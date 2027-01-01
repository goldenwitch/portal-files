// SPDX-License-Identifier: BUSL-1.1
//! The computer that uses what another offers.

use std::collections::VecDeque;
use std::fmt;
use std::time::{Duration, SystemTime};

use contracts_behaviors::Session;

use crate::address::{Address, Name, shown};
use crate::answer::{self, Answer, NoAnswer, TakerContext};
use crate::description::Description;
use crate::files::{self, Ask, Start, ask};
use crate::getting::{Getting, NotGot, Want};

/// The taker's bindings for one session, which the application passes with its own.
pub type TakerBindings = files::taker::Bindings<TakerContext>;

/// What running the taker's bindings gives [`Taker::new`].
pub type TakerKinds<S> = files::taker::Kinds<S, TakerContext>;

/// Uses what the other computer offers, in one session.
pub struct Taker<S: Session>(TakerKinds<S>);

impl<S: Session> Clone for Taker<S> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<S: Session> Taker<S> {
    /// The bindings, which the application passes with its own as it starts its side.
    #[must_use]
    pub fn bindings() -> TakerBindings {
        files::taker::Bindings {
            ask: answer::bind(),
        }
    }

    /// The taker, from what running its bindings gave.
    #[must_use]
    pub fn new(kinds: TakerKinds<S>) -> Self {
        Self(kinds)
    }

    /// Lists the folder at `address` in `offer`. Its entries come from [`Listing::page`] or [`Listing::whole`], as does why there
    /// are none. Sixteen lists and gets go on at once, and the next waits for one of them to be done
    /// with.
    ///
    /// # Errors
    ///
    /// It can't be asked for.
    pub fn list(
        &self,
        offer: &Description,
        address: &Address,
    ) -> impl Future<Output = Result<Listing<S>, NotListed>> + Send + use<S> {
        let kinds = self.0.clone();
        let (offer, address) = (offer.id, address.asked());
        async move {
            let address = address.ok_or(NotListed::Absent)?;
            let ask = Ask {
                offer,
                levels: 1,
                contents: false,
                entries: u64::MAX,
                bytes: 0,
            };
            let answer = Answer::to(kinds, ask, vec![Start { address }.into()]).await?;
            Ok(Listing {
                answer,
                folder: None,
                came: VecDeque::new(),
                ended: None,
            })
        }
    }

    /// Gets the file at `address` in `offer`, as `want` says. Its contents come from [`Getting::next`], or go to a file of
    /// this computer's with a [`Saving`](crate::Saving). Sixteen lists and gets go on at once, and the
    /// next waits for one of them to be done with.
    ///
    /// A file of more than `most` bytes isn't got, nor more than that of one whose length isn't known.
    ///
    /// # Errors
    ///
    /// Why nothing comes.
    pub fn get(
        &self,
        offer: &Description,
        address: &Address,
        want: Want,
        most: u64,
    ) -> impl Future<Output = Result<Getting<S>, NotGot>> + Send + use<S> {
        let (kinds, offer, address) = (self.0.clone(), offer.id, address.asked());
        async move {
            let address = address.ok_or(NotGot::Absent)?;
            Getting::open(kinds, offer, address, want, most).await
        }
    }
}

/// What is in a folder, as it comes. Dropping it stops the giver reading more.
pub struct Listing<S: Session> {
    answer: Answer<S>,
    /// The number of the folder, once the giver has said it.
    folder: Option<u64>,
    /// What has come and has not been given.
    came: VecDeque<Entry>,
    /// How it ended, once it has.
    ended: Option<Result<(), NotListed>>,
}

/// Some of what is in a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    /// In the order that the giver's system has them.
    pub entries: Vec<Entry>,
    /// Whether there is another page. It can turn out to be why no more entries come.
    pub more: bool,
}

