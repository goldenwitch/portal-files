// SPDX-License-Identifier: BUSL-1.1
//! Bytes that come once, in their order, as the contents of one file: a download, or what another program says.

use std::io::{ErrorKind, Read};
use std::sync::{Mutex, PoisonError};
use std::time::SystemTime;

use crate::address::Address;
use crate::taker::{Etag, File, What};
use crate::tree::{Entries, NotOpened, NotRead, OpenFile, Tree};

/// A stream, which is the whole offer.
pub(crate) struct Stream {
    /// Until it is got, which it is once.
    from: Mutex<Option<Box<dyn Read + Send>>>,
    file: File,
    /// Its length, where that is known.
    length: Option<u64>,
}

impl Stream {
    /// # Panics
    ///
    /// The system gives no random bytes.
    pub(crate) fn new(from: impl Read + Send + 'static, length: Option<u64>) -> Self {
        let mut etag = vec![0; 16];
        getrandom::fill(&mut etag).expect("the system gives random bytes");
        Self {
            from: Mutex::new(Some(Box::new(from))),
            file: File {
                length: length.unwrap_or(0),
                changed: Some(SystemTime::now()),
                etag: Etag(etag),
            },
            length,
        }
    }
}

impl Tree for Stream {
    fn look(&self, address: &Address) -> (bool, What) {
        let what = if *address == Address::offer() {
            What::File(self.file.clone())
        } else {
            What::Astray
        };
        (false, what)
    }

    fn list(&self, _: &Address) -> Result<Box<dyn Entries>, NotOpened> {
        Err(NotOpened::Absent)
    }

    fn read(&self, address: &Address) -> Result<Box<dyn OpenFile>, NotOpened> {
        if *address != Address::offer() {
            return Err(NotOpened::Absent);
        }
        let from = self.from.lock().unwrap_or_else(PoisonError::into_inner);
        let from = { from }.take();
        let gone = || NotOpened::Unreadable("it comes once, and was asked for already".to_owned());
        Ok(Box::new(Opened {
            file: self.file.clone(),
            length: self.length,
            left: Mutex::new(Left::Some(from.ok_or_else(gone)?, 0)),
        }))
    }
}

struct Opened {
    file: File,
    length: Option<u64>,
    left: Mutex<Left>,
}

/// What is left of a stream. Once it has ended it stays so, whatever it would say if it were read again.
enum Left {
    /// More may come, from the byte of this number on.
    Some(Box<dyn Read + Send>, u64),
    /// All of it has come.
    None,
    /// No more comes, and why.
    Broken(String),
}

impl Left {
    /// The next bytes, as many as come at once; none at the end.
    fn next(&mut self, into: &mut [u8], length: Option<u64>) -> Result<usize, String> {
        let (from, at) = match self {
            Self::Some(from, at) => (from, at),
            Self::None => return Ok(0),
            Self::Broken(why) => return Err(why.clone()),
        };
        let read = some(from, into).map_err(|error| error.to_string())?;
        *at += read as u64;
        // That there is no more is known as its last bytes come, since no more than its length is asked for.
        let all = match length {
            None => read == 0,
            Some(length) if *at > length => return Err("it goes on past its length".to_owned()),
            Some(length) if *at < length => {
                if read == 0 {
                    return Err("it ended before its length".to_owned());
                }
                false
            }
            Some(_) => {
                if matches!(some(from, &mut [0]), Ok(1..)) {
                    return Err("it goes on past its length".to_owned());
                }
                true
            }
        };
        if all {
            *self = Self::None;
        }
        Ok(read)
    }
}

/// Reads once, though the system interrupts that.
fn some(from: &mut dyn Read, into: &mut [u8]) -> std::io::Result<usize> {
    loop {
        match from.read(into) {
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            read => return read,
        }
    }
}

impl OpenFile for Opened {
    fn state(&self) -> Result<File, String> {
        Ok(self.file.clone())
    }

    /// A reader asks for what comes after what it had.
    fn read_at(&self, into: &mut [u8], _: u64) -> Result<usize, NotRead> {
        let mut left = self.left.lock().unwrap_or_else(PoisonError::into_inner);
        left.next(into, self.length).map_err(|why| {
            *left = Left::Broken(why.clone());
            NotRead::Ended(why)
        })
    }

    fn still_there(&self) -> Result<bool, String> {
        Ok(true)
    }
}
