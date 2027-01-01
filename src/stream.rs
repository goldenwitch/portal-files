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
        let mut from = self.from.lock().unwrap_or_else(PoisonError::into_inner);
        let from = from.take();
        let gone = || NotOpened::Unreadable("it comes once, and was asked for already".to_owned());
        Ok(Box::new(Opened {
            file: self.file.clone(),
            length: self.length,
            left: Left::Some(from.ok_or_else(gone)?, 0),
        }))
    }
}

struct Opened {
    file: File,
    length: Option<u64>,
    left: Left,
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
    /// The next bytes, from the one numbered `wanted` on, as many as come at once; none at the end.
    fn next(&mut self, into: &mut [u8], wanted: u64, length: Option<u64>) -> Result<usize, String> {
        let (from, at) = match self {
            Self::Some(from, at) => (from, at),
            Self::None => return Ok(0),
            Self::Broken(why) => return Err(why.clone()),
        };
        if *at != wanted {
            return Err("it comes in its order alone".to_owned());
        }
        let read = some(from, into)?;
        *at += read as u64;
        let all = match length {
            None => read == 0,
            Some(length) if *at > length => return Err(PAST.to_owned()),
            Some(length) if *at < length => {
                if read == 0 {
                    return Err("it ended before its length".to_owned());
                }
                false
            }
            // It says only now whether there is more, and, if it checks what it gives, whether that is good.
            Some(_) => {
                if some(from, &mut [0])? > 0 {
                    return Err(PAST.to_owned());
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

const PAST: &str = "it goes on past its length";

/// Reads once, though the system interrupts that.
fn some(from: &mut dyn Read, into: &mut [u8]) -> Result<usize, String> {
    loop {
        return match from.read(into) {
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(error) => Err(error.to_string()),
            Ok(read) if read > into.len() => Err("it gave more than there was room for".to_owned()),
            Ok(read) => Ok(read),
        };
    }
}

impl OpenFile for Opened {
    fn state(&self) -> Result<File, String> {
        Ok(self.file.clone())
    }

    fn read_at(&mut self, into: &mut [u8], at: u64) -> Result<usize, NotRead> {
        self.left.next(into, at, self.length).map_err(|why| {
            self.left = Left::Broken(why.clone());
            NotRead::Ended(why)
        })
    }

    fn still_there(&self) -> Result<bool, String> {
        Ok(true)
    }
}
