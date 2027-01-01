// SPDX-License-Identifier: BUSL-1.1
//! Getting a file, from disks that fail and givers that misbehave.

#![allow(
    clippy::single_range_in_vec_init,
    reason = "where a disk is bad is a list of ranges"
)]

use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use contracts_behaviors::testing::{idle, lose, within};
use contracts_portal::memory::Memory;

use super::{joined, joined_with, says};
use crate::files::{self, Data, File, Gap, Opened, ask};
use crate::taker::{Etag, What, time};
use crate::tree::{Entries, NotOpened, NotRead, OpenFile, Tree};
use crate::{
    Address, Description, Getting, Giver, Name, NotGot, Offer, Piece, Source, Taker, Want,
};

/// A file as a test sets it up, on a disk that can fail.
#[derive(Clone)]
pub(super) struct Disk {
    pub data: Vec<u8>,
    /// What the system says of its length, where that is wrong.
    pub says: Option<u64>,
    /// Where it can't be read.
    pub bad: Vec<Range<u64>>,
    /// The time it says that it was changed.
    pub time: i64,
    pub there: bool,
    /// Whether it can't be told if it is there.
    pub unsure: bool,
    /// Another program moves it as it is read past here.
    pub there_until: Option<u64>,
    /// How many reads have failed.
    pub failed: usize,
    /// How many bytes a read gives at most.
    pub most: usize,
}

/// A folder with the file `a` in it, and the folder `b`.
pub(super) struct Made {
    pub disk: Arc<Mutex<Disk>>,
    /// How far into it anything was read.
    pub read: Arc<AtomicU64>,
    /// How many times this file was used since it was opened.
    used: AtomicU64,
}

impl Made {
    /// Ends a test in which a file has no end, or comes a byte at a time, long before it would end by itself.
    fn use_it(&self) {
        let used = self.used.fetch_add(1, Ordering::SeqCst);
        assert!(used < 10_000, "a file is read without end");
    }
}

pub(super) fn disk(data: Vec<u8>) -> Disk {
    Disk {
        data,
        says: None,
        bad: Vec::new(),
        time: 1_000_000_000,
        there: true,
        unsure: false,
        there_until: None,
        failed: 0,
        most: usize::MAX,
    }
}

pub(super) fn bytes(length: u64) -> Vec<u8> {
    let some: Vec<_> = (1..=251).collect();
    let mut all = some.repeat(usize::try_from(length).unwrap() / some.len() + 1);
    all.truncate(usize::try_from(length).unwrap());
    all
}

impl Tree for Made {
    fn look(&self, address: &Address) -> (bool, What) {
        let what = match self.read(address) {
            Ok(file) => file.state().map_or_else(What::Unreadable, What::File),
            Err(NotOpened::Absent) if *address == at("b") => What::Folder,
            Err(NotOpened::Absent) => What::Astray,
            Err(NotOpened::Unreadable(why)) => What::Unreadable(why),
        };
        (false, what)
    }

    fn list(&self, _: &Address) -> Result<Box<dyn Entries>, NotOpened> {
        Err(NotOpened::Absent)
    }

    fn read(&self, address: &Address) -> Result<Box<dyn OpenFile>, NotOpened> {
        let at = |name: &str| Address::offer().join(&Name::new(name).unwrap());
        if *address == at("a") {
            Ok(Box::new(Made {
                disk: self.disk.clone(),
                read: self.read.clone(),
                used: AtomicU64::new(0),
            }))
        } else if *address == at("bad") {
            Err(NotOpened::Unreadable("a bad\u{1b}sector".into()))
        } else {
            Err(NotOpened::Absent)
        }
    }
}

impl OpenFile for Made {
    fn state(&self) -> Result<crate::File, String> {
        let disk = self.disk.lock().unwrap();
        let length = disk.says.unwrap_or(disk.data.len() as u64);
        let etag = [length, disk.time.cast_unsigned()].map(u64::to_le_bytes);
        Ok(crate::File {
            length,
            changed: time(disk.time),
            etag: Etag(etag.concat()),
        })
    }

