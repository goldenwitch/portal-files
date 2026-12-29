// SPDX-License-Identifier: BUSL-1.1
//! A file's contents, as they come from the giver.

use std::fmt;
use std::time::SystemTime;

use contracts_behaviors::typed::{Awaited, End, Next};
use contracts_behaviors::{ConversationId, Refusal, Session};

use crate::address::shown;
use crate::description::Id;
use crate::files::{Get, get};
use crate::taker::{Etag, TakerKinds, time};

/// What is wanted of a file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Want {
    /// All of it.
    #[default]
    Whole,
    /// All of it, unless it still has this etag, by which the application has it already.
    Unless(Etag),
    /// The rest of it, from the byte numbered `from`, if it still has this etag.
    Rest { etag: Etag, from: u64 },
}

/// The next of a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Piece {
    /// Its next bytes, 65,536 at most.
    Data(Vec<u8>),
    /// This many bytes can't be read by the giver. What comes next is after them.
    Gap(u64),
}

/// A file that is being got. Dropping it stops the giver sending more.
pub struct Getting<S: Session> {
    kinds: TakerKinds<S>,
    id: ConversationId,
    pieces: Awaited<get::Received>,
    length: Option<u64>,
    changed: Option<SystemTime>,
    etag: Etag,
    at: u64,
    most: u64,
    /// How it ended, once it has: whether the file changed meanwhile.
    ended: Option<Result<bool, NotGot>>,
}

impl<S: Session> Getting<S> {
    pub(crate) async fn open(
        kinds: TakerKinds<S>,
        offer: Id,
        address: Vec<u8>,
        want: Want,
        most: u64,
    ) -> Result<Self, NotGot> {
        let (mut unless, mut only, mut at) = (Vec::new(), Vec::new(), 0);
        match want {
            Want::Whole => {}
            Want::Unless(etag) => unless = etag.0,
            Want::Rest { etag, from } => (only, at) = (etag.0, from),
        }
        let asked = Get {
            offer,
            address,
            unless,
            only,
            from: at,
        };
        let pieces = kinds.get.open_awaited_when_room(asked, ()).await;
        let pieces = pieces.map_err(|refusal| match refusal {
            Refusal::SessionOver | Refusal::Closed => NotGot::Lost,
            _ => NotGot::Fault,
        })?;
        let mut getting = Self {
            kinds,
            id: pieces.id(),
            pieces,
            length: None,
            changed: None,
            etag: Etag(Vec::new()),
            at,
            most,
            ended: None,
        };
        let opened = match getting.said().await? {
            get::Received::Opened(opened) => opened,
            get::Received::Same => return Err(NotGot::Same),
            get::Received::Changed => return Err(NotGot::Changed),
            said => return Err(NotGot::from(said)),
        };
        getting.length = opened.sized.then_some(opened.length);
        if getting.length.is_some_and(|length| length > most) {
            return Err(NotGot::TooLong);
        }
        getting.changed = time(opened.changed.cast_signed());
        getting.etag = Etag(opened.etag);
        Ok(getting)
    }

    async fn said(&mut self) -> Result<get::Received, NotGot> {
        match self.pieces.next().await {
            Next::Received(said) => Ok(said),
            Next::End(End::Lost) => Err(NotGot::Lost),
            Next::End(_) => Err(NotGot::Fault),
        }
    }

    /// How many bytes the whole file has; none if the giver can't tell before it has sent it.
    #[must_use]
    pub fn length(&self) -> Option<u64> {
        self.length
    }

    /// When the file was last changed, by the giver's clock; none if this computer can't tell such a time.
    #[must_use]
    pub fn changed(&self) -> Option<SystemTime> {
        self.changed
    }

    /// The etag of the file that this is of.
    #[must_use]
    pub fn etag(&self) -> &Etag {
        &self.etag
    }

    /// How far into the file the next piece is, in bytes: how much has come, gaps included.
    #[must_use]
    pub fn at(&self) -> u64 {
        self.at
    }

    /// The next of the file; none at its end. Asked again after that, or after an error, it says the same.
    ///
    /// # Errors
    ///
    /// Why no more comes. What came is good, and [`Want::Rest`] asks for the rest.
    pub async fn next(&mut self) -> Result<Option<Piece>, NotGot> {
        if let Some(ended) = &self.ended {
            return ended.clone().map(|_| None);
        }
        let next = self.take().await;
        if let Err(why) = &next {
            self.ended = Some(Err(why.clone()));
            self.stop();
        }
        next
    }

