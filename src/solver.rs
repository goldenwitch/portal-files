// SPDX-License-Identifier: BUSL-1.1
//! Says what the giver reads next for an ask, as `design/asking.md` has it. It reads nothing itself.

use std::collections::VecDeque;

use crate::address::{Address, BESIDE};

/// How many entries are read at a time.
const AT_ONCE: usize = 64;

/// How many entries of a folder come before what is in the files among them.
const TOGETHER: usize = 1000;

/// How many bytes a file has at most that is read before the large ones.
const SMALL: u64 = 65536;

/// What to do next.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Next {
    /// Look at a place to start at. None is one that is no address.
    Look(Option<Address>),
    /// Open a folder to be listed, and leave the one before.
    Enter(Folder),
    /// Read so many more entries of that folder at most.
    List(usize),
    /// Read a file.
    Read(u64, Address),
    /// There is no more to do.
    Over,
}

/// A folder to go into, by its number, and how many levels it is below its start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Folder {
    pub entry: u64,
    pub address: Address,
    pub level: u64,
}

pub(crate) struct Solver {
    starts: VecDeque<Option<Address>>,
    /// The folders that are yet to be gone into, the next one last.
    folders: Vec<Folder>,
    small: VecDeque<(u64, Address)>,
    large: VecDeque<(u64, Address)>,
    /// How many more entries of the folder that is listed come before what is in the files among them; none once it is listed.
    left: Option<usize>,
    /// How many bytes more may be remembered: of starts and folders, and of large files.
    room: usize,
    room_for_large: usize,
}

/// There is no room to remember it.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct NoRoom;

impl Solver {
    /// One that remembers `room` bytes at most, and as many of large files.
    pub(crate) fn new(room: usize) -> Self {
        Self {
            starts: VecDeque::new(),
            folders: Vec::new(),
            small: VecDeque::new(),
            large: VecDeque::new(),
            left: None,
            room,
            room_for_large: room,
        }
    }

    pub(crate) fn start(&mut self, address: Option<Address>) -> Result<(), NoRoom> {
        let size = address.as_ref().map_or(BESIDE, Address::size);
        self.room = self.room.checked_sub(size).ok_or(NoRoom)?;
        self.starts.push_back(address);
        Ok(())
    }

    /// Takes a folder that is to be gone into.
    pub(crate) fn folder(&mut self, folder: Folder) -> Result<(), NoRoom> {
        let room = self.room.checked_sub(folder.address.size());
        self.room = room.ok_or(NoRoom)?;
        self.folders.push(folder);
        Ok(())
    }

    /// Takes a file that is to be read, and is `length` bytes long, or doesn't say how long.
    pub(crate) fn file(&mut self, entry: u64, address: Address, length: u64) {
        let room = self.room_for_large.checked_sub(address.size());
        match room.filter(|_| length > SMALL) {
            Some(room) => {
                self.room_for_large = room;
                self.large.push_back((entry, address));
            }
            None => self.small.push_back((entry, address)),
        }
    }

    /// Takes how many entries came of the folder that is listed, and whether there are more.
    pub(crate) fn listed(&mut self, came: usize, more: bool) {
        self.left = self
            .left
            .map(|left| left.saturating_sub(came))
            .filter(|_| more);
    }

