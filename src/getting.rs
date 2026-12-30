// SPDX-License-Identifier: BUSL-1.1
//! A file's contents, as they come from the giver.

use std::fmt;
use std::time::SystemTime;

use contracts_behaviors::Session;

use crate::address::shown;
use crate::answer::{Answer, NoAnswer};
use crate::description::Id;
use crate::files::{Ask, Have, Start, ask};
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
    /// Its next bytes, 8,192 at most.
    Data(Vec<u8>),
    /// This many bytes can't be read by the giver. What comes next is after them.
    Gap(u64),
}

/// A file that is being got. Dropping it stops the giver sending more.
pub struct Getting<S: Session> {
    answer: Answer<S>,
    length: Option<u64>,
    changed: Option<SystemTime>,
    etag: Etag,
    at: u64,
    most: u64,
    /// All of it, where it came so, and whether it was changed meanwhile.
    brief: Option<(Vec<u8>, bool)>,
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
        let have = match &want {
            Want::Whole => None,
            Want::Unless(etag) => Some((etag, u64::MAX)),
            Want::Rest { etag, from } => Some((etag, *from)),
        };
        let mut said = vec![
            Start {
                address: address.clone(),
            }
            .into(),
        ];
        if let Some((etag, from)) = have {
            let etag = etag.0.clone();
            said.push(
                Have {
                    address,
                    etag,
                    from,
                }
                .into(),
            );
        }
        let ask = Ask {
            offer,
            levels: 0,
            contents: true,
            entries: 1,
            bytes: most,
        };
        let mut answer = Answer::to(kinds, ask, said).await?;
        let file = match answer.next().await? {
            ask::Received::File(file) => file,
            ask::Received::Folder(_) | ask::Received::Other(_) => return Err(NotGot::NotAFile),
            ask::Received::Absent(_) => return Err(NotGot::Absent),
            ask::Received::Unread(it) => return Err(NotGot::Unreadable(shown(&it.reason))),
            said => return Err(NotGot::from(said)),
        };
        let mut getting = Self {
            answer,
            length: Some(file.length),
            changed: time(file.changed.cast_signed()),
            etag: Etag(file.etag),
            at: 0,
            most,
            brief: None,
            ended: None,
        };
        match (getting.answer.next().await?, want) {
            (ask::Received::Opened(opened), want) if opened.file == file.entry => {
                getting.length = opened.sized.then_some(opened.length);
                getting.changed = time(opened.changed.cast_signed());
                getting.etag = Etag(opened.etag);
                getting.at = opened.from;
                match want {
                    Want::Rest { etag, .. } if etag != getting.etag => return Err(NotGot::Changed),
                    Want::Rest { from, .. } if from == getting.at => {}
                    // The giver can't tell whether it is the same.
                    Want::Rest { .. } if getting.at == 0 => return Err(NotGot::Changed),
                    Want::Whole | Want::Unless(_) if getting.at == 0 => {}
                    _ => return Err(NotGot::Fault),
                }
            }
            (ask::Received::Brief(brief), want) if brief.file == file.entry => {
                getting.length = Some(brief.data.len() as u64);
                getting.changed = time(brief.changed.cast_signed());
                getting.etag = Etag(brief.etag);
                match want {
                    Want::Rest { etag, .. } if etag != getting.etag => return Err(NotGot::Changed),
                    Want::Rest { from: 1.., .. } => return Err(NotGot::Changed),
                    _ => getting.brief = Some((brief.data, brief.altered)),
                }
            }
            (ask::Received::Had(had), Want::Unless(_)) if had.file == file.entry => {
                return Err(NotGot::Same);
            }
            (ask::Received::Had(had), Want::Rest { etag, from }) if had.file == file.entry => {
                if etag != getting.etag || from != file.length {
                    return Err(NotGot::Changed);
                }
                getting.at = from;
                getting.ended = Some(Ok(false));
            }
            (said, _) => return Err(NotGot::from(said)),
        }
        if getting.length.is_some_and(|length| length > most) {
            return Err(NotGot::TooLong);
        }
        Ok(getting)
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
            self.answer.stop();
        }
        next
    }

    async fn take(&mut self) -> Result<Option<Piece>, NotGot> {
        if let Some((data, altered)) = self.brief.take() {
            self.ended = Some(Ok(altered));
            self.at = data.len() as u64;
            return Ok((!data.is_empty()).then_some(Piece::Data(data)));
        }
        let (piece, length) = match self.answer.next().await? {
            ask::Received::Data(it) => {
                let length = it.data.len() as u64;
                (Piece::Data(it.data), length)
            }
            ask::Received::Gap(it) => (Piece::Gap(it.length), it.length),
            ask::Received::Whole(it) => {
                // A giver that sent less than it said has another file by now, whatever it says.
                let short = self.length.is_some_and(|length| self.at < length);
                self.ended = Some(Ok(it.altered || short));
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

impl From<NoAnswer> for NotGot {
    fn from(why: NoAnswer) -> Self {
        match why {
            NoAnswer::Lost => Self::Lost,
            NoAnswer::Fault => Self::Fault,
        }
    }
}

impl From<ask::Received> for NotGot {
    fn from(said: ask::Received) -> Self {
        let not = |gone, reason: &str| match gone {
            true => Self::Absent,
            false => Self::Unreadable(shown(reason)),
        };
        match said {
            ask::Received::Unopened(it) => not(it.gone, &it.reason),
            ask::Received::Broken(it) => not(it.gone, &it.reason),
            ask::Received::Unoffered => Self::Unoffered,
            ask::Received::TooLong => Self::TooLong,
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
