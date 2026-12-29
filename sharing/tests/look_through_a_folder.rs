// SPDX-License-Identifier: BUSL-1.1
//! `docs/look-through-a-folder.md`, on folders of this computer.
#![cfg(target_os = "linux")]

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

use contracts_behaviors::testing::{idle, sides_as, within};
use contracts_portal::memory::Memory;
use portal_files::{Address, Description, Entry, Folder, Name, NotListed, Taker, What};
use sharing::guest::Guest;
use sharing::owner::Owner;

async fn session() -> (Owner<Memory>, Guest<Memory>) {
    let sides = sides_as(&sharing::sharing::contract(), sharing::sharing::owner::SIDE).await;
    let (owner, guest, _) = sides.expect("both sides");
    let owner = Owner::run(owner).expect("the owner's side");
    let guest = Guest::run(guest).expect("the guest's side");
    (owner, guest)
}

fn at(names: &[&str]) -> Address {
    let name = |name: &&str| Name::new(name.as_bytes()).expect("a name");
    names
        .iter()
        .map(name)
        .fold(Address::offer(), |address, name| address.join(&name))
}

async fn list(
    taker: &Taker<Memory>,
    offer: &Description,
    address: &Address,
) -> Result<BTreeMap<String, Entry>, NotListed> {
    let listing = within(taker.list(offer, address)).await?;
    let mut entries = BTreeMap::new();
    for entry in within(listing.whole(10_000)).await? {
        let twice = entries.insert(entry.name.to_string(), entry);
        assert_eq!(twice, None);
    }
    Ok(entries)
}

fn names(entries: &BTreeMap<String, Entry>) -> Vec<&str> {
    entries.keys().map(String::as_str).collect()
}

/// Shares `folder` with the guest, and gives the description that came.
async fn shared(owner: &Owner<Memory>, guest: &Guest<Memory>, folder: &Path) -> Description {
    let folder = Folder::at(folder).expect("a folder");
    owner.share(&folder, "Photos");
    within(guest.offers()).await.pop().expect("offered")
}

#[tokio::test(start_paused = true)]
async fn a_person_looks_through_a_folder_and_the_ones_in_it() {
    let disk = tempfile::tempdir().expect("a folder");
    let root = disk.path();
    fs::create_dir_all(root.join("2024/summer")).expect("made");
    fs::write(root.join("beach.jpg"), [7; 1234]).expect("written");
    fs::write(root.join("2024/summer/cafe.jpg"), b"").expect("written");
    let odd = std::ffi::OsStr::from_bytes(b"\xff\\\n");
    fs::write(root.join(odd), b"odd").expect("written");
    let then = SystemTime::UNIX_EPOCH + Duration::new(1_000_000_000, 500);
    let beach = fs::File::options().write(true).open(root.join("beach.jpg"));
    beach.expect("open").set_modified(then).expect("set");

    let (owner, guest) = session().await;
    assert_eq!(within(guest.offers()).await, []);
    let photos = shared(&owner, &guest, root).await;
    assert_eq!(photos.name(), "Photos");
    let entries = list(&guest.taker, &photos, &at(&[])).await.expect("listed");
    assert_eq!(names(&entries), ["2024", "beach.jpg", "\u{fffd}\\\u{fffd}"]);
    assert_eq!(entries["2024"].what, What::Folder);
    let What::File {
        length, changed, ..
    } = &entries["beach.jpg"].what
    else {
        panic!("{entries:?}");
    };
    assert_eq!((*length, *changed), (1234, Some(then)));
    // The name came as it is, though it isn't text.
    let odd = &entries["\u{fffd}\\\u{fffd}"].name;
    assert_eq!(odd.as_bytes(), b"\xff\\\n");

    let below = list(&guest.taker, &photos, &at(&["2024"])).await;
    assert_eq!(names(&below.expect("listed")), ["summer"]);
    let below = list(&guest.taker, &photos, &at(&["2024", "summer"])).await;
    assert_eq!(names(&below.expect("listed")), ["cafe.jpg"]);

    for (address, why) in [
        (at(&["gone"]), NotListed::Absent),
        (at(&["2024", "gone"]), NotListed::Absent),
        (at(&["beach.jpg"]), NotListed::NotAFolder),
        (at(&["beach.jpg", "x"]), NotListed::Absent),
    ] {
        assert_eq!(list(&guest.taker, &photos, &address).await, Err(why));
    }
    owner.stop();
    let after = list(&guest.taker, &photos, &at(&[])).await;
    assert_eq!(after, Err(NotListed::Unoffered));
}

