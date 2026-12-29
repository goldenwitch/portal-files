<!-- SPDX-License-Identifier: BUSL-1.1 -->
# How a taker asks

A taker says which things it wants of an offer and how much of each, in one **ask**. The giver finds them beside its own disk, and
sends them in one stream. The two computers wait for each other once, however many things there are. [How a file is
saved](saving.md) goes on from there, and [the vocabulary](vocabulary.md) defines the words.

| To | Starts at | Depth | Contents | Has |
| --- | --- | --- | --- | --- |
| look through a folder | the folder | 1 | no | |
| get a file | the file | 0 | yes | |
| get it unless it is still the same | the file | 0 | yes | its etag, and its length |
| get a folder | the folder | all | yes | |
| get what someone chose | each of those | all | yes | |
| see how much is in a folder | the folder | all | no | |
| go on with any of these | as before | as before | yes | the etag of each file that came, and how far |

## What there is

What is in an offer is a graph. A **thing** is a folder, a file or something else, and has a number in the answer. A name leads to it from
a folder. More than one name can lead to one thing, through a link or a second name of a file, and a link can lead back up.

- The giver numbers the things from 1, in the order that it sends them.
- It sends a thing once. Another name that leads to it is a `Same`, with its number. So a link that leads back up ends there.
- It goes breadth first: all that is one level down, then all that is two. A thing is then found by its shortest way, and nothing that
  the depth allows is left out.

## The conversation

```text
kind ask = taker:Ask(offer exact 16, depth u64, contents bool, things u64, bytes u64) asking
asking = taker:Start(address bytes 32768) asking
       / taker:Have(etag bytes 64, from u64) asking
       / taker:Go answering

answering = giver:Folder(under u64, name bytes 1024, link bool) answering
          / giver:File(under u64, name bytes 1024, link bool, length u64, changed u64, etag bytes 64) answering
          / giver:Other(under u64, name bytes 1024, link bool) answering
          / giver:Same(under u64, name bytes 1024, link bool, thing u64) answering
          / giver:Nothing(under u64, name bytes 1024) answering
          / giver:Unread(under u64, name bytes 1024, link bool, reason text 1024) answering
          / giver:Listed(folder u64) answering
          / giver:Cut(folder u64, reason text 1024) answering
          / giver:Opened(file u64, sized bool, length u64, changed u64, etag bytes 64, from u64) reading
          / giver:Had(file u64) answering
          / giver:Unopened(file u64, reason text 1024) answering
          / giver:Done / giver:TooMany / giver:TooLong / giver:Unoffered

reading = giver:Data(data bytes 65536) reading
        / giver:Gap(length u64) reading
        / giver:Whole(changed bool) answering
        / giver:Broken(reason text 1024) answering
        / giver:Unoffered

limit ask 8
cancel ask taker 0
```

- **`Ask`** says how many levels down to go, whether to send what is in the files, and the most things and bytes to send. The answer
  ends with `TooMany` or `TooLong` where there is more.
- **`Start`** is a place to start at. The giver answers for each in order, with `under` 0 and no name: one of the first six messages of
  `answering`.
- **`Have`** says that the taker has the file with this etag as far as `from`. It is known by its etag wherever it is now, so one that was
  moved meanwhile isn't sent again.
- **`Listed`** says that this was all of a folder, and **`Cut`** that no more of it can be read. One of them comes for each folder that the
  depth reaches into.
- **`Opened`** says which file comes next, how it is now, and from which byte. That is 0 where its etag is none that the taker has.
- **`Had`** says that the taker has all of the file, and **`Unopened`** that it can't be read, or is gone.
- **`Broken`** says that no more of this file can be read. The giver goes on to the next.

There is no `pace`, which counts messages: ten thousand small files would wait for it hundreds of times. Portal bounds each stream by its
bytes, and Portal Contracts holds one message of a conversation at a time, so a taker that is slow slows the giver.

## What the giver does

```mermaid
flowchart TB
    go([Go]) --> starts[Send each start,<br/>as what is in folder 0]
    starts --> files

    files{Are contents<br/>asked for?} -- yes --> read["Send each file that this<br/>folder brought (below)"]
    files -- no --> next
    read --> next{Is there a folder<br/>yet to be listed?}
    next -- no --> done([Done])
    next -- "yes, the nearest" --> list[Send each entry.<br/>One that was sent before: Same]
    list --> ended[Listed, or Cut]
    ended --> files
```

A folder's entries come before what is in its files, so the taker can say how much is to come of that folder. What becomes of one file:

```mermaid
flowchart TB
    file([File]) --> open{Can it<br/>be opened?}
    open -- no --> unopened([Unopened])
    open -- yes --> has{Does the taker<br/>have its etag?}
    has -- "yes, all of it" --> had([Had])
    has -- "yes, some of it" --> rest[Opened, from there]
    has -- no --> whole[Opened, from 0]
    rest & whole --> reading[Data and Gap]
    reading -- "its end" --> all([Whole])
    reading -- "the disk stops, or<br/>it is moved away" --> broken([Broken])
```

At any point, the answer can end with `TooMany`, `TooLong` or `Unoffered`, and the taker can cancel it.

The giver holds the number of each thing that it sent, the name of each folder that is yet to be listed, and what the taker has. It takes a
million of each at most, whatever the taker asks for, and ends with `TooMany` past that.

## What the taker has of a folder

```mermaid
flowchart TB
    classDef rest stroke-width:4px
    waiting([Waiting]):::rest
    coming([Coming]):::rest
    saved([Saved]):::rest
    missing([Missing]):::rest

    file[File] --> waiting
    waiting -- "Opened" --> coming
    waiting -- "Had" --> saved
    waiting -- "Unopened" --> missing
    coming -- "Whole" --> saved
    coming -- "Broken" --> missing
```

- **Each file that is Coming is one [`Saving`](saving.md),** with all that can become of it there.
- **If the session ends, or this computer's disk is full,** the whole ask ends. No file is Missing for that: what was Waiting or Coming is
  so still.
- **To go on,** the application asks for the same again, and the library adds what it has: each file that is Saved, and how far the one that
  was Coming has got. When to is the application's choice. A Missing file is tried again then.
- **A file that has changed since** has another etag, so it comes whole. It is saved beside the one that is there, and nothing is written over.
- **A `Same`** is one more name for what came by another. The library copies such a file here from the one that it saved. A folder isn't
  copied into itself, so it tells the application of a `Same` that is a folder.
