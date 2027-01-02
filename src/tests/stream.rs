// SPDX-License-Identifier: BUSL-1.1
//! A stream, which comes once.

use std::collections::VecDeque;
use std::io::{Error, ErrorKind, Read, Result as Io};
use std::sync::Arc;
use std::time::Duration;

use contracts_behaviors::testing::within;
use contracts_portal::memory::Memory;

use super::joined;
use crate::{
    Address, Giver, Name, NotGot, NotListed, NotSaved, Offer, Piece, Saving, Source, Taker, Want,
};

/// A download: what comes of it, and then how it goes on, each once. After that it says that it has ended, as a broken connection can.
struct Download {
    left: VecDeque<u8>,
    then: Option<Error>,
    _held: Option<Arc<()>>,
}

impl Read for Download {
    fn read(&mut self, into: &mut [u8]) -> Io<usize> {
        if self.left.is_empty() {
            return self.then.take().map_or(Ok(0), Err);
        }
        // No more at once than some network gives.
        let most = into.len().min(5000);
        self.left.read(&mut into[..most])
    }
}

fn bytes(length: usize) -> Vec<u8> {
    (0..length).map(|n| (n % 251) as u8).collect()
}

fn download(length: usize, then: Option<&str>) -> Download {
    Download {
        left: bytes(length).into(),
        then: then.map(Error::other),
        _held: None,
    }
}

/// What a taker gets of an offer: the length that it is told, what comes, and how it ends. None of it is a gap.
async fn got(
    taker: &Taker<Memory>,
    offer: &Offer,
) -> Result<(Option<u64>, Vec<u8>, Result<bool, NotGot>), NotGot> {
    let getting = taker.get(offer.description(), &Address::offer(), Want::Whole, 1 << 30);
    let mut getting = within(getting).await?;
    let (length, mut came, mut pieces) = (getting.length(), Vec::new(), 0);
    let ended = loop {
        pieces += 1;
        assert!(pieces < 1000, "it comes without end");
        match within(getting.next()).await {
            Ok(Some(Piece::Data(data))) => came.extend(data),
            Ok(Some(Piece::Gap(gap))) => panic!("a gap of {gap}"),
            Ok(None) => break Ok(getting.was_changed()),
            Err(why) => break Err(why),
        }
    };
    Ok((length, came, ended))
}

/// Long enough to save what these tests do, and short enough to find one that never ends.
const SOON: Duration = Duration::from_secs(20);

/// Around what is read before the first answer, and around what one message takes.
const LENGTHS: [usize; 9] = [0, 1, 5000, 8192, 50_000, 65_535, 65_536, 65_537, 300_000];

#[tokio::test]
async fn a_stream_is_got_whole_whether_its_length_is_known_or_not() {
    let giver = Giver::new();
    let (taker, _running, _session) = joined(giver.bindings()).await;
    for length in LENGTHS {
        for said in [Some(length as u64), None] {
            let offer = giver.offer(&Source::stream(download(length, None), said), "tool");
            let (told, came, ended) = got(&taker, &offer).await.expect("got");
            assert!(
                came == bytes(length),
                "{length} {said:?}: {} came",
                came.len()
            );
            assert_eq!(ended, Ok(false), "{length} {said:?}");
            if length >= 65_536 {
                assert_eq!(told, said);
            } else {
                // All of it is there before any is sent.
                assert_eq!(told, Some(length as u64));
            }
        }
    }
}

#[tokio::test]
async fn a_stream_that_breaks_off_is_never_whole_wherever_it_does() {
    let giver = Giver::new();
    let (taker, _running, _session) = joined(giver.bindings()).await;
    let why = "the connection broke";
    for length in LENGTHS {
        for said in [Some(1 << 20), None] {
            let source = Source::stream(download(length, Some(why)), said);
            let offer = giver.offer(&source, "tool");
            let (_, came, ended) = got(&taker, &offer).await.expect("begun");
            assert!(
                came == bytes(length),
                "{length} {said:?}: {} came",
                came.len()
            );
            assert_eq!(ended, Err(NotGot::Unreadable(why.to_owned())), "{length}");
        }
    }
}

#[tokio::test]
async fn a_stream_of_another_length_than_was_said_is_never_whole() {
    let giver = Giver::new();
    let (taker, _running, _session) = joined(giver.bindings()).await;
    for length in LENGTHS {
        for (said, why) in [
            (length as u64 + 1, "it ended before its length"),
            (
                (length as u64).saturating_sub(1),
                "it goes on past its length",
            ),
            (length as u64 / 2, "it goes on past its length"),
        ] {
            if said == length as u64 {
                continue;
            }
            let offer = giver.offer(&Source::stream(download(length, None), Some(said)), "tool");
            let (_, came, ended) = got(&taker, &offer).await.expect("begun");
            assert_eq!(
                ended,
                Err(NotGot::Unreadable(why.to_owned())),
                "{length} said to be {said}"
            );
            assert!(came.len() as u64 <= said, "{length} said to be {said}");
        }
    }
}