    async fn take(&mut self) -> Result<Option<Piece>, NotGot> {
        let (piece, length) = match self.said().await? {
            get::Received::Data(it) => {
                let length = it.data.len() as u64;
                (Piece::Data(it.data), length)
            }
            get::Received::Gap(it) => (Piece::Gap(it.length), it.length),
            get::Received::Whole(it) => {
                // A giver that sent less than it said has another file by now, whatever it says.
                let short = self.length.is_some_and(|length| self.at < length);
                self.ended = Some(Ok(it.changed || short));
                return Ok(None);
            }
            said => return Err(NotGot::from(said)),
        };
        let at = self.at.checked_add(length).ok_or(NotGot::Fault)?;
        if length == 0 || self.length.is_some_and(|length| at > length) {
            return Err(NotGot::Fault);
        }
        if at > self.most {
            return Err(NotGot::TooLong);
        }
        self.at = at;
        Ok(Some(piece))
    }

    /// Once all of it has come, whether the file was changed as it was read, so that what came may be some of the old
    /// and some of the new.
    #[must_use]
    pub fn was_changed(&self) -> bool {
        matches!(self.ended, Some(Ok(true)))
    }

    fn stop(&self) {
        // It is refused where the conversation has ended, which is as well.
        let _ = self.kinds.cancel(self.id, "");
    }
}

impl<S: Session> Drop for Getting<S> {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Why a file is not got, or not all of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotGot {
    /// The other computer doesn't offer it, or no longer does.
    Unoffered,
    /// Nothing is at the address, or only a link that leads outside the offer; or the file went from there as it was read.
    Absent,
    /// What is at the address is not a file.
    NotAFile,
    /// The giver can't read it, or no more of it, and why, for a person to read.
    Unreadable(String),
    /// It still has the etag of [`Want::Unless`].
    Same,
    /// It no longer has the etag of [`Want::Rest`].
    Changed,
    /// It has more bytes than were asked for.
    TooLong,
    /// The session ended.
    Lost,
    /// The two computers' libraries don't understand each other.
    Fault,
}

impl From<get::Received> for NotGot {
    fn from(said: get::Received) -> Self {
        match said {
            get::Received::Unoffered => Self::Unoffered,
            get::Received::Absent => Self::Absent,
            get::Received::NotFile => Self::NotAFile,
            get::Received::Unreadable(it) => Self::Unreadable(shown(&it.reason)),
            _ => Self::Fault,
        }
    }
}

impl fmt::Display for NotGot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unoffered => f.write_str("it isn't offered"),
            Self::Absent => f.write_str("there is nothing there"),
            Self::NotAFile => f.write_str("it isn't a file"),
            Self::Unreadable(why) => write!(f, "it can't be read: {why}"),
            Self::Same => f.write_str("it hasn't changed"),
            Self::Changed => f.write_str("it has changed"),
            Self::TooLong => f.write_str("it is too long"),
            Self::Lost => f.write_str("the session with the other computer ended"),
            Self::Fault => f.write_str("the other computer answered with something else"),
        }
    }
}

impl std::error::Error for NotGot {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::NotSaved;

    #[test]
    fn each_error_is_in_words_of_its_own() {
        let each = [
            NotGot::Unoffered,
            NotGot::Absent,
            NotGot::NotAFile,
            NotGot::Unreadable("a bad sector".to_owned()),
            NotGot::Same,
            NotGot::Changed,
            NotGot::TooLong,
            NotGot::Lost,
            NotGot::Fault,
        ];
        let mut said: Vec<_> = each.iter().map(ToString::to_string).collect();
        assert_eq!(said[3], "it can't be read: a bad sector");
        let saving = NotSaved::NotGot(NotGot::TooLong).to_string();
        assert_eq!(saving, said[6]);
        said.push(NotSaved::NotTheRest.to_string());
        said.push(NotSaved::Here(std::io::ErrorKind::StorageFull.into()).to_string());
        assert!(said.iter().all(|said| said.contains(' ')), "{said:?}");
        let many = said.len();
        said.sort();
        said.dedup();
        assert_eq!(said.len(), many);
    }
}