    fn read_at(&mut self, into: &mut [u8], at: u64) -> Result<usize, NotRead> {
        self.use_it();
        let mut disk = self.disk.lock().unwrap();
        let end = (disk.data.len() as u64).min(at.saturating_add(into.len() as u64));
        // A failing disk can fail to say that there is no more.
        if into.is_empty() || disk.bad.iter().any(|bad| at < bad.end && end > bad.start) {
            disk.failed += 1;
            return Err(NotRead::Here("a bad\u{1b}sector".to_owned()));
        }
        let Ok(at) = usize::try_from(at) else {
            return Ok(0);
        };
        let Some(left) = disk.data.get(at..) else {
            return Ok(0);
        };
        let read = left.len().min(into.len()).min(disk.most);
        into[..read].copy_from_slice(&left[..read]);
        self.read.fetch_max((at + read) as u64, Ordering::SeqCst);
        let there = disk
            .there_until
            .is_none_or(|until| (at + read) as u64 <= until);
        drop(disk);
        self.disk.lock().unwrap().there &= there;
        Ok(read)
    }

    fn still_there(&self) -> Result<bool, String> {
        self.use_it();
        let disk = self.disk.lock().unwrap();
        match disk.unsure {
            true => Err("too many open files".to_owned()),
            false => Ok(disk.there),
        }
    }
}

pub(super) struct Setting {
    pub giver: Giver,
    pub taker: Taker<Memory>,
    pub offer: Option<Offer>,
    pub description: Description,
    pub disk: Arc<Mutex<Disk>>,
    pub read: Arc<AtomicU64>,
    _running: files::giver::Running<Memory>,
    session: Memory,
}

pub(super) async fn setting(disk: Disk) -> Setting {
    let giver = Giver::new();
    let (taker, _running, session) = joined(giver.bindings()).await;
    let (disk, read) = (Arc::new(Mutex::new(disk)), Arc::new(AtomicU64::new(0)));
    let made = Made {
        disk: disk.clone(),
        read: read.clone(),
        used: AtomicU64::new(0),
    };
    let offer = giver.offer(&Source(Arc::new(made)), "disk");
    Setting {
        description: offer.description().clone(),
        offer: Some(offer),
        giver,
        taker,
        disk,
        read,
        _running,
        session,
    }
}

pub(super) fn at(name: &str) -> Address {
    Address::offer().join(&Name::new(name).unwrap())
}

impl Setting {
    pub async fn get(&self, want: Want, most: u64) -> Result<Getting<Memory>, NotGot> {
        within(self.taker.get(&self.description, &at("a"), want, most)).await
    }
}

/// What comes, with zeros for gaps, and where those are; and how it ends.
async fn all(getting: &mut Getting<Memory>) -> (Vec<u8>, Vec<Range<u64>>, Result<(), NotGot>) {
    let (mut all, mut gaps) = (Vec::new(), Vec::<Range<u64>>::new());
    for _ in 0..10_000 {
        let from = getting.at();
        match within(getting.next()).await {
            Ok(Some(Piece::Data(data))) => {
                assert!(!data.is_empty() && data.len() <= 65536);
                all.extend(data);
            }
            Ok(Some(Piece::Gap(length))) => {
                all.resize(all.len() + usize::try_from(length).unwrap(), 0);
                match gaps.last_mut() {
                    Some(gap) if gap.end == from => gap.end += length,
                    _ => gaps.push(from..from + length),
                }
            }
            Ok(None) => return (all, gaps, Ok(())),
            Err(why) => return (all, gaps, Err(why)),
        }
    }
    panic!("it comes in pieces without end");
}

const NO_LIMIT: u64 = u64::MAX;