    pub(crate) fn next(&mut self) -> Next {
        if let Some(start) = self.starts.pop_front() {
            return Next::Look(start);
        }
        if let Some(left @ 1..) = self.left {
            return Next::List(left.min(AT_ONCE));
        }
        if let Some((entry, address)) = self.small.pop_front() {
            return Next::Read(entry, address);
        }
        if self.left.is_some() {
            self.left = Some(TOGETHER);
            return Next::List(AT_ONCE);
        }
        if let Some(folder) = self.folders.pop() {
            self.room += folder.address.size();
            self.left = Some(TOGETHER);
            return Next::Enter(folder);
        }
        self.large
            .pop_front()
            .map_or(Next::Over, |(entry, address)| Next::Read(entry, address))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(address: &str) -> Address {
        Address::read(address.into()).expect("an address")
    }

    fn folder(entry: u64, address: &str) -> Folder {
        Folder {
            entry,
            address: at(address),
            level: 1,
        }
    }

    fn read(entry: u64, address: &str) -> Next {
        Next::Read(entry, at(address))
    }

    #[test]
    fn small_files_come_after_the_entries_and_large_ones_last() {
        let mut solver = Solver::new(10_000);
        solver.start(Some(at("a"))).expect("room");
        solver.start(None).expect("room");
        assert_eq!(solver.next(), Next::Look(Some(at("a"))));
        solver.folder(folder(1, "a")).expect("room");
        assert_eq!(solver.next(), Next::Look(None));
        assert_eq!(solver.next(), Next::Enter(folder(1, "a")));
        assert_eq!(solver.next(), Next::List(64));
        solver.file(2, at("a/large"), SMALL + 1);
        solver.file(3, at("a/small"), SMALL);
        solver.file(4, at("a/unknown"), 0);
        solver.folder(folder(5, "a/b")).expect("room");
        solver.folder(folder(6, "a/c")).expect("room");
        solver.listed(5, true);
        assert_eq!(solver.next(), Next::List(64));
        solver.listed(0, false);
        assert_eq!(solver.next(), read(3, "a/small"));
        assert_eq!(solver.next(), read(4, "a/unknown"));
        // All that is below a folder comes before the next beside it.
        assert_eq!(solver.next(), Next::Enter(folder(6, "a/c")));
        solver.folder(folder(7, "a/c/d")).expect("room");
        solver.listed(1, false);
        assert_eq!(solver.next(), Next::Enter(folder(7, "a/c/d")));
        solver.listed(0, false);
        assert_eq!(solver.next(), Next::Enter(folder(5, "a/b")));
        solver.listed(0, false);
        assert_eq!(solver.next(), read(2, "a/large"));
        assert_eq!(solver.next(), Next::Over);
        assert_eq!(solver.next(), Next::Over);
    }

    #[test]
    fn a_thousand_entries_come_before_what_is_in_the_files_among_them() {
        let mut solver = Solver::new(10_000);
        solver.folder(folder(1, "a")).expect("room");
        assert_eq!(solver.next(), Next::Enter(folder(1, "a")));
        for _ in 0..2 {
            let mut listed = 0;
            while listed < TOGETHER {
                let most = 64.min(TOGETHER - listed);
                assert_eq!(solver.next(), Next::List(most));
                solver.file(listed as u64, at("a/x"), 1);
                solver.listed(most, true);
                listed += most;
            }
            for _ in 0..16 {
                assert!(matches!(solver.next(), Next::Read(..)));
            }
        }
        assert_eq!(solver.next(), Next::List(64));
    }

    #[test]
    fn what_it_remembers_is_bounded() {
        let one = at("a").size();
        let mut solver = Solver::new(2 * one + BESIDE);
        solver.start(Some(at("a"))).expect("room");
        solver.start(None).expect("room");
        assert_eq!(solver.folder(folder(1, "bb")), Err(NoRoom));
        solver.folder(folder(1, "b")).expect("room");
        assert_eq!(solver.start(None), Err(NoRoom));
        // There is room again once it is gone into.
        for _ in 0..2 {
            assert!(matches!(solver.next(), Next::Look(_)));
        }
        assert_eq!(solver.next(), Next::Enter(folder(1, "b")));
        solver.listed(0, false);
        solver.folder(folder(2, "c")).expect("room");
        assert_eq!(solver.folder(folder(3, "d")), Err(NoRoom));

        // A large file that there is no room for comes with the small ones.
        let mut solver = Solver::new(2 * one + 1);
        for (entry, address) in [(1, "a"), (2, "bb"), (3, "c")] {
            solver.file(entry, at(address), u64::MAX);
        }
        solver.file(4, at("d"), 1);
        for (entry, address) in [(3, "c"), (4, "d"), (1, "a"), (2, "bb")] {
            assert_eq!(solver.next(), read(entry, address));
        }
        assert_eq!(solver.next(), Next::Over);
    }
}
