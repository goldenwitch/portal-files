// SPDX-License-Identifier: BUSL-1.1
//! What the giver needs of the system that an offered folder is on. Its calls block.

use crate::address::Address;

/// An offered folder. Every address in it, and every link, is followed as if the folder were the root of the
/// system's files, so nothing outside it is reached.
pub(crate) trait Tree: Send + Sync + 'static {
    /// What is at `address`, and whether that is a link and this what it leads to.
    fn look(&self, address: &Address) -> (bool, Is);

    /// Opens the folder at `address` to be listed.
    fn list(&self, address: &Address) -> Result<Box<dyn Entries>, NotOpened>;

    /// Opens the file at `address` to be read.
    fn read(&self, address: &Address) -> Result<Box<dyn Contents>, NotOpened>;
}

/// A file that is being read.
pub(crate) trait Contents: Send {
    /// How the file is now.
    fn state(&self) -> Result<State, String>;

    /// Reads into `into` from the byte numbered `at`, and gives how many were read: none at the end.
    fn read_at(&self, into: &mut [u8], at: u64) -> Result<usize, String>;

    /// Whether the file is still in the offer: at the address that it was opened by, or deleted. Or why that can't be told.
    fn still_there(&self) -> Result<bool, String>;
}

/// What the system says of a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct State {
    pub length: u64,
    /// Nanoseconds since 1970.
    pub changed: i64,
    /// Another for each file, on whichever disk it is.
    pub etag: Vec<u8>,
}

/// What is in a folder, one after another.
pub(crate) trait Entries: Send {
    /// The next, or why the rest can't be read; none at the end.
    fn next(&mut self) -> Option<Result<Found, String>>;

    /// Whether the folder is still at the address that it was opened by. One that another program has moved may be
    /// outside the offer now, so what was read of it since this last held is given to no one. Or why that can't be told.
    fn still_there(&self) -> Result<bool, String>;
}

/// Why a folder or a file could not be opened.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum NotOpened {
    /// Nothing is there, or something else.
    Absent,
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
    File(State),
    Other,
    /// A link that leads to nothing in the offer.
    Astray,
    Unread(String),
}