impl<S: Session> Listing<S> {
    /// The next entries, `most` of them at most, and one at least unless the folder has no more. The giver reads little
    /// further until the next page is asked for. If this is dropped as it waits, what had come is in the next page.
    ///
    /// # Errors
    ///
    /// Why no more come, though the folder isn't listed whole. The pages before are good.
    pub async fn page(&mut self, most: usize) -> Result<Page, NotListed> {
        let most = most.max(1);
        // One past the page tells whether there is another.
        self.wait_for(most.saturating_add(1)).await;
        let failed = matches!(self.ended, Some(Err(_)));
        if self.came.is_empty()
            && let Some(Err(why)) = &self.ended
        {
            return Err(why.clone());
        }
        let entries = self.came.drain(..most.min(self.came.len())).collect();
        let more = failed || !self.came.is_empty();
        Ok(Page { entries, more })
    }

    /// All the entries that haven't been in a page, if they are `most` at most.
    ///
    /// # Errors
    ///
    /// There are more than that, or why they can't all be had.
    pub async fn whole(mut self, most: usize) -> Result<Vec<Entry>, NotListed> {
        self.wait_for(most.saturating_add(1)).await;
        match self.ended.take() {
            Some(Err(why)) => Err(why),
            _ if self.came.len() > most => Err(NotListed::TooMany),
            _ => Ok(std::mem::take(&mut self.came).into()),
        }
    }

    /// Returns once `many` entries wait to be given, or no more come.
    async fn wait_for(&mut self, many: usize) {
        loop {
            if self.ended.is_some() {
                return;
            }
            if self.came.len() >= many {
                return;
            }
            match self.take().await {
                Ok(Some(entry)) => self.came.push_back(entry),
                Ok(None) => self.ended = Some(Ok(())),
                Err(why) => {
                    self.ended = Some(Err(why));
                    self.answer.stop();
                }
            }
        }
    }

    async fn take(&mut self) -> Result<Option<Entry>, NotListed> {
        use ask::Received as Said;
        let folder = match self.folder {
            Some(folder) => folder,
            None => {
                let folder = match self.answer.next().await? {
                    Said::Folder(it) => it.entry,
                    Said::File(_) | Said::Other(_) => return Err(NotListed::NotAFolder),
                    Said::Absent(_) => return Err(NotListed::Absent),
                    Said::Unread(it) => return Err(NotListed::Unreadable(shown(&it.reason))),
                    Said::Unoffered => return Err(NotListed::Unoffered),
                    _ => return Err(NotListed::Fault),
                };
                *self.folder.insert(folder)
            }
        };
        let (under, name, link, what) = match self.answer.next().await? {
            Said::Folder(it) => (it.under, it.name, it.link, What::Folder),
            Said::File(it) => {
                let file = What::File(File {
                    length: it.length,
                    changed: time(it.changed.cast_signed()),
                    etag: Etag(it.etag),
                });
                (it.under, it.name, it.link, file)
            }
            Said::Other(it) => (it.under, it.name, it.link, What::Other),
            Said::Absent(it) => (it.under, it.name, true, What::Astray),
            Said::Unread(it) => {
                let why = What::Unreadable(shown(&it.reason));
                (it.under, it.name, it.link, why)
            }
            Said::Listed(it) if it.folder == folder => return Ok(None),
            Said::Cut(it) if it.gone => return Err(NotListed::Absent),
            Said::Cut(it) => return Err(NotListed::Unreadable(shown(&it.reason))),
            Said::Unoffered => return Err(NotListed::Unoffered),
            _ => return Err(NotListed::Fault),
        };
        if under != folder {
            return Err(NotListed::Fault);
        }
        let name = Name::new(name).map_err(|_| NotListed::Fault)?;
        Ok(Some(Entry { name, link, what }))
    }
}

/// The time that is `nanoseconds` after the start of 1970, or before it; none if this system can't tell it.
pub(crate) fn time(nanoseconds: i64) -> Option<SystemTime> {
    let away = Duration::from_nanos(nanoseconds.unsigned_abs());
    if nanoseconds.is_negative() {
        SystemTime::UNIX_EPOCH.checked_sub(away)
    } else {
        SystemTime::UNIX_EPOCH.checked_add(away)
    }
}

