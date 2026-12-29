<!-- SPDX-License-Identifier: BUSL-1.1 -->
# How Portal Files works

An application connects computers with Portal. With this library, a person at one of them can use files that are on
another. [The journeys](README.md) say what for, and [the walkthroughs](walkthroughs.md) follow a person through each
action, step by step.

The key words "MUST", "MUST NOT", "REQUIRED", "SHALL", "SHALL NOT", "SHOULD", "SHOULD NOT", "RECOMMENDED", "NOT
RECOMMENDED", "MAY", and "OPTIONAL" in this document are to be interpreted as described in BCP 14 ([RFC
2119](https://www.rfc-editor.org/rfc/rfc2119), [RFC 8174](https://www.rfc-editor.org/rfc/rfc8174)) when, and only when,
they appear in all capitals, as shown here. The other words with a meaning of their own are in [the
vocabulary](vocabulary.md).

## Offers

An application chooses a folder, or the contents of one file, and offers it to one computer, in a session that it has
with it. A download is offered as the contents of one file, and so are the raw bytes of a disk. For that offer, the
computer that made it is the **giver**, and the one that uses it is the **taker**.

- In one session, either computer can make offers, and can be the giver of some and the taker of others.
- A session joins two computers. An application with sessions to several can offer the same folder in each. Each of
  those is an offer of its own, with its own permissions.
- The giver's application tells the library who will use each offer.
- An offer says which of these its taker may do: get, put, delete, undo and forget. Replacing a file, and moving one,
  need both put and delete.
- The giver's application tells the taker's application of an offer, by a message of its own. The giver's library gives
  it a **description** to send. All descriptions have one form, which says:
  - what the offer is called, and whether it is a folder or the contents of one file
  - what the taker may do, and whether a change can be undone
  - how long the contents are, when they were last changed and their etag, where the giver knows those
  - whether a get that was cut off can go on from where it stopped
- The description says how the offer was when it was made. The giver checks each request against the offer as it is when
  the request comes.

## Files and their addresses

- The taker names a file or a folder by its **address**: the offer, and the names from there down. An address is written
  in the same way whether the giver runs Linux or Windows.
- The library describes files, folders and links in a form of its own. The giver's library makes that from what is on
  its disk, and the taker's library makes files from it.
- The giver follows a link in an offered folder as if that folder were the root of its disk. So a link to `/etc/hosts`
  leads to `etc/hosts` in the offered folder, or to nothing.
- With each file that it gives, the giver sends an **etag**. The taker sends that back to say which contents it means:
  to replace or delete the file only if it still has those, to get the rest of it, or to get it only if it has others.
  The giver makes the etag without reading the whole file, so it can miss a change that leaves the length and the time
  as they were, and a file that was deleted and replaced by one of the same length and time. Moving a file doesn't
  change its etag.

## Requests

- The taker can **get** a file, or a folder with what is in it.
- It can ask for a **change**, which is a list of operations. A single operation is a list of one. The operations are:
  - put a file or a folder, from the taker's computer
  - make a folder
  - move a file or a folder that is on the giver's computer
  - delete a file or a folder
  - put back one thing that is held, at its own address or another
  - undo an earlier change
  - forget an earlier change, or one thing that is held
- The taker's application gives each request a name. By that name it can ask for the outcome later, in another session
  too.
- The giver does a list as a whole. It gets the files that the list puts, before it does the first operation. Then it
  does them in order, each on what the ones before it left. If one can't be done, it reverses those before it, the last
  one first.
- An application that wants some done even if others can't be sends a request for each.
- A move gives a file or a folder another name, or puts it in another folder. That folder can be in another offer of the
  same giver, if the two offers have the same journal.
- The giver can get the files for several lists at once. It does the operations of one list at a time in each journal.
  When it moves or deletes a folder, it first ends each other list that is getting a file for that folder, and that list
  is not done.
- The taker's application can stop a request. If the giver hasn't begun the operations, the list is not done. If it has,
  the application says whether the giver finishes the list or reverses it. Once the list is recorded as done, it can be
  undone.
- The giver's application can ask for changes in the folder in the same way, in the name of a person at that computer.

## Outcomes

The giver answers each request for a change with its **outcome**:

- **Done:** each operation in the list was done.
- **Not done:** one couldn't be, and the giver reversed the ones before it. The outcome says which one, and why.
- **Not known yet:** the giver sent its record to the journal, and has no answer. It leaves the files as they are until
  the journal can say whether it has the record.

The first two can have a **remainder**. While it makes or reverses a change, the giver can have a file in its hands
whose place another program has taken. It leaves that program's file there, and lists its own in the remainder, with the
address that it is from. What is in a remainder is held, until it is put back or forgotten.

## Undoing

- When a change replaces or deletes something, the giver **holds** what was there: it moves it aside on its disk.
- **Undoing** a change reverses the operations in its list. That is a change too, and undoing that one does the first
  again.
- **Forgetting** a change erases what is held for it, and it can't be undone after that. A list can forget what it
  replaces or deletes itself, which is how something is deleted for good. The giver erases after it has recorded the
  list as done, and tries again if that fails.
- The journal keeps, with each change, the name of the person who asked for it. Through an offer that allows undoing, a
  taker can see and undo the changes in that person's name, whichever offer they came through. If it allows forgetting
  too, the taker can forget them.
- The giver's application can see, undo and forget all of them. It is told who asked for each, so that it can show a
  person their own changes under *undo*, and other people's in another way.

## The journal and the keeper

An application attaches a **journal** to a folder that it offers, and can attach a **keeper** too:

- The journal stores a record of each change. The giver writes one before it begins a list, and one once the list is
  done. If the giver's program stops after the first record and before the second, it reverses what was done of the list
  when it starts again. If it stops after the second, the list stays done.
- The keeper stores what is held, so that it doesn't take up space on the giver's disk. The giver hands it over after it
  has answered the request. Without a keeper, it stays on the giver's disk.
- The library comes with a journal and a keeper that work in memory, and with ones that work in a folder. That folder
  can be one that another computer offers. An application can write its own. Both store what they are given and give it
  back, and the giver's library does the rest.
- Several folders can have the same journal, or the same keeper. Each thing in a keeper says which journal it is held
  for.

The giver's application decides what to hold and for how long. It does that through the library, so that the journal has
a record of it. It can:

- list what is held, with its size, and whether the keeper has it yet
- have something put back, at its own address or another
- forget a change, or many
- check the keeper against the journal. What the keeper has for this journal, and the journal doesn't list, is erased.
  What the journal lists, and the keeper doesn't have, is recorded as lost.

The taker's application can do the first three for the changes in its person's name, as far as the offer allows. The
last is for the giver's alone.

## Rules

- A giver MUST NOT give, change or delete anything outside an offered folder, whatever links are in it, and also when
  another program changes those, or moves a folder out, meanwhile. A file that has another name elsewhere, and what is
  mounted in the folder, are inside it.
- A get MUST NOT write to what it reads.
- A giver MUST NOT erase what it took from its place until that is forgotten or a keeper has it. Before it erases the
  one on its own disk because the keeper has it, it MUST check that the one on the disk hasn't changed since it gave it
  to the keeper. With no journal, it erases it once the change is done.
- A giver MUST NOT show a taker what is aside, or act on an address that leads to it, through any of its offers.
  Deleting a folder for good MUST NOT erase what is held in it for a change that isn't forgotten.
- A file that is put MUST NOT have its name on the giver's disk until all of it has come.
- A file that a taker gets and saves MUST NOT have its final name until it has come to its end. Where part of it
  couldn't be read, the library MUST tell the taker's application of each gap. [How a file is saved](saving.md) has charts of
  what can become of it.
- Whatever stops a list, if the journal still has its records afterwards, the giver MUST go on until the list is done or
  not done. What it couldn't put back MUST be in the remainder.
- A taker MUST NOT be able to forget a change unless the offer allows it, or to see, undo or forget one in another
  person's name. That includes making so many changes that an older one is dropped.
- A giver MUST keep each thing that is held on its own disk until the keeper has said that it has it.
- The giver's application sets how long to wait for a journal or a keeper. Within that time, the giver MUST answer the
  taker, and MUST stop holding up a restart.
