<!-- SPDX-License-Identifier: BUSL-1.1 -->
# How a file is saved

A file that a taker gets can be cut off at any point: by the person, the connection, either computer's disk or the end of
the program. These charts say what there is of it then, and how it goes on. [Get a file](../docs/get-a-file.md) says how an
application uses this, and [the vocabulary](vocabulary.md) defines the words.

Three parties each decide something:

| | Decides |
| --- | --- |
| Portal | when the session with the other computer has ended |
| The application | whether and when to go on, stop, keep or give up |
| The library | what there is of the file, and what to ask the giver for next |

## What there is of the file

This is one `Saving`. It rests in one of three states, which are round here with a thick border. The others are steps, in which
this computer's disk is at work. Nothing is drawn twice, and is the same state.

```mermaid
%%{init: {"flowchart": {"nodeSpacing": 110, "rankSpacing": 85}}}%%
flowchart TB
    classDef rest stroke-width:4px
    nothing([Nothing]):::rest
    coming([Coming]):::rest
    saved([Saved]):::rest
    again([Nothing]):::rest

    nothing -- "save, with the whole file" --> starting[Starting]
    starting -- "the .part file is made" --> coming

    coming <-- "bytes come, and are<br/>counted once written" --> writing[Writing]
    coming -- "keep" --> keeping[Keeping]
    keeping -- "the disk has it" --> coming

    coming -- "all has come" --> naming[Naming]
    naming -- "not yet" --> coming
    naming -- "it has its name" --> saved

    starting -- "it can't be made" --> again
    coming -- "discard" --> again
    keeping -- "the disk lost it" --> again
    naming -- "the disk lost it" --> again
    saved -- "the application is told,<br/>or discards" --> again
```

| State | On this computer's disk | `want` asks for | `part` | `saved` |
| --- | --- | --- | --- | --- |
| **Nothing** | nothing | the whole file | none | none |
| **Coming** | the `.part` file, as far as was counted | the rest, by the etag | where it is | none, or the file once it can have its name, if all of it has come |
| **Saved** | the file, by its name | the rest, which is empty | none | the file, once |

- **Bytes are counted once they are written.** A write that failed, or that no one waited for, is got again. Written twice, it
  is the same bytes in the same place.
- **"The disk lost it"** is when the system says that it didn't keep what was written. It says so once, so the library deletes the
  `.part` file there and then: to ask again would seem to go well. It is the same if someone else deleted the `.part` file by
  the time it is to have its name.
- **"Not yet"** is when the file can't have its name for any other reason, such as a folder that the application may
  no longer write to. All of the file is in the `.part` file. The next `saved` or `save` tries again, and asks the giver for
  nothing.
- **A gap** that the giver couldn't read is counted as it comes, with no step.
- **To start over,** `save` is given the whole file though some has come. It discards what there is, and goes on from Nothing.
- **Any other `Getting`,** of another file or from another place in this one, is refused as `NotTheRest`, and changes nothing.

## When the application stops waiting

An application stops the library by dropping the future that it waits for. That can be in any state. At rest, nothing happens. A step
goes on to its end by itself, and the next call waits for it before it does anything else, so two steps are not done at once.

| Stopped while | The next call finds | and is told |
| --- | --- | --- |
| Starting | Coming with nothing counted, or Nothing | no error: nothing was lost |
| Writing | Coming, without those bytes | no error: they are got again |
| Keeping | Coming, or Nothing | the error, if the disk lost it |
| Naming | Saved, Coming or Nothing | the error, if it isn't Saved |

`discard` is told of none of these. If the file was Naming, it can have its name by then, and stays. An application that is to delete that
one too asks `saved` first.

If the `Saving` itself is dropped, a file that was Starting is deleted, one that was Naming gets its name, and any other `.part` file
stays.

## After the program has ended

`keep` gives bytes in each state at rest, and `from_bytes` goes by them and by what is on the disk now:

```mermaid
flowchart TB
    bytes([from_bytes]) --> read{Can the bytes<br/>be read?}
    read -- no --> invalid[/InvalidData/]
    read -- yes --> was{What was it<br/>when kept?}

    was -- Nothing --> nothing([Nothing])
    was -- Saved --> named{Is a file there, as long<br/>as it was or longer?}
    named -- yes --> saved([Saved])
    named -- no --> nothing

    was -- Coming --> there{Is the .part file there,<br/>with what was counted?}
    there -- no --> nothing
    there -- yes --> locked{Does another<br/>Saving have it?}
    locked -- yes --> block[/WouldBlock/]
    locked -- no --> cut[Cut off what came<br/>after it was kept]
    cut --> coming([Coming])
```

At each of these, the system can also refuse to look, which is its own error. The bytes stay good then.

What the program was doing as it was killed makes no difference to what is counted, since the bytes are from an earlier keep. Two things
are left behind, though:

- **Killed while Starting,** or before the first keep: a `.part` file that nothing goes on with.
- **Killed after the file had its name,** with bytes that say Coming: the `.part` file is gone, so it starts over, and the person gets
  the file twice.

## What the application does

The library doesn't try again by itself. This is what an application has to choose from, each time that it goes on:

```mermaid
flowchart TB
    start([Go on]) --> told{Was it saved as<br/>it was stopped?}
    told -- "saved: the file" --> done([Tell the person,<br/>delete the bytes])
    told -- "saved: none" --> ask["get, with want<br/>if Changed: get, with Whole"]
    ask --> save[save]
    save --> how{How did get<br/>or save end?}
    how -- "Saved" --> done
    how -- "Lost" --> session[Wait for a session,<br/>get a new description]
    session --> start
    how -- "any other error" --> person{Ask the person}
    person -- "try again" --> start
    person -- "give up" --> discard([discard,<br/>delete the bytes])
```

- **`Lost` is the one that time can mend.** How long to wait is the application's choice. Portal has tried for as long as its community says
  before the session ends.
- **The others are news for the person.** Trying again helps once something has changed: the giver offers it again, a disk has
  room or a file is back.
- **An application can keep at any time that it isn't saving,** which is in each state at rest.
