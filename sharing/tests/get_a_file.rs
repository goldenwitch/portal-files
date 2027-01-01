// SPDX-License-Identifier: BUSL-1.1
//! `docs/get-a-file.md`, on files of this computer.
#![cfg(target_os = "linux")]

mod support;

use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

use contracts_behaviors::testing::within;
use contracts_portal::memory::Memory;
use portal_files::{Address, Description, Name, NotGot, Piece, Saving, Taker, Want, What};

use support::{at, session, shared};

/// What is in a file that has little more than `about` bytes.
async fn get(
    taker: &Taker<Memory>,
    offer: &Description,
    address: &Address,
    about: usize,
) -> Result<Vec<u8>, NotGot> {
    let getting = taker.get(offer, address, Want::Whole, about as u64 + 1000);
    let mut getting = within(getting).await?;
    let mut all = Vec::new();
    while let Some(piece) = within(getting.next()).await? {
        match piece {
            Piece::Data(data) => all.extend(data),
            Piece::Gap(_) => panic!("it can all be read"),
        }
    }
    Ok(all)
}

#[tokio::test(start_paused = true)]
async fn a_file_that_was_listed_is_got_and_saved() {
    let (there, here) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let photo: Vec<u8> = (0..70_000_u32).map(|n| (n % 253) as u8).collect();
    fs::create_dir(there.path().join("2024")).expect("made");
    let path = there.path().join("2024/beach.jpg");
    fs::write(&path, &photo).expect("written");
    let then = SystemTime::UNIX_EPOCH + Duration::new(1_000_000_000, 500);
    let file = fs::File::options().write(true).open(&path).expect("open");
    file.set_modified(then).expect("set");
    let read_before = fs::metadata(&path).unwrap().modified().unwrap();

    let (owner, guest) = session().await;
    let offer = shared(&owner, &guest, there.path()).await;
    let folder = guest.taker.list(&offer, &at(&["2024"]));
    let listing = within(folder).await.expect("asked");
    let entries = within(listing.whole(10)).await.expect("listed");
    let [entry] = &entries[..] else {
        panic!("{entries:?}");
    };
    let address = at(&["2024"]).join(&entry.name);
    let getting = guest.taker.get(&offer, &address, Want::Whole, 70_000);
    let getting = within(getting).await.expect("got");
    let What::File(file) = &entry.what else {
        panic!("{entry:?}");
    };
    // What a list says of a file is what a get says.
    assert_eq!(
        (getting.etag(), getting.changed()),
        (&file.etag, file.changed)
    );
    let mut saving = Saving::new(here.path(), entry.name.clone());
    let saved = within(saving.save(getting, |_| {})).await.expect("saved");
    assert_eq!(saved.path, here.path().join("beach.jpg"));
    assert!(fs::read(&saved.path).expect("read") == photo);
    let kept = fs::metadata(&saved.path).unwrap().modified().unwrap();
    assert_eq!((kept, read_before), (then, then));

    let again = guest
        .taker
        .get(&offer, &address, Want::Unless(file.etag.clone()), 1 << 30);
    assert_eq!(within(again).await.err(), Some(NotGot::Same));
    owner.stop();
    let after = get(&guest.taker, &offer, &address, 0).await;
    assert_eq!(after, Err(NotGot::Unoffered));
}

