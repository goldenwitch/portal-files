// SPDX-License-Identifier: BUSL-1.1
//! Saving what is got in a folder of this computer's, whichever system it runs.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::time::{Duration, SystemTime};

use contracts_behaviors::testing::within;

use super::get::{Disk, Setting, bytes, disk, setting};
use crate::{Gap, Name, NotGot, NotSaved, Saved, Saving, Want};

fn name(name: &str) -> Name {
    Name::new(name).expect("a name")
}

async fn save(it: &Setting, saving: &mut Saving) -> Result<Saved, NotSaved> {
    let getting = it.get(saving.want(), u64::MAX).await;
    let getting = getting.map_err(NotSaved::NotGot)?;
    let mut pieces = 0;
    let far = |_| {
        pieces += 1;
        assert!(pieces < 10_000, "it comes in pieces without end");
    };
    within(saving.save(getting, far)).await
}

/// What is in a folder, without what is random in the names of parts.
fn names(folder: &Path) -> Vec<String> {
    let names = fs::read_dir(folder).expect("a folder");
    let names = names.map(|it| {
        it.expect("an entry")
            .file_name()
            .into_string()
            .expect("text")
    });
    let names = names.map(|name| match name.strip_suffix(".part") {
        Some(start) if start.len() > 17 => {
            let (start, mark) = start.split_at(start.len() - 16);
            assert!(mark.chars().all(|c| c.is_ascii_hexdigit()), "{mark}");
            format!("{start}part")
        }
        _ => name,
    });
    let mut names: Vec<_> = names.collect();
    names.sort();
    names
}

#[tokio::test(start_paused = true)]
async fn a_file_is_saved_as_it_is_and_has_its_name_only_once_all_of_it_has_come() {
    let here = tempfile::tempdir().expect("a folder");
    let it = setting(disk(bytes(200_000))).await;
    let mut saving = Saving::new(here.path(), name("beach.jpg"));
    assert_eq!((saving.want(), saving.part()), (Want::Whole, None));
    let getting = it.get(saving.want(), u64::MAX).await.expect("got");
    let mut told = Vec::new();
    let saved = within(saving.save(getting, |far| {
        assert_eq!(names(here.path()), ["beach.jpg.part"]);
        told.push(far);
    }));
    let saved = saved.await.expect("saved");
    let each = (0..=12).map(|n| n * 16_384).chain([200_000]);
    assert_eq!(told, each.collect::<Vec<_>>());
    let path = here.path().join("beach.jpg");
    assert_eq!(
        saved,
        Saved {
            path: path.clone(),
            renamed: false,
            gaps: Vec::new(),
            changed: false,
        }
    );
    assert_eq!(names(here.path()), ["beach.jpg"]);
    assert!(fs::read(&path).expect("read") == bytes(200_000));
    let modified = fs::metadata(&path).unwrap().modified().unwrap();
    assert_eq!(modified, SystemTime::UNIX_EPOCH + Duration::from_secs(1));
    assert_eq!((saving.want(), saving.part()), (Want::Whole, None));
}

#[tokio::test(start_paused = true)]
async fn nothing_that_is_there_is_written_over() {
    let here = tempfile::tempdir().expect("a folder");
    fs::write(here.path().join("a.txt"), "mine").expect("written");
    fs::write(here.path().join("a (2).txt.part"), "mine").expect("written");
    fs::create_dir(here.path().join("a (2).txt")).expect("made");
    let it = setting(disk(bytes(10))).await;
    let mut saving = Saving::new(here.path(), name("a.txt"));
    let saved = save(&it, &mut saving).await.expect("saved");
    assert_eq!(saved.path, here.path().join("a (3).txt"));
    assert!(saved.renamed);
    fs::write(here.path().join("b.part"), "mine").expect("written");
    let mut saving = Saving::new(here.path(), name("b"));
    let saved = save(&it, &mut saving).await.expect("saved");
    assert_eq!((saved.path, saved.renamed), (here.path().join("b"), false));
    let all = [
        "a (2).txt",
        "a (2).txt.part",
        "a (3).txt",
        "a.txt",
        "b",
        "b.part",
    ];
    assert_eq!(names(here.path()), all);
    for mine in ["a.txt", "a (2).txt.part", "b.part"] {
        assert_eq!(fs::read(here.path().join(mine)).expect("read"), b"mine");
    }
}

