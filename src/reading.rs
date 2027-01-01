// SPDX-License-Identifier: BUSL-1.1
//! Gives a file's contents, past what can't be read of it.

use crate::taker::File;
use crate::tree::{NotRead, OpenFile};

/// The most bytes that are read at once.
const PIECE: usize = 65536;

/// What is tried by itself where more couldn't be read: a disk's own sector, on most.
const BLOCK: u64 = 4096;

/// How much in a row can't be read before the disk is taken to have stopped answering.
const STOPPED: u64 = 16 << 20;

/// The next of a file.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Read {
    Data(Vec<u8>),
    Gap(u64),
    /// Its end, and whether it was changed since it was opened.
    Whole(bool),
    /// No more of it can be read, and why; none where it isn't there any more.
    Broken(Option<String>),
}

/// A file as it is read, a piece at a time.
pub(crate) struct Reader {
    file: Box<dyn OpenFile>,
    /// How it was as it was opened.
    state: File,
    /// How much of it is given; none where that is all there is.
    length: Option<u64>,
    /// What was read of it before anything was asked for.
    first: Option<Vec<u8>>,
    at: u64,
    /// How much was just passed over.
    in_a_row: u64,
    /// Whether any of it couldn't be read.
    gaps: bool,
}

impl Reader {
    /// To read a file that is open, and is as `state` says, from the byte numbered `from`.
    pub(crate) fn new(file: Box<dyn OpenFile>, state: File, from: u64) -> Self {
        let mut reader = Self {
            length: (state.length > 0).then_some(state.length),
            file,
            state,
            first: None,
            at: from,
            in_a_row: 0,
            gaps: false,
        };
        if from == 0 {
            reader.read_first();
        }
        reader
    }

    /// How the file was as it was opened.
    pub(crate) fn state(&self) -> &File {
        &self.state
    }

    /// Whether the file is as long as the system says, and all of it that was given could be read.
    pub(crate) fn is_sure(&self) -> bool {
        self.length == Some(self.state.length) && !self.gaps
    }

    /// How long it is; none where that can't be told.
    pub(crate) fn length(&self) -> Option<u64> {
        self.length
    }

    /// Reads a file's start, to tell how long one that ends within it is. The kernel's own files, such as those in
    /// `/proc` and `/sys`, say a wrong length.
    fn read_first(&mut self) {
        let (mut data, mut fails) = (Vec::new(), false);
        while data.len() < PIECE {
            match self.read(PIECE - data.len(), data.len() as u64) {
                Ok(more) => {
                    if more.is_empty() {
                        self.length = Some(data.len() as u64);
                        break;
                    }
                    data.extend(more);
                }
                // It is met again as the file is given, after what was read before it.
                Err(_) => {
                    fails = true;
                    break;
                }
            }
        }
        if self.length.is_some_and(|length| length < data.len() as u64) {
            // It goes on past where it was said to end.
            self.length = None;
        }
        self.first = (!fails || !data.is_empty()).then_some(data);
    }

    /// All of a file that has `most` bytes at most, and whether it was changed since it was opened. None where it is longer, or
    /// can't be had so, and then [`Reader::next`] gives it.
    pub(crate) fn whole(&mut self, most: usize) -> Option<(Vec<u8>, bool)> {
        let length = self.length;
        let first = self
            .first
            .take_if(|first| first.len() <= most && length == Some(first.len() as u64))?;
        if self.file.still_there() == Ok(true) {
            let same = self.file.state().is_ok_and(|now| now == self.state);
            return Some((first, !same));
        }
        self.first = Some(first);
        None
    }

    /// The next of it. At its end, or once it is broken, this isn't asked again.
    pub(crate) fn next(&mut self) -> Read {
        let next = self.read_next();
        // Looked at after it was read, so that nothing that was written since it was moved is given.
        match self.file.still_there() {
            Ok(true) => next,
            Ok(false) => Read::Broken(None),
            Err(why) => Read::Broken(Some(why)),
        }
    }

    fn read_next(&mut self) -> Read {
        let piece = match self.first.take() {
            Some(data) => Ok(data),
            // A disk that fails can fail to say that there is no more.
            None if self.length == Some(self.at) => Ok(Vec::new()),
            None => self.piece(),
        };
        match piece {
            Ok(data) if data.is_empty() => {
                let same = self.file.state().is_ok_and(|now| now == self.state);
                Read::Whole(!same)
            }
            Ok(data) => {
                self.at += data.len() as u64;
                self.in_a_row = 0;
                Read::Data(data)
            }
            Err(NotRead::Ended(why)) => Read::Broken(Some(why)),
            Err(NotRead::Here(why)) if self.in_a_row >= STOPPED => Read::Broken(Some(why)),
            Err(NotRead::Here(_)) => {
                let length = self.gap();
                self.at = self.at.saturating_add(length);
                self.in_a_row += length;
                self.gaps = true;
                Read::Gap(length)
            }
        }
    }

    /// The next bytes, as many as can be read at once; none at the end.
    fn piece(&mut self) -> Result<Vec<u8>, NotRead> {
        match self.read(self.most(PIECE as u64), self.at) {
            Err(NotRead::Here(why)) => {
                let block = self.most(self.block());
                let read = self.read(block, self.at);
                read.map_err(|again| match again {
                    NotRead::Here(_) => NotRead::Here(why),
                    ended => ended,
                })
            }
            read => read,
        }
    }

    /// Up to `most` bytes from the one numbered `at`; none at the end.
    fn read(&mut self, most: usize, at: u64) -> Result<Vec<u8>, NotRead> {
        let mut data = vec![0; most];
        let read = self.file.read_at(&mut data, at)?;
        data.truncate(read);
        Ok(data)
    }

    /// `bytes`, or as many as are left of the file.
    fn most(&self, bytes: u64) -> usize {
        let left = self
            .length
            .map_or(u64::MAX, |length| length.saturating_sub(self.at));
        usize::try_from(bytes.min(left)).unwrap_or(PIECE)
    }

    /// How far it is to the end of the block that is next.
    fn block(&self) -> u64 {
        BLOCK - self.at % BLOCK
    }

    /// How much can't be read from here on, of what one piece could have had. The first block is known not to be. A disk can
    /// take long over each, so each is tried once.
    fn gap(&mut self) -> u64 {
        let end = self.at.saturating_add(self.most(PIECE as u64) as u64);
        let second = self.at.saturating_add(self.block());
        let good = (second..end)
            .step_by(BLOCK as usize)
            .find(|at| self.read(BLOCK as usize, *at).is_ok());
        good.unwrap_or(end) - self.at
    }
}
