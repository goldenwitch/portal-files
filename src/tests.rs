// SPDX-License-Identifier: BUSL-1.1
//! What a real folder can't be made to do, and what a giver that isn't this library's can: over a session in memory.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use contracts_behaviors::testing::{idle, lose, sides_as, within};
use contracts_behaviors::typed::stock;
use contracts_portal::memory::Memory;

use crate::files::{self, List, list};
use crate::tree::{Entries, Found, Is, NotOpened, Tree};
use crate::{Address, Description, Folder, Giver, NotListed, Taker, What};

/// A folder of `length` folders, whose third can't be looked at, and which can be read as far as `readable`.
struct Failing {
    length: usize,
    readable: usize,
    read: Arc<AtomicUsize>,
}

impl Tree for Failing {
    fn list(&self, address: &Address) -> Result<Box<dyn Entries>, NotOpened> {
        if *address != Address::offer() {
            return Err(NotOpened::Unreadable("a bad sector".into()));
        }
        let (length, readable) = (self.length, self.readable);
        let read = self.read.clone();
        let at = 0;
        Ok(Box::new(Failed {
            at,
            length,
            readable,
            read,
        }))
    }
}

struct Failed {
    at: usize,
    length: usize,
    readable: usize,
    read: Arc<AtomicUsize>,
}

impl Entries for Failed {
    fn still_there(&self) -> bool {
        true
    }

    fn next(&mut self) -> Option<Result<Found, String>> {
        if self.at == self.length {
            return None;
        }
        if self.at == self.readable {
            return Some(Err("a bad sector".to_owned()));
        }
        self.at += 1;
        self.read.store(self.at, Ordering::SeqCst);
        let is = if self.at == 3 {
            Is::Unread("a bad\u{1b}sector".to_owned())
        } else {
            Is::Folder
        };
        let name = self.at.to_string().into_bytes();
        let link = self.at == 3;
        Some(Ok(Found { name, link, is }))
    }
}

async fn joined(
    giver: files::giver::Bindings<()>,
) -> (Taker<Memory>, files::giver::Running<Memory>, Memory) {
    let sides = sides_as(&files::contract(), files::taker::SIDE).await;
    let (taker, giving, session) = sides.expect("both sides");
    let taker = Taker::<Memory>::bindings().run(taker).expect("the taker");
    let giving = giver.run(giving).expect("the giver");
    (Taker::new(taker.kinds()), giving, session)
}

fn failing(length: usize, readable: usize) -> (Folder, Arc<AtomicUsize>) {
    let read = Arc::new(AtomicUsize::new(0));
    let tree = Failing {
        length,
        readable,
        read: read.clone(),
    };
    (Folder(Arc::new(tree)), read)
}

/// The names that come, and why no more do, if they aren't all.
async fn names(
    taker: &Taker<Memory>,
    offer: &Description,
    address: &Address,
) -> (Vec<String>, Option<NotListed>) {
    let mut names = Vec::new();
    let mut listing = within(taker.list(offer, address)).await.expect("asked");
    loop {
        match within(listing.next()).await {
            Ok(Some(entry)) => names.push(entry.name.to_string()),
            Ok(None) => return (names, None),
            Err(why) => return (names, Some(why)),
        }
    }
}

#[tokio::test(start_paused = true)]
async fn an_entry_that_cant_be_read_is_passed_over_and_a_folder_that_cant_ends_there() {
    let giver = Giver::new();
    let (taker, _running, _session) = joined(giver.bindings()).await;
    let bad = NotListed::Unreadable("a bad sector".to_owned());
    for (length, readable, comes, ends) in [
        (200, 201, 200, None),
        (200, 100, 100, Some(bad.clone())),
        (64, 65, 64, None),
    ] {
        let offer = giver.offer(&failing(length, readable).0, "disk");
        let (names, ended) = names(&taker, offer.description(), &Address::offer()).await;
        assert_eq!((names.len(), ended), (comes, ends));
    }
    let offer = giver.offer(&failing(4, 5).0, "disk");
    let below = Address::offer().join(&crate::Name::new("1").unwrap());
    let ended = names(&taker, offer.description(), &below).await;
    assert_eq!(ended, (Vec::new(), Some(bad)));
    let listing = taker.list(offer.description(), &Address::offer()).await;
    let mut listing = listing.expect("asked");
    let mut unread = Vec::new();
    while let Some(entry) = within(listing.next()).await.expect("listed") {
        if entry.what != What::Folder {
            unread.push((entry.name.to_string(), entry.link, entry.what));
        }
    }
    let why = What::Unreadable("a bad\u{fffd}sector".to_owned());
    assert_eq!(unread, [("3".to_owned(), true, why)]);
    assert_eq!(within(listing.next()).await, Ok(None), "it stays listed");
    let cut = giver.offer(&failing(4, 2).0, "disk");
    let listing = taker.list(cut.description(), &Address::offer()).await;
    let mut listing = listing.expect("asked");
    while within(listing.next())
        .await
        .is_ok_and(|entry| entry.is_some())
    {}
    let again = within(listing.next()).await;
    assert!(matches!(again, Err(NotListed::Unreadable(_))), "{again:?}");
}

