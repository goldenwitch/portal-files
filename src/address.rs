// SPDX-License-Identifier: BUSL-1.1
//! What a file or a folder in an offer is called, whatever system either computer runs.

use std::fmt;

/// The longest name, in bytes, and the longest address: `files.contract`'s sizes for them.
const NAME: usize = 1024;
const ADDRESS: usize = 32768;

/// The name of one thing in a folder. It can be any bytes but a slash and a zero, as Linux has it, and need not be
/// text. The other computer chose it: shown with [`fmt::Display`], it can't move a terminal's cursor or change the
/// direction of what is around it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Name(Vec<u8>);

/// Why something is not a name: it is empty, `.` or `..`, too long, or has a slash or a zero in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotAName;

impl fmt::Display for NotAName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("it is not the name of a file or a folder")
    }
}

impl std::error::Error for NotAName {}

impl Name {
    /// The name `bytes` is.
    ///
    /// # Errors
    ///
    /// It is none.
    pub fn new(bytes: impl Into<Vec<u8>>) -> Result<Self, NotAName> {
        let bytes = bytes.into();
        let none = bytes.is_empty()
            || bytes.len() > NAME
            || bytes == b"."
            || bytes == b".."
            || bytes.iter().any(|byte| matches!(byte, 0 | b'/'));
        if none { Err(NotAName) } else { Ok(Self(bytes)) }
    }

    /// As much of a name that the system has as one can be.
    #[cfg(target_os = "linux")]
    pub(crate) fn cut(bytes: &[u8]) -> Self {
        Self(bytes[..bytes.len().min(NAME)].to_owned())
    }

    /// The name as it is, for comparing it, or for saving a file by it.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

impl fmt::Display for Name {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&shown(&String::from_utf8_lossy(&self.0)))
    }
}

/// `text` from the other computer, with what would change how the text around it is shown replaced.
pub(crate) fn shown(text: &str) -> String {
    let changes = |c: char| {
        c.is_control()
            || matches!(c, '\u{61c}' | '\u{2028}' | '\u{2029}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    };
    let keep = |c| if changes(c) { '\u{fffd}' } else { c };
    text.chars().map(keep).collect()
}

/// What it takes to remember an address beside its bytes.
pub(crate) const BESIDE: usize = 128;

/// Where something is in an offer: the names from the offer down to it.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Address(Vec<u8>);

impl Address {
    /// The offer itself.
    #[must_use]
    pub fn offer() -> Self {
        Self::default()
    }

    /// The address of `name` in the folder that this is the address of.
    #[must_use]
    pub fn join(&self, name: &Name) -> Self {
        let mut bytes = self.0.clone();
        if !bytes.is_empty() {
            bytes.push(b'/');
        }
        bytes.extend(&name.0);
        Self(bytes)
    }

    /// The address that `bytes` from the other computer are; none if they are not one.
    pub(crate) fn read(bytes: Vec<u8>) -> Option<Self> {
        let names = |bytes: &[u8]| {
            bytes
                .split(|byte| *byte == b'/')
                .all(|name| Name::new(name).is_ok())
        };
        (bytes.is_empty() || names(&bytes)).then_some(Self(bytes))
    }

    /// The names, with a slash between each two. None if they are more than can be asked for.
    pub(crate) fn asked(&self) -> Option<Vec<u8>> {
        (self.0.len() <= ADDRESS).then(|| self.0.clone())
    }

    /// How many bytes of memory it takes to remember one, at most, with what is remembered beside it.
    pub(crate) fn size(&self) -> usize {
        self.0.len() + BESIDE
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_one_name_and_an_address_is_names() {
        let long = [b'a'; NAME + 1];
        for not in [&b""[..], b".", b"..", b"a/b", b"/", b"a\0", &long] {
            assert_eq!(Name::new(not), Err(NotAName));
        }
        for bytes in [&b"a"[..], b"...", b".a", b"a\\b", b"\xff", &long[1..]] {
            assert_eq!(Name::new(bytes).expect("a name").as_bytes(), bytes);
        }
        for not in ["/", "/a", "a/", "a//b", "a/../b", ".", "a/.", "a\0"] {
            assert_eq!(Address::read(not.into()), None, "{not}");
        }
        let (a, b) = (Name::new("a").unwrap(), Name::new("b c").unwrap());
        assert_eq!(Address::read(Vec::new()), Some(Address::offer()));
        assert_eq!(
            Address::read("a/b c".into()),
            Some(Address::offer().join(&a).join(&b))
        );
    }

    #[test]
    fn a_name_is_shown_without_what_moves_the_text_around_it() {
        for (name, as_shown) in [
            (&b"caf\xc3\xa9"[..], "café"),
            (b"\xff.txt", "\u{fffd}.txt"),
            (b"a\x1b[2Jb\n", "a\u{fffd}[2Jb\u{fffd}"),
            ("gpj\u{202e}.exe".as_bytes(), "gpj\u{fffd}.exe"),
            ("a\u{61c}b\u{2028}c".as_bytes(), "a\u{fffd}b\u{fffd}c"),
        ] {
            assert_eq!(Name::new(name).expect("a name").to_string(), as_shown);
        }
    }

    #[test]
    fn an_address_longer_than_can_be_asked_for_is_not() {
        let name = Name::new([b'a'; NAME]).unwrap();
        let deep = (0..32).fold(Address::offer(), |address, _| address.join(&name));
        assert_eq!(deep.asked(), None);
        assert!(Address::offer().join(&name).asked().is_some());
    }
}
