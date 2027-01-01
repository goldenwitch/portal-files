<!-- SPDX-License-Identifier: BUSL-1.1 -->
# Get a file

An application gets a file from a folder that another computer offers, and saves it on this one. A file that was cut off
can be gone on with, after a restart too.

Start with [Look through a folder](look-through-a-folder.md), which gives you a `Taker`, the offer's `Description`, and
the `Entry` of the file that the person chose. All the code here runs on the taker. The giver's application only keeps
the folder offered.

## Save it

1. Make the file's address, from the address of the folder that was listed: `folder.join(&entry.name)`.
2. Make a `Saving`, from the folder to save in and the name to save by: `Saving::new("/home/ana/Downloads",
   entry.name.clone())`.
3. Ask for the file with `Taker::get`. `Saving::want` says which part to ask for: at first, the whole file.
4. Give the `Getting` that comes back to `Saving::save`.

This does the last two. It also goes on with a file that [was cut off](#go-on-with-one-that-was-cut-off):

```rust
use contracts_behaviors::Session;
use portal_files::{Address, Description, NotGot, NotSaved, Saved, Saving, Taker, Want};

/// The most bytes that this application saves of one file.
const MOST: u64 = 1 << 40;

async fn save<S: Session>(
    taker: &Taker<S>,
    offer: &Description,
    address: &Address,
    saving: &mut Saving,
) -> Result<Saved, NotSaved> {
    // An earlier save can have finished as it was stopped.
    if let Some(saved) = saving.saved().await? {
        return Ok(saved);
    }
    let mut getting = taker.get(offer, address, saving.want(), MOST).await;
    if matches!(getting, Err(NotGot::Changed)) {
        // The file is another now, so this starts over.
        getting = taker.get(offer, address, Want::Whole, MOST).await;
    }
    let getting = getting.map_err(NotSaved::NotGot)?;
    let length = getting.length();
    let far = |far| match length {
        Some(length) => println!("{far} bytes of {length}"),
        None => println!("{far} bytes"),
    };
    saving.save(getting, far).await
}

/// Tells the person what is wrong with the file.
fn report(saved: &Saved) {
    for gap in &saved.gaps {
        println!("{} bytes at {} couldn't be read", gap.length, gap.at);
    }
    if saved.changed {
        println!("the file was being changed: get it again");
    }
}
```

- **To stop,** drop the future of `Saving::save`, as `tokio::select!` does with the branches that lose.
- **`MOST` limits the whole file,** also when only the rest of it is asked for. The giver can't tell the length of some
  files, such as long ones in `/proc`. `length` is `None` for these, and one that goes on past `MOST` ends there, as
  `TooLong`.

## What a `Saving` goes through

```mermaid
stateDiagram-v2
    state "save is running" as running
    [*] --> Nothing: new
    Nothing --> running: save
    running --> [*]: save returns Saved
    running --> Coming: save fails, or is dropped
    Coming --> running: save
    running --> Saved: save is dropped as it finishes
    Saved --> [*]: saved returns Saved
    running --> Nothing: nothing of the file is left
    Coming --> Nothing: discard, or the disk lost it
```

| At rest | On this computer's disk | What the application can do |
| --- | --- | --- |
| **Nothing** | nothing | Save the whole file. |
| **Coming** | a file such as `beach.jpg.5f0c3a9e71d2b846.part`, in the folder to save in | [Go on](#go-on-with-one-that-was-cut-off), [keep](#go-on-after-a-restart) or `discard`. |
| **Saved** | the whole file, by its name | Ask `Saving::saved` where it is. `saved` says so once. `discard` forgets the file and leaves it there. |

- **After an error,** `Saving::part` tells the two states apart: the `.part` file's path in **Coming**, and `None` in
  **Nothing**. In **Nothing**, someone deleted the `.part` file, or this computer's disk couldn't make it or lost it,
  and the next `save` starts over.
- **Drop the `Saving` once it has returned `Saved`.** Another `save` with it would get the file a second time.
- **Drop a `Saving` before that only when you have kept or discarded it.** Dropping it leaves the `.part` file on the
  disk, and a new `Saving` begins one of its own.
- **`from_bytes`** makes a `Saving` in [the state that this computer's disk shows](#go-on-after-a-restart).

[How a file is saved](../design/saving.md) has the steps inside each of these.

## What the saved file is like

| Of the original | In the saved file |
| --- | --- |
| Contents | The same, with zeros for each part that the giver couldn't read. `gaps` lists those parts. |
| Time of last change | The same, as exactly as this computer's file system can store it. |
| Permissions | Those that this computer gives to a new file. |
| Name | The same, where it can be. `renamed` says when it is another, and `path` where the file is. |

| When the name | Linux | Windows |
| --- | --- | --- |
| is taken in that folder | `beach (2).jpg` | `beach (2).jpg` |
| isn't one that the system can have | every name is kept | `notes: today?` becomes `notes%3A today%3F` |
| is too long | cut before the extension | cut before the extension |

**On a failing disk,** the giver passes over what it can't read, 4,096 bytes at a time. After 16 MiB in a row, the file
ends as `Unreadable`. The next `save` goes on after those, and doesn't try them again. To try the gaps again, get the
file with a new `Saving`.

## Go on with one that was cut off

Keep the `Saving` for as long as the person may still want the file, and call the same `save` again after an error or a
stop. In a new session, use that session's `Taker`. The giver's application offers the folder again there, and sends the
new description.

`want` now asks for the rest, on condition that the file still has the etag that it had. If the etag is another, `get`
fails with `Changed`. The `.part` file is deleted when you pass `Saving::save` a `Getting` of the whole file.

## Go on after a restart

`Saving::keep` makes sure that the disk has what came, and returns bytes for the application to store.
`Saving::from_bytes` makes them a `Saving` again. `keep` can't be called while `save` runs, so `save_and_keep` stops the
save each minute, stores the bytes and goes on. It returns `None` if `closing` turns true before the file is saved:

```rust
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::Path;
use std::time::Duration;

use portal_files::{NotSaved, Saved, Saving};
use tokio::sync::watch;

/// `save` is the function above, as `async |saving| save(&taker, &offer, &address, saving).await`.
async fn save_and_keep(
    saving: &mut Saving,
    stored: &Path,
    closing: &mut watch::Receiver<bool>,
    mut save: impl AsyncFnMut(&mut Saving) -> Result<Saved, NotSaved>,
) -> Result<Option<Saved>, NotSaved> {
    loop {
        let closes = tokio::select! {
            saved = save(saving) => {
                let saved = saved?;
                // There are no bytes yet if this took less than a minute.
                let _ = fs::remove_file(stored);
                return Ok(Some(saved));
            }
            () = tokio::time::sleep(Duration::from_secs(60)) => false,
            _ = closing.wait_for(|closing| *closing) => true,
        };
        let bytes = saving.keep().await?;
        if saving.part().is_some() {
            store(stored, &bytes)?;
        }
        if closes {
            // The save can have finished as it was stopped.
            let saved = saving.saved().await?;
            if saved.is_some() {
                let _ = fs::remove_file(stored);
            }
            return Ok(saved);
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

/// What to go on with when the application has started again, or none if the `.part` file isn't there.
async fn take_up(stored: &Path) -> io::Result<Option<Saving>> {
    let saving = Saving::from_bytes(&fs::read(stored)?).await?;
    Ok(saving.part().is_some().then_some(saving))
}
```

- **If `take_up` returns `None`,** the disk that had the `.part` file may not be plugged in. Ask the person before you
  start over, and leave the stored bytes as they are until then.
- **Store with the bytes where the file comes from:** which offer, and each name in its address, from `Name::as_bytes`.
  The bytes say only where the file goes, and are for this computer.
- **Store the bytes after an error too,** if the application may close before it goes on. `save_and_keep` returns the
  error without doing so, and what came since the last `keep` is got again.
- **Killed before the first `keep`,** the application leaves a `.part` file that nothing goes on with, and starts over.
- **Call `discard` before you delete the bytes** of a file that isn't wanted any more. Only the bytes say where the
  `.part` file is.
- **A file can come twice:** if the application is killed after the file was saved, and before the bytes were deleted,
  it gets the file again, as `beach (2).jpg`.

| What `from_bytes` finds | What it returns |
| --- | --- |
| The `.part` file, with all that was kept | **Coming**, from the last `keep` on |
| The file by its name, if it was **Saved** when it was kept | **Saved** |
| Neither, or a file that is shorter than it was | **Nothing** |
| A `.part` file that another `Saving` has, as when the application was started twice | An error of the kind `WouldBlock`. Some network disks can't tell. |
| Bytes that are damaged, or from a version of the library that this one can't read | An error of the kind `InvalidData`. Make a new `Saving`. |
| A `.part` file that the system can't open | The system's error. The bytes are good for another try. |

## Offer the contents of one file

What a giver offers needn't be on its disk. An application offers the contents of one file, such as a download as it comes, by
saying how to read them:

```rust
use std::io::Read;

use portal_files::{Contents, Giver, NotRead, Offer, Source};

/// Bytes that come once, in their order.
struct Download(Box<dyn Read + Send>, u64);

impl Contents for Download {
    fn read_at(&mut self, into: &mut [u8], at: u64) -> Result<usize, NotRead> {
        if at != self.1 {
            return Err(NotRead::Ended("it has gone by".to_owned()));
        }
        let read = self.0.read(into).map_err(|why| NotRead::Ended(why.to_string()))?;
        self.1 += read as u64;
        Ok(read)
    }
}

fn pass_on(giver: &Giver, download: Box<dyn Read + Send>, length: Option<u64>) -> Offer {
    giver.offer(&Source::contents(Download(download, 0), length), "tool.zip")
}
```

The taker gets it at `Address::offer()`, as it gets any other file. This works on Windows too.

- **`NotRead::Ended` ends the get,** and the taker is told why. Contents that end before the `length` that was said do too.
- **`NotRead::Here` leaves a gap,** and what comes after is read, as from a disk with a bad sector.
- **A taker can go on from where it was cut off,** within the same offer, if `read_at` can read there.

## Without saving it

To show a file or send it on, call `Getting::next` until it returns `None`. Each `Piece` is `Data`, or a `Gap` that the
giver couldn't read. The giver reads about eight megabytes ahead at most, and then waits for the application.

To get a file only if it has changed, ask with `Want::Unless` and the etag of what you have. If the etag is still the
same, `get` fails with `Same`.

## If the file changes meanwhile

| On the giver, the file is | What comes |
| --- | --- |
| written to | Some of the old and some of the new. `changed` and `was_changed` say so at the end, unless the file has the length and the time that it had. |
| deleted, or replaced by another file | The old file, whole |
| moved or renamed | `Absent`, since the file may be outside the offered folder now |
| deleted or replaced, and has another name still, such as a backup's | `Absent` |

## When it fails

| `NotGot` | What the application can do |
| --- | --- |
| `Changed` | Get the whole file, as `save` does. |
| `Lost` | Go on in a new session, with the description from that session. |
| `TooLong` | Ask the person, and go on with a higher limit. |
| `Same` | Use what it has. |
| Any other | Show the error to the person. It prints as the reason, in words. Once the cause is fixed, go on with the same `Saving`. |

| `NotSaved` | What the application can do |
| --- | --- |
| `NotGot` | As above, for the reason inside. |
| `Here` | Show the system's error to the person. Go on once there is room on this computer's disk, or the folder can be written to. |
| `NotTheRest` | Ask with `Saving::want`: this `Getting` is of another file, or of another part. |

A connection that drops for a while is no error: the file goes on coming when Portal has it back. A `get` that only
waits may have no room: a session has [room for sixteen](look-through-a-folder.md#list-it) listings and gets that aren't
dropped.