/// A folder that answers no request, as on a disk that has stopped, and counts those that wait.
struct Stuck(Arc<AtomicUsize>, Arc<AtomicBool>);

impl Tree for Stuck {
    fn list(&self, _: &Address) -> Result<Box<dyn Entries>, NotOpened> {
        self.0.fetch_add(1, Ordering::SeqCst);
        while !self.1.load(Ordering::SeqCst) {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        Err(NotOpened::Absent)
    }
}

#[tokio::test]
async fn a_disk_that_doesnt_answer_takes_up_no_more_threads_however_often_it_is_asked() {
    let giver = Giver::new();
    let (taker, _running, _session) = joined(giver.bindings()).await;
    let waiting = Arc::new(AtomicUsize::new(0));
    let let_go = Arc::new(AtomicBool::new(false));
    let folder = Folder(Arc::new(Stuck(waiting.clone(), let_go.clone())));
    let offer = giver.offer(&folder, "disk");
    let root = Address::offer();
    let while_a_little = || tokio::time::sleep(std::time::Duration::from_millis(5));
    for _ in 0..40 {
        let listing = taker.list(offer.description(), &root);
        let listing = listing.await.expect("asked");
        while_a_little().await;
        drop(listing);
    }
    while_a_little().await;
    let stuck = waiting.load(Ordering::SeqCst);
    // One that waits for its turn ends with its offer.
    let listing = taker.list(offer.description(), &root);
    let mut listing = listing.await.expect("asked");
    while_a_little().await;
    drop(offer);
    let ended = listing.next().await;
    let_go.store(true, Ordering::SeqCst);
    assert_eq!((stuck, ended), (8, Err(NotListed::Unoffered)));
}

/// A folder with one entry in it.
struct One(fn() -> Found);

impl Tree for One {
    fn list(&self, _: &Address) -> Result<Box<dyn Entries>, NotOpened> {
        Ok(Box::new(Once(Some((self.0)()))))
    }
}

struct Once(Option<Found>);

impl Entries for Once {
    fn next(&mut self) -> Option<Result<Found, String>> {
        self.0.take().map(Ok)
    }

