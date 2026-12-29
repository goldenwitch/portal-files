<!-- SPDX-License-Identifier: BUSL-1.1 -->
# How a taker asks

A taker says what it wants of an offer in one **ask**: where to start, how many levels down to go, whether to send what is in the
files, and what it has already. The giver looks that up on its own disk, and sends it in one stream. The taker sends its whole ask
before the giver answers, so no file waits for a request of its own.

[How a file is saved](saving.md) says what becomes of each file that comes, and [the vocabulary](vocabulary.md) defines the words.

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
kind ask = taker:Ask(offer exact 16, levels u64, contents bool, entries u64, bytes u64) asking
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
          / giver:Had(file u64) answering
          / giver:Same(file u64, first u64) answering
          / giver:Unopened(file u64, gone bool, reason text 1024) answering
          / giver:Done / giver:TooMany / giver:TooLong / giver:Unoffered

reading = giver:Data(data bytes 16384) reading
        / giver:Gap(length u64) reading
        / giver:Whole(altered bool) answering
        / giver:Broken(gone bool, reason text 1024) answering
        / giver:TooLong / giver:Unoffered

limit ask 16
pace ask giver 256
cancel ask taker 0
```

An address is the names from the offer down, with a slash between each two, and is empty for the offer itself. A name is any bytes but a
slash and a zero, and is not `.` or `..`. `gone` says that something isn't there any more, and otherwise it can't be read. A time is nanoseconds from the start of 1970 in UTC, as 64-bit two's complement. A reason is
for a person to read.

### What the taker sends

- **`Ask`:** `levels` is how many levels down to go from each start: 0 is the start alone, 1 what is in it too, and the largest `u64` all of it.
  `entries` and `bytes` are the most to
  send of each: `entries` counts the messages that have a name, and `bytes` what is in `Data`.
- **`Start`:** a place to start at.
- **`Have`:** the taker has the file at this address, with this etag, as far as the byte numbered `from`. That is the largest `u64` for all of
  it, however long.
- **`Go`:** the ask is complete.

### The entries that the giver sends

A `Folder` and a `File` carry a number of their own, `entry`, which later messages call them by. The giver counts these up from 1. `under` is
the number of the folder that an entry is in.

- The giver answers each `Start` in order with one entry, which has `under` 0 and no name.
- **`Folder`** and **`File`** say what is there. `link` says that the name is of a link, and that this is what it leads to.
- **`Other`** is neither a folder nor a file, such as a device.
- **`Absent`** has nothing in the offer behind it: a start where nothing is, or a link that leads nowhere or out of the offer.
- **`Unread`** couldn't be looked at, so the giver doesn't know what it is.
- **`Listed`** says that this was all of a folder, and **`Cut`** that the rest of it can't be read, or that it is gone. One of the two comes
  for each folder that the giver goes into.

A folder that is some levels below its start is gone into if `levels` is more than that, and the start itself if `levels` isn't 0. The starts
have no `Listed` of their own. A folder is not gone into by a link, unless that is a start: it can be above the start, or have its own name
elsewhere in the answer. An application that wants what is in it asks for it as a start.

### The contents that the giver sends

Where contents are asked for, each `File` gets one of these, by its number. It is the first of them that is so:

- **`Unopened`:** it can't be read, or is gone.
- **`Had`:** the taker has all of it, by the `Have` for its address, and it still has that etag.
- **`Same`:** it came whole as entry `first`, or the taker had it there, by another name or from another start, and it still has the etag that it
  had then.
- **`Opened`:** it comes now, from the byte numbered `from`. That is what the `Have` for its address said, if it still has that etag, and 0
  otherwise. The rest is how the file is as it is opened, which can differ from what `File` said. Where `sized` is false, the giver can't tell
  the length, and `length` is 0.

After `Opened` come **`Data`**, the next bytes, and **`Gap`**, this many bytes that can't be read, until one of:

- **`Whole`:** this was its end. `altered` says that it was changed since it was opened, so that what came can be some of the old and some of
  the new.
- **`Broken`:** no more of it can be read, or it was moved out from where it was. The giver goes on to the next file.

### How the answer ends

- **`Done`:** this was all.
- **`TooMany`** or **`TooLong`:** there is more than `entries` or `bytes` allow.
- **`Unoffered`:** there is no such offer now.

The `pace` lets the giver send 256 messages more than the taker has taken, which is about 4 MB of a file at most. Without one, a giver would
read as fast as its disk can, and hold in memory all that the connection hasn't carried yet.

## What the giver does

```mermaid
flowchart TB
    go([Go]) --> starts[Send an entry<br/>for each start]
    starts --> first["Send the contents of<br/>each file among them (below)"]
    first --> next{Is there a folder<br/>yet to go into?}
    next -- no --> done([Done])
    next -- yes --> list[Send its next entries,<br/>1,000 at most]
    list --> read["Send the contents of<br/>each file among them (below)"]
    read --> more{Is there more<br/>in this folder?}
    more -- yes --> list
    more -- no --> ended[Listed, or Cut]
    ended --> next
