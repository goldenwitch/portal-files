// SPDX-License-Identifier: BUSL-1.1
//! What the giver needs of the system that an offered folder is on. Its calls block.

use crate::address::Address;

/// An offered folder. Every address in it, and every link, is followed as if the folder were the root of the
/// system's files, so nothing outside it is reached.
pub(crate) trait Tree: Send + Sync + 'static {
    /// Opens the folder at `address` to be listed.
    fn list(&self, address: &Address) -> Result<Box<dyn Entries>, NotOpened>;
}

/// What is in a folder, one after another.
pub(crate) trait Entries: Send {
    /// The next, or why the rest can't be read; none at the end.
    fn next(&mut self) -> Option<Result<Found, String>>;

    /// Whether the folder is still at the address that it was opened by. One that another program has moved may be
    /// outside the offer now, so what was read of it since this last held is given to no one.
    fn still_there(&self) -> bool;
}

/// Why a folder could not be opened.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum NotOpened {
    Absent,
    NotFolder,
    Unreadable(String),
}

/// An entry, as the system has it.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Found {
    pub name: Vec<u8>,
    /// Whether it is a link, and `is` what it leads to.
    pub link: bool,
    pub is: Is,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Is {
    Folder,
    File {
        length: u64,
        /// Nanoseconds since 1970.
        changed: i64,
        etag: Vec<u8>,
    },
    Other,
    /// A link that leads to nothing in the offer.
    Astray,
    Unread(String),
}
