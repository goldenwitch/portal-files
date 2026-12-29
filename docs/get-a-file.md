<!-- SPDX-License-Identifier: BUSL-1.1 -->
# Get a file

A person gets a file from another computer, and saves it on their own. This says how an application gives them that, and
what the library does on each computer. It goes on from [looking through a folder](look-through-a-folder.md), which says
how to set up, how a folder is offered, and how the person comes to choose a file in it. [The
vocabulary](../design/vocabulary.md) defines the words.

The giver's application does nothing for this: a folder that is offered can be listed, and its files can be got.

## Save it

```rust
use std::path::PathBuf;

use contracts_behaviors::Session;
use portal_files::{Address, Description, Entry, NotSaved, Saving, Taker};

/// The most bytes that this application saves of one file.
const MOST: u64 = 1 << 40;

async fn save<S: Session>(
    taker: &Taker<S>,
    offer: &Description,
    folder: &Address,
    entry: &Entry,
) -> Result<PathBuf, NotSaved> {
    let mut saving = Saving::new("/home/ana/Downloads", entry.name.clone());
    let address = folder.join(&entry.name);
    let getting = taker.get(offer, &address, saving.want(), MOST).await;
    let getting = getting.map_err(NotSaved::NotGot)?;
    let length = getting.length();
    let saved = saving.save(getting, |far| match length {
        Some(length) => println!("{far} bytes of {length}"),
        None => println!("{far} bytes"),
    });
    let saved = saved.await?;
    for hole in &saved.holes {
        println!("{} bytes at {} couldn't be read", hole.length, hole.at);
    }
    if saved.changed {
        println!("the file was being changed: get it again");
    }
    Ok(saved.path)
}
```

- **Until all of it has come, the file is called `beach.jpg.part`.** It then gets its name, once it is on the disk, and
  the time that it was last changed there.
- **Nothing in the folder is written over.** Where something is called `beach.jpg` already, the new file is `beach
  (2).jpg`. `renamed` says so, and `path` is where it is.
- **A name that Windows can't have is written with `%` codes there:** `notes: today?` becomes `notes%3A today%3F`. That
  is `renamed` too.
- **What the giver can't read is zeros,** in its place, so the rest of the file is where it belongs. `holes` says where.
  The giver passes over 4,096 bytes at a time. After 16 MiB in a row that it can't read, it takes the disk to have
  stopped, and the file ends as `Unreadable`.
- **The application says how much it takes at most.** A file that is longer isn't begun. One whose length the giver can't tell, such as some of
  the kernel's own, ends when it has sent that much. The error is `TooLong`.
- **To stop, the application drops what `save` returned.** The giver stops sending.

## Go on with one that was cut off

An application keeps the `Saving` for as long as the person may still want the file. After a lost session, a full disk
or a person who stopped it, the same `Saving` goes on, in a new session too:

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
- **What came stays on the disk** as `beach.jpg.part` when a `Saving` is dropped, and a new one doesn't take it up.
  `discard` deletes it.

## Without saving it

`Getting::next` gives the pieces themselves, for an application that shows a file or sends it on. Each is `Data`, or a
`Gap` of some length. The giver reads no more than about a megabyte ahead of what the application takes, so a slow
application slows the giver, and neither has the whole file in memory.

`Want::Unless` asks for a file only if its etag is another than the one that the application has. If it isn't, the
answer is `Same`.

## If the file changes meanwhile

- **Written to:** what comes can be some of the old and some of the new. `was_changed`, and `changed` in what is saved,
  say so at the end.
- **Replaced by another file, or deleted:** the old one comes to its end, whole. Most programs save a file in this way.
- **Moved to another folder:** it ends as `Absent`, since that folder may not be offered.

## When it isn't got

| | |
| --- | --- |
| `Unoffered` | The giver doesn't offer it any more, or never did in this session. |
| `Absent` | Nothing is there, or only a link that can't be followed. Or the file was moved from there as it was read. |
| `NotAFile` | It is a folder, or something else that has no contents, such as a device. |
| `Unreadable` | The giver can't read it, or any more of it, and says why. |
| `Same`, `Changed` | It has the etag that was not wanted, or hasn't the one that was. |
| `TooLong` | It has more bytes than the application said. |
| `Lost` | The session ended. |
| `Fault` | The giver's library sent something that this one doesn't take, such as more than the length that it said. |

`save` fails with one of these in `NotGot`, or with `Here` and the system's own error where this computer can't write
the file.

A connection that is lost for a while ends nothing: the file waits, and goes on coming when Portal has it back. Eight
files can be got at once in one session, and the next waits until one of those has ended or is dropped.
