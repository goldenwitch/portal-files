<!-- SPDX-License-Identifier: BUSL-1.1 -->
# Pass on a stream

A person at one computer gives another a file that isn't on a disk: a download as it comes, or a file that they picked in a
browser. This says how an application passes it on without storing it first. Either computer can run Windows or Linux. [Looking
through a folder](look-through-a-folder.md#set-up) says how to set up.

## On the giver's computer

The application offers what it reads the bytes from, and sends the taker's application the offer's description, in a message of
its own. That message has to say that it is a stream, since a description doesn't:

```rust
use std::io::Read;

use portal_files::{Giver, Offer, Source};

/// `length` is none where the download doesn't say it.
fn pass_on(giver: &Giver, download: impl Read + Send + 'static, length: Option<u64>) -> Offer {
    giver.offer(&Source::stream(download, length), "tool.zip")
}
```

- **It comes once.** Whoever asks for it again, in this session or another, gets `Unreadable`. To send it again, the application
  offers a new stream.
- **A read can wait for bytes,** and holds nothing else up but the get that it is for. At most eight reads go on at once in one
  session, those of folders included. A read that has begun isn't stopped when the offer is dropped, and a Tokio runtime waits for
  it as it ends. So the application makes the read end once the bytes aren't wanted, as by closing the connection.
- **What the download says goes wrong is what the taker is told.**

## On the taker's computer

The stream is the offer itself, so its address is `Address::offer()`, and the application chooses the name to save it by:

```rust
use contracts_behaviors::Session;
use portal_files::{Address, Description, Name, NotSaved, Saved, Saving, Taker};

async fn save<S: Session>(
    taker: &Taker<S>,
    offer: &Description,
    downloads: &str,
    name: Name,
) -> Result<Saved, NotSaved> {
    let mut saving = Saving::new(downloads, name);
    let getting = taker.get(offer, &Address::offer(), saving.want(), 1 << 40).await;
    let saved = saving.save(getting.map_err(NotSaved::NotGot)?, |far| println!("{far} bytes"));
    let saved = saved.await;
    if saved.is_err() {
        // A stream can't be gone on with, so what came of it is of no more use.
        let _ = saving.discard().await;
    }
    saved
}
```

- **It is saved only if all of it came.** One that breaks off, or has another length than was said, ends as `Unreadable`, and has no
  gaps.
- **`get` returns once 64 KiB have come,** or all of a shorter one. From then on, what comes is passed on as it does.
