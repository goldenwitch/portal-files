// SPDX-License-Identifier: BUSL-1.1
//! What an application stores of a file being saved, to go on with it once it has started again.

use std::path::{Path, PathBuf};

use crate::address::Name;
use crate::saving::Gap;

/// How the bytes start, so that a later version of the library can tell them from its own.
const VERSION: u64 = 1;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Kept {
    pub folder: PathBuf,
    pub name: Name,
    pub part: Option<KeptPart>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct KeptPart {
    pub etag: Vec<u8>,
    pub at: u64,
    pub gaps: Vec<Gap>,
    pub path: PathBuf,
    pub is: KeptAs,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum KeptAs {
    /// Some of it has come. The file at the path ends with these bytes, or did until more came.
    Coming { end: Vec<u8> },
    /// All of it has come, and has its name.
    Saved { renamed: bool, changed: bool },
}

impl KeptPart {
    /// How far the file has bytes that came, and not a gap.
    pub fn written(&self) -> u64 {
        written(self.at, &self.gaps)
    }
}

/// How far a file has bytes that came, if there are `at` of it with these gaps. Two gaps have some between them.
pub(crate) fn written(at: u64, gaps: &[Gap]) -> u64 {
    match gaps.last() {
        Some(gap) if gap.at + gap.length == at => gap.at,
        _ => at,
    }
}

impl Kept {
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut to = Vec::new();
        number(&mut to, VERSION);
        bytes(&mut to, &of_path(&self.folder));
        bytes(&mut to, self.name.as_bytes());
        let Some(part) = &self.part else {
            return to;
        };
        bytes(&mut to, &part.etag);
        bytes(&mut to, &of_path(&part.path));
        number(&mut to, part.at);
        number(&mut to, part.gaps.len() as u64);
        for gap in &part.gaps {
            number(&mut to, gap.at);
            number(&mut to, gap.length);
        }
        match &part.is {
            KeptAs::Coming { end } => {
                number(&mut to, 0);
                bytes(&mut to, end);
            }
            KeptAs::Saved { renamed, changed } => {
                number(&mut to, 1);
                number(&mut to, u64::from(*renamed));
                number(&mut to, u64::from(*changed));
            }
        }
        to
    }

    /// What was made into `from`, or none if nothing was.
    pub fn from_bytes(from: &[u8]) -> Option<Self> {
        let mut from = From(from);
        if from.number()? != VERSION {
            return None;
        }
        let folder = to_path(from.bytes()?)?;
        let name = Name::new(from.bytes()?).ok()?;
        let part = if from.0.is_empty() {
            None
        } else {
            Some(from.part()?)
        };
        from.0.is_empty().then_some(Self { folder, name, part })
    }
}

/// Bytes that are yet to be read.
struct From<'a>(&'a [u8]);

impl<'a> From<'a> {
    fn number(&mut self) -> Option<u64> {
        let (number, rest) = self.0.split_first_chunk()?;
        self.0 = rest;
        Some(u64::from_le_bytes(*number))
    }

    fn bytes(&mut self) -> Option<&'a [u8]> {
        let length = usize::try_from(self.number()?).ok()?;
        let (bytes, rest) = self.0.split_at_checked(length)?;
        self.0 = rest;
        Some(bytes)
    }

    fn flag(&mut self) -> Option<bool> {
        match self.number()? {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }

    fn part(&mut self) -> Option<KeptPart> {
        let etag = self.bytes()?.to_vec();
        let path = to_path(self.bytes()?)?;
        let at = self.number()?;
        let mut gaps = Vec::new();
        let mut before = 0;
        for _ in 0..self.number()? {
            let gap = Gap {
                at: self.number()?,
                length: self.number()?,
            };
            let end = gap.at.checked_add(gap.length)?;
            if gap.at < before || end > at {
                return None;
            }
            before = end;
            gaps.push(gap);
        }
        let is = if self.flag()? {
            KeptAs::Saved {
                renamed: self.flag()?,
                changed: self.flag()?,
            }
        } else {
            let end = self.bytes()?.to_vec();
            if end.len() as u64 > written(at, &gaps) {
                return None;
            }
            KeptAs::Coming { end }
        };
        Some(KeptPart {
            etag,
            at,
            gaps,
            path,
            is,
        })
    }
}

