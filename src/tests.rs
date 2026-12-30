// SPDX-License-Identifier: BUSL-1.1
//! What a real folder can't be made to do, and what a giver that isn't this library's can: over a session in memory.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use contracts_behaviors::testing::{idle, lose, sides_as, within};
use contracts_behaviors::typed::stock;
use contracts_portal::memory::Memory;

mod get;
mod save;

use crate::files::{self, Ask, Start, ask};
use crate::tree::{Contents, Entries, Found, Is, NotOpened, Tree};
use crate::{
    Address, Description, Entry, Folder, Giver, GiverBindings, Listing, NotListed, Taker, What,
};

/// A folder of `length` folders, whose third can't be looked at, and which can be read as far as `readable`.
struct Failing {
    length: usize,
    readable: usize,
    read: Arc<AtomicUsize>,
}

impl Tree for Failing {
    fn look(&self, _: &Address) -> (bool, Is) {
        (false, Is::Folder)
    }

    fn read(&self, _: &Address) -> Result<Box<dyn Contents>, NotOpened> {
        Err(NotOpened::Absent)
    }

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
    fn still_there(&self) -> Result<bool, String> {
        Ok(true)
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

async fn joined(giver: GiverBindings) -> (Taker<Memory>, files::giver::Running<Memory>, Memory) {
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

/// The next entry, by itself.
async fn next(listing: &mut Listing<Memory>) -> Result<Option<Entry>, NotListed> {
    let page = within(listing.page(1)).await?;
    Ok(page.entries.into_iter().next())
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
        match next(&mut listing).await {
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
    while let Some(entry) = next(&mut listing).await.expect("listed") {
        if entry.what != What::Folder {
            unread.push((entry.name.to_string(), entry.link, entry.what));
        }
    }
    let why = What::Unreadable("a bad\u{fffd}sector".to_owned());
    assert_eq!(unread, [("3".to_owned(), true, why)]);
    assert_eq!(next(&mut listing).await, Ok(None), "it stays listed");
    let cut = giver.offer(&failing(4, 2).0, "disk");
    let listing = taker.list(cut.description(), &Address::offer()).await;
    let mut listing = listing.expect("asked");
    while next(&mut listing).await.is_ok_and(|entry| entry.is_some()) {}
    let again = next(&mut listing).await;
    assert!(matches!(again, Err(NotListed::Unreadable(_))), "{again:?}");
}

#[tokio::test(start_paused = true)]
async fn a_folder_comes_a_page_at_a_time_and_whole_only_as_far_as_was_asked() {
    let giver = Giver::new();
    let (taker, _running, _session) = joined(giver.bindings()).await;
    let root = Address::offer();
    // What each page has, and whether it says that there is another, until one says that there isn't.
    let pages = async |length, readable, most| {
        let offer = giver.offer(&failing(length, readable).0, "disk");
        let listing = taker.list(offer.description(), &root).await;
        let mut listing = listing.expect("asked");
        let mut pages = Vec::new();
        loop {
            match within(listing.page(most)).await {
                Ok(page) => {
                    pages.push(page.entries.len());
                    if !page.more {
                        return (pages, None);
                    }
                }
                Err(why) => return (pages, Some(why)),
            }
        }
    };
    let bad = NotListed::Unreadable("a bad sector".to_owned());
    assert_eq!(pages(25, 26, 10).await, (vec![10, 10, 5], None));
    assert_eq!(pages(20, 21, 10).await, (vec![10, 10], None));
    assert_eq!(pages(0, 1, 10).await, (vec![0], None));
    assert_eq!(pages(3, 4, 0).await, (vec![1, 1, 1], None));
    assert_eq!(pages(3, 4, usize::MAX).await, (vec![3], None));
    // What was read before a failure comes, and then the failure.
    assert_eq!(pages(25, 15, 10).await, (vec![10, 5], Some(bad.clone())));
    assert_eq!(pages(25, 10, 10).await, (vec![10], Some(bad.clone())));
    assert_eq!(pages(25, 0, 10).await, (vec![], Some(bad.clone())));

    for (length, readable, most, whole) in [
        (25, 26, 25, Ok(25)),
        (25, 26, 24, Err(NotListed::TooMany)),
        (0, 1, 0, Ok(0)),
        (1, 2, 0, Err(NotListed::TooMany)),
        (25, 10, 25, Err(bad)),
        (20_000, 20_001, 1000, Err(NotListed::TooMany)),
    ] {
        let (folder, read) = failing(length, readable);
        let offer = giver.offer(&folder, "disk");
        let listing = taker.list(offer.description(), &root).await;
        let entries = within(listing.expect("asked").whole(most)).await;
        assert_eq!(entries.map(|entries| entries.len()), whole);
        idle().await;
        assert!(read.load(Ordering::SeqCst) < most + 1200);
    }
}

#[tokio::test]
async fn a_page_that_was_not_waited_for_is_in_the_next() {
    let giver = Giver::new();
    let (taker, _running, _session) = joined(giver.bindings()).await;
    let let_go = LetGo::default();
    let slow = Folder(Arc::new(Slow(let_go.0.clone())));
    let offer = giver.offer(&slow, "disk");
    let listing = taker.list(offer.description(), &Address::offer()).await;
    let mut listing = listing.expect("asked");
    // A page waits for one entry past it, to know that there is another, and for no more.
    let soon = std::time::Duration::from_secs(5);
    let all_but_one = tokio::time::timeout(soon, listing.page(63)).await;
    assert_eq!(
        all_but_one.expect("come").expect("listed").entries.len(),
        63
    );
    let waited = tokio::time::timeout(std::time::Duration::from_millis(100), listing.page(100));
    assert!(waited.await.is_err());
    drop(let_go);
    let page = within(listing.page(100)).await.expect("listed");
    let names: Vec<_> = page
        .entries
        .iter()
        .map(|entry| entry.name.to_string())
        .collect();
    assert_eq!(names, ["63", "64"]);
}

/// A folder of 65, whose last one comes only once it is let go: 64 are read at a time.
struct Slow(Arc<AtomicBool>);

impl Tree for Slow {
    fn look(&self, _: &Address) -> (bool, Is) {
        (false, Is::Folder)
    }

    fn read(&self, _: &Address) -> Result<Box<dyn Contents>, NotOpened> {
        Err(NotOpened::Absent)
    }

    fn list(&self, _: &Address) -> Result<Box<dyn Entries>, NotOpened> {
        Ok(Box::new(Slowly(0, self.0.clone())))
    }
}

struct Slowly(usize, Arc<AtomicBool>);

impl Entries for Slowly {
    fn next(&mut self) -> Option<Result<Found, String>> {
        while self.0 == 64 && !self.1.load(Ordering::SeqCst) {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let name = self.0.to_string().into_bytes();
        let (link, is) = (false, Is::Folder);
        self.0 += 1;
        (self.0 <= 65).then_some(Ok(Found { name, link, is }))
    }

    fn still_there(&self) -> Result<bool, String> {
        Ok(true)
    }
}

/// Lets go of what waits for it once this is dropped, as when a test fails.
#[derive(Default)]
struct LetGo(Arc<AtomicBool>);

impl Drop for LetGo {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

/// A folder that answers no request, as on a disk that has stopped, and counts those that wait.
struct Stuck(Arc<AtomicUsize>, Arc<AtomicBool>);

impl Tree for Stuck {
    fn look(&self, _: &Address) -> (bool, Is) {
        (false, Is::Folder)
    }

    fn read(&self, _: &Address) -> Result<Box<dyn Contents>, NotOpened> {
        Err(NotOpened::Absent)
    }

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
    let let_go = LetGo::default();
    let folder = Folder(Arc::new(Stuck(waiting.clone(), let_go.0.clone())));
    let soon = std::time::Duration::from_secs(5);
    let offer = giver.offer(&folder, "disk");
    let root = Address::offer();
    let while_a_little = || tokio::time::sleep(std::time::Duration::from_millis(5));
    for _ in 0..40 {
        let listing = taker.list(offer.description(), &root);
        let listing = tokio::time::timeout(soon, listing).await;
        let listing = listing.expect("there is room").expect("asked");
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
    let ended = tokio::time::timeout(soon, listing.page(1)).await;
    assert_eq!((stuck, ended), (8, Ok(Err(NotListed::Unoffered))));
}

/// A folder with one entry in it.
struct One(fn() -> Found);

impl Tree for One {
    fn look(&self, _: &Address) -> (bool, Is) {
        (false, Is::Folder)
    }

    fn read(&self, _: &Address) -> Result<Box<dyn Contents>, NotOpened> {
        Err(NotOpened::Absent)
    }

    fn list(&self, _: &Address) -> Result<Box<dyn Entries>, NotOpened> {
        Ok(Box::new(Once(Some((self.0)()))))
    }
}

struct Once(Option<Found>);

impl Entries for Once {
    fn next(&mut self) -> Option<Result<Found, String>> {
        self.0.take().map(Ok)
    }

    fn still_there(&self) -> Result<bool, String> {
        Ok(true)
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
        name: vec![b'a'; 1025],
        link: false,
        is: Is::Folder,
    };
    let longest = || Found {
        name: vec![b'a'; 1024],
        link: false,
        is: Is::Unread("as it was".to_owned()),
    };
    let too_long = "its name is too long".to_owned();
    for (one, length, why) in [
        (One(reason), 1, "é".repeat(512)),
        (One(name), 1024, too_long),
        (One(longest), 1024, "as it was".to_owned()),
    ] {
        let offer = giver.offer(&Folder(Arc::new(one)), "");
        let listing = taker.list(offer.description(), &Address::offer()).await;
        let entry = next(&mut listing.expect("asked")).await;
        let entry = entry.expect("listed").expect("an entry");
        assert_eq!(entry.name.as_bytes().len(), length);
        assert_eq!(entry.what, What::Unreadable(why));
    }
}

#[tokio::test(start_paused = true)]
async fn a_folder_is_read_no_faster_than_it_is_taken_and_no_more_once_it_is_let_go() {
    let giver = Giver::new();
    let (taker, _running, _session) = joined(giver.bindings()).await;
    let (folder, read) = failing(20_000, 20_001);
    let offer = giver.offer(&folder, "disk");
    let mut listing = taker
        .list(offer.description(), &Address::offer())
        .await
        .expect("asked");
    next(&mut listing).await.expect("listed");
    idle().await;
    let ahead = read.load(Ordering::SeqCst);
    assert!(ahead <= 1200, "{ahead} were read for one that was taken");
    drop(listing);
    idle().await;
    assert_eq!(read.load(Ordering::SeqCst), ahead);

    // Seventeen at once: the last waits for one of them.
    let (mut listings, root) = (Vec::new(), Address::offer());
    for _ in 0..16 {
        let listing = taker.list(offer.description(), &root);
        listings.push(within(listing).await.expect("asked"));
    }
    let last = taker.list(offer.description(), &root);
    tokio::pin!(last);
    tokio::select! {
        _ = &mut last => panic!("another was listed beside sixteen"),
        () = idle() => {}
    }
    listings.pop();
    within(last).await.expect("asked");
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
    next(&mut listing).await.expect("listed");
    // More is read by then than can be sent.
    idle().await;
    let gone = first.description().clone();
    drop(first);
    // What had been sent before still comes, and nothing that was only read.
    let mut came = 0;
    let ended = loop {
        match next(&mut listing).await {
            Ok(entry) => assert!(entry.is_some()),
            Err(why) => break why,
        }
        came += 1;
    };
    assert_eq!(ended, NotListed::Unoffered);
    assert!(came <= 1030, "{came} came");
    let again = names(&taker, &gone, &root).await;
    assert_eq!(again, (Vec::new(), Some(NotListed::Unoffered)));
    // The other offer of the same folder goes on, until the session doesn't.
    next(&mut other).await.expect("listed");
    lose(&session);
    let ended = loop {
        match next(&mut other).await {
            Ok(entry) => assert!(entry.is_some()),
            Err(why) => break why,
        }
    };
    assert_eq!(ended, NotListed::Lost);
    let asked = within(taker.list(second.description(), &root)).await;
    assert_eq!(asked.err(), Some(NotListed::Lost));
}

/// A giver that says `answers` to each ask, whatever it is, and `reads` in each file that it opens.
fn says(
    answers: Vec<fn() -> ask::Answering>,
    reads: Vec<fn() -> ask::Reading>,
) -> files::giver::Bindings<std::sync::Mutex<usize>> {
    let answering = Arc::new(answers);
    files::giver::Bindings {
        ask: ask::Giver::new(ask::GiverSources {
            context: |_: &Ask| std::sync::Mutex::new(0),
            answering: move |at: Arc<std::sync::Mutex<usize>>, _| Says(answering.clone(), at),
            reading: move |_, _| {
                let said: Vec<_> = reads.iter().map(|said| said()).collect();
                stock::list(said, files::Whole { altered: false }.into())
            },
        }),
    }
}

/// Goes on in the answers after each file.
struct Says(
    Arc<Vec<fn() -> ask::Answering>>,
    Arc<std::sync::Mutex<usize>>,
);

impl contracts_behaviors::typed::Source<ask::Answering> for Says {
    fn next(&mut self) -> contracts_behaviors::typed::Answer<'_, ask::Answering> {
        let mut at = self.1.lock().unwrap();
        let said = self.0.get(*at).map_or(ask::Answering::Done, |said| said());
        *at += 1;
        Box::pin(async move { Ok(said) })
    }
}

async fn joined_with(
    giver: files::giver::Bindings<std::sync::Mutex<usize>>,
) -> (Taker<Memory>, files::giver::Running<Memory>, Memory) {
    let sides = sides_as(&files::contract(), files::taker::SIDE).await;
    let (taker, giving, session) = sides.expect("both sides");
    let taker = Taker::<Memory>::bindings().run(taker).expect("the taker");
    let giving = giver.run(giving).expect("the giver");
    (Taker::new(taker.kinds()), giving, session)
}

fn folder(entry: u64, under: u64, name: &[u8]) -> ask::Answering {
    let (name, link) = (name.to_vec(), false);
    files::Folder {
        entry,
        under,
        name,
        link,
    }
    .into()
}

fn listed(folder: u64) -> ask::Answering {
    files::Listed { folder }.into()
}

#[tokio::test(start_paused = true)]
async fn a_name_that_would_lead_elsewhere_ends_the_listing() {
    type Said = fn() -> ask::Answering;
    let (root, a): (Said, Said) = (|| folder(1, 0, b""), || folder(2, 1, b"a"));
    let bad: [Said; 8] = [
        || folder(3, 1, b"../../.ssh"),
        || folder(3, 1, b".."),
        || folder(3, 1, b""),
        || folder(3, 1, b"/etc"),
        // In another folder, and what doesn't come in this.
        || folder(3, 2, b"b"),
        || listed(2),
        || files::Had { file: 1 }.into(),
        || ask::Answering::Done,
    ];
    let offer = Description::new([0; 16], "");
    for bad in bad {
        let (taker, _running, _session) = joined_with(says(vec![root, a, bad], vec![])).await;
        let came = names(&taker, &offer, &Address::offer()).await;
        assert_eq!(came, (vec!["a".to_owned()], Some(NotListed::Fault)));
    }
    let good = says(vec![root, a, || listed(1)], vec![]);
    let (taker, _running, _session) = joined_with(good).await;
    let came = names(&taker, &offer, &Address::offer()).await;
    assert_eq!(came, (vec!["a".to_owned()], None));
    let (taker, _running, _session) = joined_with(says(vec![], vec![])).await;
    let came = names(&taker, &offer, &Address::offer()).await;
    assert_eq!(came, (vec![], Some(NotListed::Fault)));
    let unread: Said = || {
        let (under, name, link, reason) = (0, Vec::new(), false, "bad".to_owned());
        files::Unread {
            under,
            name,
            link,
            reason,
        }
        .into()
    };
    let (taker, _running, _session) = joined_with(says(vec![unread], vec![])).await;
    let came = names(&taker, &offer, &Address::offer()).await;
    let why = NotListed::Unreadable("bad".to_owned());
    assert_eq!(came, (vec![], Some(why)));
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
        let ask = Ask {
            offer: offer.description().id,
            levels: 1,
            contents: false,
            entries: 10,
            bytes: 0,
        };
        let address = address.to_vec();
        let said = vec![Start { address }.into()];
        let answer = crate::answer::Answer::to(taker.kinds(), ask, said).await;
        let mut answer = answer.ok().expect("asked");
        let said = within(answer.next()).await.ok();
        let (under, name) = (0, Vec::new());
        assert_eq!(said, Some(files::Absent { under, name }.into()));
        let said = within(answer.next()).await.ok();
        assert_eq!(said, Some(ask::Received::Done));
    }
}
