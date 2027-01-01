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

use crate::address::{Address, Name};
use crate::contents::NotRead;
use crate::taker::{Entry, Etag, File, What, time};
use crate::tree::{Entries, NotOpened, OpenFile, Tree};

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
    fn look(&self, address: &Address) -> (bool, What) {
        let address = address.as_bytes();
        let itself = open_in(&self.0, address, OFlags::PATH.union(OFlags::NOFOLLOW));
        let link = itself
            .and_then(rustix::fs::fstat)
            .is_ok_and(|stat| FileType::from_raw_mode(stat.st_mode) == FileType::Symlink);
        (link, led(&self.0, address))
    }

    fn list(&self, address: &Address) -> Result<Box<dyn Entries>, NotOpened> {
        let folder = open_in(&self.0, address.as_bytes(), OFlags::DIRECTORY).map_err(not_opened)?;
        let entries = Dir::read_from(&folder).map_err(not_opened)?;
        Ok(Box::new(Listed {
            root: self.0.clone(),
            address: address.as_bytes().to_owned(),
            folder,
            entries,
            lost: Vec::new(),
        }))
    }

    fn read(&self, address: &Address) -> Result<Box<dyn OpenFile>, NotOpened> {
        let address = address.as_bytes();
        // Looked at first, since to open some devices and pipes is to do something with them.
        let found = open_in(&self.0, address, OFlags::PATH).map_err(not_opened)?;
        let is_file = |opened: &OwnedFd| {
            let stat = rustix::fs::fstat(opened).map_err(not_opened)?;
            Ok(FileType::from_raw_mode(stat.st_mode) == FileType::RegularFile)
        };
        if !is_file(&found)? {
            return Err(NotOpened::Absent);
        }
        // Another program can have put something else there, which isn't waited for.
        let flags = OFlags::NONBLOCK.union(OFlags::NOCTTY);
        let file = open_in(&self.0, address, flags).map_err(not_opened)?;
        if !is_file(&file)? {
            return Err(NotOpened::Absent);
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

/// Whether what is at `address` now is what `opened` is, or why that can't be told.
fn is_at(root: &OwnedFd, address: &[u8], opened: &Stat) -> Result<bool, String> {
    match open_in(root, address, OFlags::PATH).and_then(rustix::fs::fstat) {
        Ok(there) => Ok((opened.st_dev, opened.st_ino) == (there.st_dev, there.st_ino)),
        Err(Errno::NOENT | Errno::LOOP | Errno::NOTDIR) => Ok(false),
        Err(error) => Err(why(error)),
    }
}

struct Read {
    root: Arc<OwnedFd>,
    address: Vec<u8>,
    file: OwnedFd,
}

impl OpenFile for Read {
    fn state(&self) -> Result<File, String> {
        rustix::fs::fstat(&self.file)
            .map(|stat| state(&stat))
            .map_err(why)
    }

    fn read_at(&self, into: &mut [u8], at: u64) -> Result<usize, NotRead> {
        rustix::io::retry_on_intr(|| rustix::io::pread(&self.file, &mut *into, at))
            .map_err(|error| NotRead::Here(why(error)))
    }

    fn still_there(&self) -> Result<bool, String> {
        let mine = rustix::fs::fstat(&self.file).map_err(why)?;
        // One that was deleted, or that another has taken the place of, is nowhere else.
        Ok(mine.st_nlink == 0 || is_at(&self.root, &self.address, &mine)?)
    }
}

struct Listed {
    root: Arc<OwnedFd>,
    address: Vec<u8>,
    folder: OwnedFd,
    entries: Dir,
    /// The names that were listed and couldn't be found.
    lost: Vec<Vec<u8>>,
}

impl Entries for Listed {
    fn still_there(&self) -> Result<bool, String> {
        let mine = rustix::fs::fstat(&self.folder).map_err(why)?;
        // The offered folder itself is held open, so it is at its address though it was deleted.
        Ok(mine.st_nlink > 0 && is_at(&self.root, &self.address, &mine)?)
    }

    fn next(&mut self) -> Option<Result<Entry, String>> {
        loop {
            let Some(entry) = self.entries.next() else {
                return self.next_lost();
            };
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => return Some(Err(why(error))),
            };
            let name = entry.file_name().to_bytes();
            if matches!(name, b"." | b"..") {
                continue;
            }
            match rustix::fs::statat(&self.folder, entry.file_name(), AtFlags::SYMLINK_NOFOLLOW) {
                // It has gone since the folder was read, or the disk lists what it hasn't got.
                Err(Errno::NOENT) => self.lost.push(name.to_owned()),
                Err(error) => {
                    let what = What::Unreadable(why(error));
                    return Some(Ok(named(name, false, what)));
                }
                Ok(stat) => {
                    let link = FileType::from_raw_mode(stat.st_mode) == FileType::Symlink;
                    let what = if link { self.follow(name) } else { is(&stat) };
                    return Some(Ok(named(name, link, what)));
                }
            }
        }
    }
}

impl Listed {
    /// The next of what couldn't be found and is listed still, once all else was given.
    fn next_lost(&mut self) -> Option<Result<Entry, String>> {
        while let Some(name) = self.lost.pop() {
            let listed = match Dir::read_from(&self.folder) {
                Ok(entries) => entries,
                Err(error) => return Some(Err(why(error))),
            };
            let mut listed = listed.filter_map(Result::ok);
            if listed.any(|entry| entry.file_name().to_bytes() == name) {
                let what = What::Unreadable("it is listed, and can't be found".to_owned());
                return Some(Ok(named(&name, false, what)));
            }
        }
        None
    }

    /// What the link `name` in this folder leads to.
    fn follow(&self, name: &[u8]) -> What {
        let mut address = self.address.clone();
        if !address.is_empty() {
            address.push(b'/');
        }
        address.extend(name);
        led(&self.root, &address)
    }
}

/// An entry by the name that the system has for it. One whose name is too long to send has as much of it as can be.
fn named(name: &[u8], link: bool, what: What) -> Entry {
    let whole = Name::new(name);
    let what = if whole.is_ok() {
        what
    } else {
        What::Unreadable("its name is too long".to_owned())
    };
    let name = whole.unwrap_or_else(|_| Name::cut(name));
    Entry { name, link, what }
}

/// What `address` leads to.
fn led(root: &OwnedFd, address: &[u8]) -> What {
    match open_in(root, address, OFlags::PATH).and_then(rustix::fs::fstat) {
        Ok(stat) => is(&stat),
        Err(Errno::NOENT | Errno::LOOP | Errno::NOTDIR) => What::Astray,
        Err(error) => What::Unreadable(why(error)),
    }
}

fn is(stat: &Stat) -> What {
    match FileType::from_raw_mode(stat.st_mode) {
        FileType::Directory => What::Folder,
        FileType::RegularFile => What::File(state(stat)),
        _ => What::Other,
    }
}

fn state(stat: &Stat) -> File {
    let length = stat.st_size.cast_unsigned();
    let changed = stat
        .st_mtime
        .saturating_mul(1_000_000_000)
        .saturating_add(i64::try_from(stat.st_mtime_nsec).unwrap_or(0));
    // The disk's own number for the file, which a move keeps, and the disk's.
    let etag = [stat.st_dev, stat.st_ino, length, changed.cast_unsigned()];
    File {
        length,
        changed: time(changed),
        etag: Etag(etag.map(u64::to_le_bytes).concat()),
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
            let (link, what) = root.look(&Address::read(address.into()).expect("an address"));
            (link, matches!(what, What::File(_)), what == What::Astray)
        };
        assert_eq!(look("file"), (false, true, false));
        assert_eq!(look("link"), (true, true, false));
        assert_eq!(look("nowhere"), (true, false, true));
        assert_eq!(look("gone"), (false, false, true));
        assert_eq!(root.look(&Address::offer()), (false, What::Folder));
    }

    #[test]
    fn two_files_have_different_etags_though_only_their_disks_differ() {
        let root = Root::open(Path::new("/")).expect("a folder");
        let mut stat = rustix::fs::fstat(&*root.0).expect("it");
        let one = state(&stat).etag;
        assert_eq!(state(&stat).etag, one);
        stat.st_dev += 1;
        assert_ne!(state(&stat).etag, one);
    }

    #[test]
    fn what_cant_be_told_isnt_said_to_be_gone() {
        let root = Root::open(Path::new("/")).expect("a folder");
        let stat = rustix::fs::fstat(&*root.0).expect("it");
        let at = |address: &[u8]| is_at(&root.0, address, &stat);
        assert_eq!(at(b""), Ok(true));
        assert_eq!(at(b"proc"), Ok(false));
        assert_eq!(at(b"no such file"), Ok(false));
        assert_eq!(at(&[b'a'; 5000]), Err("File name too long".to_owned()));
    }

    #[test]
    fn a_name_that_is_listed_and_cant_be_found_is_told_of() {
        let folder = tempfile::tempdir().expect("a folder");
        std::fs::write(folder.path().join("listed"), "1").expect("written");
        let root = Root::open(folder.path()).expect("a folder");
        let opened = open_in(&root.0, b"", OFlags::DIRECTORY).expect("a folder");
        let mut listed = Listed {
            root: root.0.clone(),
            address: Vec::new(),
            entries: Dir::read_from(&opened).expect("it"),
            folder: opened,
            // As a disk that lists what it hasn't got leaves them, and one that has gone.
            lost: vec![b"listed".to_vec(), b"gone".to_vec()],
        };
        let mut next = || listed.next().map(|found| found.expect("an entry").what);
        assert!(matches!(next(), Some(What::File(_))));
        assert!(matches!(next(), Some(What::Unreadable(_))));
        assert_eq!(next(), None);
    }

    #[test]
    fn a_name_that_is_too_long_is_cut_and_told_of() {
        let of = |length| named(&vec![b'a'; length], false, What::Folder);
        assert_eq!(of(1024).what, What::Folder);
        let long = of(1025);
        assert_eq!(long.name.as_bytes().len(), 1024);
        let why = "its name is too long".to_owned();
        assert_eq!(long.what, What::Unreadable(why));
    }

    #[test]
    fn a_reason_is_in_words() {
        assert_eq!(why(Errno::ACCESS), "Permission denied");
    }
}
