<!-- SPDX-License-Identifier: BUSL-1.1 -->
# How a taker asks

A taker says what it wants of an offer in one **ask**: where to start, how many levels down to go, whether to send what
is in the files, and what it has already. The giver looks that up on its own disk, and sends it. The taker sends its
whole ask before the giver answers, so no file waits for a request of its own.

The answer is one thing to the application, and comes over several of the session's streams. Entries and small files
come together in the ask's own. A larger file comes in one of its own, beside others, so that it holds nothing else up.

[How a file is saved](saving.md) says what becomes of each file that comes, and [the vocabulary](vocabulary.md) defines
the words.

| To | Starts at | Levels down | Contents | Says that it has |
| --- | --- | --- | --- | --- |
| look through a folder | the folder | 1 | no | |
| see how much is in a folder | the folder | all | no | |
| get a file | the file | 0 | yes | |
| get a file unless it is the same | the file | 0 | yes | all of it, by its etag |
| get a folder | the folder | all | yes | |
| get what a person chose | each of those | all | yes | |
| go on with a get | as before | as before | yes | each file that came, and how far |

## The conversation

```text
kind ask = taker:Ask(ask u64, offer exact 16, levels u64, contents bool, apart u64, entries u64, bytes u64) asking
asking = taker:Start(address bytes 32768) asking
       / taker:Have(address bytes 32768, etag bytes 64, from u64) asking
       / taker:Go answering

answering = giver:Folder(entry u64, under u64, name bytes 1024, link bool) answering
          / giver:File(entry u64, under u64, name bytes 1024, link bool, length u64, changed u64, etag bytes 64) answering
          / giver:Other(under u64, name bytes 1024, link bool) answering
          / giver:Absent(under u64, name bytes 1024) answering
          / giver:Unread(under u64, name bytes 1024, link bool, reason text 1024) answering
          / giver:Listed(folder u64) answering
          / giver:Cut(folder u64, gone bool, reason text 1024) answering
          / giver:Opened(file u64, sized bool, length u64, changed u64, etag bytes 64, from u64) reading
          / giver:Apart(file u64) answering
          / giver:Had(file u64) answering
          / giver:Same(file u64, first u64) answering
          / giver:Unopened(file u64, gone bool, reason text 1024) answering
          / giver:Done / giver:TooMany / giver:TooLong / giver:Unoffered

reading = giver:Data(data bytes 16384) reading
        / giver:Gap(length u64) reading
        / giver:Whole(altered bool) answering
        / giver:Broken(gone bool, reason text 1024) answering
        / giver:TooLong / giver:Unoffered

kind contents = giver:Contents(ask u64, file u64, sized bool, length u64, changed u64, etag bytes 64, from u64) coming
coming = giver:Data(data bytes 16384) coming
       / giver:Gap(length u64) coming
       / giver:Whole(altered bool) / giver:Broken(gone bool, reason text 1024) / giver:TooLong

limit ask 8
pace ask giver 256
cancel ask taker 0

limit contents 8
pace contents giver 64
cancel contents taker 0
cancel contents giver 0

precede ask contents
```

An address is the names from the offer down, with a slash between each two, and is empty for the offer itself. A name is
any bytes but a slash and a zero, and is not `.` or `..`. `gone` says that something isn't there any more, and otherwise
it can't be read. A time is nanoseconds from the start of 1970 in UTC, as 64-bit two's complement. A reason is for a
person to read.

### What the taker sends

- **`Ask`:** `ask` is a number that the taker hasn't used in the session, by which the giver says what a `contents`
  belongs to. `apart` is how many files may come beside each other in streams of their own. With 0, each file comes
  after the one before it. `levels` is how many levels down to go from each start: 0 is the start alone, 1 what is in it
  too, and the largest `u64` all of it. `entries` and `bytes` are the most to send of each: `entries` counts the
  messages that have a name, and `bytes` what is in `Data`.
- **`Start`:** a place to start at.
- **`Have`:** the taker has the file at this address, with this etag, as far as the byte numbered `from`. That is the
  largest `u64` for all of it, however long.
- **`Go`:** the ask is complete.

### The entries that the giver sends

A `Folder` and a `File` carry a number of their own, `entry`, which later messages call them by. The giver counts these
up from 1. `under` is the number of the folder that an entry is in.

- The giver answers each `Start` in order with one entry, which has `under` 0 and no name.
- **`Folder`** and **`File`** say what is there. `link` says that the name is of a link, and that this is what it leads
  to.
- **`Other`** is neither a folder nor a file, such as a device.
- **`Absent`** has nothing in the offer behind it: a start where nothing is, or a link that leads nowhere or out of the
  offer.