#[tokio::test(start_paused = true)]
async fn gaps_are_zeros_in_their_places() {
    let here = tempfile::tempdir().expect("a folder");
    let mut it = disk(bytes(300_000));
    // One in two pieces, and one at the end.
    it.bad = vec![4096..100_000, 299_999..300_000];
    let it = setting(it).await;
    let mut saving = Saving::new(here.path(), name("a"));
    let saved = save(&it, &mut saving).await.expect("saved");
    let gap = |at: u64, end: u64| Gap {
        at,
        length: end - at,
    };
    assert_eq!(saved.gaps, [gap(4096, 102_400), gap(299_008, 300_000)]);
    let mut whole = bytes(300_000);
    whole[4096..102_400].fill(0);
    whole[299_008..].fill(0);
    assert!(fs::read(&saved.path).expect("read") == whole);
}

/// A disk that stops answering from `from` on.
fn stops(length: u64, from: u64) -> Disk {
    let mut it = disk(bytes(length));
    it.bad = std::iter::once(from..u64::MAX).collect();
    it
}

#[tokio::test(start_paused = true)]
async fn one_that_was_cut_off_goes_on_from_there_unless_the_file_has_changed() {
    const LENGTH: u64 = 20 << 20;
    let here = tempfile::tempdir().expect("a folder");
    let it = setting(stops(LENGTH, 1 << 20)).await;
    let mut saving = Saving::new(here.path(), name("a"));
    let cut = save(&it, &mut saving).await.expect_err("cut off");
    assert!(
        matches!(cut, NotSaved::NotGot(NotGot::Unreadable(_))),
        "{cut}"
    );
    let part = saving.part().expect("a part").to_owned();
    assert_eq!(part.parent(), Some(here.path()));
    assert_eq!(names(here.path()), ["a.part"]);
    assert_eq!(saving.gaps()[0].at, 1 << 20);
    let Want::Rest { from, .. } = saving.want() else {
        panic!("it isn't gone on with");
    };
    assert!((17 << 20..LENGTH).contains(&from), "{from}");

    // In another session, with the disk as it was.
    it.disk.lock().unwrap().bad.clear();
    let as_it_was = it.disk.lock().unwrap().clone();
    let again = setting(as_it_was).await;
    let first = again.get(saving.want(), u64::MAX).await.expect("got");
    assert_eq!(first.at(), from);
    let mut told = Vec::new();
    let saved = within(saving.save(first, |far| told.push(far))).await;
    let saved = saved.expect("saved");
    assert_eq!(told[0], from);
    let gap = Gap {
        at: 1 << 20,
        length: from - (1 << 20),
    };
    assert_eq!(
        saved.gaps,
        [gap],
        "it is told of what was passed over before"
    );
    let mut whole = bytes(LENGTH);
    whole[1 << 20..usize::try_from(from).unwrap()].fill(0);
    assert!(fs::read(&saved.path).expect("read") == whole);
    assert_eq!(names(here.path()), ["a"]);

    // The file changed meanwhile.
    let it = setting(stops(LENGTH, 1 << 20)).await;
    let mut saving = Saving::new(here.path(), name("b"));
    save(&it, &mut saving).await.expect_err("cut off");
    *it.disk.lock().unwrap() = {
        let mut new = disk(vec![9; 1000]);
        new.time = 5;
        new
    };
    let changed = save(&it, &mut saving).await.expect_err("changed");
    assert!(matches!(changed, NotSaved::NotGot(NotGot::Changed)));
    let whole = it.get(Want::Whole, u64::MAX).await.expect("got");
    let saved = within(saving.save(whole, |_| {})).await.expect("saved");
    assert_eq!(fs::read(&saved.path).expect("read"), [9; 1000]);
    assert_eq!(saved.gaps, []);
    assert_eq!(names(here.path()), ["a", "b"]);
}