/// How a time is sent: in nanoseconds after the start of 1970, or before it. One that is further off than that goes, or that isn't known, is
/// the start of 1970.
pub(crate) fn sent(time: Option<SystemTime>) -> u64 {
    let nanoseconds = |away: Duration| i64::try_from(away.as_nanos()).unwrap_or(0);
    let time = time.unwrap_or(SystemTime::UNIX_EPOCH);
    match time.duration_since(SystemTime::UNIX_EPOCH) {
        Ok(after) => nanoseconds(after),
        Err(before) => -nanoseconds(before.duration()),
    }
    .cast_unsigned()
}

/// One thing in a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: Name,
    /// Whether it is a link. `what` is then what it leads to, and it can be used as if it were that.
    pub link: bool,
    pub what: What,
}

/// What an entry is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum What {
    Folder,
    File(File),
    /// Neither, such as a device. It can't be opened.
    Other,
    /// A link that leads outside the offer, or to nothing. It can't be opened.
    Astray,
    /// The giver could not look at it, and why, for a person to read.
    Unreadable(String),
}

/// A file as it was when the giver looked at it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct File {
    /// In bytes.
    pub length: u64,
    /// When its contents were last changed, by the giver's clock; none if this computer can't tell such a time.
    pub changed: Option<SystemTime>,
    pub etag: Etag,
}

/// The giver's mark for a file as it was. A file whose contents have changed has another, as far as the giver can
/// tell without reading it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Etag(pub(crate) Vec<u8>);

/// Why a folder is not listed, or not all of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotListed {
    /// The other computer doesn't offer it, or no longer does.
    Unoffered,
    /// Nothing is at the address, or only a link that leads outside the offer; or the folder went from there as it was
    /// listed.
    Absent,
    /// What is at the address is not a folder.
    NotAFolder,
    /// It can't be read, or no more of it can, and why, for a person to read.
    Unreadable(String),
    /// It has more entries than were asked for.
    TooMany,
    /// The session ended.
    Lost,
    /// The two computers' libraries don't understand each other.
    Fault,
}

impl From<NoAnswer> for NotListed {
    fn from(why: NoAnswer) -> Self {
        match why {
            NoAnswer::Lost => Self::Lost,
            NoAnswer::Fault => Self::Fault,
        }
    }
}

impl fmt::Display for NotListed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unoffered => f.write_str("it isn't offered"),
            Self::Absent => f.write_str("there is nothing there"),
            Self::NotAFolder => f.write_str("it isn't a folder"),
            Self::Unreadable(why) => write!(f, "it can't be read: {why}"),
            Self::TooMany => f.write_str("it has too many files and folders in it"),
            Self::Lost => f.write_str("the session with the other computer ended"),
            Self::Fault => f.write_str("the other computer answered with something else"),
        }
    }
}

impl std::error::Error for NotListed {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_can_be_before_1970() {
        let (then, away) = (SystemTime::UNIX_EPOCH, Duration::from_micros(1));
        assert_eq!(time(1000), Some(then + away));
        assert_eq!(time(-1000), Some(then - away));
        assert_eq!(time(0), Some(then));
        for nanoseconds in [1000_i64, -1000, 0] {
            assert_eq!(sent(time(nanoseconds)).cast_signed(), nanoseconds);
        }
        assert_eq!(sent(None), 0);
    }

    #[test]
    fn each_error_is_in_words_of_its_own() {
        let said = [
            NotListed::Unoffered,
            NotListed::Absent,
            NotListed::NotAFolder,
            NotListed::Unreadable("a bad sector".to_owned()),
            NotListed::TooMany,
            NotListed::Lost,
            NotListed::Fault,
        ];
        let said = said.map(|why| why.to_string());
        let mut each = said.to_vec();
        each.extend([
            crate::NotAName.to_string(),
            crate::NotADescription.to_string(),
        ]);
        assert!(each.iter().all(|said| said.contains(' ')), "{each:?}");
        each.sort();
        each.dedup();
        assert_eq!(each.len(), said.len() + 2);
        assert_eq!(said[3], "it can't be read: a bad sector");
    }
}