- **`Unread`** couldn't be looked at, so the giver doesn't know what it is.
- **`Listed`** says that this was all of a folder, and **`Cut`** that the rest of it can't be read, or that it is gone.
  One of the two comes for each folder that the giver goes into.

A folder that is some levels below its start is gone into if `levels` is more than that, and the start itself if
`levels` isn't 0. The starts have no `Listed` of their own. A folder is not gone into by a link, unless that is a start:
it can be above the start, or have its own name elsewhere in the answer. An application that wants what is in it asks
for it as a start.

### The contents that the giver sends

Where contents are asked for, each `File` gets one of these in the `ask`, by its number. It is the first of them that is
so:

- **`Unopened`:** it can't be read, or is gone.
- **`Had`:** the taker has all of it, by the `Have` for its address, and it still has that etag.
- **`Same`:** it is the file of entry `first`, by another name or from another start, with the same etag.
- **`Apart`:** it comes in a `contents` of its own. With `apart` 0, none does.
- **`Opened`:** it comes here now.

`Opened` and `Contents` say from which byte the file comes. That is what the `Have` for its address said, if it still
has that etag, and 0 otherwise. The rest is how the file is as it is opened, which can differ from what `File` said.
Where `sized` is false, the giver can't tell the length, and `length` is 0.

After either come **`Data`**, the next bytes, and **`Gap`**, this many bytes that can't be read, until one of:

- **`Whole`:** this was its end. `altered` says that it was changed since it was opened, so that what came can be some
  of the old and some of the new.
- **`Broken`:** no more of it can be read, or it was moved out from where it was. The giver goes on to the next file.

`TooLong` can end a file part-way too, and so can the end of the offer.

### What the taker can count on

The giver chooses the order, and which files are `Apart`. The taker goes by these alone:

- **A folder comes before what is in it,** and its `Listed` or `Cut` after all of that.
- **An entry comes before what becomes of it,** and each `File` has one outcome, where contents are asked for.
- **`first` is a `File` that has had its `Had`, `Opened` or `Apart` already.**

Portal keeps the order within a stream, and not between two, so a taker of several has more to do:

- **A `Contents` can come before the `File` that it is of,** or its `Apart`. The taker takes no more of it until it has
  had both.
- **`Same` can come before all of the first has.** The file stays Waiting until the first is Saved. The taker goes on
  taking the `ask` meanwhile.
- **The answer is over** once the `ask` has ended, and each file that was `Apart` has. The giver opens one `contents`
  for each `Apart`, right after it.
- **To stop one file,** the taker cancels its `contents`, once that comes if it hasn't yet. What comes of it in the
  `ask` is dropped. The others and the entries go on.
- **To stop all of it,** the taker cancels the `ask`, and each `contents` that is open for it or arrives later.
- **The giver cancels a `contents`** when the offer ends, or once the taker has cancelled the `ask`.

### How the answer ends

- **`Done`:** these were all the entries, and each file has had its outcome here.
- **`TooMany`** or **`TooLong`:** there is more than `entries` or `bytes` allow.
- **`Unoffered`:** there is no such offer now. The taker takes a `contents` that the giver cancels for the same.

`bytes` counts what is in `Data` over all the streams. A file that is `Apart` can come to that limit after the `ask` has
ended with `Done`, so the application is told `TooLong` if the `ask` or any `contents` ended with it.

The `pace` lets the giver send so many messages more than the taker has taken: about 4 MB of small files in an `ask`,
and 1 MB in each `contents`. Without one, a giver would read as fast as its disk can, and hold in memory all that the
connection hasn't carried yet. `ask` takes precedence, so entries come at once though large files are on their way: room
in the session's window is kept for eight asks, and the files that are `Apart` share the rest.

## How the giver goes about it

An ask says what is wanted, and not how to get it. That is worked out by one part of the giver, the **solver**. It reads
nothing and sends nothing itself: it is told what was asked for and what was found, and says what to do next.

```mermaid
flowchart LR
    asked([The ask]) --> solver{{Solver}}
    solver -- "list this folder,<br/>read this file" --> disk[(Disk)]
    disk -- "what was found,<br/>what failed" --> solver
    solver -- "send this here,<br/>or apart" --> streams([Streams])
    streams -- "there is room" --> solver
```

