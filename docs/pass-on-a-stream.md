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

**Say the length wherever it is known.** With it, a stream that stops early, or goes on for longer, is never taken for whole.
Without it, the library can only go by how the stream ends. One that stops early and says nothing of it then passes for whole, as
the output of a program that was killed does. So where the length isn't known, `download` has to fail if it ended badly.

- **With a length, it is read once more after its last byte,** to hear whether there is more, or whether what checks the bytes found
  them bad. So it has to end there. A connection that stays open doesn't, and `download.take(length)` does.
- **It comes once.** Whoever asks for it again, in this session or another, gets `Unreadable`, also where the first had set too low a
  limit on its bytes. To send it again, the application offers a new stream.
- **A read can wait for bytes.** Eight reads go on at once in one session, those of folders included. So eight streams that give
  nothing hold up everything else in the session, and an application offers fewer at once.
- **A read that has begun isn't stopped** when the offer is dropped, and a Tokio runtime waits for it as it ends. So the application
  makes it end once the bytes aren't wanted, as by closing the connection. Between reads, the stream is let go of once the taker stops
  or goes on, or the session ends.
- **The taker is told how it failed,** in the words that the stream gave.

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
    if let Err(NotSaved::NotGot(_)) = saved {
        // The rest of it can't be had any more.
        let _ = saving.discard().await;
    }
    saved
}
```

- **One that breaks off ends as `Unreadable`,** as does one of another length than was said. It has no gaps.
- **After `Here`, all of it may have come,** and only its name be missing, as when the folder can't be written to. Keep the `Saving`,
  see to what the error says, and call `saving.saved()`, which tries again.
- **`get` returns once 64 KiB have come,** or all of a shorter one. From then on, what comes is passed on as it does.
