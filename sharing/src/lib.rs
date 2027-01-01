// SPDX-License-Identifier: BUSL-1.1
//! The two sides of an application that shares folders between an owner's computer and a guest's, as small as
//! they can be. What `docs` says is tested on them.

contracts_behaviors::include_contract!(sharing);

pub mod guest;
pub mod owner;

#[doc = include_str!("../../docs/look-through-a-folder.md")]
#[cfg(all(doctest, target_os = "linux"))]
struct LookThroughAFolder;

#[doc = include_str!("../../docs/get-a-file.md")]
#[cfg(doctest)]
struct GetAFile;

#[doc = include_str!("../../docs/pass-on-a-stream.md")]
#[cfg(doctest)]
struct PassOnAStream;
