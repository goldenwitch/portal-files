<!-- SPDX-License-Identifier: BUSL-1.1 -->
# How a taker asks

A taker says what it wants of an offer in one **ask**: where to start, how many levels down to go, whether to send what
is in the files, and what it has already. The giver looks that up in what it offers, and answers in one stream. The taker
sends its whole ask before the giver answers, so no file waits for a request of its own.

| To | Starts at | Levels down | Contents | Has |
| --- | --- | --- | --- | --- |
| look through a folder | the folder | 1 | no | |
| see how much is in a folder | the folder | all | no | |
| get a file | the file | 0 | yes | |
| get a file unless it is the same | the file | 0 | yes | all of it |
| get a folder | the folder | all | yes | |
| get what a person chose | each of those | all | yes | |
| go on with a get | as before | as before | yes | each file that came, and how far |

[`files.contract`](../files.contract) has the messages and their fields, in [Portal Contracts'
notation](https://github.com/goldenwitch/portal-contracts/blob/main/docs/notation.md). [The vocabulary](vocabulary.md)
defines the words.

## An answer

A taker asks for all of a folder that has a photo of 5 MB, a note of 300 bytes, and a folder with one more note. This
comes:

```text
Folder  1  in 0                     the start
Folder  2  in 1, "letters"
File    3  in 1, "note.txt"         300 bytes
File    4  in 1, "photo.jpg"        5,000,000 bytes
Listed  1                           that was all of folder 1
Brief   3                           all that is in the note
File    5  in 2, "to-ana.txt"       200 bytes
Listed  2
Brief   5
Opened  4                           from byte 0
Data                                as often as it takes
Whole
Done
```

## What the taker sends

- **`Ask`:** `levels` is how many levels down to go from each start. 0 is the start alone, 1 what is in it too, and the
  largest `u64` all of it. `entries` and `bytes` are the most to send: `entries` counts the messages that have a name,
  and `bytes` what is in the files.
- **`Start`:** the address of a place to start at.
- **`Have`:** the taker has the file at this address, with this etag, as far as the byte numbered `from`. That is the
  largest `u64` for all of it, however long.
- **`Go`:** the ask is complete.

## The entries

Each `Folder` and `File` has a number, by which later messages call it. The giver counts them up from 1. `under` is the
number of the folder that an entry is in, and 0 for a start.

- For each `Start` there is one entry, in the same order, with no name.
- **`Folder`** and **`File`** say what is there. `link` says that the name is of a link, and that this is what it leads
  to.
- **`Other`** is neither, such as a device.
- **`Absent`** has nothing in the offer behind it: a start where nothing is, or a link that leads nowhere or out of the
  offer.
- **`Unread`** couldn't be looked at, so the giver doesn't know what it is.

The giver goes into each folder that is fewer than `levels` levels below its start. It doesn't go into one by a link,
unless the link is a start: that folder can contain the start, or have its own name elsewhere in the answer. After all
that is in a folder that it goes into comes one of these:

- **`Listed`:** that was all of it.
- **`Cut`:** the rest of it can't be read, or it is `gone`.

## The contents

Where contents are asked for, one of these comes for each `File`, unless the answer ends first:

```mermaid
flowchart TB
    file([File]) --> open{Can it<br/>be opened?}
    open -- no --> unopened([Unopened])
    open -- yes --> has{Is there a Have for its<br/>address, with its etag?}
    has -- "yes, for all of it" --> had([Had])
    has -- "no, or for some of it" --> sent{Has it come whole<br/>already in this answer,<br/>with this etag?}
    sent -- yes --> same([Same])
    sent -- no --> fits{Does the taker have<br/>none of it, and is it<br/>8,192 bytes at most?}
    fits -- yes --> brief([Brief])
    fits -- no --> opened[Opened]
    opened --> data[Data and Gap]
    data -- "its end" --> whole([Whole])
    data -- "the disk stops, or<br/>it is moved away" --> broken([Broken])
```

- **`Same`** says as which entry it came, by another name or from another start. One that was `Had` counts too, and one
  that had a `Gap` doesn't.
- **`Brief`** has all of a file in one message.
- **`Opened`** says from which byte it comes: from where a `Have` with this etag says, and otherwise from 0. It says
  again how long the file is and when it was changed, which can differ from what `File` said. Where `sized` is false,
  the giver can't tell how long it is.
- **`Gap`** is this many bytes that can't be read.
- **`altered`,** in `Brief` and `Whole`, says that the file has another length or time than when it was opened, so that
  what came can be some of the old and some of the new. A change that puts both back isn't told.
- **A file that says that it is empty,** as the kernel's own do, is read to see whether that is so. If it isn't, no
  `Have` counts for it, since its etag doesn't change with what is in it. Some of the kernel's files, in
  `/sys`, say a length that isn't so instead, and can be taken for the same.
- **`Unopened`** and **`Broken`** say why, or that it is `gone`. Where the giver can't tell whether it is there still,
  it isn't said to be gone. The giver goes on to the next file.

## The end

- **`Done`:** that was all.
- **`TooMany`:** there are more entries than `entries`, or more folders than the giver can remember.
- **`TooLong`:** there is more in the files than `bytes`. It can come part-way through one.
- **`Unoffered`:** there is no such offer now.

The taker stops an answer by cancelling it. What came before any of these is good.

To go on, it asks for the same again, with a `Have` for each file of which something came. That gets past `TooLong`, and
past an answer that was cut off, as long as the giver can remember each `Have`. A folder of more than about 300,000
files is best asked for in parts. It doesn't get past `TooMany`, for which the taker asks for more entries, or for one
of the folders at a time.

## What comes first

One small part of the giver, the **solver**, says what to read next. It reads nothing itself. It goes by these, the
first that applies:

1. Send what was read.
2. Look at the next start.
3. List on in the folder that it is in, up to 1,000 entries.
4. Read the small files that this found. A file is small if it is 65,536 bytes long at most, or doesn't say how long it
   is.
5. Go on with that folder, or into the next. It goes through all that is below a folder before the next beside it.
6. Read the large files, in the order that it found them.

So entries come before contents, for the taker to say how much is to come of them, and small files before large ones, so
that most files are whole early. A taker can't count on this order, but only on what the sections above say, so that a
better one can take its place.

## What it holds

- **What is on its way:** the giver sends 1,024 messages at most that the taker hasn't taken, about 8 MB. Portal
  Contracts doesn't bound that by itself.
- **Each `Have`,** up to 64 MiB of memory. The giver passes over those after that, and sends those files again.
- **Which files came whole,** up to 100,000. It sends one again that it has forgotten.
- **The starts, and the folders that it is yet to go into,** up to 64 MiB. Past that, the answer is `TooMany`.
- **The large files that wait,** up to 64 MiB. One that there is no room for is sent with the small ones.
