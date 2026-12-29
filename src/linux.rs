// SPDX-License-Identifier: BUSL-1.1
//! A folder on Linux. The kernel follows each address and each link in it, with the folder as their root, as it
//! opens what they lead to: a link that another program changes meanwhile is followed so too.

use std::ffi::OsStr;
use std::os::fd::OwnedFd;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::sync::Arc;

use rustix::fs::{AtFlags, Dir, FileType, Mode, OFlags, ResolveFlags, Stat};
use rustix::io::Errno;

use crate::address::Address;
use crate::tree::{Entries, Found, Is, NotOpened, Tree};

/// How many times an open is tried again that the kernel gave up because something moved meanwhile.
const TRIES: usize = 64;

pub(crate) struct Root(Arc<OwnedFd>);

impl Root {
    pub(crate) fn open(path: &Path) -> std::io::Result<Self> {
        let flags = OFlags::PATH.union(OFlags::DIRECTORY);
        let root = rustix::fs::open(path, flags.union(OFlags::CLOEXEC), Mode::empty())?;
        // A kernel that can't keep to the folder is found here, and not at the first request.
        open_in(&root, b"", OFlags::PATH)?;
        Ok(Self(Arc::new(root)))
    }
}

/// Opens what is at `address`, with `root` as the root of it and of every link on the way.
fn open_in(root: &OwnedFd, address: &[u8], flags: OFlags) -> Result<OwnedFd, Errno> {
    let path = if address.is_empty() { b"." } else { address };
    // No program that the application starts is given it.
    let flags = flags.union(OFlags::CLOEXEC);
    let keep = ResolveFlags::IN_ROOT.union(ResolveFlags::NO_MAGICLINKS);
    let path = OsStr::from_bytes(path);
    for _ in 0..TRIES {
        match rustix::fs::openat2(root, path, flags, Mode::empty(), keep) {
            Err(Errno::AGAIN | Errno::INTR) => {}
            opened => return opened,
        }
    }
    Err(Errno::AGAIN)
}

/// Why the system would not do something, without its number for it.
fn why(error: Errno) -> String {
    let said = std::io::Error::from(error).to_string();
    said.split(" (os error").next().unwrap_or(&said).to_owned()
}

impl Tree for Root {
    fn list(&self, address: &Address) -> Result<Box<dyn Entries>, NotOpened> {
        let not = |error| match error {
            // A link to itself, or through the system's own, leads to nothing.
            Errno::NOENT | Errno::LOOP => NotOpened::Absent,
            // Either what is there is no folder, or something on the way isn't, and then nothing is there.
            Errno::NOTDIR => match open_in(&self.0, address.as_bytes(), OFlags::PATH) {
                Ok(_) => NotOpened::NotFolder,
                Err(_) => NotOpened::Absent,
            },
            error => NotOpened::Unreadable(why(error)),
        };
        let folder = open_in(&self.0, address.as_bytes(), OFlags::DIRECTORY).map_err(not)?;
        let entries = Dir::read_from(&folder).map_err(not)?;
        Ok(Box::new(Listed {
            root: self.0.clone(),
            address: address.as_bytes().to_owned(),
            folder,
            entries,
        }))
    }
}

struct Listed {
    root: Arc<OwnedFd>,
    address: Vec<u8>,
    folder: OwnedFd,
    entries: Dir,
}

impl Entries for Listed {
    fn still_there(&self) -> bool {
        self.is_there().unwrap_or(false)
    }

    fn next(&mut self) -> Option<Result<Found, String>> {
        loop {
            let entry = match self.entries.next()? {
                Ok(entry) => entry,
                Err(error) => return Some(Err(why(error))),
            };
            let name = entry.file_name().to_bytes();
            if matches!(name, b"." | b"..") {
                continue;
            }
            match rustix::fs::statat(&self.folder, entry.file_name(), AtFlags::SYMLINK_NOFOLLOW) {
                // It has gone since the folder was read.
                Err(Errno::NOENT) => {}
                Err(error) => {
                    let is = Is::Unread(why(error));
                    let name = name.to_owned();
                    let link = false;
                    return Some(Ok(Found { name, link, is }));
                }
                Ok(stat) => {
                    let link = FileType::from_raw_mode(stat.st_mode) == FileType::Symlink;
                    let is = if link { self.follow(name) } else { is(&stat) };
                    let name = name.to_owned();
                    return Some(Ok(Found { name, link, is }));
                }
            }
        }
    }
}

impl Listed {
    fn is_there(&self) -> Result<bool, Errno> {
        let mine = rustix::fs::fstat(&self.folder)?;
        let there = open_in(&self.root, &self.address, OFlags::PATH)?;
        let there = rustix::fs::fstat(there)?;
        // The offered folder itself is held open, so it is at its address though it was deleted.
        Ok(mine.st_nlink > 0 && (mine.st_dev, mine.st_ino) == (there.st_dev, there.st_ino))
    }

    /// What the link `name` in this folder leads to.
    fn follow(&self, name: &[u8]) -> Is {
        let mut address = self.address.clone();
        if !address.is_empty() {
            address.push(b'/');
        }
        address.extend(name);
        let led = open_in(&self.root, &address, OFlags::PATH).and_then(rustix::fs::fstat);
        match led {
            Ok(stat) => is(&stat),
            Err(Errno::NOENT | Errno::LOOP | Errno::NOTDIR) => Is::Astray,
            Err(error) => Is::Unread(why(error)),
        }
    }
}

fn is(stat: &Stat) -> Is {
    match FileType::from_raw_mode(stat.st_mode) {
        FileType::Directory => Is::Folder,
        FileType::RegularFile => {
            let length = stat.st_size.cast_unsigned();
            let changed = stat
                .st_mtime
                .saturating_mul(1_000_000_000)
                .saturating_add(i64::try_from(stat.st_mtime_nsec).unwrap_or(0));
            // The disk's own number for the file, which a move keeps.
            let etag = [stat.st_ino, length, changed.cast_unsigned()];
            Is::File {
                length,
                changed,
                etag: etag.map(u64::to_le_bytes).concat(),
            }
        }
        _ => Is::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_opened_is_given_to_no_other_program() {
        let root = Root::open(Path::new("/")).expect("a folder");
        let opened = open_in(&root.0, b"proc", OFlags::DIRECTORY).expect("a folder");
        for held in [&*root.0, &opened] {
            let flags = rustix::io::fcntl_getfd(held).expect("open");
            assert!(flags.contains(rustix::io::FdFlags::CLOEXEC));
        }
    }

    #[test]
    fn a_reason_is_in_words() {
        assert_eq!(why(Errno::ACCESS), "Permission denied");
    }
}
