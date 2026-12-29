<!-- SPDX-License-Identifier: BUSL-1.1 -->
# Look through a folder

A person sees what is in a folder on another computer, and in the folders in it. This says how an application gives them
that, and what the library does on each computer. [The vocabulary](../design/vocabulary.md) defines the words, and
[`sharing`](../sharing) is an application that does it.

## On the giver's computer

The application offers a folder, and sends the taker's application the offer's description, in a message of its own:

```rust
use portal_files::{Folder, Giver, Offer};

fn share(giver: &Giver) -> std::io::Result<(Offer, Vec<u8>)> {
    let folder = Folder::at("/srv/photos")?;
    let offer = giver.offer(&folder, "Photos");
    let description = offer.description().to_bytes();
    Ok((offer, description))
}
```

- There is one `Giver` for each session. Its bindings go with the application's own as it starts its side.
- The folder is offered until the `Offer` is dropped. That ends what the taker is doing in it, too.
- One `Folder` can be offered in several sessions, by the `Giver` of each.
- A folder can be offered from Linux 5.6 or later.

## On the taker's computer

The application lists the folder, and shows each entry as it comes:

```rust
use contracts_behaviors::Session;
use portal_files::{Address, Description, NotListed, Taker, What};

async fn show<S: Session>(taker: &Taker<S>, description: &[u8]) -> Result<(), NotListed> {
    let Ok(photos) = Description::from_bytes(description) else {
        return Err(NotListed::Fault);
    };
    println!("{}", photos.name());
    let mut listing = taker.list(&photos, &Address::offer()).await?;
    while let Some(entry) = listing.next().await? {
        match entry.what {
            What::Folder => println!("{}/", entry.name),
            What::File { length, .. } => println!("{}, {length} bytes", entry.name),
            What::Other | What::Astray => println!("{}, which can't be opened", entry.name),
            What::Unreadable(why) => println!("{}: {why}", entry.name),
        }
    }
    Ok(())
}
```

When the person opens a folder in it, the application lists that one, at the address of the first joined with its name:

```rust
use portal_files::{Address, Entry};

fn opened(shown: &Address, entry: &Entry) -> Address {
    shown.join(&entry.name)
}
```

- **Entries come one at a time,** in the order that the giver's system has them, which is no useful one to a person. The
  application sorts them.
- **The giver reads no more than a few hundred entries ahead** of what the application has taken. Dropping the `Listing`
  stops it.
- **A listing is of one moment.** It isn't kept up to date, so the application lists the folder again to see what has
  changed.
- **Eight folders can be listed at once** in one session. The next waits until one of those is done with.

## What an entry says

| | |
| --- | --- |
| `Folder` | It can be listed. |
| `File` | Its length, when it was last changed, and its etag. |
| `Other` | Something that is neither, such as a device. It can't be opened. |
| `Astray` | A link that leads outside the offer, or to nothing. It can't be opened. |
| `Unreadable` | The giver couldn't look at it, and says why. The rest of the folder still comes. |

- **A link is listed as what it leads to,** with `link` set, and can be opened as that. It is followed as if the offered
  folder were the root of the disk: with `/srv/photos` offered, a link to `/2024` leads to `/srv/photos/2024`.
- **A name is bytes,** which on Linux need not be text. The application compares and joins names as they are. As it
  shows one, the library puts `�` for what isn't text, and for what would move a terminal's cursor or turn the text
  around it, so two names can look alike.
- **An etag** changes when the file's length or its time does, or when another file takes its place. Renaming the file
  keeps it.

## When there is no list

`list` and `next` say why:

| | |
| --- | --- |
| `Unoffered` | The giver doesn't offer it any more, or never did in this session. |
| `Absent` | Nothing is there now, or only a link that can't be followed. |
| `NotAFolder` | It is something else now, such as a file. |
| `Unreadable` | The giver can't read it, or the rest of it, and says why. The entries before that are good. |
| `Lost` | The session ended. The application needs a new session, and a new description. |
| `Fault` | The giver's library sent something that this one doesn't take, such as a name with a slash in it. |

A connection that is lost for a while ends nothing: the entries wait, and go on coming when Portal has it back.
