// SPDX-License-Identifier: BUSL-1.1
//! Use the files on another computer. `design/how-it-works.md` says how the library works, and `docs` how an
//! application puts it to work, a walkthrough at a time.
//!
//! The computer that offers its files runs a [`Giver`], and the one that uses them a [`Taker`]. An application
//! runs one of each for every session, so that either computer can make offers.

mod address;
mod answer;
mod answering;
mod contents;
mod description;
mod getting;
mod giver;
mod kept;
#[cfg(target_os = "linux")]
mod linux;
mod names;
mod reading;
mod saving;
mod solver;
mod taker;
#[cfg(test)]
mod tests;
// There is a folder to offer on Linux alone.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod tree;

pub use address::{Address, Name, NotAName};
pub use answer::TakerContext;
pub use contents::{Contents, NotRead};
pub use description::{Description, NotADescription};
pub use getting::{Getting, NotGot, Piece, Want};
pub use giver::{Giver, GiverBindings, Offer, Source};
pub use saving::{Gap, NotSaved, Saved, Saving};
pub use taker::{
    Entry, Etag, File, Listing, NotListed, Page, Taker, TakerBindings, TakerKinds, What,
};

contracts_behaviors::include_contract!(files);
