<!-- SPDX-License-Identifier: BUSL-1.1 -->
# Get a file

A person gets a file from another computer, and saves it on their own. This says how an application gives them that, and
what the library does on each computer. It goes on from [looking through a folder](look-through-a-folder.md), which says
how to set up, how a folder is offered, and how the person comes to choose a file in it. [The
vocabulary](../design/vocabulary.md) defines the words.

The giver's application does nothing for this: a folder that is offered can be listed, and its files can be got.

## Save it

```rust
use contracts_behaviors::Session;
use portal_files::{Address, Description, NotSaved, Saved, Saving, Taker};

/// The most bytes that this application saves of one file.
const MOST: u64 = 1 << 40;

async fn save<S: Session>(
    taker: &Taker<S>,
    offer: &Description,
    address: &Address,
    saving: &mut Saving,
) -> Result<Saved, NotSaved> {
    let getting = taker.get(offer, address, saving.want(), MOST).await;
    let getting = getting.map_err(NotSaved::NotGot)?;
    let length = getting.length();
    let saved = saving.save(getting, |far| match length {
        Some(length) => println!("{far} bytes of {length}"),
        None => println!("{far} bytes"),
    });
    let saved = saved.await?;
    for gap in &saved.gaps {
        println!("{} bytes at {} couldn't be read", gap.length, gap.at);
    }
    if saved.changed {
        println!("the file was being changed: get it again");
    }
    Ok(saved)
}
```

For a file that was listed, the address is the folder's joined with the entry's name, and the application makes the
`Saving` from the folder on this computer and that name: `Saving::new("/home/ana/Downloads", entry.name.clone())`.

- **Until all of it has come, the file has a name such as `beach.jpg.5f0c3a9e71d2b846.part`,** which no other file gets.
  `Saving::part` says where it is. Once all of it is on the disk, it gets its name. The saved file has the original's time of last change. The original's permissions aren't copied.
- **Nothing in the folder is written over.** Where something is called `beach.jpg` already, the new file is `beach
  (2).jpg`. `renamed` says so, and `path` is where it is.
- **A name that Windows can't have is written with `%` codes there:** `notes: today?` becomes `notes%3A today%3F`. That
  is `renamed` too, and so is a name that is cut because it is too long for this computer.
- **What the giver can't read is zeros,** in its place, so the rest of the file is where it belongs. `gaps` says where,
  and `Saving::gaps` does for one that was cut off. The giver passes over 4,096 bytes at a time. After 16 MiB in a row
  that it can't read, it takes the disk to have stopped, and the file ends as `Unreadable`.
- **The application says how much it takes at most.** That counts the whole file, also when only the rest is asked for.
  A longer one isn't begun. One whose length the giver can't tell, such as some of the kernel's own, ends before it
  would pass that. The error is `TooLong`.
- **To stop, the application drops the future of `Saving::save`** before it is done, as `tokio::select!` does. The giver
  stops sending.

## Go on with one that was cut off

An application keeps the `Saving` for as long as the person may still want the file. After a full disk, a lost session
or a person who stopped it, the same `Saving` goes on. In a new session, that is with the description of the offer in
that session:

```rust
use contracts_behaviors::Session;
use portal_files::{Address, Description, NotGot, NotSaved, Saved, Saving, Taker, Want};

async fn go_on<S: Session>(
    taker: &Taker<S>,
    offer: &Description,
    address: &Address,
    saving: &mut Saving,
) -> Result<Saved, NotSaved> {
    let mut getting = taker.get(offer, address, saving.want(), 1 << 40).await;
    if matches!(getting, Err(NotGot::Changed)) {
        // What there is can't be gone on with, so this starts over.
        getting = taker.get(offer, address, Want::Whole, 1 << 40).await;
    }
    let getting = getting.map_err(NotSaved::NotGot)?;
    saving.save(getting, |_| {}).await
}
```

- **`want` asks for the rest, if the file still has the etag** that it had. If it hasn't, the giver says `Changed` and
  sends nothing.
- **What was passed over stays so.** Going on doesn't try the gaps again. To do that, the application gets the whole
  file with a new `Saving`.
- **If this computer's disk didn't keep what was written,** as the system says at the end, the library deletes it, and the
  `Saving` starts over.
- **If the file can't be given its name,** as when the application may no longer write to the folder, `save` fails with
  `Here`. All of the file is still in the `.part` file, and the next `save` tries again. The `.part` file is in that same
  folder: if the folder was deleted, the `.part` file is gone too, and the `Saving` starts over.
- **If all of it had come as the application stopped it,** the file gets its name all the same. `Saving::saved` says where
  it is, once, without asking the giver, and so does the next `save`.
- **What came stays on the disk** in the `.part` file when a `Saving` is dropped, and a new one doesn't take it up.
  `discard` deletes it.

[How a file is saved](../design/saving.md) has charts of what can happen to a file that is being saved.

## Go on after the application has restarted

`Saving::keep` gives bytes to store, and `Saving::from_bytes` makes them a `Saving` again. The application chooses where
they are stored, and how often. Here that is each minute, and as the person closes it:

