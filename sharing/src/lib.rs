// SPDX-License-Identifier: BUSL-1.1
//! An application that shares folders between an owner's computer and a guest's, as small as one can be. The
//! walkthroughs in `docs` are written on it, and tested here.

contracts_behaviors::include_contract!(sharing);

pub mod guest;
pub mod owner;

#[doc = include_str!("../../docs/look-through-a-folder.md")]
#[cfg(all(doctest, target_os = "linux"))]
struct LookThroughAFolder;