#[tokio::test(start_paused = true)]
async fn a_file_of_any_length_comes_as_it_is() {
    for length in [0, 1, 4096, 65535, 65536, 65537, 1_000_000] {
        for most in [1000, usize::MAX] {
            let mut it = disk(bytes(length));
            it.most = most;
            let it = setting(it).await;
            let mut getting = it.get(Want::Whole, length).await.expect("got");
            assert_eq!(getting.length(), Some(length));
            let since = getting
                .changed()
                .unwrap()
                .duration_since(std::time::UNIX_EPOCH);
            assert_eq!(since.unwrap().as_secs(), 1);
            let came = all(&mut getting).await;
            assert_eq!(came, (bytes(length), vec![], Ok(())), "{length}");
            assert!(!getting.was_changed());
            assert_eq!(getting.at(), length);
            assert_eq!(within(getting.next()).await, Ok(None), "it stays ended");
        }
    }
}

#[tokio::test(start_paused = true)]
async fn what_cant_be_read_is_a_gap_and_the_rest_comes() {
    let length = 300_001;
    for (bad, gaps) in [
        // From within one block to within the next: both are lost.
        (vec![70_000..74_000], vec![69_632..77_824]),
        (vec![0..1], vec![0..4096]),
        (vec![4096..8192], vec![4096..8192]),
        // To the end, which isn't a block's.
        (vec![299_999..300_001], vec![299_008..300_001]),
        // More than one piece, and two apart.
        (
            vec![65_536..200_704, 250_000..250_001],
            vec![65_536..200_704, 249_856..253_952],
        ),
    ] {
        let mut it = disk(bytes(length));
        it.bad.clone_from(&bad);
        let it = setting(it).await;
        let mut getting = it.get(Want::Whole, length).await.expect("got");
        let mut whole = bytes(length);
        for gap in &gaps {
            let gap = usize::try_from(gap.start).unwrap()..usize::try_from(gap.end).unwrap();
            whole[gap].fill(0);
        }
        let (came, found, ended) = all(&mut getting).await;
        assert_eq!((found, ended), (gaps, Ok(())), "{bad:?}");
        assert!(came == whole, "{bad:?}");
        assert!(!getting.was_changed());
    }
}

#[tokio::test(start_paused = true)]
async fn what_can_be_read_before_a_bad_block_comes_from_the_middle_of_a_block_on() {
    let mut it = disk(bytes(20_000));
    it.bad = vec![4096..8192];
    let it = setting(it).await;
    let whole = it.get(Want::Whole, NO_LIMIT).await.expect("got");
    let rest = Want::Rest {
        etag: whole.etag().clone(),
        from: 100,
    };
    let mut getting = it.get(rest, NO_LIMIT).await.expect("got");
    let (came, gaps, ended) = all(&mut getting).await;
    assert_eq!((gaps, ended), (vec![4096..8192], Ok(())));
    assert!(came[..3996] == bytes(20_000)[100..4096]);
}

#[tokio::test(start_paused = true)]
async fn a_disk_that_is_slow_to_fail_is_asked_little_more_than_once_for_each_block() {
    let mut it = disk(bytes(1 << 20));
    it.bad = vec![65_536..65_536 * 5];
    let it = setting(it).await;
    let mut getting = it.get(Want::Whole, NO_LIMIT).await.expect("got");
    let (_, gaps, ended) = all(&mut getting).await;
    assert_eq!((gaps, ended), (vec![65_536..65_536 * 5], Ok(())));
    // Each of the 64 blocks, and for each of the four pieces that they are in, the piece as a whole.
    assert_eq!(it.disk.lock().unwrap().failed, 64 + 4);
}

