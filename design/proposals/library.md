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
  show the offer to a person, use it, and tell:
  - what it is called, and whether it is a folder or the contents of one file
  - what it allows, and whether a change to it can be undone
  - how long the contents are, when they were last changed and their etag, where those are known
  - whether a get that was cut off can go on from where it stopped
- **A description is what was so when it was made.** The giver checks each request against the offer as it is then.
- **The verbs are get, put, move, delete, undo and forget.** A get of a folder gives what is in it. A put can replace a
  file, and can make a folder. A move gives a file or a folder another name, another folder, or both. It can go from one
  of a giver's offers to another, where both have the same journal.
- **An offer allows each of getting, putting, deleting, undoing and forgetting, or doesn't.** To replace or to move
  needs both putting and deleting.
- **A person undoes their own changes.** The journal says who made each change, as the giver's application names them. A
  taker sees, undoes and forgets its own, where the offer allows that, and not another's. Without that, it can still ask
  what came of its own requests, each of which it gives a name.
- **The giver's application can undo and forget anyone's,** since the folder is its own. It is told whose each is, so
  that it can keep *undo* for the person's own changes, and show reversing someone else's as something else.
- **An address is an offer and the names below it,** the same whatever system either computer runs. The library has its
  own model of files, and turns it into a system's form only where a file is read or written.
- **An offered folder is the root** for every address and link in it.
- **An etag tells whether a file is still as it was,** as far as the giver can tell without reading it. A move doesn't
  change it. A get gives one with each file, and the taker sends it back to change only what it saw, to go on with a
  copy only of the same contents, or not to get again what it has.

### Changes

- **A request for a change is a list of operations, done as a whole.** If one can't be done, those before it are
  reversed. One operation is a list of one, so there is one way to change anything. An application that wants each to be
  done or not by itself sends a request for each.
- **The operations are done in the order of the list,** each on what the ones before it left. What a list puts comes
  first, and waits on the disk that it is for, outside everything that the list changes. Etags are of the files as they
  were before the list.
- **Changes in one journal are made one at a time,** once what they put has come.
- **One record in the journal says that a list is done.** Without that record it is reversed, in the opposite order, if
  anything stops it, even after its last operation. So everything in a list has the same journal.
- **What a change replaces or deletes is held,** so that the change can be undone. An undo is a change like any other:
  it reverses a whole list, and can be undone itself, which redoes the first.
- **Forgetting a change erases what was held for it,** and then it can't be undone. A list can forget what it does
  itself, or what earlier changes did. Since that can't be reversed, the erasing comes after the record, and is tried
  again until it has worked.
- **Where the file system can't swap two files in one step,** the giver takes the old one aside and then puts the new
  one in its place.

### Outcomes

Every request for a change comes to one of these, and the journal has it, if there is one:

- **Done:** all of the list.
- **Not done:** what had been done of it was reversed. The outcome says which operation couldn't be done, and why.
- **Not known yet:** the giver doesn't know whether its record is in the journal. It does no more, and reverses nothing,
  until the journal can tell.

**Done and not done can each have a remainder.** That is what the giver took from its place and couldn't put where it
belongs, because another program had taken the name meanwhile. A remainder is part of the outcome, and not a failure of
its own:

- The outcome lists each thing in it, with the address that it is from and why it couldn't go there.
- It is held like anything else, for as long as the application likes. It can be put back at its address once that is
  free, put at another, or forgotten.
- The library leaves the other program's file where it is.

### The journal and the keeper

- **An application attaches a journal and a keeper to a folder that it offers.** The journal records each change, and
  the keeper takes what is held off the disk it was on. Without a keeper, it stays aside there. Either can be the
  library's, in memory or in a folder on any computer, or the application's own. They only store and give back: the
  library makes every change and every check itself. Several folders can have the same journal.
- **The journal is the truth about what is held.** Each thing that a keeper has says which journal it is for. What it
  has for a journal that doesn't list it is a leftover, to be erased. What the journal lists and the keeper doesn't have
  is lost, and the journal comes to say so. What a keeper has for another journal, or for one that can't be read, is
  left alone.
- **The application manages what is held, through the library.** It can list it, with what each thing is, how large, and
  whether the keeper has it yet; put one back, at its own place or another; forget one or many; and check the keeper
  against the journal. Each of these goes into the journal. An application doesn't change what a journal or a keeper has
  by itself.
- **What to hold, for how long, and when to ask the person are the application's to decide.** The library doesn't forget
  a change by itself.

## What any version of it must do

- A giver MUST NOT give, change or delete anything outside an offered folder, whatever links are in it, and also when
  another program changes those meanwhile. A file that has another name elsewhere, and what is mounted in the folder,
  are inside it.
- A get MUST NOT write to what it reads.
- A giver MUST NOT erase what it took from its place until that is forgotten or a keeper has it. Before it erases what a
  keeper has, it MUST check that it is still what the keeper was given. With no journal, it erases that once the change
  is made.
- What is aside MUST NOT be listed in a folder, and no address leads to it. Deleting a folder for good MUST NOT erase
  what is held in it for a change that isn't forgotten.
- A put file MUST NOT be at its place with only part of its contents. One that was got has all of them, or the
  application is told of each gap.
- A list MUST come to be done or not done, whatever stops it, where the journal outlasts what stopped it. What it
  couldn't put back MUST be in the remainder.
- A taker MUST NOT be able to forget a change unless the offer allows it, or to see, undo or forget another's. That
  includes making so many changes that an older one is dropped.
- Where a journal or a keeper fails or doesn't answer, the giver MUST still have what the keeper hasn't said that it
  holds, and MUST answer the taker, and let a restart go on, after a time that the application sets.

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
  erasing; a move and then a replace of the new name, a folder made and then a file put in it, a folder moved and then a
  file put in it; two lists at once on the same names; a journal that recorded it and whose answer was lost.
- Remainders: another program that takes the name while a change is reversed, and while it is swapped back; one that is
  put back, put elsewhere, forgotten, and still there after a restart.
- Saving on Windows: `a:b` and `a?b`; `Makefile` and `makefile`; `CON`; a junction.