```rust
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::Path;
use std::time::Duration;

use contracts_behaviors::Session;
use portal_files::{Address, Description, NotGot, NotSaved, Saved, Saving, Taker, Want};
use tokio::sync::watch;

async fn save_and_keep<S: Session>(
    taker: &Taker<S>,
    offer: &Description,
    address: &Address,
    saving: &mut Saving,
    stored: &Path,
    closing: &mut watch::Receiver<bool>,
) -> Result<Option<Saved>, NotSaved> {
    loop {
        // It can have been saved as it was stopped.
        if let Some(saved) = saving.saved().await? {
            fs::remove_file(stored)?;
            return Ok(Some(saved));
        }
        let save = async {
            let mut getting = taker.get(offer, address, saving.want(), 1 << 40).await;
            if matches!(getting, Err(NotGot::Changed)) {
                getting = taker.get(offer, address, Want::Whole, 1 << 40).await;
            }
            saving.save(getting.map_err(NotSaved::NotGot)?, |_| {}).await
        };
        let closes = tokio::select! {
            saved = save => {
                let saved = saved?;
                // It isn't there if this took less than a minute.
                let _ = fs::remove_file(stored);
                return Ok(Some(saved));
            }
            () = tokio::time::sleep(Duration::from_secs(60)) => false,
            _ = closing.wait_for(|closing| *closing) => true,
        };
        store(stored, &saving.keep().await?)?;
        if closes {
            return Ok(None);
        }
    }
}

/// Stores `bytes` in place of what is stored, which stays whole until they are on the disk.
fn store(at: &Path, bytes: &[u8]) -> io::Result<()> {
    let new = at.with_extension("new");
    let mut file = File::create(&new)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    fs::rename(new, at)
}

/// What to go on with when the application has started again.
async fn take_up(stored: &Path) -> io::Result<Saving> {
    Saving::from_bytes(&fs::read(stored)?).await
}
```

- **A `Saving` can't be kept while it saves,** so the application stops it, as above, and asks for the rest.
- **It goes on from where it was kept.** What came after that is got again. The library has the disk keep what came before
  it gives the bytes, so that a power cut doesn't lose it.
- **If `keep` fails because the disk didn't keep it,** the library deletes what had come, and the `Saving` starts over.
- **Before the application deletes the bytes of a file that isn't wanted any more,** it calls `discard`, which deletes the
  `.part` file.
- **An application that is killed after the file was saved, and before it deleted the bytes,** gets it a second time, as
  `beach (2).jpg`.
- **The bytes are for the same computer,** and name the file and its folder. They don't say which offer or address it comes
  from, so the application stores that with them.

What `from_bytes` finds:

- **The `.part` file is gone, or shorter than it was:** the `Saving` starts over. `part` is none, and `want` asks for the
  whole file. A disk that isn't plugged in can look like that too, so an application that finds `part` to be none can ask
  the person before it goes on.
- **The file had its name as it was kept:** `saved` says where it is, if it is there still. If it isn't, the `Saving`
  starts over.
- **Another `Saving` has the `.part` file,** as when the application was started twice: that is an error, of the kind
  `WouldBlock`. Some file systems, such as some network disks, can't tell.
- **The bytes are not from `keep`, or are cut, or are from a version of the library that this one can't read:** that is an
  error of the kind `InvalidData`. The application makes a new `Saving`.
- **The system can't open the `.part` file,** as when the person may not write to it: that is its own error, and the bytes
  stay good for another try.

## Without saving it

`Getting::next` gives the pieces themselves, for an application that shows a file or sends it on. Each is `Data`, or a
`Gap` of some length. The giver reads no more than about eight megabytes ahead of what the application takes, so a slow
application slows the giver, and neither has the whole file in memory.

`Want::Unless` asks for a file only if its etag is another than the one that the application has. If it isn't, the
answer is `Same`.

## If the file changes meanwhile

- **Written to:** what comes can be some of the old and some of the new. `was_changed`, and `changed` in what is saved,
  say so at the end, unless the file has the length and the time that it had.
- **Deleted, or replaced by another file:** the old one comes to its end, whole.
- **Moved or renamed:** it ends as `Absent`, since it may not be in the offered folder any more. So does one that was
  deleted and has another name still, as when a program keeps the old file as a backup.

## When it isn't got

| | |
| --- | --- |
| `Unoffered` | The giver doesn't offer it any more, or never did in this session. |
| `Absent` | Nothing is there, or only a link that can't be followed. Or the file was moved from there as it was read. |
| `NotAFile` | It is a folder, or something else that has no contents, such as a device. |
| `Unreadable` | The giver can't read it, or any more of it, and says why. |
| `Same` | `Want::Unless` was asked for, and the file still has that etag. |
| `Changed` | The rest was asked for, and the file has another etag now. |
| `TooLong` | It has more bytes than the application said. |
| `Lost` | The session ended. The application needs a new session, and a new description. |
| `Fault` | The giver's library sent something that this one doesn't take, such as more than the length that it said. |

`save` fails with one of these in `NotGot`, with `Here` and the system's own error where this computer can't write the
file, or with `NotTheRest` where the `Getting` that it was given doesn't go on from what the `Saving` has.

A connection that is lost for a while ends nothing: the file waits, and goes on coming when Portal has it back. Sixteen
lists and gets go on at once in one session, and the next waits until one of those has ended or is dropped.
