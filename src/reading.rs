// SPDX-License-Identifier: BUSL-1.1
//! Gives a file's contents, past what can't be read of it.

use std::sync::{Arc, Mutex, PoisonError};

use contracts_behaviors::Failed;
use contracts_behaviors::typed::{Answer, Source};

use crate::address::Address;
use crate::files::{Data, Gap, Get, Opened, Unreadable, Whole, get};
use crate::giver::{Asked, cut};
use crate::tree::{Contents, NotOpened, State, Tree};

/// The most bytes in one message: `files.contract`'s size for them.
const PIECE: usize = 65536;

/// What is tried by itself where more couldn't be read: a disk's own sector, on most.
const BLOCK: u64 = 4096;

/// How much in a row can't be read before the disk is taken to have stopped answering.
const STOPPED: u64 = 16 << 20;

/// One request for a file, and the file once it is open.
#[derive(Default)]
pub struct Opening {
    asked: Asked,
    wanted: Mutex<Option<Wanted>>,
    file: Mutex<Option<Reader>>,
}

struct Wanted {
    /// None where what was asked for is no address.
    address: Option<Address>,
    unless: Vec<u8>,
    only: Vec<u8>,
    from: u64,
}

/// What is in `held`, which is left empty.
fn taken<T>(held: &Mutex<Option<T>>) -> Option<T> {
    held.lock().unwrap_or_else(PoisonError::into_inner).take()
}

impl Opening {
    pub(crate) fn new(asked: Asked, get: &Get) -> Self {
        let wanted = Wanted {
            address: Address::read(get.address.clone()),
            unless: get.unless.clone(),
            only: get.only.clone(),
            from: get.from,
        };
        Self {
            asked,
            wanted: Mutex::new(Some(wanted)),
            file: Mutex::new(None),
        }
    }
}

impl Source<get::Opening> for Arc<Opening> {
    fn next(&mut self) -> Answer<'_, get::Opening> {
        Box::pin(async move {
            let wanted = taken(&self.wanted).ok_or_else(Failed::default)?;
            Ok(
                match self.asked.read(move |tree| open(tree, &wanted)).await {
                    None => get::Opening::Unoffered,
                    Some(opened) => match opened? {
                        Ok((reader, opened)) => {
                            *self.file.lock().unwrap_or_else(PoisonError::into_inner) =
                                Some(reader);
                            opened.into()
                        }
                        Err(not) => not,
                    },
                },
            )
        })
    }
}

fn unreadable(why: &str) -> Unreadable {
    Unreadable { reason: cut(why) }
}

fn open(tree: &dyn Tree, wanted: &Wanted) -> Result<(Reader, Opened), get::Opening> {
    let address = wanted.address.as_ref().ok_or(get::Opening::Absent)?;
    let file = tree.read(address).map_err(|not| match not {
        NotOpened::Absent => get::Opening::Absent,
        NotOpened::Other => get::Opening::NotFile,
        NotOpened::Unreadable(why) => unreadable(&why).into(),
    })?;
    let state = file.state().map_err(|why| unreadable(&why))?;
    if state.etag == wanted.unless {
        return Err(get::Opening::Same);
    }
    if !wanted.only.is_empty() && state.etag != wanted.only {
        return Err(get::Opening::Changed);
    }
    if state.length > 0 && wanted.from > state.length {
        return Err(get::Opening::Changed);
    }
    let mut reader = Reader {
        length: (state.length > 0).then_some(state.length),
        file,
        state,
        first: None,
        at: wanted.from,
        in_a_row: 0,
    };
    if wanted.from == 0 {
        reader.read_first();
    }
    let opened = Opened {
        sized: reader.length.is_some(),
        length: reader.length.unwrap_or(0),
        changed: reader.state.changed.cast_unsigned(),
        etag: reader.state.etag.clone(),
    };
    Ok((reader, opened))
}

