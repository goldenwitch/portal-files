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
use crate::tree::{Contents, Entries, Found, Is, NotOpened, State, Tree};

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
    fn look(&self, address: &Address) -> (bool, Is) {
        let address = address.as_bytes();
        let itself = open_in(&self.0, address, OFlags::PATH.union(OFlags::NOFOLLOW));
        let link = itself
            .and_then(rustix::fs::fstat)
            .is_ok_and(|stat| FileType::from_raw_mode(stat.st_mode) == FileType::Symlink);
        (link, led(&self.0, address))
    }

    fn list(&self, address: &Address) -> Result<Box<dyn Entries>, NotOpened> {
        let not = |error| match error {
            // Either what is there is no folder, or something on the way isn't, and then nothing is there.
            Errno::NOTDIR => match open_in(&self.0, address.as_bytes(), OFlags::PATH) {
                Ok(_) => NotOpened::Other,
                Err(_) => NotOpened::Absent,
            },
            error => not_opened(error),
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

    fn read(&self, address: &Address) -> Result<Box<dyn Contents>, NotOpened> {
        let address = address.as_bytes();
        // Looked at first, since to open some devices and pipes is to do something with them.
        let found = open_in(&self.0, address, OFlags::PATH).map_err(not_opened)?;
        let is_file = |opened: &OwnedFd| {
            let stat = rustix::fs::fstat(opened).map_err(not_opened)?;
            Ok(FileType::from_raw_mode(stat.st_mode) == FileType::RegularFile)
        };
        if !is_file(&found)? {
            return Err(NotOpened::Other);
        }
        // Another program can have put something else there, which isn't waited for.
        let flags = OFlags::NONBLOCK.union(OFlags::NOCTTY);
        let file = open_in(&self.0, address, flags).map_err(not_opened)?;
        if !is_file(&file)? {
            return Err(NotOpened::Other);
        }
        Ok(Box::new(Read {
            root: self.0.clone(),
            address: address.to_owned(),
            file,
        }))
    }
}

/// Why nothing was opened, of a folder or of a file.
fn not_opened(error: Errno) -> NotOpened {
    match error {
        // A link to itself, or through the system's own, leads to nothing; nor is anything below a file.
        Errno::NOENT | Errno::LOOP | Errno::NOTDIR => NotOpened::Absent,
        error => NotOpened::Unreadable(why(error)),
    }
}

/// Whether what is at `address` now is what `opened` is.
fn is_at(root: &OwnedFd, address: &[u8], opened: &Stat) -> Result<bool, Errno> {
    let there = rustix::fs::fstat(open_in(root, address, OFlags::PATH)?)?;
    Ok((opened.st_dev, opened.st_ino) == (there.st_dev, there.st_ino))
}

struct Read {
    root: Arc<OwnedFd>,
    address: Vec<u8>,
    file: OwnedFd,
}

impl Contents for Read {
    fn state(&self) -> Result<State, String> {
        rustix::fs::fstat(&self.file)
            .map(|stat| state(&stat))
            .map_err(why)
    }

    fn read_at(&self, into: &mut [u8], at: u64) -> Result<usize, String> {
        rustix::io::retry_on_intr(|| rustix::io::pread(&self.file, &mut *into, at)).map_err(why)
    }

    fn still_there(&self) -> bool {
        rustix::fs::fstat(&self.file).is_ok_and(|mine| {
            // One that was deleted, or that another has taken the place of, is nowhere else.
            mine.st_nlink == 0 || is_at(&self.root, &self.address, &mine).unwrap_or(false)
        })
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
        // The offered folder itself is held open, so it is at its address though it was deleted.
        Ok(mine.st_nlink > 0 && is_at(&self.root, &self.address, &mine)?)
    }

    /// What the link `name` in this folder leads to.
    fn follow(&self, name: &[u8]) -> Is {
        let mut address = self.address.clone();
        if !address.is_empty() {
            address.push(b'/');
        }
        address.extend(name);
        led(&self.root, &address)
    }
}

/// What `address` leads to.
fn led(root: &OwnedFd, address: &[u8]) -> Is {
    match open_in(root, address, OFlags::PATH).and_then(rustix::fs::fstat) {
        Ok(stat) => is(&stat),
        Err(Errno::NOENT | Errno::LOOP | Errno::NOTDIR) => Is::Astray,
        Err(error) => Is::Unread(why(error)),
    }
}

fn is(stat: &Stat) -> Is {
    match FileType::from_raw_mode(stat.st_mode) {
        FileType::Directory => Is::Folder,
        FileType::RegularFile => Is::File(state(stat)),
        _ => Is::Other,
    }
}

fn state(stat: &Stat) -> State {
    let length = stat.st_size.cast_unsigned();
    let changed = stat
        .st_mtime
        .saturating_mul(1_000_000_000)
        .saturating_add(i64::try_from(stat.st_mtime_nsec).unwrap_or(0));
    // The disk's own number for the file, which a move keeps.
    let etag = [stat.st_ino, length, changed.cast_unsigned()];
    State {
        length,
        changed,
        etag: etag.map(u64::to_le_bytes).concat(),
        disk: stat.st_dev,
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
    fn what_is_at_an_address_says_whether_that_is_a_link() {
        let folder = tempfile::tempdir().expect("a folder");
        std::fs::write(folder.path().join("file"), "1").expect("written");
        for (name, to) in [("link", "file"), ("nowhere", "gone")] {
            std::os::unix::fs::symlink(to, folder.path().join(name)).expect("linked");
        }
        let root = Root::open(folder.path()).expect("a folder");
        let look = |address: &str| {
            let (link, is) = root.look(&Address::read(address.into()).expect("an address"));
            (link, matches!(is, Is::File(_)), is == Is::Astray)
        };
        assert_eq!(look("file"), (false, true, false));
        assert_eq!(look("link"), (true, true, false));
        assert_eq!(look("nowhere"), (true, false, true));
        assert_eq!(look("gone"), (false, false, true));
        assert_eq!(root.look(&Address::offer()), (false, Is::Folder));
    }

    #[test]
    fn a_reason_is_in_words() {
        assert_eq!(why(Errno::ACCESS), "Permission denied");
    }
}