#[tokio::test(start_paused = true)]
async fn what_isnt_the_rest_isnt_put_after_what_there_is() {
    let here = tempfile::tempdir().expect("a folder");
    let it = setting(disk(bytes(1000))).await;
    let whole = it.get(Want::Whole, u64::MAX).await.expect("got");
    let etag = whole.etag().clone();
    let from = 500;
    let rest = it.get(Want::Rest { etag, from }, u64::MAX).await;
    let mut saving = Saving::new(here.path(), name("a"));
    let not = within(saving.save(rest.expect("got"), |_| {})).await;
    assert!(matches!(not, Err(NotSaved::NotTheRest)), "{not:?}");
    assert_eq!(names(here.path()), [""; 0]);
}

#[tokio::test(start_paused = true)]
async fn the_rest_of_another_file_or_from_elsewhere_isnt_taken_for_the_rest() {
    let here = tempfile::tempdir().expect("a folder");
    let it = setting(stops(20 << 20, 1 << 20)).await;
    let mut saving = Saving::new(here.path(), name("a"));
    save(&it, &mut saving).await.expect_err("cut off");
    let Want::Rest { etag, from } = saving.want() else {
        panic!("it isn't gone on with");
    };
    let mut other = disk(bytes(20 << 20));
    other.time = 7;
    let other = setting(other).await;
    let whole = other.get(Want::Whole, u64::MAX).await.expect("got");
    let of_another = Want::Rest {
        etag: whole.etag().clone(),
        from,
    };
    let of_another = other.get(of_another, u64::MAX).await.expect("got");
    let from = from - 4096;
    let elsewhere = it.get(Want::Rest { etag, from }, u64::MAX).await;
    for getting in [of_another, elsewhere.expect("got")] {
        let not = within(saving.save(getting, |_| {})).await;
        assert!(matches!(not, Err(NotSaved::NotTheRest)), "{not:?}");
    }
    assert_eq!(names(here.path()), ["a.part"]);
}

#[tokio::test(start_paused = true)]
async fn one_that_isnt_wanted_any_more_can_be_deleted() {
    let here = tempfile::tempdir().expect("a folder");
    let it = setting(stops(20 << 20, 10)).await;
    let mut saving = Saving::new(here.path(), name("a"));
    save(&it, &mut saving).await.expect_err("cut off");
    assert_eq!(names(here.path()), ["a.part"]);
    saving.discard().await.expect("deleted");
    assert_eq!((names(here.path()).len(), saving.part()), (0, None));
    assert_eq!(saving.want(), Want::Whole);
    saving.discard().await.expect("nothing to delete");
    // Someone deleted it first.
    save(&it, &mut saving).await.expect_err("cut off");
    fs::remove_file(saving.part().expect("a part")).expect("deleted");
    saving.discard().await.expect("it is gone");
    // What is dropped stays, for a person to find.
    save(&it, &mut saving).await.expect_err("cut off");
    drop(saving);
    assert_eq!(names(here.path()), ["a.part"]);
}

#[tokio::test(start_paused = true)]
async fn a_folder_that_isnt_there_is_said_so() {
    let here = tempfile::tempdir().expect("a folder");
    let it = setting(disk(bytes(10))).await;
    let mut saving = Saving::new(here.path().join("gone"), name("a"));
    match save(&it, &mut saving).await {
        Err(NotSaved::Here(why)) => assert_eq!(why.kind(), ErrorKind::NotFound),
        other => panic!("{other:?}"),
    }
}

#[tokio::test(start_paused = true)]
async fn a_file_that_changed_as_it_was_read_is_saved_and_says_so() {
    let here = tempfile::tempdir().expect("a folder");
    let it = setting(disk(bytes(20_000_000))).await;
    let mut saving = Saving::new(here.path(), name("a"));
    let getting = it.get(saving.want(), u64::MAX).await.expect("got");
    let mut pieces = 0;
    let change = |far| {
        pieces += 1;
        assert!(pieces < 10_000, "it comes in pieces without end");
        if far == 65_536 {
            it.disk.lock().unwrap().data.truncate(15_000_000);
        }
    };
    let saved = within(saving.save(getting, change)).await.expect("saved");
    assert!(saved.changed);
    assert_eq!(fs::metadata(&saved.path).unwrap().len(), 15_000_000);
}

