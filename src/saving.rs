// SPDX-License-Identifier: BUSL-1.1
//! Saves a file that is got in a folder of this computer's.

use std::fmt;
use std::fs::{File, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use contracts_behaviors::Session;
use tokio::task::{JoinError, JoinHandle, spawn_blocking};

use crate::address::Name;
use crate::getting::{Getting, NotGot, Piece, Want};
use crate::kept::{Kept, KeptAs, KeptPart};
use crate::names;
use crate::taker::Etag;

/// How many names are tried for a file before it is given up.
const TRIES: usize = 10_000;

/// A file being saved, which goes on from where it was, in another session too, if it is cut off.
///
/// Until all of the file has come, what there is of it is in a file of its own, which has `.part` at the end of its name. That
/// stays when this is dropped.
pub struct Saving {
    folder: PathBuf,
    name: Name,
    part: Option<Part>,
    step: Option<Step>,
}

/// What is being done to the file. It goes on though no one waits for it, so what comes of it is taken up before anything else
/// is done. `design/saving.md` has a chart of these, and of what [`Is`] says.
enum Step {
    /// The file is made for what has this etag.
    Starting(JoinHandle<io::Result<New>>, Etag),
    Writing(JoinHandle<io::Result<()>>),
    Keeping(JoinHandle<io::Result<()>>),
    Naming(JoinHandle<io::Result<Named>>),
}

/// What came of giving a file its name, where there is anything of it still.
enum Named {
    Saved(Saved),
    /// All of it is there, by the name that it had.
    Not(io::Error),
}

/// What has been saved of a file.
struct Part {
    etag: Etag,
    at: u64,
    gaps: Vec<Gap>,
    /// Once all of it has come: when the giver says that it was last changed, and whether it was changed meanwhile.
    whole: Option<(Option<SystemTime>, bool)>,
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
            step: None,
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
        // All of it had come, and no one waited to hear.
        if let Some(saved) = self.saved().await? {
            return Ok(saved);
        }
        let goes_on = |part: &Part| part.at == getting.at() && part.etag == *getting.etag();
        if !self.part.as_ref().is_some_and(goes_on) {
            if getting.at() > 0 {
                return Err(NotSaved::NotTheRest);
            }
            self.discard().await?;
            let (folder, name) = (self.folder.clone(), self.name.clone());
            let new = spawn_blocking(move || create(&folder, &name));
            self.step = Some(Step::Starting(new, getting.etag().clone()));
            self.settle().await?;
        }
        far(getting.at());
        while let Some(piece) = getting.next().await.map_err(NotSaved::NotGot)? {
            match piece {
                Piece::Data(data) => {
                    let (_, file) = self.coming()?;
                    let (at, length) = (self.at(), data.len() as u64);
                    let write = spawn_blocking(move || write_all_at(&file, &data, at));
                    self.step = Some(Step::Writing(write));
                    self.settle().await?;
                    self.came(length, false);
                }
                Piece::Gap(length) => self.came(length, true),
            }
            far(getting.at());
        }
        if let Some(part) = &mut self.part {
            part.whole = Some((getting.changed(), getting.was_changed()));
        }
        self.saved().await?.ok_or(NotSaved::NotTheRest)
    }

    /// Begins to give the file its name, if all of it has come and it is yet to have that.
    fn name_it(&mut self) {
        let Some(Part {
            at,
            gaps,
            whole: Some((time, changed)),
            is: Is::Coming { path, file },
            ..
        }) = &self.part
        else {
            return;
        };
        let last = Last {
            file: file.clone(),
            path: path.clone(),
            length: *at,
            gaps: gaps.clone(),
            folder: self.folder.clone(),
            name: self.name.clone(),
            time: *time,
            changed: *changed,
        };
        self.step = Some(Step::Naming(spawn_blocking(move || last.end())));
    }

    /// How many bytes there are of it.
    fn at(&self) -> u64 {
        self.part.as_ref().map_or(0, |part| part.at)
    }

    /// The file that what comes is written to, and where it is.
    fn coming(&self) -> Result<(PathBuf, Arc<File>), NotSaved> {
        match self.part.as_ref().map(|part| &part.is) {
            Some(Is::Coming { path, file }) => Ok((path.clone(), file.clone())),
            _ => Err(NotSaved::NotTheRest),
        }
    }

    /// Counts what came next.
    fn came(&mut self, length: u64, gap: bool) {
        let Some(part) = &mut self.part else {
            return;
        };
        if gap {
            match part.gaps.last_mut() {
                Some(gap) if gap.at + gap.length == part.at => gap.length += length,
                _ => part.gaps.push(Gap {
                    at: part.at,
                    length,
                }),
            }
        }
        part.at += length;
    }

    /// Waits for the step that is being done, and takes up what comes of it.
    async fn settle(&mut self) -> io::Result<()> {
        let done = match &mut self.step {
            None => Ok(()),
            Some(Step::Writing(write)) => working(write).await,
            Some(Step::Starting(new, etag)) => working(new).await.map(|mut new| {
                self.part = new.0.take().map(|(path, file)| Part {
                    etag: etag.clone(),
                    at: 0,
                    gaps: Vec::new(),
                    whole: None,
                    is: Is::Coming {
                        path,
                        file: Arc::new(file),
                    },
                });
            }),
            // Where one of these fails, there is nothing of the file any more.
            Some(Step::Keeping(sync)) => working(sync).await.inspect_err(|_| self.part = None),
            Some(Step::Naming(end)) => match working(end).await {
                Ok(Named::Saved(saved)) => {
                    if let Some(part) = &mut self.part {
                        part.is = Is::Saved(saved);
                    }
                    Ok(())
                }
                Ok(Named::Not(why)) => Err(why),
                Err(why) => {
                    self.part = None;
                    Err(why)
                }
            },
        };
        self.step = None;
        done
    }

    /// As [`Saving::settle`], for a step that was left as this was stopped.
    async fn take_up(&mut self) -> io::Result<()> {
        let again = matches!(self.step, Some(Step::Starting(..) | Step::Writing(_)));
        let done = self.settle().await;
        // Nothing that was counted is lost with these, and what they did is done again.
        if again { Ok(()) } else { done }
    }

    /// The file, if all of it had come as [`Saving::save`] was stopped, or as this was kept, so that no one has heard. It is told
    /// once, here or by `save`. If it couldn't be given its name then, this tries again.
    ///
    /// # Errors
    ///
    /// This computer's disk didn't keep it, and this starts over; or it can't be given its name.
    pub async fn saved(&mut self) -> io::Result<Option<Saved>> {
        self.take_up().await?;
        self.name_it();
        self.settle().await?;
        let saved = self
            .part
            .take_if(|part| matches!(part.is, Is::Saved(_)))
            .map(|part| part.is);
        Ok(match saved {
            Some(Is::Saved(saved)) => Some(saved),
            _ => None,
        })
    }

    /// Has the disk keep what has come, and gives bytes for the application to store, to go on from here with after this
    /// program has ended: [`Saving::from_bytes`] takes them. They are for this computer, and hold the names of the file and
    /// its folder.
    ///
    /// What comes later isn't in them, and is got again if they are gone on with.
    ///
    /// # Errors
    ///
    /// The disk didn't keep it. What had come is deleted, and this starts over.
    pub async fn keep(&mut self) -> io::Result<Vec<u8>> {
        self.take_up().await?;
        if let Ok((path, file)) = self.coming() {
            let sync = spawn_blocking(move || sync(&file, &path));
            self.step = Some(Step::Keeping(sync));
            self.settle().await?;
        }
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
            Is::Coming { path, .. } => (path, KeptAs::Coming),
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

    /// Takes up a file from what [`Saving::keep`] gave. If what had come of it is there no more, this starts over:
    /// [`Saving::part`] is none.
    ///
    /// # Errors
    ///
    /// - [`io::ErrorKind::InvalidData`]: the bytes are none that `keep` gave, or are from another version that this one can't
    ///   read.
    /// - [`io::ErrorKind::WouldBlock`]: another `Saving` has this file, in this program or another.
    /// - Others: the system can't open what had come.
    pub async fn from_bytes(bytes: &[u8]) -> io::Result<Self> {
        let kept = Kept::from_bytes(bytes).ok_or(io::ErrorKind::InvalidData)?;
        let mut saving = Self::new(kept.folder, kept.name);
        if let Some(part) = kept.part {
            saving.part = working(spawn_blocking(move || open_again(part))).await?;
        }
        Ok(saving)
    }

    /// Deletes what has come of the file, if it isn't all.
    ///
    /// # Errors
    ///
    /// The system can't. It is still there, and this can be tried again.
    pub async fn discard(&mut self) -> io::Result<()> {
        // Whatever came of a step, what matters is what there is now.
        let _ = self.take_up().await;
        let Ok((path, _)) = self.coming() else {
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
    fn end(self) -> io::Result<Named> {
        let kept = self.keep();
        drop(self.file);
        if let Err(why) = kept {
            // The system says once that it lost what was written, so a second try would seem to go well.
            let _ = std::fs::remove_file(&self.path);
            return Err(why);
        }
        let (path, renamed) = match place(&self.path, &self.folder, &self.name) {
            Ok(placed) => placed,
            Err(why) if self.path.exists() => return Ok(Named::Not(why)),
            Err(why) => return Err(why),
        };
        // The application is told that it has its name, so the disk is to keep that too. Some systems can't be asked to.
        #[cfg(unix)]
        let _ = File::open(&self.folder).and_then(|folder| folder.sync_all());
        Ok(Named::Saved(Saved {
            path,
            renamed,
            gaps: self.gaps,
            changed: self.changed,
        }))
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

/// Has the file for as long as it is open, so that nothing else goes on with it meanwhile. Not every file system can do that.
fn claim(file: &File) -> io::Result<()> {
    match file.try_lock() {
        Err(TryLockError::WouldBlock) => Err(io::ErrorKind::WouldBlock.into()),
        _ => Ok(()),
    }
}

/// What was kept, if it is there still. What came to the file after that is zeros then.
fn open_again(kept: KeptPart) -> io::Result<Option<Part>> {
    let there = |length: u64| match std::fs::metadata(&kept.path) {
        Err(why) if why.kind() == io::ErrorKind::NotFound => Ok(false),
        there => there.map(|there| there.is_file() && there.len() >= length),
    };
    let to = kept.written();
    let is = match kept.is {
        KeptAs::Saved { renamed, changed } => {
            if !there(kept.at)? {
                return Ok(None);
            }
            Is::Saved(Saved {
                path: kept.path,
                renamed,
                gaps: kept.gaps.clone(),
                changed,
            })
        }
        KeptAs::Coming => {
            if !there(to)? {
                return Ok(None);
            }
            let file = File::options().write(true).open(&kept.path)?;
            claim(&file)?;
            file.set_len(to)?;
            file.set_len(kept.at)?;
            Is::Coming {
                path: kept.path,
                file: Arc::new(file),
            }
        }
    };
    Ok(Some(Part {
        whole: None,
        etag: Etag(kept.etag),
        at: kept.at,
        gaps: kept.gaps,
        is,
    }))
}

/// What comes of `work` that holds nothing else up.
async fn working<T>(work: impl Future<Output = Result<io::Result<T>, JoinError>>) -> io::Result<T> {
    work.await.unwrap_or_else(|why| Err(io::Error::other(why)))
}

/// Makes a new file for what comes. Its name is random in part, so that no other file has it, then or later.
fn create(folder: &Path, name: &Name) -> io::Result<New> {
    let mut mark = [0; 8];
    getrandom::fill(&mut mark).map_err(io::Error::other)?;
    let end = format!(".{:016x}.part", u64::from_le_bytes(mark));
    let path = folder.join(names::here(name, 1, &end));
    let file = File::options().write(true).create_new(true).open(&path)?;
    claim(&file)?;
    Ok(New(Some((path, file))))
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
        assert!(last.end().is_err());
        assert_eq!(folder.path().read_dir().expect("a folder").count(), 0);
    }

    /// One of which a byte has come, to `file`.
    fn coming(folder: &Path, file: File) -> Saving {
        let mut saving = Saving::new(folder, Name::new("a").expect("a name"));
        saving.part = Some(Part {
            whole: None,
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
        for waited in [true, false] {
            let folder = tempfile::tempdir().expect("a folder");
            std::fs::write(folder.path().join("a.part"), "1").expect("written");
            let mut saving = coming(folder.path(), File::open("/dev/null").expect("open"));
            if !waited {
                // As it is once a keep was stopped.
                let (path, file) = saving.coming().expect("a part");
                saving.step = Some(Step::Keeping(spawn_blocking(move || sync(&file, &path))));
            }
            saving.keep().await.expect_err("it can't be synced");
            assert_eq!((saving.want(), saving.part()), (Want::Whole, None));
            assert_eq!(folder.path().read_dir().expect("a folder").count(), 0);
        }
    }

    #[tokio::test]
    async fn one_that_cant_be_given_its_name_can_be_given_it_later() {
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().join("a.part");
        std::fs::write(&path, "1").expect("written");
        let file = File::options().write(true).open(&path).expect("open");
        let mut saving = coming(folder.path(), file);
        // The folder that it is to be in is gone, and is there again later.
        saving.folder = folder.path().join("b");
        saving.part.as_mut().expect("a part").whole = Some((None, false));
        saving.name_it();
        saving.saved().await.expect_err("it has no name");
        assert_eq!(saving.part(), Some(&*path));
        assert!(matches!(saving.want(), Want::Rest { from: 1, .. }));
        std::fs::create_dir(&saving.folder).expect("made");
        saving.part.as_mut().expect("a part").whole = Some((None, false));
        saving.name_it();
        let saved = saving.saved().await.expect("saved").expect("told");
        assert_eq!(std::fs::read(saved.path).expect("read"), b"1");
        assert!(!path.exists());
    }

    #[tokio::test]
    async fn what_failed_with_nothing_lost_as_no_one_waited_is_done_again() {
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().join("a.part");
        let mut saving = coming(folder.path(), File::create(path).expect("made"));
        let failed = || spawn_blocking(|| Err(io::ErrorKind::StorageFull.into()));
        saving.step = Some(Step::Writing(failed()));
        assert_eq!(saving.saved().await.expect("no error"), None);
        assert!(matches!(saving.want(), Want::Rest { from: 1, .. }));
        saving.step = Some(Step::Writing(failed()));
        saving.settle().await.expect_err("it is waited for");
        let failed = spawn_blocking(|| Err(io::ErrorKind::StorageFull.into()));
        saving.part = None;
        saving.step = Some(Step::Starting(failed, Etag(vec![1])));
        assert_eq!(saving.saved().await.expect("no error"), None);
        assert_eq!(saving.want(), Want::Whole);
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
            saving.step = Some(Step::Naming(spawn_blocking(move || {
                Ok(Named::Saved(ended))
            })));
            let kept = saving.keep().await.expect("kept");
            assert_eq!(saving.part(), None);
            assert!(matches!(saving.want(), Want::Rest { from: 1, .. }));
            assert_eq!(saving.saved().await.expect("saved"), Some(saved.clone()));
            assert_eq!(saving.saved().await.expect("told"), None);
            assert_eq!(saving.want(), Want::Whole);
            // Only if it is there still, all of it.
            for (now, there) in [(None, false), (Some(""), false), (Some("1"), true)] {
                if let Some(now) = now {
                    std::fs::write(&saved.path, now).expect("written");
                }
                let mut again = Saving::from_bytes(&kept).await.expect("taken up");
                assert_eq!(again.part(), None);
                let told = again.saved().await.expect("saved");
                assert_eq!(told, there.then(|| saved.clone()));
            }
            std::fs::remove_file(&saved.path).expect("deleted");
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
