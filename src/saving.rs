// SPDX-License-Identifier: BUSL-1.1
//! Saves a file that is got in a folder of this computer's.

use std::fmt;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use contracts_behaviors::Session;
use tokio::task::{JoinError, JoinHandle, spawn_blocking};

use crate::address::Name;
use crate::getting::{Getting, NotGot, Piece, Want};
use crate::kept::{Kept, KeptAs, KeptPart, written};
use crate::names;
use crate::taker::Etag;

/// What a file is called until all of it has come.
const PART: &str = ".part";

/// How much of the end of what has come is kept, to know the file again by.
const END: u64 = 4096;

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
    etag: Etag,
    at: u64,
    gaps: Vec<Gap>,
    is: Is,
}

enum Is {
    /// More of it is to come, or it is yet to be given its name.
    Coming { path: PathBuf, file: Arc<File> },
    /// It has its name, and the application is yet to be told.
    Saved(Saved),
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
        match &self.part.as_ref()?.is {
            Is::Coming { path, .. } => Some(path),
            Is::Saved(_) => None,
        }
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
        self.settle().await?;
        let goes_on = |part: &Part| part.at == getting.at() && part.etag == *getting.etag();
        if !self.part.as_ref().is_some_and(goes_on) {
            if getting.at() > 0 {
                return Err(NotSaved::NotTheRest);
            }
            self.discard().await?;
            self.start(getting.etag().clone()).await?;
        }
        // All of it had come, and no one waited to hear.
        if let Some(saved) = self.saved() {
            return Ok(saved);
        }
        let Some(part) = &mut self.part else {
            return Err(NotSaved::NotTheRest);
        };
        let Is::Coming { path, file } = &part.is else {
            return Err(NotSaved::NotTheRest);
        };
        far(part.at);
        while let Some(piece) = getting.next().await.map_err(NotSaved::NotGot)? {
            match piece {
                Piece::Data(data) => {
                    let (file, at) = (file.clone(), part.at);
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
            file: file.clone(),
            path: path.clone(),
            length: part.at,
            gaps: part.gaps.clone(),
            folder: self.folder.clone(),
            name: self.name.clone(),
            time: getting.changed(),
            changed: getting.was_changed(),
        };
        self.ending = Some(spawn_blocking(move || last.end()));
        self.settle().await?;
        self.saved().ok_or(NotSaved::NotTheRest)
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
                etag,
                at: 0,
                gaps: Vec::new(),
                is: Is::Coming {
                    path,
                    file: Arc::new(file),
                },
            });
        }
        Ok(())
    }

    /// Waits for the steps that no one waited for, and takes up what came of them.
    async fn settle(&mut self) -> io::Result<()> {
        if let Some(starting) = &mut self.starting {
            // Dropped, it deletes the file that it made.
            drop(working(starting).await);
            self.starting = None;
        }
        if let Some(ending) = &mut self.ending {
            let ended = working(ending).await;
            self.ending = None;
            // Either it has its name, or it was deleted because the disk didn't keep all of it.
            match (ended, &mut self.part) {
                (Ok(saved), Some(part)) => part.is = Is::Saved(saved),
                (Ok(_), None) => {}
                (Err(why), _) => {
                    self.part = None;
                    return Err(why);
                }
            }
        }
        Ok(())
    }

    /// The file that was saved, once, if it was.
    fn saved(&mut self) -> Option<Saved> {
        match self.part.take()? {
            Part {
                is: Is::Saved(saved),
                ..
            } => Some(saved),
            part => {
                self.part = Some(part);
                None
            }
        }
    }

    /// Has the disk keep what has come, and gives bytes for the application to store, to go on from here with after this
    /// program has ended: [`Saving::from_bytes`] takes them. They are for this computer, and hold the names of the file and
    /// its folder.
    ///
    /// What comes later isn't in them, and is got again if they are gone on with.
    ///
    /// # Errors
    ///
    /// The disk didn't keep it, and this starts over; or the system can't say where it is or read its end, and this can be
    /// gone on with.
    pub async fn keep(&mut self) -> io::Result<Vec<u8>> {
        self.settle().await?;
        // The program can be started elsewhere the next time.
        let folder = std::path::absolute(self.folder.join("."))?;
        let mut kept = Kept {
            folder,
            name: self.name.clone(),
            part: None,
        };
        let Some(part) = &self.part else {
            return Ok(kept.to_bytes());
        };
        let (path, is) = match &part.is {
            Is::Saved(saved) => {
                let (renamed, changed) = (saved.renamed, saved.changed);
                (&saved.path, KeptAs::Saved { renamed, changed })
            }
            Is::Coming { path, file } => {
                let (file, at) = (file.clone(), path.clone());
                let synced = working(spawn_blocking(move || sync(&file, &at))).await;
                if let Err(why) = synced {
                    self.part = None;
                    return Err(why);
                }
                let (at, to) = (path.clone(), written(part.at, &part.gaps));
                let end = working(spawn_blocking(move || {
                    read(&mut File::open(at)?, to, to.min(END))
                }));
                (path, KeptAs::Coming { end: end.await? })
            }
        };
        kept.part = Some(KeptPart {
            etag: part.etag.0.clone(),
            at: part.at,
            gaps: part.gaps.clone(),
            path: std::path::absolute(path)?,
            is,
        });
        Ok(kept.to_bytes())
    }

    /// Takes up a file from what [`Saving::keep`] gave. If what had come of it is there no more, or isn't as it was, this
    /// leaves whatever is there alone, and starts over: [`Saving::part`] is none.
    ///
    /// # Errors
    ///
    /// The bytes are none that `keep` gave, or are from another version that this one can't read, which is
    /// [`io::ErrorKind::InvalidData`]; or the system can't open what had come.
    pub async fn from_bytes(bytes: &[u8]) -> io::Result<Self> {
        let kept = Kept::from_bytes(bytes).ok_or(io::ErrorKind::InvalidData)?;
        let mut saving = Self::new(kept.folder, kept.name);
        let Some(part) = kept.part else {
            return Ok(saving);
        };
        let to = part.written();
        let KeptPart {
            etag,
            at,
            gaps,
            path,
            is,
        } = part;
        let is = match is {
            KeptAs::Saved { renamed, changed } => Is::Saved(Saved {
                path,
                renamed,
                gaps: gaps.clone(),
                changed,
            }),
            KeptAs::Coming { end } => {
                let from = path.clone();
                let opened = working(spawn_blocking(move || open_again(&from, to, &end, at)));
                let Some(file) = opened.await? else {
                    return Ok(saving);
                };
                let file = Arc::new(file);
                Is::Coming { path, file }
            }
        };
        let etag = Etag(etag);
        saving.part = Some(Part { etag, at, gaps, is });
        Ok(saving)
    }

    /// Deletes what has come of the file, if it isn't all.
    ///
    /// # Errors
    ///
    /// The system can't. It is still there, and this can be tried again.
    pub async fn discard(&mut self) -> io::Result<()> {
        // Whatever came of it as it ended, there is no part of the file any more.
        let _ = self.settle().await;
        let Some(path) = self.part().map(Path::to_owned) else {
            self.part = None;
            return Ok(());
        };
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

/// Has the disk keep what was written to the file at `path`, or deletes it: the system says once that it lost what was
/// written, so a second try would seem to go well.
fn sync(file: &File, path: &Path) -> io::Result<()> {
    file.sync_all().inspect_err(|_| {
        let _ = std::fs::remove_file(path);
    })
}

/// The `length` bytes of a file before the one numbered `to`.
fn read(file: &mut File, to: u64, length: u64) -> io::Result<Vec<u8>> {
    file.seek(SeekFrom::Start(to - length))?;
    let mut data = Vec::new();
    file.take(length).read_to_end(&mut data)?;
    Ok(data)
}

/// Opens the file at `path` to go on from the byte numbered `at`, if its bytes before the one numbered `to` are still `end`.
/// All after those is zeros then.
fn open_again(path: &Path, to: u64, end: &[u8], at: u64) -> io::Result<Option<File>> {
    let mut file = match File::options().read(true).write(true).open(path) {
        Err(why) if why.kind() == io::ErrorKind::NotFound => return Ok(None),
        opened => opened?,
    };
    if read(&mut file, to, end.len() as u64)? != end {
        return Ok(None);
    }
    file.set_len(to)?;
    file.set_len(at)?;
    Ok(Some(file))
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

    /// One of which a byte has come, to `file`.
    fn coming(folder: &Path, file: File) -> Saving {
        let mut saving = Saving::new(folder, Name::new("a").expect("a name"));
        saving.part = Some(Part {
            etag: Etag(vec![1]),
            at: 1,
            gaps: Vec::new(),
            is: Is::Coming {
                path: folder.join("a.part"),
                file: Arc::new(file),
            },
        });
        saving
    }

    /// What the system says that it can't sync stands for a disk that fails.
    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn what_the_disk_doesnt_keep_as_it_is_to_be_kept_is_deleted() {
        let folder = tempfile::tempdir().expect("a folder");
        std::fs::write(folder.path().join("a.part"), "1").expect("written");
        let mut saving = coming(folder.path(), File::open("/dev/null").expect("open"));
        saving.keep().await.expect_err("it can't be synced");
        assert_eq!((saving.want(), saving.part()), (Want::Whole, None));
        assert_eq!(folder.path().read_dir().expect("a folder").count(), 0);
    }

    #[tokio::test]
    async fn one_that_was_saved_as_no_one_waited_says_so_after_a_restart() {
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().join("a.part");
        std::fs::write(&path, "1").expect("written");
        let file = File::options().write(true).open(&path).expect("open");
        for (renamed, changed) in [(true, false), (false, true)] {
            let mut saving = coming(folder.path(), file.try_clone().expect("another"));
            let saved = Saved {
                path: folder.path().join("b"),
                renamed,
                gaps: vec![Gap { at: 0, length: 1 }],
                changed,
            };
            let part = saving.part.as_mut().expect("a part");
            part.gaps.clone_from(&saved.gaps);
            let ended = saved.clone();
            saving.ending = Some(spawn_blocking(move || Ok(ended)));
            let kept = saving.keep().await.expect("kept");
            let again = Saving::from_bytes(&kept).await.expect("taken up");
            for mut saving in [saving, again] {
                assert_eq!(saving.part(), None);
                assert!(matches!(saving.want(), Want::Rest { from: 1, .. }));
                assert_eq!(saving.saved(), Some(saved.clone()));
                assert_eq!(saving.want(), Want::Whole);
            }
        }
        // To delete one that was saved deletes nothing.
        let mut saving = coming(folder.path(), file);
        saving.part.as_mut().expect("a part").is = Is::Saved(Saved {
            path: path.clone(),
            renamed: false,
            gaps: Vec::new(),
            changed: false,
        });
        saving.discard().await.expect("nothing to delete");
        assert_eq!(saving.want(), Want::Whole);
        assert!(path.exists());
    }

    #[tokio::test]
    async fn one_is_found_again_from_another_folder() {
        for folder in ["", "here/../there"] {
            let mut saving = Saving::new(folder, Name::new("a").expect("a name"));
            let kept = saving.keep().await.expect("kept");
            let kept = Kept::from_bytes(&kept).expect("kept");
            assert_eq!((kept.folder.is_absolute(), kept.part), (true, None));
        }
    }
}