#[tokio::test(start_paused = true)]
async fn a_name_that_this_computer_cant_have_is_another() {
    let here = tempfile::tempdir().expect("a folder");
    let it = setting(disk(bytes(10))).await;
    let mut saving = Saving::new(here.path(), name("a:b?"));
    let saved = save(&it, &mut saving).await.expect("saved");
    let is = if cfg!(windows) { "a%3Ab%3F" } else { "a:b?" };
    assert_eq!(names(here.path()), [is]);
    assert_eq!(saved.renamed, cfg!(windows));
    // On Windows, one name with the other's letters is the other's.
    for name in ["Makefile", "makefile"] {
        let mut saving = Saving::new(here.path(), Name::new(name).unwrap());
        save(&it, &mut saving).await.expect("saved");
    }
    assert_eq!(names(here.path()).len(), 3);
}

/// `what`, given up after it was polled `times` times, if it isn't done by then.
async fn at_most<T>(times: usize, what: impl Future<Output = T>) -> Option<T> {
    let (mut what, mut left) = (std::pin::pin!(what), times);
    std::future::poll_fn(|context| {
        if left == 0 {
            return std::task::Poll::Ready(None);
        }
        left -= 1;
        what.as_mut().poll(context).map(Some)
    })
    .await
}

#[tokio::test]
async fn one_that_is_stopped_anywhere_goes_on_and_no_other_is_mixed_up_with_it() {
    let it = setting(disk(bytes(50_000))).await;
    let mut other = disk(vec![9; 50_000]);
    other.time = 7;
    let other = setting(other).await;
    let (mut stopped, mut done) = (0, 0);
    // How far it gets in so many polls depends on how busy the computer is, so each is tried many times.
    for round in 0..120 {
        let times = round % 30 + 1;
        let here = tempfile::tempdir().expect("a folder");
        let mut saving = Saving::new(here.path(), name("a"));
        let getting = it.get(saving.want(), u64::MAX).await.expect("got");
        let first = at_most(times, saving.save(getting, |_| {})).await;
        if first.is_none() {
            stopped += 1;
            // Another, by the same name, takes whatever names are free, and is stopped too.
            let mut second = Saving::new(here.path(), name("a"));
            let getting = other.get(second.want(), u64::MAX).await.expect("got");
            let already = at_most(times % 7 + 1, second.save(getting, |_| {})).await;
            let saved = save(&it, &mut saving).await.expect("saved");
            assert!(
                fs::read(&saved.path).expect("read") == bytes(50_000),
                "{times}"
            );
            // It can be done by then.
            let saved = match already {
                Some(saved) => saved,
                None => save(&other, &mut second).await,
            };
            let saved = saved.expect("saved");
            assert!(
                fs::read(&saved.path).expect("read") == [9; 50_000],
                "{times}"
            );
            assert_eq!(names(here.path()), ["a", "a (2)"], "{times}");
        } else {
            done += 1;
            assert_eq!(names(here.path()), ["a"]);
        }
    }
    // The first poll of one only begins to make its file.
    assert!(stopped >= 10, "{stopped} stopped, {done} done");
}

