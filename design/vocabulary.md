<!-- SPDX-License-Identifier: BUSL-1.1 -->
# Vocabulary

*Session* is as in [Portal's vocabulary](https://github.com/goldenwitch/portal/blob/main/spec/vocabulary.md).

- **Ask**: one request of a taker's, for as much of an offer as it says. [How a taker asks](asking.md) has all that it can say.
- **Solver**: the part of the giver that chooses what to do next for an ask. It neither reads nor sends.
- **Application**: the program that uses Portal Files. It runs on each computer that makes or uses offers.
- **Other computer**: in a journey, the one that has the files, or that they are put on, and that the person isn't
  using.
- **Offer**: a folder, or the contents of one file wherever they come from, that one computer lets another use, in one
  session. It says what that one can do with it.
- **Description**: what the giver's application sends the taker's to tell it of an offer: enough to show it to a person,
  decide about it and use it.
- **Giver** and **taker**: for one offer, the computer that made it, and the one that uses it. In a session, a computer
  can be the giver of some offers and the taker of others.
- **Address**: what is meant in an offer, as the names from the offer down to it. It is the same whatever system either
  computer runs.
- **Entry**: a file, a folder, a link, or something else that has a name in a folder.
- **Link**: an entry that leads to a path, which is followed to what is there: a symbolic link, and on Windows a
  junction or a mounted volume too.
- **Etag**: the giver's mark for a file as it was at one moment, as in HTTP ([RFC
  9110](https://www.rfc-editor.org/rfc/rfc9110#name-etag)). A file whose contents have changed has another, as far as
  the giver can tell without reading it. The taker can only compare it with another of the same file's, and send it
  back.
- **Copy**: the work of making one file or one folder again somewhere else, on the other computer or on another disk. It
  lasts until all of it has arrived or it ends early. What it makes is a file or a folder, and not "a copy".
- **Gap**: a part of a file that couldn't be read, known by where it is and how long.
- **Operation**: one thing asked for in an offered folder: a file or a folder put, moved or deleted, a folder made,
  something held put back, or a change undone or forgotten.
- **Change**: a list of operations that is asked for in one request, and done as a whole.
- **Held**: kept so that a change can be undone. What is held is aside or in a keeper.
- **Aside**: on the giver's disk, near the place that it was taken from, under a name of the library's own.
- **Outcome**: what came of a request for a change: done, not done, or not known yet.
- **Remainder**: the part of an outcome that says what the giver took from its place and couldn't put where it belongs,
  because another program had taken the name. It is held.
- **Journal**: the record of the changes that were made in an offered folder, in order.
- **Keeper**: what holds the files that changes replaced or deleted, where they don't stay beside their places. The
  journal says what it holds.
- **Attach**: to give an offered folder its journal or its keeper, which can be the library's or the application's own.
- **Undo**, **redo** and **forget**: to take a change back, to make it again, and to erase what was held for it.