    fn still_there(&self) -> bool {
        true
    }
}

#[tokio::test(start_paused = true)]
async fn what_is_too_long_to_send_is_cut() {
    let giver = Giver::new();
    let (taker, _running, _session) = joined(giver.bindings()).await;
    let reason = || Found {
        name: b"a".to_vec(),
        link: false,
        is: Is::Unread("é".repeat(1000)),
    };
    let name = || Found {
        name: vec![b'a'; 2000],
        link: false,
        is: Is::Folder,
    };
    let too_long = "its name is too long".to_owned();
    for (one, length, why) in [
        (One(reason), 1, "é".repeat(512)),
        (One(name), 1024, too_long),
    ] {
        let offer = giver.offer(&Folder(Arc::new(one)), "");
        let listing = taker.list(offer.description(), &Address::offer()).await;
        let entry = within(listing.expect("asked").next()).await;
        let entry = entry.expect("listed").expect("an entry");
        assert_eq!(entry.name.as_bytes().len(), length);
        assert_eq!(entry.what, What::Unreadable(why));
    }
}

#[tokio::test(start_paused = true)]
async fn a_folder_is_read_no_faster_than_it_is_taken_and_no_more_once_it_is_let_go() {
    let giver = Giver::new();
    let (taker, _running, _session) = joined(giver.bindings()).await;
    let (folder, read) = failing(1_000_000, 1_000_001);
    let offer = giver.offer(&folder, "disk");
    let mut listing = taker
        .list(offer.description(), &Address::offer())
        .await
        .expect("asked");
    within(listing.next()).await.expect("listed");
    idle().await;
    let ahead = read.load(Ordering::SeqCst);
    assert!(ahead <= 256, "{ahead} were read for one that was taken");
    drop(listing);
    idle().await;
    assert_eq!(read.load(Ordering::SeqCst), ahead);

    // Nine at once: the last waits for one of them.
    let (mut listings, root) = (Vec::new(), Address::offer());
    for _ in 0..8 {
        let listing = taker.list(offer.description(), &root);
        listings.push(within(listing).await.expect("asked"));
    }
    let ninth = taker.list(offer.description(), &root);
    tokio::pin!(ninth);
    tokio::select! {
        _ = &mut ninth => panic!("a ninth was listed beside eight"),
        () = idle() => {}
    }
    listings.pop();
    within(ninth).await.expect("asked");
}

#[tokio::test(start_paused = true)]
async fn a_listing_ends_with_its_offer_and_with_the_session() {
    let giver = Giver::new();
    let (taker, _running, session) = joined(giver.bindings()).await;
    let folder = failing(5000, 5001).0;
    let (first, second) = (giver.offer(&folder, "a"), giver.offer(&folder, "b"));
    let root = Address::offer();
    let mut listing = taker.list(first.description(), &root).await.expect("asked");
    let mut other = taker
        .list(second.description(), &root)
        .await
        .expect("asked");
    within(listing.next()).await.expect("listed");
    let gone = first.description().clone();
    drop(first);
    // What had been sent before still comes.
    let ended = loop {
        match within(listing.next()).await {
            Ok(entry) => assert!(entry.is_some()),
            Err(why) => break why,
        }
    };
    assert_eq!(ended, NotListed::Unoffered);
    let again = names(&taker, &gone, &root).await;
    assert_eq!(again, (Vec::new(), Some(NotListed::Unoffered)));
    // The other offer of the same folder goes on, until the session doesn't.
    within(other.next()).await.expect("listed");
    lose(&session);
    let ended = loop {
        match within(other.next()).await {
            Ok(entry) => assert!(entry.is_some()),
            Err(why) => break why,
        }
    };
    assert_eq!(ended, NotListed::Lost);
    let asked = within(taker.list(second.description(), &root)).await;
    assert_eq!(asked.err(), Some(NotListed::Lost));
}

/// A giver that answers each request with a folder that has these names in it.
fn hostile(names: &'static [&'static [u8]]) -> files::giver::Bindings<()> {
    files::giver::Bindings {
        list: list::Giver::new(list::GiverSources {
            context: |_| (),
            listing: move |_, _: List| {
                let entry = |name: &&[u8]| {
                    let (name, link) = (name.to_vec(), false);
                    list::Listing::from(files::Folder { name, link })
                };
                let entries: Vec<_> = names.iter().map(entry).collect();
                stock::list(entries, list::Listing::Listed)
            },
        }),
    }
}

#[tokio::test(start_paused = true)]
async fn a_name_that_would_lead_elsewhere_ends_the_listing() {
    const BAD: [&[&[u8]]; 4] = [
        &[b"a", b"../../.ssh"],
        &[b"a", b".."],
        &[b"a", b""],
        &[b"a", b"/etc"],
    ];
    for bad in BAD {
        let (taker, _running, _session) = joined(hostile(bad)).await;
        let offer = Description::new([0; 16], "");
        let came = names(&taker, &offer, &Address::offer()).await;
        assert_eq!(came, (vec!["a".to_owned()], Some(NotListed::Fault)));
    }
}

#[tokio::test(start_paused = true)]
async fn an_address_that_a_taker_makes_up_leads_to_nothing() {
    let giver = Giver::new();
    let sides = sides_as(&files::contract(), files::taker::SIDE).await;
    let (taker, giving, _session) = sides.expect("both sides");
    let taker = Taker::<Memory>::bindings().run(taker).expect("the taker");
    let _giving = giver.bindings().run(giving).expect("the giver");
    let offer = giver.offer(&failing(1, 2).0, "disk");
    for address in [&b"/"[..], b"..", b"1/../..", b"1//2", b"1/", b"\0"] {
        let asked = List {
            offer: offer.description().id,
            address: address.to_vec(),
        };
        let mut said = taker.list.open_awaited(asked, ()).expect("asked");
        let said = within(said.next()).await;
        let absent = contracts_behaviors::typed::Next::Received(list::Received::Absent);
        assert_eq!(said, absent);
    }
}
