// SPDX-License-Identifier: BUSL-1.1
//! Two real portals, over a network in memory, and a folder of this computer.
#![cfg(target_os = "linux")]

use std::fs;

use contracts_behaviors::Contracted;
use contracts_behaviors::testing::within;
use portal_dropspot::testing::{Community, settings};
use portal_files::{Address, Folder, NotListed};
use sharing::guest::Guest;
use sharing::owner::Owner;
use sharing::sharing as contract;

/// More than are on their way at once, so that some are still to come when the connection is lost.
const FILES: usize = 1000;

#[tokio::test(start_paused = true)]
async fn a_folder_is_listed_over_a_portal_and_goes_on_after_the_connection_was_lost() {
    let disk = tempfile::tempdir().expect("a folder");
    for n in 0..FILES {
        fs::write(disk.path().join(n.to_string()), b"").expect("written");
    }
    let mut settings = settings(2);
    settings.extensions = contracts_portal::extensions(&contract::contract());
    let community = Community::in_memory(settings).expect("a community");
    let (one, other) = (community.portal(), community.portal());
    let (one, other) = tokio::join!(
        Contracted::start(one.expect("a portal"), contract::owner::SIDE),
        Contracted::start(other.expect("a portal"), contract::guest::SIDE),
    );
    let owner = Owner::run(one.expect("a side")).expect("the owner's side");
    let guest = Guest::run(other.expect("a side")).expect("the guest's side");

    owner.share(&Folder::at(disk.path()).expect("a folder"), "Photos");
    let photos = within(guest.offers()).await.pop().expect("offered");
    assert_eq!(photos.name(), "Photos");
    let listing = within(guest.taker.list(&photos, &Address::offer())).await;
    let mut listing = listing.expect("asked");
    let first = within(listing.page(10)).await.expect("listed");
    assert_eq!((first.entries.len(), first.more), (10, true));

    // Portal loses the connection, and finds it again.
    let severed = guest.running.side().session().sever_tunnels().await;
    assert!(severed > 0);
    let rest = within(listing.whole(FILES)).await.expect("listed");
    let mut names: Vec<_> = first.entries.iter().chain(&rest).collect();
    names.sort_by_key(|entry| &entry.name);
    names.dedup_by_key(|entry| &entry.name);
    assert_eq!((rest.len(), names.len()), (FILES - 10, FILES));

    owner.stop();
    let after = within(guest.taker.list(&photos, &Address::offer())).await;
    let after = within(after.expect("asked").whole(FILES)).await;
    assert_eq!(after, Err(NotListed::Unoffered));
}