fn number(to: &mut Vec<u8>, number: u64) {
    to.extend(number.to_le_bytes());
}

fn bytes(to: &mut Vec<u8>, bytes: &[u8]) {
    number(to, bytes.len() as u64);
    to.extend(bytes);
}

/// A path as this system has it, which needn't be text.
fn of_path(path: &Path) -> Vec<u8> {
    #[cfg(unix)]
    return std::os::unix::ffi::OsStrExt::as_bytes(path.as_os_str()).to_vec();
    #[cfg(windows)]
    return std::os::windows::ffi::OsStrExt::encode_wide(path.as_os_str())
        .flat_map(u16::to_le_bytes)
        .collect();
}

fn to_path(bytes: &[u8]) -> Option<PathBuf> {
    #[cfg(unix)]
    return Some(<std::ffi::OsStr as std::os::unix::ffi::OsStrExt>::from_bytes(bytes).into());
    #[cfg(windows)]
    {
        let (units, []) = bytes.as_chunks() else {
            return None;
        };
        let units: Vec<_> = units.iter().copied().map(u16::from_le_bytes).collect();
        let path: std::ffi::OsString = std::os::windows::ffi::OsStringExt::from_wide(&units);
        Some(path.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn each() -> Vec<Kept> {
        let gaps = vec![Gap { at: 0, length: 5 }, Gap { at: 60, length: 40 }];
        let part = |is| KeptPart {
            etag: vec![1, 2, 3],
            at: 100,
            gaps: gaps.clone(),
            path: PathBuf::from("/home/ana/é.part"),
            is,
        };
        let parts = [
            None,
            Some(part(KeptAs::Coming { end: vec![9; 60] })),
            Some(part(KeptAs::Saved {
                renamed: true,
                changed: false,
            })),
            Some(part(KeptAs::Saved {
                renamed: false,
                changed: true,
            })),
        ];
        let kept = |part| Kept {
            folder: PathBuf::from("/home/ana"),
            name: Name::new("é").expect("a name"),
            part,
        };
        parts.map(kept).to_vec()
    }

    #[test]
    fn what_is_kept_is_read_as_it_was_and_nothing_else_is() {
        for kept in each() {
            let bytes = kept.to_bytes();
            assert_eq!(Kept::from_bytes(&bytes), Some(kept.clone()));
            let more = [&bytes[..], &[0]].concat();
            assert_eq!(Kept::from_bytes(&more), None);
            // Cut off where the part begins, it is as one of which nothing has come.
            for cut in 0..bytes.len() {
                let cut = Kept::from_bytes(&bytes[..cut]);
                assert!(cut.is_none_or(|cut| cut.part.is_none() && kept.part.is_some()));
            }
            let mut later = bytes;
            later[0] = 2;
            assert_eq!(Kept::from_bytes(&later), None);
        }
    }

    #[test]
    fn what_cant_be_so_isnt_taken() {
        let whole = each()[1].clone();
        let with = |change: &dyn Fn(&mut KeptPart)| {
            let mut kept = whole.clone();
            change(kept.part.as_mut().expect("a part"));
            Kept::from_bytes(&kept.to_bytes())
        };
        assert_eq!(with(&|_| ()), Some(whole.clone()));
        // Gaps that lie past the end, on each other, or past all numbers.
        assert_eq!(with(&|part| part.gaps[1].length = 41), None);
        assert_eq!(with(&|part| part.gaps[1].at = 4), None);
        assert!(with(&|part| part.gaps[0].length = 60).is_some());
        assert_eq!(with(&|part| part.gaps[1].length = u64::MAX), None);
        // An end that is longer than what it is the end of.
        assert_eq!(
            with(&|part| part.is = KeptAs::Coming { end: vec![9; 61] }),
            None
        );
    }

    #[test]
    fn what_was_written_ends_before_a_gap_at_the_end() {
        let gap = |at, length| Gap { at, length };
        for (gaps, end) in [
            (vec![], 100),
            (vec![gap(0, 50)], 100),
            (vec![gap(0, 50), gap(60, 40)], 60),
            (vec![gap(0, 100)], 0),
        ] {
            assert_eq!(written(100, &gaps), end);
        }
    }
}