/// What checks its bytes, as what unpacks an archive does, says that they were bad only once all of them have come.
#[tokio::test]
async fn a_stream_that_fails_after_its_last_byte_is_never_whole() {
    let giver = Giver::new();
    let (taker, _running, _session) = joined(giver.bindings()).await;
    for length in LENGTHS {
        let source = Source::stream(download(length, Some("bad checksum")), Some(length as u64));
        let offer = giver.offer(&source, "tool");
        let (_, came, ended) = got(&taker, &offer).await.expect("begun");
        assert!(came.len() <= length);
        let why = "bad checksum".to_owned();
        assert_eq!(ended, Err(NotGot::Unreadable(why)), "{length}");
    }
}

/// An application lets a connection end badly, or stay open, after the length that it knows.
#[tokio::test]
async fn a_stream_that_is_taken_to_its_length_is_whole() {
    let giver = Giver::new();
    let (taker, _running, _session) = joined(giver.bindings()).await;
    for length in [5000, 65_536, 300_000] {
        let from = download(length, Some("reset")).take(length as u64);
        let offer = giver.offer(&Source::stream(from, Some(length as u64)), "tool");
        let (_, came, ended) = got(&taker, &offer).await.expect("got");
        assert!(came == bytes(length) && ended == Ok(false));
    }
}

/// Gives what each call says: how many bytes it says that it gave, or a panic.
struct Faulty(Vec<Option<usize>>);

impl Read for Faulty {
    fn read(&mut self, into: &mut [u8]) -> Io<usize> {
        let more = self.0.pop().expect("it isn't read again").expect("a fault");
        Ok(into.len() + more)
    }
}

#[tokio::test]
async fn a_faulty_stream_is_never_whole_and_the_next_is_got_all_the_same() {
    let giver = Giver::new();
    let (taker, _running, _session) = joined(giver.bindings()).await;
    let more = || NotGot::Unreadable("it gave more than there was room for".to_owned());
    for (faults, length, why) in [
        (vec![Some(1000)], None, more()),
        (vec![Some(1000)], Some(66_536), more()),
        // The application's own code failed.
        (vec![None], None, NotGot::Fault),
        (vec![None, Some(0)], None, NotGot::Fault),
    ] {
        let offer = giver.offer(&Source::stream(Faulty(faults), length), "faulty");
        let ended = got(&taker, &offer).await.and_then(|(.., ended)| ended);
        assert_eq!(ended, Err(why));
    }
    let offer = giver.offer(&Source::stream(download(9, None), None), "tool");
    assert_eq!(got(&taker, &offer).await.expect("got").1, bytes(9));
}

#[test]
fn a_read_that_the_system_interrupts_is_made_again() {
    let mut from = download(0, None);
    from.then = Some(ErrorKind::Interrupted.into());
    let source = crate::stream::Stream::new(from, None);
    let opened = crate::tree::Tree::read(&source, &Address::offer());
    let mut opened = opened.unwrap_or_else(|_| panic!("it isn't there"));
    assert_eq!(opened.read_at(&mut [0; 9], 0), Ok(0));
}

/// A taker that knew the etag before it asked could ask for the rest of it.
#[test]
fn a_stream_is_read_from_its_start_alone() {
    let source = crate::stream::Stream::new(download(20, None), None);
    let opened = crate::tree::Tree::read(&source, &Address::offer());
    let mut opened = opened.unwrap_or_else(|_| panic!("it isn't there"));
    assert!(opened.read_at(&mut [0; 9], 10).is_err());
    assert!(opened.read_at(&mut [0; 9], 0).is_err());
}

/// All of it has come and can't come again, so it isn't asked for again when it can have its name.
#[tokio::test]
async fn a_stream_that_could_not_be_given_its_name_is_given_it_later() {
    let giver = Giver::new();
    let (taker, _running, _session) = joined(giver.bindings()).await;
    let here = tempfile::tempdir().expect("a folder");
    // Everything that it could be called is something else.
    let other = |n: usize| match n {
        1 => here.path().join("tool"),
        n => here.path().join(format!("tool ({n})")),
    };
    for n in 1..=10_001 {
        std::fs::write(other(n), "").expect("written");
    }
    let offer = giver.offer(&Source::stream(download(100_000, None), None), "tool");
    let mut saving = Saving::new(here.path(), Name::new("tool").expect("a name"));
    let address = Address::offer();
    let getting = within(taker.get(offer.description(), &address, saving.want(), 1 << 30)).await;
    let saved = tokio::time::timeout(SOON, saving.save(getting.expect("got"), |_| {})).await;
    let saved = saved.expect("it ends");
    assert!(matches!(saved, Err(NotSaved::Here(_))), "{saved:?}");
    saving.saved().await.expect_err("no name yet");
    std::fs::remove_file(other(2)).expect("deleted");
    let saved = saving.saved().await.expect("no error").expect("saved");
    assert_eq!(saved.path, other(2));
    assert!(std::fs::read(&saved.path).expect("there") == bytes(100_000));
}

