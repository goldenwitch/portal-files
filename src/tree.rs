// SPDX-License-Identifier: BUSL-1.1
//! What the giver needs of what is offered. Its calls block.

use crate::address::Address;
use crate::taker::{Entry, File, What};

/// What is offered, with all that is in it. In a folder, every address and every link is followed as if it were the root of the
/// system's files, so nothing outside it is reached.
pub(crate) trait Tree: Send + Sync + 'static {
    /// What is at `address`, and whether that is a link and this what it leads to.
    fn look(&self, address: &Address) -> (bool, What);

    /// Opens the folder at `address` to be listed.
    fn list(&self, address: &Address) -> Result<Box<dyn Entries>, NotOpened>;

    /// Opens the file at `address` to be read.
    fn read(&self, address: &Address) -> Result<Box<dyn OpenFile>, NotOpened>;
}

/// A file that is being read.
pub(crate) trait OpenFile: Send {
    /// How the file is now.
    fn state(&self) -> Result<File, String>;

    /// Reads into `into` from the byte numbered `at`, and gives how many were read: none at the end.
    fn read_at(&mut self, into: &mut [u8], at: u64) -> Result<usize, NotRead>;

    /// Whether the file is still in the offer: at the address that it was opened by, or deleted. Or why that can't be told.
    fn still_there(&self) -> Result<bool, String>;
}

/// What is in a folder, one after another.
pub(crate) trait Entries: Send {
    /// The next, or why the rest can't be read; none at the end.
    fn next(&mut self) -> Option<Result<Entry, String>>;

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

/// Why nothing was read.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum NotRead {
    /// What is there can't be read, and what comes after it can be, as on a disk with a bad sector.
    #[cfg_attr(
        not(target_os = "linux"),
        allow(dead_code, reason = "only a folder has them")
    )]
    Here(String),
    /// No more of it comes, as of a download that broke off.
    Ended(String),
}