```

Where contents aren't asked for, the giver leaves out those two steps. It goes through a folder and all that is below it before the next folder beside it. The entries come before the contents of the files among
them, so the taker can say how much is to come of those.

What becomes of one file:

```mermaid
flowchart TB
    file([File]) --> open{Can it<br/>be opened?}
    open -- no --> unopened([Unopened])
    open -- yes --> has{Is there a Have for its<br/>address, with its etag?}
    has -- "yes, for all of it" --> had([Had])
    has -- "for some of it, or no" --> sent{Did it come whole<br/>already, as it is now?}
    sent -- yes --> same([Same])
    sent -- "no, but there is<br/>a Have for some of it" --> rest[Opened, from there]
    sent -- no --> whole[Opened, from 0]
    rest & whole --> reading[Data and Gap]
    reading -- "its end" --> all([Whole])
    reading -- "the disk stops,<br/>or it is moved out" --> broken([Broken])
```

The giver bounds what it remembers for an ask, whatever the taker sends:

- **Each `Have`,** up to 64 MiB. It passes over those after that, and sends those files again.
- **Which files came whole,** up to 100,000. It sends one again that it has forgotten.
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
    waiting -- "Opened" --> under
    waiting -- "Had, or Same" --> saved
    waiting -- "Unopened" --> missing
    under -- "Whole, and it has its name" --> saved
    under -- "Broken" --> missing
```

- **A file that is Under way is one [`Saving`](saving.md),** with all that can become of it there.
- **A file that is `Same`** is made here from the one that was saved. An address that comes twice, from two starts, is one file here.
- **A file that was Saved from an earlier answer** starts as Saved, and only `Opened` with another etag changes that. If it comes again with the
  same etag, because the giver had forgotten the `Have`, what comes is dropped.
- **The application is told of the rest too:** each `Absent`, `Unread` and `Other`, each folder that was `Cut`, and each that a link leads to.
- **However the ask ends before `Done`,** a file that is Waiting or Under way stays so, and isn't Missing. That is so if the session ended,
  the application stopped it, a limit was reached, or this computer's disk is full.

To go on, the application asks for the same again, and the library adds a `Have` for each file of which something came: all of one that is
Saved, and as far as it got of one that is Under way or `Broken`. The application chooses:

- **when** to go on
- **whether to get again** a file that has gaps, or that was altered as it was read. The library then leaves out the `Have`
  of each name that it knows for that file.
- **what to do after `TooMany`.** To ask for the same again ends in the same place, so it asks for more entries, or for one of the folders at a
  time. After `TooLong`, the same ask goes on from there. If that brought nothing new, it does the same.

A file whose etag is another by then comes whole. If the older one is Saved, it stays, and the new one is saved beside it. If it was only
partly here, that part is deleted.
