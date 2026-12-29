// SPDX-License-Identifier: BUSL-1.1
//! Saves a file that is got in a folder of this computer's.

use std::fmt;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use contracts_behaviors::Session;
use tokio::task::{JoinError, JoinHandle, spawn_blocking};

use crate::address::Name;
use crate::getting::{Getting, NotGot, Piece, Want};
use crate::names;
use crate::taker::Etag;

/// What a file is called until all of it has come.
const PART: &str = ".part";

/// How many names are tried for a file before it is given up.
const TRIES: usize = 10_000;

/// A file being saved, which goes on from where it was, in another session too, if it is cut off.
///
/// Until all of the file has come, what there is of it is in a file of its own, with `.part` after its name. That stays when
/// this is dropped.
pub struct Saving {
    folder: PathBuf,
    name: Name,
    part: Option<Part>,
    /// The steps that make the file, and that give it its name. Each goes on though no one waits for it, so what comes of it
    /// is asked for here before anything else is done.
    starting: Option<JoinHandle<io::Result<New>>>,
    ending: Option<JoinHandle<io::Result<Saved>>>,
}

/// What has been saved of a file.
struct Part {
    path: PathBuf,
    file: Arc<File>,
    etag: Etag,
    at: u64,
    gaps: Vec<Gap>,
}

/// A new file with nothing in it, which is deleted when it is dropped before it is wanted.
struct New(Option<(PathBuf, File)>);

impl Drop for New {
    fn drop(&mut self) {
        if let Some((path, file)) = self.0.take() {
            drop(file);
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Part of a file that the giver couldn't read, which is zeros in what was saved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gap {
    /// Where it starts, in bytes from the start of the file.
    pub at: u64,
    pub length: u64,
}

/// A file that was saved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    pub path: PathBuf,
    /// Whether it has another name than it had: this computer can't have that one, or has something else by it.
    pub renamed: bool,
    /// What of it couldn't be read, in order.
    pub gaps: Vec<Gap>,
    /// Whether the file was changed as it was read, so that this may be some of the old and some of the new.
    pub changed: bool,
}

impl Saving {
    /// To save a file in `folder`, as `name`, or as near to that as this computer can have.
    #[must_use]
    pub fn new(folder: impl Into<PathBuf>, name: Name) -> Self {
        Self {
            folder: folder.into(),
            name,
            part: None,
            starting: None,
            ending: None,
        }
    }

    /// What to ask for to go on: the rest of the file, or all of it if there is nothing of it yet.
    #[must_use]
    pub fn want(&self) -> Want {
        self.part.as_ref().map_or(Want::Whole, |part| Want::Rest {
            etag: part.etag.clone(),
            from: part.at,
        })
    }

    /// Where what has come of it is, if there is any and it isn't all.
    #[must_use]
    pub fn part(&self) -> Option<&Path> {
        self.part.as_ref().map(|part| &*part.path)
    }

    /// What of that couldn't be read, in order.
    #[must_use]
    pub fn gaps(&self) -> &[Gap] {
        self.part.as_ref().map_or(&[], |part| &part.gaps)
    }

    /// Saves what comes of `getting`, and gives the file its name once all of it is on the disk. It tells `far` how many bytes
    /// there are of it, as they come. If `getting` isn't the rest of what there is, this starts over.
    ///
    /// Dropped before it returns, it stops the giver sending more, and can be gone on with.
    ///
    /// # Errors
    ///
    /// Why it isn't saved. What came stays, for [`Saving::want`] to go on from, unless this computer's disk didn't keep it.
    pub async fn save<S: Session>(
        &mut self,
        mut getting: Getting<S>,
        mut far: impl FnMut(u64),
    ) -> Result<Saved, NotSaved> {
        // All of it had come, and no one waited to hear.
        if self.ending.is_some() {
            return self.end().await;
        }
        let goes_on = |part: &Part| part.at == getting.at() && part.etag == *getting.etag();
        if !self.part.as_ref().is_some_and(goes_on) {
            if getting.at() > 0 {
                return Err(NotSaved::NotTheRest);
            }
            self.discard().await?;
            self.start(getting.etag().clone()).await?;
        }
        let Some(part) = &mut self.part else {
            return Err(NotSaved::NotTheRest);
        };
        far(part.at);
        while let Some(piece) = getting.next().await.map_err(NotSaved::NotGot)? {
            match piece {
                Piece::Data(data) => {
                    let (file, at) = (part.file.clone(), part.at);
                    let length = data.len() as u64;
                    working(spawn_blocking(move || write_all_at(&file, &data, at))).await?;
                    part.at += length;
                }
                Piece::Gap(length) => {
                    match part.gaps.last_mut() {
                        Some(gap) if gap.at + gap.length == part.at => gap.length += length,
                        _ => part.gaps.push(Gap {
                            at: part.at,
                            length,
                        }),
                    }
                    part.at += length;
                }
            }
            far(part.at);
        }
        let last = Last {
            file: part.file.clone(),
            path: part.path.clone(),
            length: part.at,
            gaps: part.gaps.clone(),
            folder: self.folder.clone(),
            name: self.name.clone(),
            time: getting.changed(),
            changed: getting.was_changed(),
        };
        self.ending = Some(spawn_blocking(move || last.end()));
        self.end().await
    }

