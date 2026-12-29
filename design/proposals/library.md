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
- **The verbs are get, put and delete,** as Rescue's are. A get of a folder gives what is in it. An offer says which of
  them it allows.
- **An address is an offer and the names below it,** the same whatever system either computer runs. The library has its
  own model of files, and turns it into a system's form only where a file is read or written.
- **An offered folder is the root** for every address and link in it.
- **An etag tells whether something is still as it was.** A get gives one with each file, and the taker sends it back to
  change only what it saw, to go on with a copy only of the same contents, or not to get again what it has.
- **Changes are made in transactions.** The contract takes a set of operations in one request, and all of them are done
  or none. One change by itself is a transaction of one, so there is one way to change anything.
- **Each operation is paired with the one that takes it back:** putting a file with taking it out, deleting with putting
  back, and replacing with swapping again. That pair is what reverses a transaction that fails part-way, and what undoes
  and redoes one that was done.
- **The journal decides whether a transaction was done.** It is, from the record that says so, and not before. One that
  was cut off before that record is reversed.
- **Forgetting can't be taken back,** so it is done after that record, and again until it has worked. What a change
  replaced or deleted is moved aside, and erased once the change is forgotten.
- **An application attaches a journal and a keeper to a folder that it offers.** The journal records each change, and
  the keeper holds what was moved aside. Either can be the library's, in memory or in a folder on any computer, or the
  application's own. They only store and give back: the library makes every change and every check itself.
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
- A transaction MUST NOT be left part-way: whatever stops it, all of it comes to be done or reversed. Where another
  program is in the way of reversing it, the library MUST touch nothing of that program's, and MUST say what is left.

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
- Changing: another program saving to the same name between any two steps; two puts to one name; a link already at the
  name; a program that stops at any step, of an undo as well as of a change; a file system with no swap, or whose file
  numbers don't last.
- The journal and the keeper: one that did what it was asked and whose answer was lost; two folders that share a keeper;
  two programs with one journal; a deleted folder with files in it that are held for other changes; a change forgotten
  while it is being held.
- Transactions: one that fails, or whose program stops, after each of its operations and while it is being reversed; two
  operations in one on the same name; two transactions at once on the same names; one that is reversed after another
  program took a name it needs.
- Saving on Windows: `a:b` and `a?b`; `Makefile` and `makefile`; `CON`; a junction.