#[tokio::test(start_paused = true)]
async fn an_etag_changes_with_the_file_and_not_with_its_name() {
    let disk = tempfile::tempdir().expect("a folder");
    let file = disk.path().join("a");
    fs::write(&file, b"one").expect("written");
    let (owner, guest) = session().await;
    let offer = shared(&owner, &guest, disk.path()).await;
    let etag = async |name: &str| {
        let entries = list(&guest.taker, &offer, &at(&[])).await.expect("listed");
        match &entries[name].what {
            What::File { etag, .. } => etag.clone(),
            what => panic!("{what:?}"),
        }
    };
    let first = etag("a").await;
    assert_eq!(etag("a").await, first);
    let moved = disk.path().join("b");
    fs::rename(&file, &moved).expect("moved");
    assert_eq!(etag("b").await, first);
    let modified = fs::metadata(&moved).unwrap().modified().unwrap();
    fs::write(&moved, b"longer").expect("written");
    let opened = fs::File::options().write(true).open(&moved).expect("open");
    opened.set_modified(modified).expect("set");
    assert_ne!(etag("b").await, first, "its length has changed");
    fs::write(&moved, b"two").expect("written");
    let later = modified + Duration::from_nanos(1);
    opened.set_modified(later).expect("set");
    assert_ne!(etag("b").await, first, "its time has changed");
    // Another file, of the same length and time.
    fs::write(disk.path().join("c"), b"two").expect("written");
    let other = fs::File::options().write(true).open(disk.path().join("c"));
    other.expect("open").set_modified(later).expect("set");
    assert_ne!(etag("b").await, etag("c").await);
}

#[tokio::test(start_paused = true)]
async fn a_link_is_followed_as_if_the_folder_were_the_root_of_the_disk() {
    let disk = tempfile::tempdir().expect("a folder");
    let (root, outside) = (disk.path().join("shared"), disk.path().join("private"));
    fs::create_dir_all(root.join("in/deep")).expect("made");
    fs::create_dir_all(root.join("etc")).expect("made");
    fs::create_dir_all(&outside).expect("made");
    fs::write(outside.join("secret"), b"secret").expect("written");
    fs::write(root.join("in/file"), b"12345").expect("written");
    for (name, to) in [
        ("to-folder", "in/deep"),
        ("to-file", "in/file"),
        ("from-the-root", "/in/file"),
        ("up-too-far", "../../../in/file"),
        ("etc-hosts", "/etc/hosts"),
        ("out", "../private"),
        ("out-to-a-file", "../private/secret"),
        ("gone", "nothing"),
        ("itself", "itself"),
        ("through-a-file", "in/file/x"),
        ("proc", "/proc/self/root"),
        ("in/up", "../in/file"),
    ] {
        symlink(to, root.join(name)).expect("linked");
    }
    symlink(&outside, root.join("out-in-full")).expect("linked");
    rustix::fs::mknodat(
        rustix::fs::CWD,
        root.join("pipe"),
        rustix::fs::FileType::Fifo,
        rustix::fs::Mode::RUSR,
        0,
    )
    .expect("made");

    let (owner, guest) = session().await;
    let offer = shared(&owner, &guest, &root).await;
    let entries = list(&guest.taker, &offer, &at(&[])).await.expect("listed");
    let what = |name: &str| match &entries[name].what {
        What::File { length, .. } => format!("a file of {length}"),
        what => format!("{what:?}"),
    };
    for (name, link, is) in [
        ("in", false, "Folder"),
        ("pipe", false, "Other"),
        ("to-folder", true, "Folder"),
        ("to-file", true, "a file of 5"),
        ("from-the-root", true, "a file of 5"),
        ("up-too-far", true, "a file of 5"),
        ("etc-hosts", true, "Astray"),
        ("out", true, "Astray"),
        ("out-to-a-file", true, "Astray"),
        ("out-in-full", true, "Astray"),
        ("gone", true, "Astray"),
        ("itself", true, "Astray"),
        ("through-a-file", true, "Astray"),
        ("proc", true, "Astray"),
    ] {
        assert_eq!(
            (entries[name].link, what(name).as_str()),
            (link, is),
            "{name}"
        );
    }
    // One that is waited for by whoever opens it.
    let pipe = list(&guest.taker, &offer, &at(&["pipe"])).await;
    assert_eq!(pipe, Err(NotListed::NotAFolder));
    let through = list(&guest.taker, &offer, &at(&["to-folder"])).await;
    assert_eq!(through, Ok(BTreeMap::new()));
    let below = list(&guest.taker, &offer, &at(&["in"])).await;
    let below = below.expect("listed");
    assert!(matches!(below["up"].what, What::File { length: 5, .. }));
    for name in ["out", "out-in-full", "proc", "itself", "gone"] {
        let opened = list(&guest.taker, &offer, &at(&[name])).await;
        assert_eq!(opened, Err(NotListed::Absent), "{name}");
    }
}