    /// Makes the file for what comes.
    async fn start(&mut self, etag: Etag) -> io::Result<()> {
        let (folder, name) = (self.folder.clone(), self.name.clone());
        let starting = self
            .starting
            .insert(spawn_blocking(move || create(&folder, &name)));
        let new = working(starting).await;
        self.starting = None;
        if let Some((path, file)) = new?.0.take() {
            self.part = Some(Part {
                path,
                file: Arc::new(file),
                etag,
                at: 0,
                gaps: Vec::new(),
            });
        }
        Ok(())
    }

    /// Waits for the file to have its name.
    async fn end(&mut self) -> Result<Saved, NotSaved> {
        let Some(ending) = &mut self.ending else {
            return Err(NotSaved::NotTheRest);
        };
        let ended = working(ending).await;
        // Either it has its name, or it was deleted because the disk didn't keep all of it.
        self.ending = None;
        self.part = None;
        Ok(ended?)
    }

    /// Deletes what has come of the file, if it isn't all.
    ///
    /// # Errors
    ///
    /// The system can't. It is still there, and this can be tried again.
    pub async fn discard(&mut self) -> io::Result<()> {
        if self.ending.is_some() {
            // Whatever came of it, there is no part of the file any more.
            let _ = self.end().await;
        }
        if let Some(starting) = &mut self.starting {
            // Dropped, it deletes the file that it made.
            drop(working(starting).await);
            self.starting = None;
        }
        let Some(part) = &self.part else {
            return Ok(());
        };
        let path = part.path.clone();
        let deleted = working(spawn_blocking(move || std::fs::remove_file(path))).await;
        match deleted {
            Err(why) if why.kind() != io::ErrorKind::NotFound => Err(why),
            _ => {
                self.part = None;
                Ok(())
            }
        }
    }
}

/// All that is needed to give a file its name, once the last of it has come.
struct Last {
    file: Arc<File>,
    path: PathBuf,
    length: u64,
    gaps: Vec<Gap>,
    folder: PathBuf,
    name: Name,
    time: Option<SystemTime>,
    changed: bool,
}

impl Last {
    fn end(self) -> io::Result<Saved> {
        let kept = self.keep();
        drop(self.file);
        if let Err(why) = kept {
            // The system says once that it lost what was written, so a second try would seem to go well.
            let _ = std::fs::remove_file(&self.path);
            return Err(why);
        }
        let (path, renamed) = place(&self.path, &self.folder, &self.name)?;
        Ok(Saved {
            path,
            renamed,
            gaps: self.gaps,
            changed: self.changed,
        })
    }

    /// Has the disk keep all that was written.
    fn keep(&self) -> io::Result<()> {
        // Zeros, where it ends in a gap.
        self.file.set_len(self.length)?;
        if let Some(time) = self.time {
            // A file system can be without such a time, and the file is as good.
            let _ = self.file.set_modified(time);
        }
        self.file.sync_all()
    }
}

/// What comes of `work` that holds nothing else up.
async fn working<T>(work: impl Future<Output = Result<io::Result<T>, JoinError>>) -> io::Result<T> {
    work.await.unwrap_or_else(|why| Err(io::Error::other(why)))
}

/// Makes a new file for what comes, under a name that nothing has.
fn create(folder: &Path, name: &Name) -> io::Result<New> {
    first_free(|nth| {
        let path = folder.join(names::here(name, nth, PART));
        let file = File::options().write(true).create_new(true).open(&path)?;
        Ok(New(Some((path, file))))
    })
}

/// Gives the file at `from` its name in `folder`, or the first like it that nothing has, and says whether that is another.
fn place(from: &Path, folder: &Path, name: &Name) -> io::Result<(PathBuf, bool)> {
    let path = first_free(|nth| {
        let path = folder.join(names::here(name, nth, ""));
        move_to(from, &path)?;
        Ok(path)
    })?;
    let as_it_was = path.file_name().map(|name| name.as_encoded_bytes()) == Some(name.as_bytes());
    Ok((path, !as_it_was))
}

/// Moves the file at `from` to `to`, or fails if anything is there.
fn move_to(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    let moved = {
        use rustix::fs::{CWD, RenameFlags, renameat_with};
        renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE).map_err(io::Error::from)
    };
    // It has its new name, whatever becomes of the old.
    #[cfg(not(target_os = "linux"))]
    let moved = std::fs::hard_link(from, to).map(|()| drop(std::fs::remove_file(from)));
    match moved.as_ref().map_err(io::Error::kind) {
        Ok(()) | Err(io::ErrorKind::AlreadyExists | io::ErrorKind::NotFound) => moved,
        // Some file systems can't do either.
        Err(_) => claim_and_move(from, to),
    }
}