#[tokio::test(start_paused = true)]
async fn a_disk_that_stops_answering_ends_the_file_after_what_came_before() {
    const STOPPED: u64 = 16 << 20;
    // Not in a row, so it goes on past more than that in all.
    let mut it = disk(bytes(40 << 20));
    it.bad = vec![0..STOPPED - 4096, STOPPED..STOPPED + (8 << 20)];
    let it = setting(it).await;
    let mut getting = it.get(Want::Whole, NO_LIMIT).await.expect("got");
    let (came, _, ended) = all(&mut getting).await;
    assert_eq!((came.len(), ended), (40 << 20, Ok(())));

    let mut bad = disk(bytes(40 << 20));
    bad.bad = std::iter::once(100_000..NO_LIMIT).collect();
    let it = setting(bad).await;
    let mut getting = it.get(Want::Whole, NO_LIMIT).await.expect("got");
    let (came, gaps, ended) = all(&mut getting).await;
    let why = NotGot::Unreadable("a bad\u{fffd}sector".to_owned());
    assert_eq!(ended, Err(why.clone()));
    assert_eq!(came[..98_304], bytes(98_304));
    assert_eq!(gaps, [98_304..came.len() as u64]);
    let passed = came.len() as u64 - 98_304;
    assert!((STOPPED..STOPPED + 65_536).contains(&passed), "{passed}");
    assert_eq!(within(getting.next()).await, Err(why), "it stays ended");
}

#[tokio::test(start_paused = true)]
async fn a_file_whose_length_is_said_wrong_comes_to_its_end() {
    // As in `/proc`, and as in `/sys`; and one that is as long as it says, by chance or not.
    for (says, length, sized) in [
        (0, 10, true),
        (4096, 10, true),
        (0, 65_535, true),
        (0, 65_536, false),
        (0, 200_000, false),
        (0, 0, true),
        (4096, 200_000, false),
        (4096, 65_536, false),
        (4096, 5000, true),
    ] {
        let mut it = disk(bytes(length));
        it.says = Some(says);
        let it = setting(it).await;
        let mut getting = it.get(Want::Whole, 200_000).await.expect("got");
        assert_eq!(getting.length(), sized.then_some(length), "{says} {length}");
        assert_eq!(all(&mut getting).await, (bytes(length), vec![], Ok(())));
        assert!(!getting.was_changed(), "{says} {length}");
    }
}

#[tokio::test(start_paused = true)]
async fn no_more_comes_than_was_asked_for() {
    let it = setting(disk(bytes(1000))).await;
    assert!(it.get(Want::Whole, 1000).await.is_ok());
    let not = it.get(Want::Whole, 999).await.err();
    assert_eq!(not, Some(NotGot::TooLong));
    let mut endless = disk(bytes(200_000));
    endless.says = Some(0);
    let it = setting(endless).await;
    let mut getting = it.get(Want::Whole, 150_000).await.expect("got");
    let (came, _, ended) = all(&mut getting).await;
    assert_eq!((came.len(), ended), (150_000, Err(NotGot::TooLong)));
}

#[tokio::test(start_paused = true)]
async fn a_file_that_changes_as_it_is_read_says_so() {
    let change = |change: fn(&mut Disk)| async move {
        let it = setting(disk(bytes(20_000_000))).await;
        let mut getting = it.get(Want::Whole, NO_LIMIT).await.expect("got");
        within(getting.next()).await.expect("got").expect("a piece");
        change(&mut it.disk.lock().unwrap());
        let (came, _, ended) = all(&mut getting).await;
        (came.len() + 8192, ended, getting.was_changed())
    };
    let written = change(|it| it.time += 1).await;
    assert_eq!(written, (20_000_000, Ok(()), true));
    // No more of it comes than it had.
    let grown = change(|it| it.data.extend([7; 1000])).await;
    assert_eq!(grown, (20_000_000, Ok(()), true));
    let shorter = change(|it| it.data.truncate(15_000_000)).await;
    assert_eq!(shorter, (15_000_000, Ok(()), true));
    let (came, ended, _) = change(|it| it.there = false).await;
    assert_eq!(ended, Err(NotGot::Absent));
    assert!(came < 10_000_000, "{came} came");
    // What can't be told isn't said to be gone.
    let (_, ended, _) = change(|it| it.unsure = true).await;
    let why = NotGot::Unreadable("too many open files".to_owned());
    assert_eq!(ended, Err(why));
}

