<!-- SPDX-License-Identifier: BUSL-1.1 -->
# Vocabulary

- **Application**: the program that uses Portal Files, with a part on each of the two computers.
- **Other computer**: in a journey, the one that the person isn't using.
- **Offer**: a file or a folder that one computer lets the other use. It says whether files can be got from it, put in
  it and deleted from it, and whether changes to it can be forgotten.
- **Description**: what an application sends the other side to tell it of an offer: enough to show it to a person,
  decide about it and use it.
- **Giver** and **taker**: the side that made an offer, and the side that uses it. Each side is the giver of its own
  offers and the taker of the other's.
- **Address**: what is meant in an offer, as the names from the offer down to it. It is the same whatever system either
  computer runs.
- **Entry**: a file, a folder, a link, or something else that has a name in a folder.
- **Link**: an entry that leads to a path, which is followed to what is there: a symbolic link, and on Windows a
  junction or a mounted volume too.
- **Etag**: the giver's mark for a file as it was at one moment, as in HTTP ([RFC
  9110](https://www.rfc-editor.org/rfc/rfc9110#name-etag)). A file whose contents have changed has another. The taker
  can only compare it with another of the same file's, and send it back.
- **Copy**: the work of sending one file or one folder from either computer to the other. It lasts until all of it has
  arrived or it ends early. What arrives is a file or a folder, and not "a copy".
- **Gap**: a part of a file that couldn't be read, known by where it is and how long.
- **Operation**: one thing done in an offered folder: a file put or replaced, a folder made, something deleted, put back
  or forgotten.
- **Transaction**: a set of operations of which all are done or none.
- **Change**: a transaction that was done, as the journal has it.
- **Journal**: the record of the changes that were made in an offered folder, in order.
- **Keeper**: what holds the files that changes replaced or deleted, where they don't stay beside their places. The
  journal says what it holds.
- **Attach**: to give an offered folder its journal or its keeper, which can be the library's or the application's own.
- **Undo**, **redo** and **forget**: to take a change back, to make it again, and to erase what was held for it.