/// The system's own files, among which are links that lead around any folder they are in.
#[tokio::test(start_paused = true)]
async fn the_systems_own_links_lead_nowhere() {
    let (owner, guest) = session().await;
    let offer = shared(&owner, &guest, Path::new("/")).await;
    let entries = list(&guest.taker, &offer, &at(&["proc", "self"])).await;
    let entries = entries.expect("listed");
    assert_eq!(entries["root"].what, What::Astray);
    assert_eq!(entries["cwd"].what, What::Astray);
    let through = list(&guest.taker, &offer, &at(&["proc", "self", "root"])).await;
    assert_eq!(through, Err(NotListed::Absent));
}

/// A name that is a folder one moment, and a link out the next.
#[tokio::test]
async fn a_folder_changed_for_a_link_as_it_is_asked_for_gives_nothing_from_outside() {
    let disk = tempfile::tempdir().expect("a folder");
    let (root, outside) = (disk.path().join("shared"), disk.path().join("private"));
    for folder in [root.join("a/b"), root.join("spare"), outside.join("b")] {
        fs::create_dir_all(folder).expect("made");
    }
    fs::write(root.join("a/b/mine"), b"").expect("written");
    fs::write(outside.join("b/secret"), b"").expect("written");
    symlink("../private", root.join("link")).expect("linked");
    let done = Arc::new(AtomicBool::new(false));
    let changing = std::thread::spawn({
        let (done, a, link) = (done.clone(), root.join("a"), root.join("link"));
        move || {
            let mut changes = 0;
            while !done.load(Ordering::SeqCst) {
                let swap = rustix::fs::RenameFlags::EXCHANGE;
                let cwd = rustix::fs::CWD;
                rustix::fs::renameat_with(cwd, &a, cwd, &link, swap).expect("swapped");
                changes += 1;
            }
            changes
        }
    });
    let (owner, guest) = session().await;
    let offer = shared(&owner, &guest, &root).await;
    let (mut listed, mut not) = (0, 0);
    for _ in 0..3000 {
        match list(&guest.taker, &offer, &at(&["a", "b"])).await {
            Ok(entries) => {
                assert_eq!(names(&entries), ["mine"]);
                listed += 1;
            }
            Err(NotListed::Absent) => not += 1,
            Err(why) => panic!("{why}"),
        }
    }
    done.store(true, Ordering::SeqCst);
    let changes = changing.join().expect("changed");
    assert!(
        listed > 0 && not > 0 && changes > 100,
        "{listed} listed, {not} not, {changes} changes"
    );
}

/// A folder with more in it than is read ahead, half listed.
async fn half_listed(
    guest: &Guest<Memory>,
    offer: &Description,
    folder: &Path,
    address: &Address,
) -> portal_files::Listing<Memory> {
    for n in 0..2000 {
        fs::write(folder.join(format!("mine-{n}")), b"").expect("written");
    }
    let listing = within(guest.taker.list(offer, address)).await;
    let mut listing = listing.expect("asked");
    let first = within(listing.page(1)).await.expect("listed");
    assert!(first.more);
    idle().await;
    listing
}