Whatever it chooses, it keeps to [what the taker can count on](#what-the-taker-can-count-on) and to the ask's limits.
Within those, it goes by these rules:

1. **Send nothing that needn't be.** What the taker has is `Had`, and what is sent once is `Same`.
2. **Send what is ready, whenever there is room for it.** So a slow disk doesn't keep the connection idle.
3. **Read small files before anything else,** and send them in the `ask`. More of them are whole if it is cut off. A
   file is small if its end is within its first 65,536 bytes. It is read before any of it is sent, so that a slow one
   doesn't hold up the entries.
4. **Otherwise list on,** while fewer than 1,000 files wait to be read. That can be part-way through a folder. It goes
   through a folder and all that is below it before the next beside it, so that folders are whole one after another, and
   few are remembered.
5. **Beside those, read large files,** each in a stream of its own, in the order that they were found. There are as many
   at once as the ask allows, and no more than the giver's application does. One is `Apart` once there is a stream for
   it, and asks that wait for one take turns. With `apart` 0, a large file is read in the `ask`, once no small one
   waits.
6. **Let a file wait in which a read has failed,** while another that has its stream can go on. From then on, one file
   is read at a time, which is faster and does less harm on a disk that is failing.

Rules 3 and 4 do one thing at a time between them. What was read and isn't sent yet is at most 4 MiB, and then nothing
more is read until some of it is.

They are simple on purpose. A better way to go about an ask can take their place, with no change to the contract or to
the taker.

What becomes of one file:

```mermaid
flowchart TB
    file([File]) --> open{Can it<br/>be opened?}
    open -- no --> unopened([Unopened])
    open -- yes --> has{Is there a Have for its<br/>address, with its etag?}
    has -- "yes, for all of it" --> had([Had])
    has -- "for some of it, or no" --> sent{Is it sent already,<br/>as it is now?}
    sent -- yes --> same([Same])
    sent -- no --> small{Is it small,<br/>or apart 0?}
    small -- yes --> here[Opened]
    small -- no --> apart[Apart, and Contents]
    here & apart --> reading["Data and Gap, from where<br/>the Have says, or from 0"]
    reading -- "its end" --> all([Whole])
    reading -- "the disk stops,<br/>or it is moved out" --> broken([Broken])
```

The giver bounds what it remembers for an ask, whatever the taker sends:

- **Each `Have`,** up to 64 MiB. It passes over those after that, and sends those files again.
- **Which files were sent,** up to 100,000. It sends one again that it has forgotten.
- **Each folder yet to go into,** up to 64 MiB of names. Past that, the answer ends with `TooMany`.

## What the taker has of each file

```mermaid
flowchart TB
    classDef rest stroke-width:4px
    waiting([Waiting]):::rest
    under([Under way]):::rest
    saved([Saved]):::rest
    missing([Missing]):::rest

    file[File] --> waiting
    waiting -- "Opened, or Contents" --> under
    waiting -- "Had, or Same and<br/>the first is Saved" --> saved
    waiting -- "Unopened" --> missing
    under -- "all came, and it has its name" --> saved
    under -- "no more can come" --> missing
    waiting & under -- "the application stops it" --> stopped([Stopped]):::rest
```

- **Several files can be Under way at once,** as many as are `Apart` and one more.
- **A file that is Under way is one [`Saving`](saving.md),** with all that can become of it there.
- **A file that is `Same`** is made here once the first is Saved. If that is Missing or Stopped, this one stays Waiting,
  and going on gets it.
- **An address that comes twice,** from two starts, is one file here. If it comes again while it is Under way, the taker
  stops the second.
- **A file that was Saved from an earlier answer** starts as Saved, and only `Opened` with another etag changes that. If
  it comes again with the same etag, because the giver had forgotten the `Have`, what comes is dropped.
- **The application is told of the rest too:** each `Absent`, `Unread` and `Other`, each folder that was `Cut`, and each
  that a link leads to.
- **However the answer ends before all of it has come,** a file that is Waiting or Under way stays so, and isn't
  Missing. That is so if the session ended, the application stopped it, a limit was reached, or this computer's disk is
  full.

To go on, the application asks for the same again, and the library adds a `Have` for each file of which something came:
all of one that is Saved, and as far as it got of one that is Under way, Missing or Stopped. The application chooses:

- **when** to go on
- **whether to go on with** a file that it stopped
- **whether to get again** a file that has gaps, or that was altered as it was read. The library then leaves out the
  `Have` of each name that it knows for that file.
- **what to do after `TooMany`.** To ask for the same again ends in the same place, so it asks for more entries, or for
  one of the folders at a time. After `TooLong`, the same ask goes on from there. If that brought nothing new, it does
  the same.

A file whose etag is another by then comes whole. If the older one is Saved, it stays, and the new one is saved beside
it. If it was only partly here, that part is deleted.
