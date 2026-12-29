// SPDX-License-Identifier: BUSL-1.1
//! What the giver's application sends the taker's to tell it of an offer.

use std::fmt;

use crate::address::shown;

/// What an offer is known by, in the session that it was made in: random, so that one from an earlier session is
/// not taken for another in this.
pub(crate) type Id = [u8; 16];

/// The longest name of an offer, in bytes.
const NAME: usize = 1024;

/// Tells the taker of an offer: enough to show it to a person, and to use it. The giver's application sends it as
/// bytes, in a message of its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Description {
    pub(crate) id: Id,
    name: String,
}

/// Why bytes are not a description.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotADescription;

impl fmt::Display for NotADescription {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("it does not describe an offer")
    }
}

impl std::error::Error for NotADescription {}

impl Description {
    /// The most bytes that one takes, for the size of the field it is sent in.
    pub const LONGEST: usize = size_of::<Id>() + NAME;

    pub(crate) fn new(id: Id, name: &str) -> Self {
        let name = name[..name.floor_char_boundary(NAME)].to_owned();
        Self { id, name }
    }

    /// What the offer is called, which the giver's application chose. As a [`Name`](crate::Name) is shown, it
    /// doesn't change how the text around it is.
    #[must_use]
    pub fn name(&self) -> String {
        shown(&self.name)
    }

    /// The description as it is sent.
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        [&self.id, self.name.as_bytes()].concat()
    }

    /// The description that was sent as `bytes`.
    ///
    /// # Errors
    ///
    /// They are none.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, NotADescription> {
        let (id, name) = bytes.split_first_chunk().ok_or(NotADescription)?;
        let name = std::str::from_utf8(name).map_err(|_| NotADescription)?;
        if name.len() > NAME {
            return Err(NotADescription);
        }
        Ok(Self {
            id: *id,
            name: name.to_owned(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_description_is_read_as_it_was_sent_and_nothing_else_is() {
        // An application's contract has a field of this size.
        assert_eq!(Description::LONGEST, 1040);
        let long = "é".repeat(NAME);
        for (name, kept) in [("Photos", "Photos"), ("", ""), (&long, &long[..NAME])] {
            let sent = Description::new([7; 16], name);
            assert_eq!(sent.name(), kept);
            let bytes = sent.to_bytes();
            assert!(bytes.len() <= Description::LONGEST);
            assert_eq!(Description::from_bytes(&bytes), Ok(sent));
        }
        let too_long = vec![b'a'; Description::LONGEST + 1];
        for not in [&[7; 15][..], &[&[7; 16][..], b"\xff"].concat(), &too_long] {
            assert_eq!(Description::from_bytes(not), Err(NotADescription));
        }
    }
}
