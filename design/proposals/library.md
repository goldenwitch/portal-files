<!-- SPDX-License-Identifier: BUSL-1.1 -->
# Proposal: the library

Two computers use each other's files over a session that an application has already started ([the
journeys](../README.md)). Each side offers files and folders, and the other gets, puts and deletes what is in them by
[address](../vocabulary.md). Both sides are the same, and what a side can use is what it was offered.

The library has its own model of files, which holds what Linux and Windows each have. A file is turned from its system's
form into the model as it is read, and into a system's form as it is written, and nowhere between.

An application attaches two things to a folder that it offers: a [journal](#the-journal), which records each change, and
a [keeper](#the-keeper), which holds what was replaced or deleted. The library has some for one computer, and an
application can attach its own, such as one that writes to storage elsewhere. The other side sees no difference.

The key words "MUST", "MUST NOT", "REQUIRED", "SHALL", "SHALL NOT", "SHOULD", "SHOULD NOT", "RECOMMENDED", "NOT
RECOMMENDED", "MAY", and "OPTIONAL" in this document are to be interpreted as described in BCP 14
([RFC 2119](https://www.rfc-editor.org/rfc/rfc2119), [RFC 8174](https://www.rfc-editor.org/rfc/rfc8174)) when, and only
when, they appear in all capitals, as shown here. The other words with a meaning of their own are in
[the vocabulary](../vocabulary.md).

## The contract

`files.contract` is for one direction. An application includes it twice, with its sides the other way round:

```text
include from_machine desk taker
include from_desk desk giver
```

```text
# The conversations of Portal Files in one direction. The giver offers files and folders, and the taker asks for what
# is in them. An application includes this contract twice, once for each direction.
#
# An offer is a number that the giver gave. An address says what is meant in it: names from the offer down, with a
# slash between each two, and nothing for the offer itself. A name is any bytes but a slash and a zero, and is not "."
# or "..". A version is the giver's mark for a file, folder or link as it was, and nothing where any will do. A time
# is nanoseconds from the start of 1970 in UTC, as 64-bit two's complement. A reason is detail for a person to read:
# the message says what went wrong.
#
# System is 1 for Unix, where mode is the permission bits, and owner and group are numbers. It is 2 for Windows, where
# mode is the file attributes and the others are 0. It is 0, as they all are, where none of these is known.

# Gets what is at an address. For a folder, that is the folder and what is in it, with what is in the folders below too
# if below is set. Files come with their contents if contents is set. From is where to start in a file.
#
# Each entry comes after the folder it is in, and before anything outside that folder. In a file, Data is the next
# bytes, Gap says that this many couldn't be read, and Ended that there are no more, and whether the file changed as
# it was read. Broken says that no more of the file can be read. A Link has its text, as its system has it, and inside
# says whether it leads to something in the offer, and to the address of that. Other is what has no contents to give,
# such as a device. Missing says that an entry, or the rest of the folder named, couldn't be read. Got says that this
# is all.
kind get = taker:Get(offer u64, address bytes 32768, version bytes 64, below bool, contents bool, from u64) giving
giving = giver:Folder(address bytes 32768, version bytes 64, modified u64, system u64, mode u64, owner u64,
                      group u64) giving
       / giver:Link(address bytes 32768, version bytes 64, modified u64, text bytes 32768, inside bool,
                    to bytes 32768) giving
       / giver:Other(address bytes 32768, version bytes 64) giving
       / giver:Missing(address bytes 32768, reason text 1024) giving
       / giver:File(address bytes 32768, version bytes 64, modified u64, system u64, mode u64, owner u64,
                    group u64, sized bool, length u64) reading
       / giver:Got / giver:Unoffered / giver:Refused / giver:Absent / giver:Changed / giver:Unfit(reason text 1024)
       / giver:Unreadable(reason text 1024) / giver:Leaving
reading = giver:Data(data bytes 65536) reading / giver:Gap(length u64) reading / giver:Ended(changed bool) giving
        / giver:Broken(reason text 1024) giving / giver:Leaving
limit get 8
pace get giver 8
cancel get taker 256

# Puts a file at an address, with the contents that the taker offers in the other direction by the number source, or
# makes a folder there. Replaces is the version of the file that it takes the place of, and nothing where nothing is
# to be there. Placed gives the change its number in the journal, or 0 if none is kept.
#
# Occupied says that something is there, Changed that it is not the version named, Absent that the folder to put it in,
# or the file to replace, isn't there, Unfit that the giver's system can't have it, Full that there is no room for it,
# or for another change in the journal, Unwritable that it couldn't be written, and Undelivered that the source didn't come whole.
kind put = taker:Put(offer u64, address bytes 32768, source u64, replaces bytes 64) putting
         / taker:Make(offer u64, address bytes 32768) putting
putting = giver:Placed(change u64, version bytes 64) / giver:Unoffered / giver:Refused / giver:Occupied
        / giver:Changed / giver:Absent / giver:Unfit(reason text 1024) / giver:Full
        / giver:Unwritable(reason text 1024) / giver:Undelivered / giver:Leaving
limit put 4
cancel put taker 256

# Deletes what is at an address, if it is the version named. A folder with anything in it is deleted only if below is
# set. Deleted gives the change its number, as Placed does.
kind delete = taker:Delete(offer u64, address bytes 32768, version bytes 64, below bool) deleting
deleting = giver:Deleted(change u64) / giver:Unoffered / giver:Refused / giver:Absent / giver:Changed
         / giver:NotEmpty / giver:Full / giver:Unfit(reason text 1024) / giver:Unwritable(reason text 1024)
         / giver:Leaving
limit delete 1

# The journal of an offer: its changes that can be undone or redone, the oldest first. What is 1 for a file put where
# there was nothing, 2 for a file replaced, 3 for a folder made, 4 for what was deleted, and 5 for what the giver took
# out by mistake and couldn't put back.
kind journal = taker:Journal(offer u64) telling
telling = giver:Change(change u64, address bytes 32768, what u64, undone bool) telling
        / giver:Told / giver:Unoffered / giver:Refused / giver:Leaving
limit journal 1
pace journal giver 8
cancel journal taker 256

# Undoes a change, does it again, or forgets it, which erases what was kept for it. Unknown says that the journal has no
# such change, or that it is undone already or not undone. The rest are as in put and delete.
kind revise = taker:Undo(offer u64, change u64) revising / taker:Redo(offer u64, change u64) revising
            / taker:Forget(offer u64, change u64) revising
revising = giver:Revised / giver:Unoffered / giver:Refused / giver:Unknown / giver:Occupied / giver:Changed / giver:Absent
         / giver:NotEmpty / giver:Unwritable(reason text 1024) / giver:Leaving
limit revise 1
```

## Offers

- The giver numbers its offers from 1, and doesn't use a number again in the session. The application tells the other
  side what each offer is, in a conversation of its own.
- An offer is a **folder**, or the **contents** of one file. Contents have the empty address alone. They are read at any
  place, as a file or an opened disk is, or once from the start, as a download is.
- An offer allows getting, putting, deleting and forgetting, each or not. The giver MUST answer `Refused` to what isn't
  allowed. To replace a file, both putting and deleting MUST be allowed. Contents allow getting alone, and have no
  journal.
- A `Get` of contents that can be read once MUST be answered `Unoffered` after the first, and `Unfit` where `from` isn't
  0.
- When the application withdraws an offer, the giver MUST answer `Unoffered` to each new request in it, and end each
  `Get` under way with `Leaving`, and each put that hasn't moved its file to its name yet with `Unoffered`.

## Addresses

- The giver MUST answer `Unfit` to an address that has an empty name, `.`, `..` or a zero byte in it, and to a name that
  its system can't have. On Windows, that is a name with a control character or one of `\ : * ? " < > |` in it, one that
  ends in a dot or a space, and a device's name, such as `CON`.
- On Linux a name is its bytes. On Windows it is the name in [WTF-8](https://simonsapin.github.io/wtf-8/), which is
  UTF-8 that can also hold the names Windows allows and Unicode doesn't.
- Neither side changes a name to another form of the same letters, or to another case. Whether `readme` finds `README`
  is up to the giver's file system.
- As text, for a person or a URI, each byte that isn't a letter, a digit, a slash or one of `-._~` is `%` and two
  hexadecimal digits, as Rescue writes its own.

## Staying inside the folder

The offered folder is the root for every address and link in it.

- The giver MUST follow a link in an address, the last name included, as if the offered folder were the root of its file
  system. A link's text that starts at a root starts at the offered folder, and `..` there stays there.
- The system MUST do that as it opens the file, and not the giver before it, since a link can change in between. On
  Linux this is `openat2` with `RESOLVE_IN_ROOT` and `RESOLVE_NO_MAGICLINKS`. A Linux without it, before 5.6, can't
  offer a folder. On Windows the giver opens one name at a time from the folder before it, without following links, and
  works out each link by this rule.
- For what is in a folder, and for a put and a delete, the giver MUST open the folder as above and then work from the
  opened folder, by name, without following a link.
- Files that also have a name elsewhere (hard links) are in the folder, and on Linux so is what is mounted in it. On
  Windows, a junction and a mounted volume are links, and lead outside unless this rule finds what they name inside.

## Getting

- **The first entry is what the address leads to,** at the address that was asked for. Below it, links are given as
  links.
- **A link is `inside`** if following it by the rule above reaches something.
- **A version** is made of the file's number in its file system, its length and the time it was modified. On a file
  system that keeps no such numbers, as FAT doesn't, it is the other two. Moving a file doesn't change it. A program
  that changes a file and sets that time back isn't noticed.
- **A `Get` that names a version** MUST be answered `Changed` if the file has another. A taker that goes on with a file
  from where it stopped MUST name the version it has.
- **A file is given to the length it has as it is opened,** which `File` says, wherever the giver starts. The kernel's
  own files, such as those in `/proc` and `/sys`, say a wrong one. Where contents are asked for, the giver MUST read the
  first 65,536 bytes before it sends `File`: if the file ends within them, that is its length. If it doesn't, and says
  that it is empty, or the length isn't known, `sized` is false, `length` is 0, and the file is given to its end.
- **What can't be read is a `Gap`.** The giver MUST try the 4,096-byte block that a failed read starts in by itself
  before it gives that block as a gap. After 16 MiB in a row that can't be read, it MUST send `Broken` and go on to the
  next entry.
- **`Ended` says `changed`** if the version is another after the last read, or the file ended before `length`.
- The giver MUST send `Missing` for what it can't open or list, and go on. Where the address is too long, and where the
  rest of a folder can't be listed, it names the folder.
- The taker MUST cancel a `Get` with an entry that isn't directly in a folder that it was given and hasn't been left.
  The same goes for a `Missing` that names neither such an entry nor such a folder. It MUST expect any bytes in a name.

## Changing

A change is a put, a folder made, or a delete. The giver doesn't write over a file. It takes the old one out of its
place, and doesn't erase it until the change is forgotten.

### In what order

Every change goes through these steps, whatever is attached, and so does each undo and redo. Only the second touches
what people see, and only the others reach what is attached.

| | Step | Who does it |
|---|---|---|
| 1 | Record what is about to be done, as `Planned` | the journal |
| 2 | Do it, and check what was taken out. That stays beside its place | the giver, in the offered folder |
| 3 | Record that it was done, as `Done`, and answer the taker | the journal |
| 4 | Record that what was taken out is about to be held, as `Keeping`, hold it, and record that as `Kept` | the journal, and the keeper between the two |
| 5 | Erase what is beside the place | the giver, in the offered folder |

With no keeper attached, steps 4 and 5 don't happen, and what was taken out stays beside its place. A keeper can take as
long as it needs: the taker has its answer, and the change can be undone, before it starts.

### Names beside the place

The giver writes and leaves files beside the one that is changed, under names of its own: `.portal-files.` and 16 random
hexadecimal digits. It MUST create or move each there in a step that fails if the name is taken.

While the giver uses such a name, a `Get` leaves it out, an address with it is `Absent`, and a folder with nothing else
in it is empty. Any other name of that form is an entry like the rest, so what was left behind can be found, and got or
deleted.

### A put

1. The giver checks the address, and gets the source from the taker, in the other direction, with `contents` set. It
   writes each part to a file of its own before it takes the next. A gap in the source, or a source that changed as it
   was read, makes the put `Undelivered`.
2. It gives the file the time that the source has. Where both systems are Unix, it gives it the permission bits of the
   source too, without set-user-ID, set-group-ID and the sticky bit, and otherwise those of any new file. A file that
   replaces another gets the owner, the group and the permissions of that one instead, as far as the giver can set them.
   It flushes the file to the disk, and then records the change as `Planned`.
3. Where nothing is to be replaced, it moves the file to its name in one step that fails if anything has that name. If
   it does fail for that, the giver answers `Occupied`.
4. Where a version is to be replaced, it swaps the two files in one step, and checks what it took out. If that isn't the
   version named, it swaps them back and answers `Changed`. Only a file can be replaced: for anything else it answers
   `Occupied`.
5. It flushes the folder, where the file system can, records the change as `Done`, and answers `Placed`.

If a put ends in any other way, the giver MUST delete the file that it wrote, and record a change that was `Planned` as
`Dropped`. A put that is stopped as it finishes can still be made, and is then in the journal.

### A delete

The giver records it as `Planned`, moves the entry to a name of its own beside it, checks what it took out, records it
as `Done`, and answers `Deleted`. If what it took out isn't the version named, it moves it back, records `Dropped`, and
answers `Changed`. The version of a folder says nothing of what is in the folders below it. The giver MUST answer
`Changed` to a `Delete` that names no version, and `Refused` to one of the offer itself.

### Checking what was taken out

Another program can change the name between any two steps, so the giver looks at what it has, and not at what it
expected.

- It MUST open the entry before it moves it, keep it open until it has checked, and compare what it took out with what
  it opened as well as with the version.
- What it took out wrongly, it moves back in a step that fails if the name is taken. If that fails, it MUST leave it
  beside, and record it as `Stray`, a change of kind 5. Undoing that puts it back once the name is free.
- Before it erases a file by a name of its own, it MUST check in the same way that it is the one it means to erase, and
  otherwise leave it as above.

A program that opened a file before the giver took it out can still write to it. Those writes are in the file as long as
it is beside its place. They are lost once a keeper has the file or the change is forgotten.

A file system may lack a step that these need:

- With no swap, the giver takes the old file out first, and then puts the new one in. For a moment, there is nothing by
  that name.
- With no move that fails where the name is taken, the giver MUST answer `Unwritable`, and change nothing.

## The journal

A journal is a list of records that only grows. The giver decides what each says, and the journal only has to store
them, in order:

```rust
trait Journal {
    /// Adds the record numbered `at`, from 0. It returns once the record is as safe as this journal makes one.
    async fn append(&self, at: u64, record: &[u8]) -> Result<(), NotAppended>;
    /// The records from the one numbered `from`, in order.
    async fn read(&self, from: u64) -> Result<Records, String>;
    /// Whether the records outlast the program.
    fn lasts(&self) -> bool;
}
```

What any journal is held to:

- It MUST store a record only as the next one. If `at` is taken by the same bytes, that is a success, so that the giver
  can try again when it doesn't know whether a record arrived. If it is taken by others, that is `NotAppended::Taken`.
- It MUST NOT change or drop a record. A record is at most 131,072 bytes, and the journal takes it as bytes with no
  meaning.

What the giver does with one:

- A record starts with the version of the format, which is 1, and then says what it is:

  | Record | Says |
  |---|---|
  | `Opened` | the number of the offered folder in its file system |
  | `Planned` | a change is about to be made, undone or redone: its number, its address, the versions before and after, and the names beside the place |
  | `Done`, `Dropped` | what was planned was done, or wasn't |
  | `Stray` | what was taken out wrongly and is still beside its place, and by what name |
  | `Keeping`, `Kept` | a keeper is about to hold what the change took out, by this key, and does hold it |
  | `Forgotten` | a change can't be undone any more, and what is held for it is about to be erased |
  | `Erased` | what was held by this key, or by this name beside the place, is erased |

- If `Planned` can't be appended, the giver MUST NOT make the change, and answers `Unwritable`. If `Done` can't, the
  change stands, and the giver answers that it was made.
- When it doesn't know whether a record arrived, or a later one than `Planned` failed, the giver MUST append the same
  bytes at the same number again before any other record. Until that succeeds, it answers `Unwritable` to each further
  change. A `Planned` that arrives after its change was refused is followed by `Dropped`.
- After `Taken`, another program is using the journal. The giver MUST make no more changes in the folder. It puts back
  what it has done and not recorded, or leaves what it took out beside its place, and tells its application.
- The changes that a taker sees, and what can be undone, are worked out from the records from the first on. Numbers of
  changes go on from the last one in the journal.

**With no journal attached,** nothing is recorded. A change has the number 0, it can't be undone, and what it took out
is erased once it has been checked. What would be a `Stray` stays beside its place, and the giver tells its application.

### Undo, redo and forget

- **Undo** puts back what the change took out, and takes out what it put in, by the same steps. **Redo** does the same
  the other way.
- Changes can be undone in any order. The giver MUST NOT undo or redo one if what is there isn't the version that the
  change left: it answers `Changed`, `Occupied` or `Absent`. A folder that was made is taken out whatever its version,
  if it is the same folder and is empty, and otherwise the answer is `NotEmpty`.
- What a keeper gives back is a new file, with another version. The giver writes it beside the place first, MUST record
  its version in `Planned`, and treats it as the one that it stands for, so that the change before it can be undone too.
- What an undo or a redo takes out is held in its turn, by a key of its own. What the keeper gave back is then erased
  there.
- **Forget** erases what is held for a change, beside its place or by the keeper, and frees that space. The giver MUST
  record `Forgotten` first, then erase, and then record `Erased`. If that is a folder with files beside their places in
  it that are held for other changes, the giver forgets those changes too.
- The giver holds the last 100 changes that aren't forgotten, or as many as the application says. When there are that
  many, it forgets the oldest, if the offer allows forgetting. If not, it MUST answer `Full` to a further change, so
  that the taker can't push out what the owner of the folder may want back. A `Stray` doesn't count, and is forgotten
  only when someone asks for that.
- The taker can undo and redo a change that the offer would allow it to make, and forget one if the offer allows
  forgetting. The giver's own application can do all of these in any case.

### Opening and closing

- While a folder is offered with a journal, the giver MUST hold a lock on the folder that no other program can also
  hold, and MUST NOT offer it if it can't get one. On Linux that is `flock` on the opened folder.
- When a journal has records, the giver MUST first check that `Opened` is of the same folder. If it isn't, it MUST NOT
  offer it. An application attaches the same journal in the next session, and that is how changes outlast one.
- The giver then finishes what was cut off, before it answers any request:
  - A `Planned` with nothing after it: it looks at the address and the names beside it. If all of it was done, it
    records `Done`. If not, it goes back to how things were before, and records `Dropped`. Where what it finds is
    neither, it touches nothing, and records what is beside the place as `Stray`.
  - A `Keeping` without a `Kept`: it has the keeper forget that key, and starts step 4 again.
  - A `Kept` with the thing still beside its place, and a `Forgotten` without its `Erased`: it erases what is left.
- When the application closes a journal that lasts, nothing is forgotten. When it closes one that doesn't, the giver
  forgets every change first, since no one could find what was left. It leaves each `Stray` beside its place, and tells
  the application its name. A program that stops before that leaves the files beside their places.

### How long an attached thing can take

The application sets how long the giver waits for a journal, 30 seconds if it doesn't say, and how long for a keeper to
take the next piece of what it is given, or to give one. After that, the giver goes on as if the call had failed with no
word of whether it was done. So the taker gets its answer, and `leave` returns, whatever is attached. What isn't
finished by then is finished when the journal is next opened.

## The keeper

A keeper holds what changes took out, so that it doesn't take up space in the offered folder:

```rust
trait Keeper {
    /// Holds the entries by `key`. It returns once all of them are as safe as this keeper makes them.
    async fn keep(&self, key: &Key, entries: Entries) -> Result<(), String>;
    /// The entries, as they were given.
    async fn give_back(&self, key: &Key) -> Result<Entries, String>;
    /// Erases what is held by `key`, whole or in part. If nothing is, that is a success.
    async fn forget(&self, key: &Key) -> Result<(), String>;
    /// Whether what it holds outlasts the program.
    fn lasts(&self) -> bool;
}
```

`Entries` is what a `Get` of the thing with everything below it gives, so a keeper needs to know nothing of the system
that a file is from. A `Key` is 32 random bytes, which the giver makes for each thing that it has held, so one keeper
can serve many folders.

What any keeper is held to:

- It MUST hold every entry whole before `keep` succeeds. What it has of one that failed, it keeps by that key until it
  is told to forget it, and MUST NOT give back.
- It MUST take a second `keep` by the same key in place of the first.

What the giver does with one:

- It MUST erase what is beside the place only once `Kept` is in the journal. Until then an undo uses what is there. If a
  change is undone or forgotten while it is being held, the giver stops that, and has the keeper forget the key.
- It MUST NOT give a keeper what `Entries` can't hold all of: something with a gap, a `Broken` file, a `Missing` or an
  `Other` in it, a file with another name elsewhere, or one that changed as it was read. The same goes for a folder with
  files beside their places in it that are held for other changes. All of that stays beside its place. So does what a
  keeper failed to hold, and the giver tells its application of either.
- If a keeper can't give something back, the giver answers the undo with `Unwritable`, and changes nothing.
- A keeper that lasts needs a journal that does, since the keys are in it. The giver MUST refuse such a keeper
  without such a journal. The other way round is allowed: the giver then forgets what the keeper held when the journal is next opened.

What isn't in the library's model, such as access control lists, is lost when a keeper gives a file back. It isn't lost
by what stays beside its place.

## What can be attached

| | Outlasts the program | Outlasts the computer's disk | Needs |
|---|---|---|---|
| **Journal in memory** | no | no | nothing. The library attaches it if the application says nothing |
| **Journal in a folder** | yes | if the folder is on another computer | a folder |
| **No keeper** | yes, beside each place | no | nothing. This is what the library does if the application says nothing |
| **Keeper in memory** | no | no | memory, up to a size that the application says. It fails what is larger |
| **Keeper in a folder** | yes | if the folder is on another computer | a folder |
| **One of the application's own** | as it is made | as it is made | the interface above |

The library has all but the last.

- **The folder** is one on this computer, or one that another computer offers through Portal Files. The two are the same
  to the library, so a shared folder on a third computer needs nothing more. Offered for this, it SHOULD have no journal
  of its own.
- **A journal in a folder** writes each record as a file whose name is its number, put where there is nothing. A name
  that is taken is `Taken`, or a success if the contents are the same.
- **A keeper in a folder** writes each change as a tar archive, as [below](#writing-to-a-computers-own-files), and reads
  it back.
- **A keeper in memory** loses what it holds if the program stops. An application that attaches one has chosen that.
- **Two in one.** One that writes to its own disk first and to other storage later is itself a journal, or a keeper. So
  the library has no rule for that, and it says for itself how safe a record is when it returns.
- **Records and entries hold names and contents.** One that sends them elsewhere SHOULD encrypt them first.

One for Azure's append blobs, for instance, fits `append` as it is, since Azure can refuse an append that isn't at the
position it was meant for. It would be a crate of its own, and this library doesn't depend on it.

## Writing to a computer's own files

The library gives an application two ways to keep what it gets. Neither writes over a file.

- **Saving in a folder** creates each entry as a new one, working from the opened folder without following links. Where
  the system can't have a name, it writes a character as `%` and two digits: each that it can't have, a last dot or
  space, and the first of a device's name. Where the name is taken, as `Makefile` is on Windows once `makefile` is
  there, it adds a number. It tells the application each name that it changed. It makes a link where the link leads
  inside what was got and the system lets it, and otherwise says that it didn't. Gaps are zeros, and the application is
  told of each.
- **A tar archive**, in the pax format, holds every name and link as it was. Gaps are zeros in it, and the application
  is told of each. A file whose length isn't known and is more than 65,536 bytes is left out, and the application is
  told.

## Stopping, restarting and losing the connection

- When the application lets go of a get or a put before it ends, the library MUST cancel its conversation.
- Of the eight gets in a direction, the library MUST keep four for puts. A request past what the contract allows at once
  fails as `Busy`.
- `leave` is for before a restart. From then on, a side answers each new request with `Leaving`, and ends each get under
  way so, which makes a put on the other side that takes from it `Undelivered`. Its own puts and deletes under way go
  on. It returns once each has ended, what a keeper is being given is held or left, and each journal is closed. `stay`
  undoes it for a computer that didn't restart, and opens them again.
- While Portal looks for a lost connection, a copy waits, and goes on when it is found. When the session ends, each copy
  ends with it, and the offers too. In a new session, the taker asks for the files that it doesn't have, and for the
  rest of the one that was cut off.
- A session can't finish while a copy is under way, so the application stops them all before it closes the session.

## What an application gets

It is the same on both sides, here on Rescue's desk:

```rust
let (bindings, files) = portal_files::files();
let running = rescue::desk::Bindings {
    write_image: ..,
    from_machine: bindings.taker,
    from_desk: bindings.giver,
}
.run(side)?;
let files = files.join(running.from_machine.clone());

let theirs = files.theirs(number);                  // an offer of the other side's
let mut got = theirs.get(&address, All).await?;     // or Entries, or Details
while let Some(piece) = got.next().await? { .. }    // an entry, data, a gap, or what is missing

let change = theirs.put(&address, contents, NothingThere).await?;   // or Replacing(version)
theirs.undo(change).await?;

let folder = Folder::at("/srv/shared")?
    .journal(InFolder::at(records))                 // or any Journal
    .keeper(InFolder::at(kept));                    // or any Keeper
let mine = files.offer(folder.allow(Get | Put));    // mine.number(), until it is let go
```

Each failure is a value that says which of the contract's it is, with its reason where it has one. Three more come from
the application's own side: `Busy`, `Stopped`, and `Lost`, where the session ended. A put whose contents failed gives
the application's own error back. The sentences that a person reads are the application's.

## In Rescue

- The contract includes this one twice, in place of `take_file`, `place_file` and `fetch`. Rescue keeps what it ranks
  above those, now above `from_machine.get` and `from_desk.get`. Any application SHOULD rank the conversations that its
  users wait on above those two.
- The machine offers `/`, with everything allowed, forgetting included, and says its number in `Hello`. It offers the
  contents of each disk, for getting, and says the number in the disk's `Disk`.
- The desk offers one file at a time, for a put. Its web fetcher stays in Rescue, and gives contents.
- `files/<path>` stays the URI of a file. The page and the desk commands save a folder as a tar archive, as now. Before
  a file is replaced or deleted, they say what would be lost, as they do for a disk.
- The machine attaches a journal in memory and no keeper. Its own files are in memory too, so a journal in a folder
  there would last no longer. The desk can later offer a folder for both, with no change to the contract.
- `World` loses `take_file` and `place_file`. Before a restart, the machine waits for `leave`, and then for its disk
  writes.
- Its sticks have to be made again. [Showing the screen with Portal
  Remote](https://github.com/goldenwitch/portal-rescue/issues/72) needs that too, so one release SHOULD carry both.

## The order it is built in

The contract holds all of it from the start, since a change to it means minting communities again.

1. Offering folders on Linux, offering contents on both, getting, and the tar archive.
2. Putting, deleting and undoing on Linux, with both interfaces, the journal in memory and no keeper.
3. The journal and the keeper in a folder, and the keeper in memory.
4. Saving in a folder, on Linux and Windows.
5. Offering folders on Windows. Until then the library has no way to do so there.

Rescue can move to it after the second.

## Shown by

- Each journey's outcomes, over a session in memory, with each system's own file system.
- Every way out of an offered folder that a link, `..`, `/proc` or a change of link in mid-request can try: none gives a
  file from outside.
- Names from each system, including those that aren't text, got, saved on the other and put back.
- A put, a delete, an undo and a redo, each stopped at every step, and each with another program changing the file at
  that step: whatever was there is still there, or is in the journal.
- One set of tests that the library gives for any journal, and one for any keeper. Each of its own passes them, and an
  application runs them on what it makes.
- The program stopped at every step of a change, an undo and a forget, and opened again with the same journal: each
  change is there or isn't, and nothing is lost.
- A journal and a keeper that fail, that never answer, and that do what they were asked but say nothing, at every call:
  the taker gets an answer, `leave` returns, and nothing is lost.
- A giver that sends entries out of order or outside their folder: the taker cancels, and has written nothing outside.
- Rescue's contract, including this one twice, compiles, and Rescue's own tests of files pass.
