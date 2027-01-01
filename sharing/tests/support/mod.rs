// SPDX-License-Identifier: BUSL-1.1
//! Both sides of the application, over a session in memory.

use std::path::Path;

use contracts_behaviors::testing::{sides_as, within};
use contracts_portal::memory::Memory;
use portal_files::{Address, Description, Name, Source};
use sharing::guest::Guest;
use sharing::owner::Owner;

/// The owner's side and the guest's.
pub type Both = (Owner<Memory>, Guest<Memory>);

pub async fn session() -> Both {
    let sides = sides_as(&sharing::sharing::contract(), sharing::sharing::owner::SIDE).await;
    let (owner, guest, _) = sides.expect("both sides");
    let owner = Owner::run(owner).expect("the owner's side");
    let guest = Guest::run(guest).expect("the guest's side");
    (owner, guest)
}

pub fn at(names: &[&str]) -> Address {
    let name = |name: &&str| Name::new(name.as_bytes()).expect("a name");
    names
        .iter()
        .map(name)
        .fold(Address::offer(), |address, name| address.join(&name))
}

/// Shares `folder` with the guest, and gives the description that came.
pub async fn shared(owner: &Owner<Memory>, guest: &Guest<Memory>, folder: &Path) -> Description {
    let folder = Source::folder(folder).expect("a folder");
    owner.share(&folder, "Photos");
    within(guest.offers()).await.pop().expect("offered")
}