#[tokio::test(start_paused = true)]
async fn what_is_read_of_a_file_as_it_is_moved_isnt_given() {
    let mut it = disk(bytes(200_000));
    it.there_until = Some(131_072);
    let it = setting(it).await;
    let mut getting = it.get(Want::Whole, NO_LIMIT).await.expect("got");
    let (came, _, ended) = all(&mut getting).await;
    assert_eq!((came.len(), ended), (131_072, Err(NotGot::Absent)));
}

#[tokio::test(start_paused = true)]
async fn the_rest_or_only_what_is_new_can_be_asked_for() {
    let it = setting(disk(bytes(100_000))).await;
    let getting = it.get(Want::Whole, NO_LIMIT).await.expect("got");
    let etag = getting.etag().clone();
    let same = it.get(Want::Unless(etag.clone()), NO_LIMIT).await.err();
    assert_eq!(same, Some(NotGot::Same));
    let rest = |from| Want::Rest {
        etag: etag.clone(),
        from,
    };
    for from in [0, 1, 70_000, 99_999, 100_000] {
        let mut getting = it.get(rest(from), NO_LIMIT).await.expect("got");
        assert_eq!((getting.at(), getting.length()), (from, Some(100_000)));
        let from = usize::try_from(from).unwrap();
        let came = all(&mut getting).await;
        assert_eq!(came, (bytes(100_000)[from..].to_vec(), vec![], Ok(())));
        assert!(!getting.was_changed());
    }
    for past in [100_001, u64::MAX] {
        let past = it.get(rest(past), NO_LIMIT).await.err();
        assert_eq!(past, Some(NotGot::Changed));
    }
    it.disk.lock().unwrap().time += 1;
    let changed = it.get(rest(10), NO_LIMIT).await.err();
    assert_eq!(changed, Some(NotGot::Changed));
    let new = it.get(Want::Unless(etag), NO_LIMIT).await.expect("got");
    assert_eq!(new.length(), Some(100_000));

    // One of the kernel's own says that it is empty, whatever is in it, and that it hasn't changed.
    for (length, unless) in [(100_000, None), (10, None), (0, Some(NotGot::Same))] {
        let mut own = disk(bytes(length));
        own.says = Some(0);
        let it = setting(own).await;
        let whole = it.get(Want::Whole, NO_LIMIT).await.expect("got");
        let etag = whole.etag().clone();
        let again = it.get(Want::Unless(etag.clone()), NO_LIMIT).await;
        assert_eq!(again.err(), unless, "{length}");
        let from = length / 2;
        let rest = it.get(Want::Rest { etag, from }, NO_LIMIT).await;
        let changed = (length > 0).then_some(NotGot::Changed);
        assert_eq!(rest.err(), changed, "{length}");
    }
}

#[tokio::test(start_paused = true)]
async fn what_is_no_file_isnt_got_and_says_why() {
    let mut it = setting(disk(bytes(10))).await;
    let bad = NotGot::Unreadable("a bad\u{fffd}sector".to_owned());
    for (name, why) in [("b", NotGot::NotAFile), ("c", NotGot::Absent), ("bad", bad)] {
        let got = it.taker.get(&it.description, &at(name), Want::Whole, 10);
        assert_eq!(within(got).await.err(), Some(why));
    }
    it.offer = None;
    let gone = it.get(Want::Whole, 10).await.err();
    assert_eq!(gone, Some(NotGot::Unoffered));
    lose(&it.session);
    idle().await;
    let lost = it.get(Want::Whole, 10).await.err();
    assert_eq!(lost, Some(NotGot::Lost));
}