/// How many more entries come, none of which is a secret, and how it ends.
async fn rest(listing: &mut portal_files::Listing<Memory>) -> (usize, Result<(), NotListed>) {
    let mut came = 0;
    loop {
        let page = match within(listing.page(50)).await {
            Ok(page) => page,
            Err(why) => return (came, Err(why)),
        };
        for entry in &page.entries {
            let name = entry.name.to_string();
            assert!(name.starts_with("mine-"), "{name}");
        }
        came += page.entries.len();
        if !page.more {
            return (came, Ok(()));
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_folder_that_is_moved_out_as_it_is_listed_is_listed_no_further() {
    let disk = tempfile::tempdir().expect("a folder");
    let (root, outside) = (disk.path().join("shared"), disk.path().join("private"));
    fs::create_dir_all(root.join("in")).expect("made");
    let (owner, guest) = session().await;
    let offer = shared(&owner, &guest, &root).await;
    let mut listing = half_listed(&guest, &offer, &root.join("in"), &at(&["in"])).await;
    fs::rename(root.join("in"), &outside).expect("moved");
    for n in 0..2000 {
        fs::write(outside.join(format!("secret-{n}")), b"").expect("written");
    }
    let (came, ended) = rest(&mut listing).await;
    assert_eq!(ended, Err(NotListed::Absent));
    assert!(came < 500, "{came} came");

    // Another folder is at its address now, and isn't taken for it.
    fs::rename(&outside, disk.path().join("other")).expect("moved");
    fs::create_dir(root.join("in")).expect("made");
    let mut listing = half_listed(&guest, &offer, &root.join("in"), &at(&["in"])).await;
    fs::rename(root.join("in"), &outside).expect("moved");
    fs::create_dir(root.join("in")).expect("made");
    assert_eq!(rest(&mut listing).await.1, Err(NotListed::Absent));
}

#[tokio::test(start_paused = true)]
async fn an_offered_folder_that_was_deleted_is_absent_and_not_empty() {
    let disk = tempfile::tempdir().expect("a folder");
    let root = disk.path().join("shared");
    fs::create_dir(&root).expect("made");
    let (owner, guest) = session().await;
    let offer = shared(&owner, &guest, &root).await;
    let empty = list(&guest.taker, &offer, &at(&[])).await;
    assert_eq!(empty, Ok(BTreeMap::new()));
    fs::remove_dir(&root).expect("removed");
    let gone = list(&guest.taker, &offer, &at(&[])).await;
    assert_eq!(gone, Err(NotListed::Absent));
}

#[tokio::test(start_paused = true)]
async fn a_file_that_goes_as_its_folder_is_listed_is_left_out() {
    let disk = tempfile::tempdir().expect("a folder");
    let (owner, guest) = session().await;
    let offer = shared(&owner, &guest, disk.path()).await;
    let mut listing = half_listed(&guest, &offer, disk.path(), &at(&[])).await;
    for n in (0..2000).step_by(2) {
        fs::remove_file(disk.path().join(format!("mine-{n}"))).expect("removed");
    }
    let (came, ended) = rest(&mut listing).await;
    assert_eq!(ended, Ok(()));
    assert!((800..1500).contains(&came), "{came} came");
}

/// The kernel gives up on a way with `..` in it where anything is moved meanwhile, and says to try again.
#[tokio::test]
async fn a_link_that_goes_up_is_followed_while_other_things_are_moved() {
    let disk = tempfile::tempdir().expect("a folder");
    let (root, moving) = (disk.path().join("shared"), disk.path().join("moving"));
    fs::create_dir_all(root.join("a")).expect("made");
    fs::create_dir_all(&moving).expect("made");
    symlink("a/../a/../a/../a/../a", root.join("up")).expect("linked");
    let done = Arc::new(AtomicBool::new(false));
    let changing = std::thread::spawn({
        let done = done.clone();
        move || {
            while !done.load(Ordering::SeqCst) {
                fs::rename(&moving, moving.with_extension("x")).expect("moved");
                fs::rename(moving.with_extension("x"), &moving).expect("moved");
            }
        }
    });
    let (owner, guest) = session().await;
    let offer = shared(&owner, &guest, &root).await;
    let mut failed = Vec::new();
    for _ in 0..3000 {
        failed.extend(list(&guest.taker, &offer, &at(&["up"])).await.err());
    }
    done.store(true, Ordering::SeqCst);
    changing.join().expect("moved");
    assert_eq!(failed, []);
}

#[test]
fn only_a_folder_can_be_offered() {
    let disk = tempfile::tempdir().expect("a folder");
    fs::write(disk.path().join("file"), b"").expect("written");
    assert!(Folder::at(disk.path().join("file")).is_err());
    assert!(Folder::at(disk.path().join("gone")).is_err());
    assert!(Folder::at(disk.path()).is_ok());
}
