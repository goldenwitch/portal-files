// SPDX-License-Identifier: BUSL-1.1
//! The contents of one file, wherever they come from: a download, the raw bytes of a disk, or what a program makes.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

use crate::address::Address;
use crate::taker::{Etag, File, What};
use crate::tree::{Entries, NotOpened, OpenFile, Tree};

/// Gives the contents of one file, which an application offers with [`Source::contents`](crate::Source::contents). Its call can
/// block, and one taker's is made after another's.
pub trait Contents: Send + 'static {
    /// Reads into `into` from the byte numbered `at`, and gives how many were read: none at the end. A taker that gets all of it from its
    /// start asks for the bytes in their order.
    ///
    /// # Errors
    ///
    /// None can be read there, and whether any can be after that.
    fn read_at(&mut self, into: &mut [u8], at: u64) -> Result<usize, NotRead>;
}

/// Why nothing was read, for a person to read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotRead {
    /// What is there can't be read, and what comes after it can be, as on a disk with a bad sector. The taker gets a gap.
    Here(String),
    /// No more of it comes, as of a download that broke off. The taker's get ends.
    Ended(String),
}

/// One file, which is the whole offer.
pub(crate) struct One {
    contents: Arc<Mutex<dyn Contents>>,
    state: File,
    /// Its length, where that is known.
    length: Option<u64>,
}

impl One {
    /// # Panics
    ///
    /// The system gives no random bytes.
    pub(crate) fn new(contents: impl Contents, length: Option<u64>) -> Self {
        // These are its contents for as long as it is offered, and no others.
        let mut etag = vec![0; 16];
        getrandom::fill(&mut etag).expect("the system gives random bytes");
        Self {
            contents: Arc::new(Mutex::new(contents)),
            state: File {
                length: length.unwrap_or(0),
                changed: Some(SystemTime::now()),
                etag: Etag(etag),
            },
            length,
        }
    }
}

impl Tree for One {
    fn look(&self, address: &Address) -> (bool, What) {
        let what = if *address == Address::offer() {
            What::File(self.state.clone())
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
        Ok(Box::new(Opened {
            contents: self.contents.clone(),
            state: self.state.clone(),
            length: self.length,
        }))
    }
}

struct Opened {
    contents: Arc<Mutex<dyn Contents>>,
    state: File,
    length: Option<u64>,
}

impl OpenFile for Opened {
    fn state(&self) -> Result<File, String> {
        Ok(self.state.clone())
    }

    fn read_at(&self, into: &mut [u8], at: u64) -> Result<usize, NotRead> {
        let mut contents = self.contents.lock().unwrap_or_else(PoisonError::into_inner);
        let read = contents.read_at(into, at)?;
        if read == 0 && !into.is_empty() && self.length.is_some_and(|length| at < length) {
            return Err(NotRead::Ended("it ended before its length".to_owned()));
        }
        Ok(read.min(into.len()))
    }

    fn still_there(&self) -> Result<bool, String> {
        Ok(true)
    }
}
