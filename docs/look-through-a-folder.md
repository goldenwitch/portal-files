<!-- SPDX-License-Identifier: BUSL-1.1 -->
# Look through a folder

An application shows a person what is in a folder on another computer, and in the folders in it. The computer that
offers the folder is the **giver**, and the one that looks through it is the **taker**. [The support
table](../README.md#what-the-library-does) says which systems can be each, and [the vocabulary](../design/vocabulary.md)
defines the other words.

1. Both applications [set up](#set-up) the library, in a session between them.
2. The giver's application [offers the folder](#offer-the-folder), and sends the taker's application a description of
   the offer.
3. The taker's application [lists the folder](#list-it) by that description, and then each folder that the person opens.

## Set up

The two applications talk in a [Portal
Contracts](https://github.com/goldenwitch/portal-contracts/blob/main/docs/quick-start.md) contract of their own, which
includes Portal Files' contract. [`sharing`](../sharing) has both sides of a small application, to copy from:

1. **Depend on** `portal-files`, `contracts-behaviors` and `contracts-build` ([`Cargo.toml`](../sharing/Cargo.toml)).
   Outside this repository, the first is `portal-files = { git = "https://github.com/goldenwitch/portal-files", branch =
   "main" }`. The other two come from the same source as in that `Cargo.toml`, so that your application and Portal Files
   share one copy.
2. **Include Portal Files' contract** in yours, once for each computer that offers folders, and add a message that
   carries a description, of `Description::LONGEST` bytes ([`sharing.contract`](../sharing/sharing.contract)). The build
   script says where the included contract comes from ([`build.rs`](../sharing/build.rs)).
3. **Mint the community** with the settings that your whole contract needs, from `contracts_portal::session` ([the test
   over a portal](../sharing/tests/over_a_portal.rs)). Each `include` of Portal Files' needs a little over 16 MiB of the
   session's window for each side, which is all that Portal gives by default.
4. **Bind both roles** as each side of a session starts, in a Tokio runtime: `giver.bindings()` of a new `Giver`, and
   `Taker::bindings()`. Make the `Taker` from what running the bindings returns ([`owner.rs`](../sharing/src/owner.rs),
   [`guest.rs`](../sharing/src/guest.rs)).

[The tests](../sharing/tests/look_through_a_folder.rs) run both sides in one program, over a session in memory. Such
tests also need `contracts-portal`, `tokio`, and the `testing` feature of `contracts-behaviors`. [Another
test](../sharing/tests/over_a_portal.rs) starts the two sides over real portals.

## Offer the folder

```rust
use portal_files::{Giver, Offer, Source};

fn share(giver: &Giver) -> std::io::Result<(Offer, Vec<u8>)> {
    let folder = Source::folder("/srv/photos")?;
    let offer = giver.offer(&folder, "Photos");
    let description = offer.description().to_bytes();
    Ok((offer, description))
}
```

The giver's application sends the description to the taker's application, in the message that their contract has for it.
The giver's library then answers what the taker asks for. The application keeps the `Offer` for as long as the taker may
use the folder: dropping the `Offer` ends every listing and [get](get-a-file.md) that uses it. An offer is for one
session: in the next one, the application offers the folder again, on the `Giver` of that session.

## List it

The taker's application asks for a `Listing`, and takes a page of entries at a time:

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
            What::File(file) => println!("{}, {} bytes", entry.name, file.length),
            What::Other | What::Astray => println!("{}, which can't be opened", entry.name),
            What::Unreadable(why) => println!("{}: {why}", entry.name),
        }
    }
    Ok(page.more)
}
```

When the person opens a folder, its address is the address of the folder that is shown, joined with the entry's name:

```rust
use portal_files::{Address, Entry};

fn opened(shown: &Address, entry: &Entry) -> Address {
    shown.join(&entry.name)
}
```

This is what the application sees of one listing:

```mermaid
stateDiagram-v2
    [*] --> Listing: list
    [*] --> NotListed: list fails
    Listing --> Listing: page, and more is true
    Listing --> Ended: page, and more is false
    Listing --> [*]: whole, or drop
    Ended --> [*]: drop
    Listing --> NotListed: page or whole fails
    NotListed --> [*]
```

- **To show a folder,** use `page`. Keep the `Listing` for the next page, and drop it when the person has seen enough:
  the giver reads about a thousand entries ahead, and then waits.
- **To sort the entries, or to go through all the folders in a folder,** use `whole`, with the most entries that the
  application has room for. A giver can send entries without end, so put a limit on all the folders together too.
- **Drop one `Listing` before you list the folders in it.** A session has room for sixteen listings and gets at once. A
  `Listing` takes up its room until it is dropped, also when it has ended, and the seventeenth waits for that. An
  application that holds sixteen and waits for another waits for good. `whole` drops the `Listing` for you.
- **Pass over folders that have `link` set** when you go through all the folders, since a link can lead back to a folder
  that it is in.
- **List the folder again** to see what has changed in it.

## What an entry can be used for

| `What` | List it | [Get it](get-a-file.md) |
| --- | --- | --- |
| `Folder` | ✓ | |
| `File` | | ✓ |
| `Other`, such as a device | | |
| `Astray`, a link that leads to nothing in the offered folder | | |
| `Unreadable`, with the giver's reason | | |

- **A link is listed as what it leads to,** and used as that. The giver follows a link as if the offered folder were the
  root of the disk: with `/srv/photos` offered, a link to `/2024` leads to `/srv/photos/2024`.
- **Two names can look alike.** A name is bytes, which need not be text. Printing a name replaces what isn't text, or
  would disturb the text around it, with `�`. So use the `Name` itself to compare or to join, and the printed name only
  to show.
- **The etag tells whether a file has changed,** without getting it. [How it
  works](../design/how-it-works.md#files-and-their-addresses) says what the etag can miss.

## When it fails

Most errors come from `page` or `whole`, since `list` returns before the giver has looked at the folder. The entries
that `page` returned before an error are good. `whole` returns the error alone.

| `NotListed` | What the application can do |
| --- | --- |
| `TooMany` | List again, with `page` or with a higher limit. |
| `Lost` | List again in a new session, with the description from that session. |
| Any other | Show the error to the person. It prints as the reason, in words. |

A connection that drops for a while is no error: the listing goes on when Portal has it back.