/// A file as it is read, a piece at a time.
struct Reader {
    file: Box<dyn Contents>,
    /// How it was as it was opened.
    state: State,
    /// How much of it is given; none where that is all there is.
    length: Option<u64>,
    /// What was read of it before anything was asked for.
    first: Option<Vec<u8>>,
    at: u64,
    /// How much was just passed over.
    in_a_row: u64,
}

impl Reader {
    /// Reads a file's start, to tell how long one that ends within it is. The kernel's own files, such as those in
    /// `/proc` and `/sys`, say a wrong length.
    fn read_first(&mut self) {
        let mut data = vec![0; PIECE];
        let mut read = 0;
        while read < PIECE {
            match self.file.read_at(&mut data[read..], read as u64) {
                Ok(0) => {
                    self.length = Some(read as u64);
                    break;
                }
                Ok(more) => read += more,
                // It is met again, and passed over, as the file is given.
                Err(_) => return,
            }
        }
        data.truncate(read);
        if self.length.is_some_and(|length| length < read as u64) {
            // It goes on past where it was said to end.
            self.length = None;
        }
        self.first = Some(data);
    }

    fn next(&mut self) -> get::Reading {
        let next = self.read_next();
        // Looked at after it was read, so that nothing that was written since it was moved is given.
        if self.file.still_there() {
            next
        } else {
            get::Reading::Absent
        }
    }

    fn read_next(&mut self) -> get::Reading {
        let piece = match self.first.take() {
            Some(data) if !data.is_empty() => Ok(data),
            _ => self.piece(),
        };
        match piece {
            Ok(data) if data.is_empty() => {
                let short = self.length.is_some_and(|length| self.at < length);
                let same = self.file.state().is_ok_and(|now| now == self.state);
                let changed = short || !same;
                Whole { changed }.into()
            }
            Ok(data) => {
                self.at += data.len() as u64;
                self.in_a_row = 0;
                Data { data }.into()
            }
            Err(why) if self.in_a_row >= STOPPED => unreadable(&why).into(),
            Err(_) => {
                let length = self.gap();
                self.at = self.at.saturating_add(length);
                self.in_a_row += length;
                Gap { length }.into()
            }
        }
    }

    /// The next bytes, as many as can be read at once; none at the end.
    fn piece(&self) -> Result<Vec<u8>, String> {
        self.read(self.most(PIECE as u64)).or_else(|why| {
            let block = self.most(self.block(self.at));
            self.read(block).map_err(|_| why)
        })
    }

    fn read(&self, most: usize) -> Result<Vec<u8>, String> {
        let mut data = vec![0; most];
        let read = self.file.read_at(&mut data, self.at)?;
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

    /// How far it is from `at` to the end of the block that it is in.
    fn block(&self, at: u64) -> u64 {
        BLOCK - at % BLOCK
    }

    /// How much can't be read from here on, of what one piece could have had. A disk can take long over each block.
    fn gap(&self) -> u64 {
        let most = self.most(PIECE as u64) as u64;
        let mut gap = self.block(self.at).min(most);
        while gap < most {
            let at = self.at.saturating_add(gap);
            let more = self.block(at).min(most - gap);
            let mut block = vec![0; usize::try_from(more).unwrap_or(PIECE)];
            if self.file.read_at(&mut block, at).is_ok() {
                break;
            }
            gap += more;
        }
        gap
    }
}

/// Gives a file that is open, as fast as the taker takes it.
pub(crate) struct Reading {
    asked: Asked,
    reader: Option<Reader>,
}

impl Reading {
    pub(crate) fn of(opening: &Opening) -> Self {
        Self {
            asked: opening.asked.clone(),
            reader: taken(&opening.file),
        }
    }
}

impl Source<get::Reading> for Reading {
    fn next(&mut self) -> Answer<'_, get::Reading> {
        Box::pin(async move {
            let mut reader = self.reader.take().ok_or_else(Failed::default)?;
            let read = self.asked.read(move |_| {
                let next = reader.next();
                (reader, next)
            });
            let Some(read) = read.await else {
                return Ok(get::Reading::Unoffered);
            };
            let (reader, next) = read?;
            self.reader = Some(reader);
            Ok(next)
        })
    }
}