#[tokio::test]
async fn one_that_is_stopped_anywhere_can_be_deleted() {
    let it = setting(disk(bytes(50_000))).await;
    for times in 1..30 {
        let here = tempfile::tempdir().expect("a folder");
        let mut saving = Saving::new(here.path(), name("a"));
        let getting = it.get(saving.want(), u64::MAX).await.expect("got");
        let done = at_most(times, saving.save(getting, |_| {})).await;
        saving.discard().await.expect("deleted");
        // What was being made may be deleted a moment later. Whatever is there is whole.
        let left = || {
            let names = names(here.path());
            names.is_empty() || names == ["a"]
        };
        for _ in 0..1000 {
            if left() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        assert!(left(), "{times}: {:?}", names(here.path()));
        if done.is_some() || !names(here.path()).is_empty() {
            assert!(fs::read(here.path().join("a")).expect("read") == bytes(50_000));
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_part_that_someone_deleted_isnt_said_to_be_saved_and_leaves_no_empty_file() {
    let here = tempfile::tempdir().expect("a folder");
    let it = setting(disk(bytes(200_000))).await;
    let mut saving = Saving::new(here.path(), name("a"));
    let getting = it.get(saving.want(), u64::MAX).await.expect("got");
    let delete = |far| {
        if far == 65_536 {
            let mut parts = fs::read_dir(here.path()).expect("a folder");
            let part = parts.next().expect("a part").expect("an entry");
            fs::remove_file(part.path()).expect("deleted");
        }
    };
    match within(saving.save(getting, delete)).await {
        Err(NotSaved::Here(why)) => assert_eq!(why.kind(), ErrorKind::NotFound),
        other => panic!("{other:?}"),
    }
    assert_eq!(names(here.path()), [""; 0]);
    let saved = save(&it, &mut saving).await.expect("saved");
    assert!(fs::read(saved.path).expect("read") == bytes(200_000));
}

#[tokio::test(start_paused = true)]
async fn a_part_that_cant_be_deleted_isnt_forgotten() {
    let here = tempfile::tempdir().expect("a folder");
    let it = setting(stops(20 << 20, 10)).await;
    let mut saving = Saving::new(here.path(), name("a"));
    save(&it, &mut saving).await.expect_err("cut off");
    // A folder can't be deleted as a file is.
    let part = saving.part().expect("a part").to_owned();
    fs::rename(&part, here.path().join("moved")).expect("moved");
    fs::create_dir(&part).expect("made");
    for _ in 0..2 {
        saving.discard().await.expect_err("it is a folder");
        assert_eq!(saving.part(), Some(&*part));
    }
    fs::remove_dir(&part).expect("removed");
    saving.discard().await.expect("it is gone");
}

/// `saving` as it is after the program that has it ended, and was started again.
async fn restarted(mut saving: Saving) -> Saving {
    let kept = saving.keep().await.expect("kept");
    drop(saving);
    Saving::from_bytes(&kept).await.expect("taken up")
}

#[tokio::test]
async fn one_that_is_stopped_anywhere_goes_on_after_a_restart() {
    let it = setting(disk(bytes(50_000))).await;
    let (mut nothing, mut some, mut all) = (0, 0, 0);
    for round in 0..120 {
        let times = round % 30 + 1;
        let here = tempfile::tempdir().expect("a folder");
        let mut saving = Saving::new(here.path(), name("a"));
        let getting = it.get(saving.want(), u64::MAX).await.expect("got");
        if at_most(times, saving.save(getting, |_| {})).await.is_some() {
            continue;
        }
        // One keep that no one waits for does no harm.
        let _ = at_most(round % 4, saving.keep()).await;
        let mut saving = restarted(saving).await;
        match (saving.part(), saving.want()) {
            (_, Want::Whole | Want::Rest { from: 0, .. }) => nothing += 1,
            (Some(_), _) => some += 1,
            (None, _) => all += 1,
        }
        let saved = save(&it, &mut saving).await.expect("saved");
        assert_eq!(saved.path, here.path().join("a"));
        assert!(!saved.renamed && !saved.changed);
        assert!(fs::read(&saved.path).expect("read") == bytes(50_000));
        assert_eq!(names(here.path()), ["a"], "{times}");
        assert_eq!((saving.want(), saving.part()), (Want::Whole, None));
    }
    println!("{nothing} had nothing, {some} some and {all} all of it");
    assert!(nothing > 0 && some > 0);
}

/// A saving that was cut off after `from` bytes of a file of 20 MiB, and the disk that it comes from, mended.
async fn cut_off(here: &Path, from: u64) -> (Setting, Saving) {
    let it = setting(stops(20 << 20, from)).await;
    let mut saving = Saving::new(here, name("a"));
    save(&it, &mut saving).await.expect_err("cut off");
    it.disk.lock().unwrap().bad.clear();
    (it, saving)
}

#[tokio::test(start_paused = true)]
async fn one_goes_on_from_where_it_was_kept_whatever_came_later() {
    let here = tempfile::tempdir().expect("a folder");
    let (it, mut saving) = cut_off(here.path(), 1 << 20).await;
    let (want, gaps) = (saving.want(), saving.gaps().to_vec());
    assert_eq!(gaps.len(), 1);
    let kept = saving.keep().await.expect("kept");
    let part = saving.part().expect("a part").to_owned();
    // No other has it meanwhile, and what there is is left as it is.
    let why = Saving::from_bytes(&kept).await.err().expect("an error");
    assert_eq!(why.kind(), ErrorKind::WouldBlock);
    drop(saving);
    // More came before the program ended, where there is to be a gap.
    let mut came = fs::read(&part).expect("read");
    assert_eq!(came.len(), 1 << 20);
    came.resize(19 << 20, 9);
    fs::write(&part, came).expect("written");

    let mut saving = Saving::from_bytes(&kept).await.expect("taken up");
    assert_eq!((saving.want(), saving.gaps()), (want, &gaps[..]));
    assert_eq!(saving.part(), Some(&*part));
    let saved = save(&it, &mut saving).await.expect("saved");
    assert_eq!(saved.gaps, gaps);
    let mut whole = bytes(20 << 20);
    let gap =
        usize::try_from(gaps[0].at).unwrap()..usize::try_from(gaps[0].at + gaps[0].length).unwrap();
    whole[gap].fill(0);
    assert!(fs::read(&saved.path).expect("read") == whole);
    assert_eq!(names(here.path()), ["a"]);
}

#[tokio::test(start_paused = true)]
async fn one_whose_part_isnt_there_or_is_cut_starts_over() {
    for left in [None, Some(1000), Some(1 << 20)] {
        let here = tempfile::tempdir().expect("a folder");
        let (it, mut saving) = cut_off(here.path(), 1 << 20).await;
        let kept = saving.keep().await.expect("kept");
        let part = saving.part().expect("a part").to_owned();
        drop(saving);
        // Another by that name, stopped before anything of it came, and a file of someone's, are nothing to it.
        let mut other = Saving::new(here.path(), name("a"));
        let small = setting(disk(bytes(100_000))).await;
        let getting = small.get(Want::Whole, u64::MAX).await.expect("got");
        let _ = at_most(1, other.save(getting, |_| {})).await;
        let of_other = other.keep().await.expect("kept");
        fs::write(here.path().join("a.part"), "mine").expect("written");
        match left {
            Some(left) => {
                let file = fs::File::options().write(true).open(&part).expect("open");
                file.set_len(left).expect("cut");
            }
            None => fs::remove_file(&part).expect("deleted"),
        }
        let mut saving = Saving::from_bytes(&kept).await.expect("taken up");
        assert_eq!(saving.part().is_some(), left == Some(1 << 20));
        assert_eq!(saving.want() == Want::Whole, left != Some(1 << 20));
        let saved = save(&it, &mut saving).await.expect("saved");
        assert_eq!(fs::metadata(&saved.path).expect("there").len(), 20 << 20);
        drop(other);
        let mut other = Saving::from_bytes(&of_other).await.expect("taken up");
        let saved = save(&small, &mut other).await.expect("saved");
        assert!(fs::read(&saved.path).expect("read") == bytes(100_000));
        assert_eq!(fs::read(here.path().join("a.part")).expect("read"), b"mine");
    }
}

#[tokio::test(start_paused = true)]
async fn what_cant_be_taken_up_is_an_error() {
    let here = tempfile::tempdir().expect("a folder");
    let folder = here.path().join("folder");
    fs::create_dir(&folder).expect("made");
    let (_, mut saving) = cut_off(&folder, 1 << 20).await;
    let kept = saving.keep().await.expect("kept");
    drop(saving);
    for not in [&b""[..], b"something else", &kept[..kept.len() - 1]] {
        let why = Saving::from_bytes(not).await.err().expect("an error");
        assert_eq!(why.kind(), ErrorKind::InvalidData);
    }
    // A file where the folder was isn't only a part that is gone, except to Windows.
    fs::remove_dir_all(&folder).expect("deleted");
    fs::write(&folder, "").expect("written");
    assert_eq!(Saving::from_bytes(&kept).await.is_err(), cfg!(unix));
}

#[tokio::test(start_paused = true)]
async fn one_that_was_taken_up_can_be_deleted() {
    let here = tempfile::tempdir().expect("a folder");
    let (_, saving) = cut_off(here.path(), 1 << 20).await;
    let mut saving = restarted(saving).await;
    saving.discard().await.expect("deleted");
    assert_eq!(names(here.path()), [""; 0]);
}