/// As [`move_to`], in two steps: an empty file takes the name, which fails if anything has it, and is then written over. What
/// another program writes to it between the two is lost, as nothing else that such a file system can do prevents.
fn claim_and_move(from: &Path, to: &Path) -> io::Result<()> {
    drop(File::options().write(true).create_new(true).open(to)?);
    std::fs::rename(from, to).inspect_err(|_| {
        let _ = std::fs::remove_file(to);
    })
}

/// What `made` gives for the first name that isn't taken, by the number of times that it was tried.
fn first_free<T>(mut made: impl FnMut(usize) -> io::Result<T>) -> io::Result<T> {
    for nth in 1..TRIES {
        match made(nth) {
            Err(why) if why.kind() == io::ErrorKind::AlreadyExists => {}
            made => return made,
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

/// Writes all of `data` from the byte numbered `at`. Done twice, it is as if it were once, so a write that no one waited for
/// does no harm to the one that is made in its place.
fn write_all_at(file: &File, data: &[u8], at: u64) -> io::Result<()> {
    #[cfg(unix)]
    return std::os::unix::fs::FileExt::write_all_at(file, data, at);
    #[cfg(windows)]
    {
        let mut written = 0;
        while written < data.len() {
            let to = at + written as u64;
            match std::os::windows::fs::FileExt::seek_write(file, &data[written..], to) {
                Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                Ok(more) => written += more,
                Err(why) if why.kind() == io::ErrorKind::Interrupted => {}
                Err(why) => return Err(why),
            }
        }
        Ok(())
    }
}

/// Why a file is not saved, or not all of it.
#[derive(Debug)]
pub enum NotSaved {
    /// No more of it comes.
    NotGot(NotGot),
    /// This computer can't write it, as when its disk is full.
    Here(io::Error),
    /// What was given to go on with is the rest of another file, or of another part of this one.
    NotTheRest,
}

impl From<io::Error> for NotSaved {
    fn from(why: io::Error) -> Self {
        Self::Here(why)
    }
}

impl fmt::Display for NotSaved {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotGot(why) => why.fmt(f),
            Self::Here(why) => write!(f, "this computer can't save it: {why}"),
            Self::NotTheRest => f.write_str("it isn't the rest of what was saved"),
        }
    }
}

impl std::error::Error for NotSaved {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_moved_only_to_where_nothing_is_by_either_way() {
        for way in [move_to, claim_and_move] {
            let folder = tempfile::tempdir().expect("a folder");
            let at = |name: &str| folder.path().join(name);
            std::fs::write(at("from"), "new").expect("written");
            std::fs::write(at("taken"), "mine").expect("written");
            let taken = way(&at("from"), &at("taken")).expect_err("taken");
            assert_eq!(taken.kind(), io::ErrorKind::AlreadyExists);
            assert_eq!(std::fs::read(at("taken")).expect("there"), b"mine");
            way(&at("from"), &at("to")).expect("moved");
            assert_eq!(std::fs::read(at("to")).expect("there"), b"new");
            assert!(!at("from").exists());
            // Nothing is left by the name where there is nothing to move.
            let gone = way(&at("from"), &at("empty")).expect_err("gone");
            assert_eq!(gone.kind(), io::ErrorKind::NotFound);
            assert!(!at("empty").exists());
        }
    }

    #[test]
    fn what_the_disk_didnt_keep_is_deleted_and_not_gone_on_with() {
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().join("a.part");
        std::fs::write(&path, "written").expect("written");
        // One that can only be read can't be given its length, which stands for a disk that fails.
        let file = Arc::new(File::open(&path).expect("open"));
        let last = Last {
            file,
            path: path.clone(),
            length: 7,
            gaps: Vec::new(),
            folder: folder.path().to_owned(),
            name: Name::new("a").expect("a name"),
            time: None,
            changed: false,
        };
        last.end().expect_err("it can't be written");
        assert_eq!(folder.path().read_dir().expect("a folder").count(), 0);
    }
}