#[tokio::test(start_paused = true)]
async fn a_file_is_read_no_faster_than_it_is_taken_and_ends_with_its_offer_or_the_session() {
    let mut it = setting(disk(bytes(20 << 20))).await;
    let mut getting = it.get(Want::Whole, NO_LIMIT).await.expect("got");
    within(getting.next()).await.expect("got");
    idle().await;
    let ahead = it.read.load(Ordering::SeqCst);
    assert!(ahead <= 9 << 20, "{ahead} were read for one that was taken");
    drop(getting);
    idle().await;
    assert_eq!(it.read.load(Ordering::SeqCst), ahead);

    let mut getting = it.get(Want::Whole, NO_LIMIT).await.expect("got");
    within(getting.next()).await.expect("got");
    it.offer = None;
    assert_eq!(all(&mut getting).await.2, Err(NotGot::Unoffered));

    let again = it.giver.offer(
        &Source(Arc::new(Made {
            disk: it.disk.clone(),
            read: it.read.clone(),
            used: AtomicU64::new(0),
        })),
        "again",
    );
    it.description = again.description().clone();
    let mut getting = it.get(Want::Whole, NO_LIMIT).await.expect("got");
    within(getting.next()).await.expect("got");
    lose(&it.session);
    assert_eq!(all(&mut getting).await.2, Err(NotGot::Lost));
}

type Answering = fn() -> ask::Answering;

fn file(entry: u64, length: u64) -> ask::Answering {
    File {
        entry,
        under: 0,
        name: Vec::new(),
        link: false,
        length,
        changed: 0,
        etag: Vec::new(),
    }
    .into()
}

fn opened(file: u64, length: Option<u64>, from: u64) -> ask::Answering {
    Opened {
        file,
        sized: length.is_some(),
        length: length.unwrap_or(0),
        changed: 0,
        etag: Vec::new(),
        from,
    }
    .into()
}

/// A file with three bytes, in one message.
fn all_of(file: u64, altered: bool) -> ask::Answering {
    files::Brief {
        file,
        changed: 0,
        etag: Vec::new(),
        altered,
        data: b"abc".to_vec(),
    }
    .into()
}

#[tokio::test(start_paused = true)]
async fn a_file_that_comes_in_one_message_is_as_any_other() {
    let offer = Description::new([0; 16], "");
    let answers: [Answering; 2] = [|| all_of(1, false), || all_of(1, true)];
    for (altered, answer) in [false, true].into_iter().zip(answers) {
        let giver = says(vec![|| file(1, 20), answer], vec![]);
        let (taker, _running, _session) = joined_with(giver).await;
        let get = |most| within(taker.get(&offer, &at("a"), Want::Whole, most));
        let mut getting = get(3).await.expect("got");
        // How it is now, and not how it was listed.
        assert_eq!((getting.length(), getting.at()), (Some(3), 0));
        assert!(!getting.was_changed());
        let piece = within(getting.next()).await;
        assert_eq!(piece, Ok(Some(Piece::Data(b"abc".to_vec()))));
        assert_eq!(getting.at(), 3);
        for _ in 0..2 {
            assert_eq!(within(getting.next()).await, Ok(None));
        }
        assert_eq!(getting.was_changed(), altered);
        assert_eq!(get(2).await.err(), Some(NotGot::TooLong));
    }
}

#[tokio::test(start_paused = true)]
async fn a_giver_that_sends_what_it_didnt_say_is_believed_no_further() {
    let data = || Data { data: vec![1; 10] }.into();
    let no_data = || Data { data: vec![] }.into();
    let gap = || Gap { length: 10 }.into();
    let no_gap = || Gap { length: 0 }.into();
    let endless = || Gap { length: u64::MAX }.into();
    type Said = fn() -> ask::Reading;
    type Case = (Answering, Vec<Said>, u64, Result<bool, NotGot>);
    let unsized_: Answering = || opened(1, None, 0);
    let cases: [Case; 9] = [
        (|| opened(1, Some(20), 0), vec![data, gap], 20, Ok(false)),
        (unsized_, vec![data, gap], 20, Ok(false)),
        // Less than it said is another file than it said.
        (|| opened(1, Some(30), 0), vec![data, gap], 20, Ok(true)),
        (
            || opened(1, Some(15), 0),
            vec![data, data],
            10,
            Err(NotGot::Fault),
        ),
        (
            || opened(1, Some(15), 0),
            vec![data, gap],
            10,
            Err(NotGot::Fault),
        ),
        (unsized_, vec![data, no_data], 10, Err(NotGot::Fault)),
        (unsized_, vec![data, no_gap], 10, Err(NotGot::Fault)),
        (unsized_, vec![data, endless], 10, Err(NotGot::Fault)),
        (unsized_, vec![data; 200], 1000, Err(NotGot::TooLong)),
    ];
    for (opened, said, comes, ends) in cases {
        let giver = says(vec![|| file(1, 20), opened], said);
        let (taker, _running, _session) = joined_with(giver).await;
        let offer = Description::new([0; 16], "");
        let most = if comes == 1000 { 1000 } else { NO_LIMIT };
        let getting = taker.get(&offer, &at("a"), Want::Whole, most);
        let mut getting = within(getting).await.expect("got");
        let ended = loop {
            match within(getting.next()).await {
                Ok(Some(_)) => {}
                Ok(None) => break Ok(getting.was_changed()),
                Err(why) => break Err(why),
            }
        };
        assert_eq!((getting.at(), ended), (comes, ends));
    }
}

