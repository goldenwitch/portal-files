<!-- SPDX-License-Identifier: BUSL-1.1 -->
# Proposal: the library

A person takes files off the other computer and puts files on it, through an application that already connects the two
([the journeys](../README.md)). The part of Portal Files on the other computer is the **host**, and the part on the
computer in use is the **guest**. The guest asks for every copy. To put a file on the host, the guest offers it by a
number, and the host fetches it by that number. An application can offer a file in the same way.

The key words MUST, SHOULD and MAY are as in
[Portal Contracts' vocabulary](https://github.com/goldenwitch/portal-contracts/blob/main/spec/vocabulary.md), and the
other words as in [this library's](../vocabulary.md).

## The contract

`files.contract`, which an application's contract includes:

```text
# The conversations of Portal Files, between the host, on the other computer, and the guest, on the one in use.
#
# Paths are the host's. A reason is detail for a person to read: the message says what went wrong.

# Takes the file at a path off the host, or the folder there as a tar archive. File gives its length, and
# Data its bytes in order. Gap says that this many bytes of the file it names were sent as zeros, and Missing
# that what it names isn't in the archive, or not all of it is. In a folder, both name it as the archive does.
# Taken says that all of it was sent. Absent says that nothing is at the path, Unfit that what is there can't be
# copied, Unreadable that no more of it can be read, and Leaving that the host copies no more.
kind take = guest:Take(path text 4096) finding
finding = host:File(length u64) sending / host:Folder sending / host:Absent / host:Unfit(reason text 1024)
        / host:Unreadable(reason text 1024) / host:Leaving
sending = host:Data(data bytes 65536) sending / host:Gap(path text 4096, length u64) sending
        / host:Missing(path text 4096, reason text 1024) sending
        / host:Taken / host:Unreadable(reason text 1024) / host:Leaving
limit take 2
pace take host 8
cancel take guest 256

# Puts what the guest offered by this number at a path on the host. Placed says that it is there, whole. Occupied
# says that something is there already, NoPlace that the path can't name a new file, Full that there is no room for
# it, Unwritable that the disk can't take it, Undelivered that the guest didn't send all of it, and Leaving that
# the host copies no more.
kind put = guest:Put(path text 4096, offer u64) putting
putting = host:Placed / host:Occupied / host:NoPlace(reason text 1024) / host:Full
        / host:Unwritable(reason text 1024) / host:Undelivered / host:Leaving
limit put 2
cancel put guest 256

# Gets what the guest offered by this number. Sent says that all of it was sent, Unoffered that nothing is offered by the
# number, and Failed that the guest can't get the rest of it.
kind fetch = host:Fetch(offer u64) fetching
fetching = guest:Bytes(data bytes 65536) fetching / guest:Sent / guest:Unoffered / guest:Failed(reason text 1024)
limit fetch 4
pace fetch guest 8
cancel fetch host 256
```

## Taking

The host's application gives the library a `System`, which says what is at a path: contents that can be read at an offset,
with their length, or a folder. The library has one for Linux. Rescue wraps it, to open a disk itself and give that as
contents.

- **A file's length is settled as it is opened.** The host MUST send exactly the bytes that `File` said, and no more if
  the file grows. Where it has become shorter, the rest is a gap.
- **A file that ends within its first 65,536 bytes is read before `File` is sent,** and its length is what was read. The
  kernel's own files, such as those in `/proc`, say that they are empty. One that says so and holds more than that is `Unfit`.
- **What can't be read is a gap.** The host MUST try the 4,096-byte block that a failed read starts in by itself, and send
  zeros for it if that fails too. It MUST send one `Gap` for each file that has any, with the total, after the file's bytes,
  or before the `Unreadable` that cuts them short.
- **A disk that stops answering ends the copy.** After 16 MiB in a row of one file that can't be read, the host MUST send
  `Unreadable`. What is gone because the file became shorter doesn't count.
- **A folder is a tar archive** in the pax format, whose entries start at the folder's own name, or at `.` for `/`. It holds
  folders, files, and links as links. The host MUST send `Missing` for a file, folder or link that it can't open, for a file
  that would be `Unfit` by itself, and for a folder whose list of files breaks off. It leaves out devices, pipes and sockets,
  which have no contents, and says nothing of them.
- **A `Gap` or `Missing` names a path as text.** Linux takes any bytes for a name, so the host MUST replace what isn't UTF-8
  with U+FFFD, and cut the path at 4,096 bytes. The archive holds each name as it is.
- **The path itself can be a link,** and the host copies what it leads to.

The host MUST write nothing to what it copies.

## Putting

1. The guest offers the file, and sends `Put` with the offer's number.
2. The host checks the path. It MUST answer `Occupied` where anything is there, a link included, and `NoPlace` where the
   folder isn't there or the path doesn't name a file.
3. The host creates a file in the same folder, named `.portal-files.<16 random hexadecimal digits>.part`. It MUST create it
   as a new file, and never open one that is there. The file gets the permissions that a new file gets on that computer, so a
   program has to be made one before it runs.
4. The host fetches the offer, and writes each `Bytes` before it takes the next, so that a slow disk slows the guest.
5. After `Sent`, the host MUST flush the file to the disk, and then give it its name in one step that fails if anything has
   that name. On a file system with no such step, it MUST first create an empty file by that name, as a new file, and then
   rename over that one.
6. The host MUST flush the folder too, where the file system can, and then send `Placed`.

If the put ends in any other way, the host MUST delete the files that it created. If the other computer loses power, the file
from step 3 stays there, by that name, and on a file system with no such step as 5 asks for, an empty file can be left by the
name that was asked for. A put that is stopped as it finishes can still have placed its file.

Rescue names this file after the one being put, `.tool.part`, and opens it if it is there. It then writes through a link
by that name, and a second put to the same path can empty the file that the first has just placed. Step 3 prevents both.

## Offers

An offer is something the guest can send: contents that are asked for a piece at a time, so that neither computer holds the
whole file. The library numbers the offers of a session from 0.

- The guest MUST answer `Unoffered` to a number that isn't offered now. It sends each offer once. The application
  withdraws an offer by letting go of it, and the guest MUST then end a fetch of it that is under way with `Failed`.
- The guest MUST send `Failed` where the contents end before a length that is known for them, as a download that breaks
  off does.
- The library makes the offer for a `put`. For a file that the application needs, its part on the guest's computer makes
  the offer and sends the number in a conversation of its own, and its part on the host's computer fetches it.
- The library MUST keep two of the four fetches for puts. An application that asks for a third at once gets `Busy`.

The contents can come from anywhere. Rescue's web fetcher stays in Rescue, and gives contents.

## Stopping, restarting and losing the connection

- When the application lets go of a take, a put or a fetch before it ends, the library MUST cancel its conversation.
- The guest can list the takes and puts under way, by path, and stop them all. That withdraws every offer too, so that the
  fetches end.
- `Host::leave` is for before a restart. From then on, the host MUST answer each `Take` and `Put` with `Leaving`, and end
  each take under way with `Leaving`. Puts under way go on, and `leave` returns once each has ended
  and what it had to delete is deleted, those that were stopped included. `Host::stay` undoes it, for a computer that didn't
  restart.
- An application that doesn't want to wait for puts stops them at the guest first, as Rescue does.
- While Portal looks for a lost connection, a copy waits, and goes on when it is found. When the session ends, each copy ends
  with it. A new session starts a copy from the beginning.
- A session can't finish while a copy is under way, so the application stops them all before it closes the session.

## What an application gets

On the other computer:

```rust
let (bindings, host) = portal_files::host(system);
let running = rescue::machine::Bindings { write_image: .., files: bindings }.run(side)?;
let host = host.join(running.files.clone());   // a put that came before waits for this

host.fetch(number).await?;       // contents, a piece at a time
host.leave().await;              // before a restart
```

On the computer in use:

```rust
let (bindings, guest) = portal_files::guest();
let running = rescue::desk::Bindings { write_image: .., files: bindings }.run(side)?;
let guest = guest.join(running.files.clone());

let mut taking = guest.take("/mnt/Users/Ana").await?;    // taking.length: none for a folder
while let Some(piece) = taking.next().await? {
    // Data, a Gap or a Missing, in the order they came.
}
let putting = guest.put("/tmp/tool", contents);          // putting.sent(): how much has gone
putting.placed().await?;
let offer = guest.offer(contents);                       // offer.number(), until it is let go
```

Each failure is a value that says which of the contract's it is, with its reason where it has one. Three more come from
the application's own side: `Busy`, where two takes, puts or fetches are under way already, `Stopped`, and `Lost`, where the
session ended. A put whose contents failed gives the application's own error back. The sentences that a person reads are the
application's.

## In Rescue

- The contract has `include files desk guest` in place of `take_file`, `place_file` and `fetch`. Rescue keeps what it ranks
  above them, now above `files.take` and `files.fetch`. Any application SHOULD rank the conversations that its users wait on
  above those two.
- `World` loses `take_file` and `place_file`, and Rescue passes a `System` that opens disks.
- Before a restart, the machine waits for `Host::leave`, and then for its disk writes.
- The page and the desk commands word each failure, and name what is missing and what has gaps. They limit how many they
  show, since a failing disk can have any number.
- Its sticks have to be made again. [Showing the screen with Portal Remote](https://github.com/goldenwitch/portal-rescue/issues/72)
  needs that too, so one release SHOULD carry both.

## Shown by

- Each journey's outcomes, over a session in memory and a made-up file system.
- On Linux, a file, a folder, and contents with parts that can't be read, copied and compared byte by byte.
- A link, a file and a folder already at the path of a put, and one that appears there during it: each is unchanged after.
- Two puts to one path at once: one is placed whole, and the other gets `Occupied`.
- A put that is stopped, whose contents fail, or whose session ends, at each step: nothing that it created is left.
- Rescue's contract, including this one, compiles, and Rescue's own tests of files pass.