#[tokio::test(start_paused = true)]
async fn a_link_gives_what_is_in_the_folder_and_nothing_from_outside() {
    let disk = tempfile::tempdir().expect("a folder");
    let (root, outside) = (disk.path().join("shared"), disk.path().join("private"));
    fs::create_dir_all(root.join("in")).expect("made");
    fs::create_dir_all(&outside).expect("made");
    fs::write(root.join("in/file"), b"mine").expect("written");
    fs::write(outside.join("secret"), b"secret").expect("written");
    for (name, to) in [
        ("to-file", "in/file"),
        ("from-the-root", "/in/file"),
        ("out", "../private/secret"),
        ("hosts", "/etc/hosts"),
        ("itself", "itself"),
        ("proc", "/proc/self/root/etc/hosts"),
    ] {
        symlink(to, root.join(name)).expect("linked");
    }
    symlink(outside.join("secret"), root.join("out-in-full")).expect("linked");
    let pipe = root.join("pipe");
    let (fifo, mode) = (rustix::fs::FileType::Fifo, rustix::fs::Mode::RWXU);
    rustix::fs::mknodat(rustix::fs::CWD, &pipe, fifo, mode, 0).expect("made");

    let (owner, guest) = session().await;
    let offer = shared(&owner, &guest, &root).await;
    for (address, is) in [
        (at(&["in", "file"]), Ok(b"mine".to_vec())),
        (at(&["to-file"]), Ok(b"mine".to_vec())),
        (at(&["from-the-root"]), Ok(b"mine".to_vec())),
        (at(&["out"]), Err(NotGot::Absent)),
        (at(&["out-in-full"]), Err(NotGot::Absent)),
        (at(&["hosts"]), Err(NotGot::Absent)),
        (at(&["itself"]), Err(NotGot::Absent)),
        (at(&["proc"]), Err(NotGot::Absent)),
        (at(&["gone"]), Err(NotGot::Absent)),
        (at(&["in", "file", "x"]), Err(NotGot::Absent)),
        (at(&["in"]), Err(NotGot::NotAFile)),
        (at(&[]), Err(NotGot::NotAFile)),
        (at(&["pipe"]), Err(NotGot::NotAFile)),
    ] {
        assert_eq!(
            get(&guest.taker, &offer, &address, 0).await,
            is,
            "{address:?}"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn one_of_the_systems_own_files_isnt_taken_for_the_same() {
    let (owner, guest) = session().await;
    let offer = shared(&owner, &guest, Path::new("/")).await;
    let address = at(&["proc", "uptime"]);
    let get = |want| within(guest.taker.get(&offer, &address, want, 1000));
    let etag = get(Want::Whole).await.expect("got").etag().clone();
    assert!(get(Want::Unless(etag.clone())).await.is_ok());
    let rest = get(Want::Rest { etag, from: 3 }).await;
    assert_eq!(rest.err(), Some(NotGot::Changed));
}

#[tokio::test(start_paused = true)]
async fn the_systems_own_files_come_though_they_say_a_wrong_length() {
    let (owner, guest) = session().await;
    let offer = shared(&owner, &guest, Path::new("/")).await;
    for path in [
        "/proc/version",
        "/proc/cpuinfo",
        "/sys/kernel/mm/transparent_hugepage/enabled",
    ] {
        let Ok(is) = fs::read(path) else {
            continue;
        };
        let names: Vec<_> = path[1..].split('/').collect();
        let came = get(&guest.taker, &offer, &at(&names), is.len())
            .await
            .expect("got");
        // Some of what the kernel says of a processor changes from one moment to the next.
        let same = came == is || (path == "/proc/cpuinfo" && !came.is_empty());
        assert!(same, "{path}");
    }
}

/// The first piece of a long file, with the rest still to come.
async fn begun(folder: &Path) -> (support::Both, portal_files::Getting<Memory>) {
    fs::write(folder.join("a"), vec![1; 20_000_000]).expect("written");
    let (owner, guest) = session().await;
    let offer = shared(&owner, &guest, folder).await;
    let getting = guest.taker.get(&offer, &at(&["a"]), Want::Whole, 1 << 30);
    let mut getting = within(getting).await.expect("got");
    within(getting.next()).await.expect("got").expect("a piece");
    ((owner, guest), getting)
}

async fn rest(getting: &mut portal_files::Getting<Memory>) -> Result<bool, NotGot> {
    while let Some(piece) = within(getting.next()).await? {
        let Piece::Data(data) = piece else {
            panic!("it can all be read");
        };
        assert!(data.iter().all(|byte| *byte == 1), "of another file");
    }
    Ok(getting.was_changed())
}

#[tokio::test(start_paused = true)]
async fn a_file_that_is_replaced_or_deleted_as_it_is_read_is_the_old_one_to_its_end() {
    let disk = tempfile::tempdir().expect("a folder");
    let (_both, mut getting) = begun(disk.path()).await;
    // As most programs save a file.
    fs::write(disk.path().join("new"), vec![2; 20_000_000]).expect("written");
    fs::rename(disk.path().join("new"), disk.path().join("a")).expect("replaced");
    assert_eq!(rest(&mut getting).await, Ok(false));
    assert_eq!(getting.at(), 20_000_000);
    let (_both, mut getting) = begun(disk.path()).await;
    fs::remove_file(disk.path().join("a")).expect("deleted");
    assert_eq!(rest(&mut getting).await, Ok(false));
}

#[tokio::test(start_paused = true)]
async fn a_file_that_is_moved_out_as_it_is_read_is_read_no_further() {
    let disk = tempfile::tempdir().expect("a folder");
    let root = disk.path().join("shared");
    fs::create_dir(&root).expect("made");
    let (_both, mut getting) = begun(&root).await;
    fs::rename(root.join("a"), disk.path().join("private")).expect("moved");
    fs::write(disk.path().join("private"), vec![2; 20_000_000]).expect("written");
    assert_eq!(rest(&mut getting).await, Err(NotGot::Absent));
    assert!(getting.at() < 10_000_000, "{} came", getting.at());
}

/// A name that is a file one moment, and a link out the next.
#[tokio::test]
async fn a_file_changed_for_a_link_as_it_is_asked_for_gives_nothing_from_outside() {
    let disk = tempfile::tempdir().expect("a folder");
    let root = disk.path().join("shared");
    fs::create_dir(&root).expect("made");
    fs::write(root.join("a"), b"mine").expect("written");
    fs::write(disk.path().join("secret"), b"secret").expect("written");
    symlink("../secret", root.join("link")).expect("linked");
    let done = Arc::new(AtomicBool::new(false));
    let changing = std::thread::spawn({
        let (done, a, link) = (done.clone(), root.join("a"), root.join("link"));
        move || {
            while !done.load(Ordering::SeqCst) {
                let (cwd, swap) = (rustix::fs::CWD, rustix::fs::RenameFlags::EXCHANGE);
                rustix::fs::renameat_with(cwd, &a, cwd, &link, swap).expect("swapped");
            }
        }
    });
    let (owner, guest) = session().await;
    let offer = shared(&owner, &guest, &root).await;
    let (mut got, mut not) = (0, 0);
    let begun = std::time::Instant::now();
    for _ in 0..1000 {
        // It takes a second or two, unless reading is broken.
        if begun.elapsed() > Duration::from_secs(10) {
            break;
        }
        match get(&guest.taker, &offer, &at(&["a"]), 0).await {
            Ok(came) => {
                assert_eq!(came, b"mine");
                got += 1;
            }
            Err(NotGot::Absent) => not += 1,
            Err(why) => panic!("{why}"),
        }
    }
    done.store(true, Ordering::SeqCst);
    changing.join().expect("changed");
    assert!(got > 0 && not > 0, "{got} got, {not} not");
}

#[tokio::test(start_paused = true)]
async fn a_name_that_isnt_text_is_kept() {
    let (there, here) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let odd = <std::ffi::OsStr as std::os::unix::ffi::OsStrExt>::from_bytes(b"\xff:\\\n");
    fs::write(there.path().join(odd), b"odd").expect("written");
    let (owner, guest) = session().await;
    let offer = shared(&owner, &guest, there.path()).await;
    let name = Name::new(&b"\xff:\\\n"[..]).expect("a name");
    let getting = guest
        .taker
        .get(&offer, &Address::offer().join(&name), Want::Whole, 10);
    let getting = within(getting).await.expect("got");
    let mut saving = Saving::new(here.path(), name);
    let saved = within(saving.save(getting, |_| {})).await.expect("saved");
    assert_eq!((saved.path.file_name(), saved.renamed), (Some(odd), false));
}