/// It is let go of as the get is, though it isn't at its end.
#[tokio::test]
async fn a_get_that_is_cancelled_lets_go_of_the_stream() {
    let giver = Giver::new();
    let (taker, _running, _session) = joined(giver.bindings()).await;
    let held = Arc::new(());
    let mut from = download(40 << 20, None);
    from._held = Some(held.clone());
    let offer = giver.offer(&Source::stream(from, None), "tool");
    let address = Address::offer();
    let getting = within(taker.get(offer.description(), &address, Want::Whole, 1 << 30)).await;
    within(getting.expect("got").next())
        .await
        .expect("some")
        .expect("more");
    for _ in 0..1000 {
        if Arc::strong_count(&held) == 1 {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("it is held still");
}

/// What was saved of one that broke off stays, though it is asked for again.
#[tokio::test]
async fn a_stream_is_got_once_and_what_was_saved_of_it_stays() {
    let giver = Giver::new();
    let (taker, _running, _session) = joined(giver.bindings()).await;
    let here = tempfile::tempdir().expect("a folder");
    let source = Source::stream(download(200_000, Some("the connection broke")), None);
    let offer = giver.offer(&source, "tool");
    let mut saving = Saving::new(here.path(), Name::new("tool").expect("a name"));
    let (description, address) = (offer.description(), Address::offer());
    let getting = within(taker.get(description, &address, saving.want(), 1 << 30)).await;
    let saved = tokio::time::timeout(SOON, saving.save(getting.expect("got"), |_| {})).await;
    let saved = saved.expect("it ends");
    assert!(matches!(
        saved,
        Err(NotSaved::NotGot(NotGot::Unreadable(_)))
    ));
    let part = saving.part().expect("some of it").to_owned();
    assert_eq!(std::fs::metadata(&part).expect("there").len(), 200_000);
    let again = giver.offer(&source, "tool");
    for (offer, want) in [(&offer, saving.want()), (&again, Want::Whole)] {
        let got = within(taker.get(offer.description(), &address, want, 1 << 30)).await;
        let why = "it comes once, and was asked for already".to_owned();
        assert_eq!(got.err(), Some(NotGot::Unreadable(why)));
    }
    assert_eq!(std::fs::metadata(&part).expect("there").len(), 200_000);
}

/// A stream that gives nothing, until it is let go of.
struct Slow(std::sync::mpsc::Receiver<()>);

impl Read for Slow {
    fn read(&mut self, _: &mut [u8]) -> Io<usize> {
        let _ = self.0.recv();
        Ok(0)
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_slow_stream_holds_nothing_else_up_however_often_it_is_asked_for() {
    let giver = Giver::new();
    let (taker, _running, _session) = joined(giver.bindings()).await;
    let (let_go, waits) = std::sync::mpsc::channel();
    let slow = giver.offer(&Source::stream(Slow(waits), None), "slow");
    let soon = Duration::from_millis(50);
    for _ in 0..20 {
        let address = Address::offer();
        let got = taker.get(slow.description(), &address, Want::Whole, 100);
        let _ = tokio::time::timeout(soon, got).await;
    }
    let other = giver.offer(&Source::stream(download(9, None), None), "other");
    let got = tokio::time::timeout(Duration::from_secs(10), got(&taker, &other)).await;
    assert_eq!(got.expect("answered").expect("got").1, bytes(9));
    drop(let_go);
}

#[tokio::test]
async fn nothing_is_in_a_stream_and_it_is_let_go_of_with_its_offer() {
    let giver = Giver::new();
    let (taker, _running, _session) = joined(giver.bindings()).await;
    let held = Arc::new(());
    let mut from = download(10, None);
    from._held = Some(held.clone());
    let offer = giver.offer(&Source::stream(from, None), "tool");
    assert_eq!(offer.description().name(), "tool");
    let below = Address::offer().join(&Name::new("a").expect("a name"));
    let got = taker
        .get(offer.description(), &below, Want::Whole, 100)
        .await;
    assert_eq!(got.err(), Some(NotGot::Absent));
    let listing = taker.list(offer.description(), &Address::offer()).await;
    let listed = within(listing.expect("asked").whole(10)).await;
    assert_eq!(listed, Err(NotListed::NotAFolder));
    let description = offer.description().clone();
    drop(offer);
    let got = taker
        .get(&description, &Address::offer(), Want::Whole, 100)
        .await;
    assert_eq!(got.err(), Some(NotGot::Unoffered));
    // What ran for it can end a moment after the taker was answered.
    let let_go = async {
        while Arc::strong_count(&held) > 1 {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    };
    let let_go = tokio::time::timeout(Duration::from_secs(10), let_go).await;
    assert!(let_go.is_ok(), "it is held still");
}
