<!-- SPDX-License-Identifier: BUSL-1.1 -->
# Look through a folder

A person sees what is in a folder on another computer, and in the folders in it. This says how an application gives them
that, and what the library does on each computer. [The vocabulary](../design/vocabulary.md) defines the words.

Only a computer with Linux 5.6 or later can offer a folder. The taker can run Windows or Linux.

## Set up

The two applications talk in a [Portal
Contracts](https://github.com/goldenwitch/portal-contracts/blob/main/docs/quick-start.md) contract of their own, and
Portal Files' conversations are part of it. [`sharing`](../sharing) has both sides of a small application, to copy from:

1. The application depends on `portal-files`, and on `contracts-behaviors` and `contracts-build` from the same source as
   `portal-files` does ([`Cargo.toml`](../sharing/Cargo.toml)). Outside this repository, that is `portal-files = { git =
   "https://github.com/goldenwitch/portal-files", branch = "main" }`.
2. Its contract includes Portal Files' twice, once for the offers of each computer, and has a message to carry a
   description, of `Description::LONGEST` bytes ([`sharing.contract`](../sharing/sharing.contract)). Its build says
   where the included contract comes from ([`build.rs`](../sharing/build.rs)).
3. Its community is minted with the settings that the whole contract needs, from `contracts_portal::session`
   ([the test over a portal](../sharing/tests/over_a_portal.rs)). Each `include` of Portal Files' needs a little over 16 MiB
   of the session's window for each side, which is all that Portal gives by default.
4. As it starts its side of a session, each application makes a `Giver` for its own offers, and passes
   `giver.bindings()` and `Taker::bindings()` with its own bindings. What running them returns has a field to make the
   `Taker` from, and `TakerContext` in its type ([`owner.rs`](../sharing/src/owner.rs), [`guest.rs`](../sharing/src/guest.rs)).

[The tests](../sharing/tests/look_through_a_folder.rs) run both sides in one program, over a session in memory.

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

- The folder is offered until the `Offer` is dropped. A listing that is under way then ends, after the entries that were
  already sent.
- One `Folder` can be offered in several sessions, by the `Giver` of each.

## On the taker's computer

The application lists the folder, and shows a page of it at a time:

```rust
use contracts_behaviors::Session;
use portal_files::{Address, Description, NotListed, Taker, What};

/// Shows the first hundred things in a folder, and says whether there are more.
async fn show<S: Session>(taker: &Taker<S>, description: &[u8]) -> Result<bool, NotListed> {
    let Ok(photos) = Description::from_bytes(description) else {
        return Err(NotListed::Fault);
    };
    println!("{}", photos.name());
    let mut listing = taker.list(&photos, &Address::offer()).await?;
    let page = listing.page(100).await?;
    for entry in page.entries {
        match entry.what {
            What::Folder => println!("{}/", entry.name),
            What::File { length, .. } => println!("{}, {length} bytes", entry.name),
            What::Other | What::Astray => println!("{}, which can't be opened", entry.name),
            What::Unreadable(why) => println!("{}: {why}", entry.name),
        }
    }
    Ok(page.more)
}
```

When the person opens a folder in it, the application lists that one, at the address of the first joined with its name:

```rust
use portal_files::{Address, Entry};

fn opened(shown: &Address, entry: &Entry) -> Address {
    shown.join(&entry.name)
}
```

- **`page` gives as many entries as the application asks for,** at most, and says whether there is another page. The
  application keeps the `Listing` to get that one, and drops it when the person has seen enough. The giver reads no more
  than a few hundred entries ahead.
- **`whole` gives all of them at once,** or `TooMany` if there are more than the application says that it takes. One
  that sorts the entries, or goes through all the folders in a folder, uses this.
- **Every call has a most,** because a folder can have more entries than the application has room for, and a giver can
  send entries without end. An application that goes through many folders counts them all together too.
- **Entries come in the order that the giver's system has them.**
- **A listing isn't kept up to date.** The application lists the folder again to see what has changed.
- **Sixteen lists and [gets](get-a-file.md) go on at once** in one session. The next waits until one of those has ended
  or is dropped. So an application that goes through all the folders in a folder finishes one `Listing` before it lists the folders that
  were in it: if it holds sixteen open and waits for another, it waits for good.
- **A link can lead back to a folder that it is in.** An application that goes through all the folders passes over
  entries with `link` set.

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
  shows one, the library puts `�` for what isn't text and for what would move a terminal's cursor or turn the text
  around it. So two names can look alike.
- **An etag** is made from the file's number on its disk, its length and its time. Renaming the file keeps it, and [how
  it works](../design/how-it-works.md#files-and-their-addresses) says what it can miss.

## When there is no list

`list`, `page` and `whole` say why:

| | |
| --- | --- |
| `Unoffered` | The giver doesn't offer it any more, or never did in this session. |
| `Absent` | Nothing is there now, or only a link that can't be followed. Or the folder was there, and was moved or deleted as it was listed: the entries before that are good. |
| `NotAFolder` | It is something else now, such as a file. |
| `Unreadable` | The giver can't read it, or the rest of it, and says why. The entries before that are good. Linux gives this for an address of more than 4,096 bytes. |
| `TooMany` | `whole` was asked for fewer than there are. |
| `Lost` | The session ended. The application needs a new session, and a new description. |
| `Fault` | The giver's library sent something that this one doesn't take, such as a name with a slash in it. |

A connection that is lost for a while ends nothing: the entries wait, and go on coming when Portal has it back.
