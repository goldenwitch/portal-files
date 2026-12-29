<!-- SPDX-License-Identifier: BUSL-1.1 -->
# Proposal: the library

Two computers use each other's files over a session that an application has already started ([the
journeys](../README.md)). This is what is decided. The contract, the interfaces and the limits are worked out in code,
and written down from what works. [The walkthroughs](walkthroughs.md) follow a person through it, step by step.

The key words "MUST", "MUST NOT", "REQUIRED", "SHALL", "SHALL NOT", "SHOULD", "SHOULD NOT", "RECOMMENDED", "NOT
RECOMMENDED", "MAY", and "OPTIONAL" in this document are to be interpreted as described in BCP 14 ([RFC
2119](https://www.rfc-editor.org/rfc/rfc2119), [RFC 8174](https://www.rfc-editor.org/rfc/rfc8174)) when, and only when,
they appear in all capitals, as shown here. The other words with a meaning of their own are in [the
vocabulary](../vocabulary.md).

## Decided

- **Both sides are the same.** Each offers files and folders, and uses what the other offers. The contract is for one
  direction, and an application includes it twice, once for each.
- **The application tells the other side what is offered,** when and how it likes. The library gives it a description of
  each offer to send, which is the same type for a folder, a file, a disk or a download. From it, the other side can
  show the offer to a person, use it, and tell without asking for anything more:
  - what it is called, and whether it is a folder or the contents of one file
  - which verbs it allows, and whether a change to it can be undone
  - how long the contents are, when they were last changed and their etag, where those are known
  - whether a get that was cut off can go on from where it stopped
- **A description is what was so when it was made.** The giver checks each request against the offer as it is then.
- **The verbs are get, put, move and delete.** A get of a folder gives what is in it. A move gives a file or a folder
  another name, another folder, or both. It can go from one of a giver's offers to another, where both have the same
  journal. An offer says whether it allows getting, putting and deleting, and a move needs the last two.
- **An address is an offer and the names below it,** the same whatever system either computer runs. The library has its
  own model of files, and turns it into a system's form only where a file is read or written.
- **An offered folder is the root** for every address and link in it.
- **An etag tells whether something is still as it was.** A get gives one with each file, and the taker sends it back to
  change only what it saw, to go on with a copy only of the same contents, or not to get again what it has.
- **A change can be undone and redone.** What it replaced or deleted is moved aside, and erased once the change is
  forgotten.
- **A request for a change is a list of operations, and all of them are done or none.** One operation is a list of one,
  so there is one way to change anything. An application that wants each to be done or not by itself sends a request for
  each.
- **The operations are done in the order of the list,** each on what the ones before it left. What a list needs from the
  taker comes first, so nothing is changed if that doesn't all come.
- **A list is one change.** One record in the journal says that all of it is done, and one undo takes all of it back.
  Until that record, it is reversed if anything stops it. So everything in a list has the same journal.
- **What can't be reversed comes after that record,** which is erasing. A list can have forgetting in it, of what the
  list itself replaces or deletes, or of what an earlier change did. The erasing is tried again until it has worked.
- **An application attaches a journal and a keeper to a folder that it offers.** The journal records each change, and
  the keeper holds what was moved aside. Either can be the library's, in memory or in a folder on any computer, or the
  application's own. They only store and give back: the library makes every change and every check itself. Several
  folders can have the same journal.
- **The journal is the truth about what is held.** What a keeper has and the journal doesn't is a leftover, to be
  erased. What the journal has and the keeper doesn't is lost, and the journal comes to say so.
- **The application manages what is held, through the library.** It can list it, with what each thing is, how large, and
  whether the keeper has it yet; put one back, at its own place or another; forget one or many; and check the keeper
  against the journal. Each of these goes into the journal. An application doesn't change what a journal or a keeper has
  by itself.
- **What to hold, for how long, and when to ask the person are the application's to decide.** The library forgets
  nothing unless it is told to.

## What any version of it is held to

- A giver MUST NOT give, change or delete anything outside an offered folder, whatever links are in it and whatever
  another program does meanwhile.
- A giver MUST NOT erase anything that a change took out before the change is forgotten, or anything that it took out by
  mistake.
- A file MUST NOT be at its place with only part of its contents.
- A taker MUST NOT be able to forget a change unless the offer allows it, by any means.
- A journal or a keeper that fails, or never answers, MUST NOT lose a file, or keep the taker or a restart waiting
  without end.
- A copy that isn't whole MUST be said not to be, with what is missing.
- A list of operations MUST come to be done whole or not at all, whatever stops it. Where another program is in the way
  of reversing it, the library MUST touch nothing of that program's, and MUST say what is left aside.

## What is built first

Each on Linux, with both sides in one test:

1. **Get a folder** through an offer. This tries out offers, addresses and the contract.
2. **Replace a file and undo it,** with the journal and the keeper in memory, and then both in a folder. This tries out
   whether those are the right two things to attach, and what each is asked for.

Rescue moves to the library once it can do what `take_file`, `place_file` and `fetch` do today. Its contract can change
after that too, since a rescue is made anew often.

## Cases to test

Reviews of an earlier draft found that these go wrong easily.

- Getting: a link, `..`, `/proc` or a folder swapped for a link in mid-request that leads outside; a file that changes,
  or becomes shorter, as it is read; a file in `/proc` or `/sys`, whose length is wrong; a disk that stops answering
  part-way; a name that isn't text; entries that a hostile giver puts outside their folder.
- Changing: another program saving to the same name between any two steps; two puts to one name; a move of a folder into
  itself, onto a name that differs only in case, or to another file system, stopped at each step or with the first one
  changed while it is copied; a link already at the name; a program that stops at any step, of an undo as well as of a
  change; a file system with no swap, or whose file numbers don't last.
- The journal and the keeper: one that did what it was asked and whose answer was lost; two folders that share a keeper;
  two programs with one journal; a deleted folder with files in it that are held for other changes; a change forgotten
  while it is being held.
- A list: one that fails, or whose program stops, after each operation, while it is reversed, and part-way through the
  erasing; two operations in it on one name; two lists at once on the same names; one that is reversed after another
  program took a name that it needs.
- Saving on Windows: `a:b` and `a?b`; `Makefile` and `makefile`; `CON`; a junction.
