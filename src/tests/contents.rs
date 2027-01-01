// SPDX-License-Identifier: BUSL-1.1
//! The contents of one file, which come from an application.

use std::collections::VecDeque;

use contracts_behaviors::testing::within;
use contracts_portal::memory::Memory;

use super::joined;
use crate::{Address, Contents, Giver, Name, NotGot, NotRead, Offer, Piece, Source, Taker, Want};

/// Bytes that come once, in their order, as of a download: so many, and then why no more do.
struct Coming {
    left: VecDeque<u8>,
    at: u64,
    then: Option<&'static str>,
}

impl Contents for Coming {
    fn read_at(&mut self, into: &mut [u8], at: u64) -> Result<usize, NotRead> {
        if at != self.at {
            return Err(NotRead::Ended("it has gone by".to_owned()));
        }
        // No more at once than some network gives.
        let read = into.len().min(1000).min(self.left.len());
        for (into, byte) in into.iter_mut().zip(self.left.drain(..read)) {
            *into = byte;
        }
        self.at += read as u64;
        match self.then {
            Some(why) if read == 0 => Err(NotRead::Ended(why.to_owned())),
            _ => Ok(read),
        }
    }
}

fn bytes(length: usize) -> Vec<u8> {
    (0..length).map(|n| (n % 251) as u8).collect()
}

fn coming(length: usize, then: Option<&'static str>) -> Coming {
    Coming {
        left: bytes(length).into(),
        at: 0,
        then,
    }
}

/// What a taker gets of an offer: the length that it is told, what comes, the gaps, and how it ends.
async fn got(
    taker: &Taker<Memory>,
    offer: &Offer,
    want: Want,
) -> Result<(Option<u64>, Vec<u8>, u64, Result<bool, NotGot>), NotGot> {
    let getting = taker.get(offer.description(), &Address::offer(), want, 1 << 30);
    let mut getting = within(getting).await?;
    let (length, mut came, mut gaps) = (getting.length(), Vec::new(), 0);
    let mut pieces = 0;
    let ended = loop {
        pieces += 1;
        assert!(pieces < 1000, "it comes without end");
        match within(getting.next()).await {
            Ok(Some(Piece::Data(data))) => came.extend(data),
            Ok(Some(Piece::Gap(gap))) => gaps += gap,
            Ok(None) => break Ok(getting.was_changed()),
            Err(why) => break Err(why),
        }
    };
    Ok((length, came, gaps, ended))
}

#[tokio::test]
async fn what_comes_once_is_got_whole_whatever_its_length_and_whether_that_is_known() {
    let giver = Giver::new();
    let (taker, _running, _session) = joined(giver.bindings()).await;
    for length in [0, 1, 8192, 65_536, 65_537, 300_000] {
        for said in [Some(length as u64), None] {
            let offer = giver.offer(&Source::contents(coming(length, None), said), "tool");
            let (told, came, gaps, ended) = got(&taker, &offer, Want::Whole).await.expect("got");
            assert!(came == bytes(length), "{length} {said:?}: {}", came.len());
            assert_eq!((gaps, ended), (0, Ok(false)), "{length} {said:?}");
            // A short one's is known though no one said it, as all of it is there before any is sent.
            let short = length < 65_536;
            let known = said
                .filter(|length| *length > 0)
                .or(short.then_some(length as u64));
            assert_eq!(told, known, "{length} {said:?}");
        }
    }
}

/// A download that broke off isn't a disk that can't be read in one place: nothing is made up for what didn't come.
#[tokio::test]
async fn what_breaks_off_ends_the_get_with_what_came_before_and_no_gap() {
    let giver = Giver::new();
    let (taker, _running, _session) = joined(giver.bindings()).await;
    let why = "the connection broke";
    for length in [0, 1000, 65_536, 100_000] {
        for said in [Some(1 << 20), None] {
            let offer = giver.offer(&Source::contents(coming(length, Some(why)), said), "tool");
            let (_, came, gaps, ended) = got(&taker, &offer, Want::Whole).await.expect("begun");
            assert!(came == bytes(length), "{length}: {}", came.len());
            assert_eq!((gaps, ended), (0, Err(NotGot::Unreadable(why.to_owned()))));
        }
    }
    // One that ends before the length that was said broke off too.
    let offer = giver.offer(
        &Source::contents(coming(70_000, None), Some(70_001)),
        "tool",
    );
    let (_, came, _, ended) = got(&taker, &offer, Want::Whole).await.expect("begun");
    assert_eq!(came.len(), 70_000);
    assert!(matches!(ended, Err(NotGot::Unreadable(_))), "{ended:?}");
}

/// The bytes of a disk, one sector of which is bad.
struct Disk(Vec<u8>);

impl Contents for Disk {
    fn read_at(&mut self, into: &mut [u8], at: u64) -> Result<usize, NotRead> {
        let at = usize::try_from(at).expect("small");
        let end = self.0.len().min(at + into.len());
        if at < 86_016 && end > 81_920 {
            return Err(NotRead::Here("a bad sector".to_owned()));
        }
        into[..end - at].copy_from_slice(&self.0[at..end]);
        Ok(end - at)
    }
}

#[tokio::test]
async fn what_can_be_read_anywhere_has_gaps_and_is_gone_on_with() {
    let giver = Giver::new();
    let (taker, _running, _session) = joined(giver.bindings()).await;
    let offer = giver.offer(
        &Source::contents(Disk(bytes(200_000)), Some(200_000)),
        "disk",
    );
    let (_, came, gaps, ended) = got(&taker, &offer, Want::Whole).await.expect("got");
    assert_eq!((came.len(), gaps, ended), (200_000 - 4096, 4096, Ok(false)));
    let getting = taker.get(offer.description(), &Address::offer(), Want::Whole, 1 << 30);
    let etag = within(getting).await.expect("asked").etag().clone();
    let rest = Want::Rest {
        etag,
        from: 150_000,
    };
    let (_, came, ..) = got(&taker, &offer, rest.clone()).await.expect("got");
    assert!(came == bytes(200_000)[150_000..]);
    // Another offer's contents are others, whatever they are.
    let another = giver.offer(
        &Source::contents(Disk(bytes(200_000)), Some(200_000)),
        "disk",
    );
    assert_eq!(got(&taker, &another, rest).await, Err(NotGot::Changed));
}

#[tokio::test]
async fn nothing_is_in_the_contents_of_one_file_and_it_is_let_go_of_with_its_offer() {
    let giver = Giver::new();
    let (taker, _running, _session) = joined(giver.bindings()).await;
    let offer = giver.offer(&Source::contents(coming(10, None), None), "tool");
    assert_eq!(offer.description().name(), "tool");
    let below = Address::offer().join(&Name::new("a").expect("a name"));
    let got = taker
        .get(offer.description(), &below, Want::Whole, 100)
        .await;
    assert_eq!(got.err(), Some(NotGot::Absent));
    let listing = taker.list(offer.description(), &Address::offer()).await;
    let listed = within(listing.expect("asked").whole(10)).await;
    assert_eq!(listed, Err(crate::NotListed::NotAFolder));
    let description = offer.description().clone();
    drop(offer);
    let got = taker
        .get(&description, &Address::offer(), Want::Whole, 100)
        .await;
    assert_eq!(got.err(), Some(NotGot::Unoffered));
}