#[tokio::test(start_paused = true)]
async fn a_giver_that_answers_something_else_is_not_believed() {
    let whole = Want::Whole;
    let etag = |bytes: &[u8]| crate::Etag(bytes.to_vec());
    let rest = |of: &[u8], from| Want::Rest {
        etag: etag(of),
        from,
    };
    let (one, had): (Answering, Answering) = (|| file(1, 20), || files::Had { file: 1 }.into());
    let from_5: Answering = || opened(1, Some(20), 5);
    let same: Answering = || files::Same { file: 1, first: 1 }.into();
    let done: Answering = || ask::Answering::Done;
    let another: Answering = || opened(2, Some(20), 0);
    let had_another: Answering = || files::Had { file: 2 }.into();
    let brief: Answering = || all_of(1, false);
    let brief_another: Answering = || all_of(2, false);
    let cases: [(Vec<Answering>, Want, Result<u64, NotGot>); 21] = [
        (vec![one, from_5], rest(b"", 5), Ok(5)),
        (vec![one, from_5], rest(b"", 6), Err(NotGot::Fault)),
        (vec![one, from_5], rest(b"x", 5), Err(NotGot::Changed)),
        (vec![one, from_5], whole.clone(), Err(NotGot::Fault)),
        (
            vec![one, || opened(1, Some(20), 0)],
            rest(b"", 5),
            Err(NotGot::Changed),
        ),
        (
            vec![one, from_5],
            Want::Unless(etag(b"x")),
            Err(NotGot::Fault),
        ),
        (vec![one, had], whole.clone(), Err(NotGot::Fault)),
        (vec![one, had], rest(b"", 20), Ok(20)),
        (vec![one, had], rest(b"x", 20), Err(NotGot::Changed)),
        (vec![one, had_another], rest(b"", 20), Err(NotGot::Fault)),
        (
            vec![one, had_another],
            Want::Unless(etag(b"")),
            Err(NotGot::Fault),
        ),
        (vec![one, another], whole.clone(), Err(NotGot::Fault)),
        (vec![one, same], whole.clone(), Err(NotGot::Fault)),
        (vec![one, brief], whole.clone(), Ok(0)),
        (vec![one, brief], Want::Unless(etag(b"x")), Ok(0)),
        (vec![one, brief], rest(b"", 0), Ok(0)),
        (vec![one, brief], rest(b"", 1), Err(NotGot::Changed)),
        (vec![one, brief], rest(b"x", 0), Err(NotGot::Changed)),
        (vec![one, brief], rest(b"x", 1), Err(NotGot::Changed)),
        (vec![one, brief_another], whole.clone(), Err(NotGot::Fault)),
        (vec![done], whole, Err(NotGot::Fault)),
    ];
    for (n, (answers, want, ends)) in cases.into_iter().enumerate() {
        let (taker, _running, _session) = joined_with(says(answers, vec![])).await;
        let offer = Description::new([0; 16], "");
        let got = within(taker.get(&offer, &at("a"), want, 100)).await;
        assert_eq!(got.map(|got| got.at()), ends, "{n}");
    }
}
