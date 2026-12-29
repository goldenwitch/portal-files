// SPDX-License-Identifier: BUSL-1.1
//! Saves a file that is got in a folder of this computer's.

use std::fmt;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use contracts_behaviors::Session;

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
}

/// What has been saved of a file.
struct Part {
    path: PathBuf,
    file: Arc<File>,
    etag: Etag,
    at: u64,
    gaps: Vec<Gap>,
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
    /// Dropped before it returns, it stops the giver sending more.
    ///
    /// # Errors
    ///
    /// Why it isn't saved. What came stays, for [`Saving::want`] to go on from.
    pub async fn save<S: Session>(
        &mut self,
        mut getting: Getting<S>,
        mut far: impl FnMut(u64),
    ) -> Result<Saved, NotSaved> {
        let goes_on = |part: &Part| part.at == getting.at() && part.etag == *getting.etag();
        if !self.part.as_ref().is_some_and(goes_on) {
            if getting.at() > 0 {
                return Err(NotSaved::NotTheRest);
            }
            self.discard()?;
            let (folder, name) = (self.folder.clone(), self.name.clone());
            let (path, file) = blocking(move || create(&folder, &name)).await?;
            self.part = Some(Part {
                path,
                file: Arc::new(file),
                etag: getting.etag().clone(),
                at: 0,
                gaps: Vec::new(),
            });
        }
        let Some(part) = &mut self.part else {
            return Err(NotSaved::NotTheRest);
        };
        far(part.at);
        while let Some(piece) = getting.next().await.map_err(NotSaved::NotGot)? {
            match piece {
                Piece::Data(data) => {
                    let (file, at) = (part.file.clone(), part.at);
                    part.at += blocking(move || {
                        write_all_at(&file, &data, at)?;
                        Ok(data.len() as u64)
                    })
                    .await?;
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
        let (file, length, changed) = (part.file.clone(), part.at, getting.changed());
        let (from, folder, name) = (part.path.clone(), self.folder.clone(), self.name.clone());
        let (path, renamed) = blocking(move || {
            // Zeros, where it ends in a gap.
            file.set_len(length)?;
            if let Some(changed) = changed {
                // A file system can be without such a time, and the file is as good.
                let _ = file.set_modified(changed);
            }
            file.sync_all()?;
            drop(file);
            place(&from, &folder, &name)
        })
        .await
        .inspect_err(|why| {
            // It was given its name by one that wasn't waited for, or someone deleted it.
            if why.kind() == io::ErrorKind::NotFound {
                self.part = None;
            }
        })?;
        let gaps = self.part.take().map(|part| part.gaps);
        Ok(Saved {
            path,
            renamed,
            gaps: gaps.unwrap_or_default(),
            changed: getting.was_changed(),
        })
    }

    /// Deletes what has come of the file, if it isn't all.
    ///
    /// # Errors
    ///
    /// The system can't.
    pub fn discard(&mut self) -> io::Result<()> {
        let Some(part) = self.part.take() else {
            return Ok(());
        };
        drop(part.file);
        match std::fs::remove_file(&part.path) {
            Err(why) if why.kind() != io::ErrorKind::NotFound => Err(why),
            _ => Ok(()),
        }
    }
}

/// Runs `work` where it holds nothing else up.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> io::Result<T> + Send + 'static,
) -> io::Result<T> {
    tokio::task::spawn_blocking(work)
        .await
        .unwrap_or_else(|why| Err(io::Error::other(why)))
}

/// Makes a new file for what comes, under a name that nothing has.
fn create(folder: &Path, name: &Name) -> io::Result<(PathBuf, File)> {
    first_free(|nth| {
        let path = folder.join(names::here(name, nth, PART));
        let file = File::options().write(true).create_new(true).open(&path)?;
        Ok((path, file))
    })
}

/// Gives the file at `from` its name in `folder`, or the first like it that nothing has. Nothing that is there is written over.
fn place(from: &Path, folder: &Path, name: &Name) -> io::Result<(PathBuf, bool)> {
    let (path, nth) = first_free(|nth| {
        let path = folder.join(names::here(name, nth, ""));
        match std::fs::hard_link(from, &path) {
            // It has its name, whatever becomes of the other.
            Ok(()) => drop(std::fs::remove_file(from)),
            Err(why) if why.kind() == io::ErrorKind::AlreadyExists => return Err(why),
            // Some file systems have no second name for a file. An empty one takes the name first, which fails if
            // anything has it, and is then written over.
            Err(_) => {
                File::options().write(true).create_new(true).open(&path)?;
                std::fs::rename(from, &path)?;
            }
        }
        Ok((path, nth))
    })?;
    let as_it_was = path.file_name().map(|name| name.as_encoded_bytes()) == Some(name.as_bytes());
    Ok((path, nth > 1 || !as_it_was))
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
