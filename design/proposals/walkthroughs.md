<!-- SPDX-License-Identifier: BUSL-1.1 -->
# Walkthroughs

What happens, step by step, when a person does each of these. They are the [journeys](../README.md) seen from inside,
and follow from [what is decided](library.md). [The vocabulary](../vocabulary.md) defines the words.

In each, the person uses the **taker's** computer, and the files are on the **giver's**. On both, the application is
what the person sees, and the library is what it calls.

## Look through a folder

1. The giver's application offers a folder, and sends its description to the other side.
2. The taker's application shows the folder's name and what can be done in it.
3. The person opens it. The application gets the folder without what is in the files.
4. The giver sends each entry: its name, what it is, and for a file its length, when it was last changed, and its etag.
5. The application shows them as they come. For a folder in it, the person opens that, and step 3 repeats.

- **An entry can't be read:** the giver says which, and goes on. The application shows it as unreadable.
- **A link leads outside the folder:** it is shown as a link that leads nowhere. Opening it finds nothing.

## Delete a folder

1. The person chooses a folder and *delete*. The application gets what is in it, as far down as it wants to say, and
   shows what will go. From the offer's description it knows whether that can be undone, and says so.
2. The person says yes, and the application asks the library to delete it.
3. The giver checks that the offer allows it, and ends each put under way in that folder. Those puts are told that their
   folder has gone.
4. The giver records in the journal that it is about to delete the folder.
5. It moves the folder aside in one step, with all that is in it. That takes as long for a million files as for one, and
   there is no time at which part of the folder is deleted.
6. It records that this is done, and answers. The person sees that the folder has gone, and can undo it.
7. If a keeper is attached, the giver gives it the folder, which can take long. Once the keeper has all of it, the giver
   erases what it moved aside. Until then the folder still takes up space on that disk, and so it does for as long as
   there is no keeper and the change isn't forgotten.

- **A file was added or changed after the person looked:** it goes too, since a folder has no etag. Undoing brings it
  back.
- **The connection is lost before the answer:** the person doesn't know whether it was deleted. When it is back, the
  application looks in the journal, which says.
- **The giver's program stops between 4 and 6:** when it starts again, it sees from the journal what it was doing, looks
  at what is there, and records whether it was done. That needs a journal that outlasts the program.
- **Another disk is mounted in the folder, or the system refuses:** nothing is deleted, and the person is told why.
- **The keeper fails:** the folder stays aside on that disk. It can still be undone, and the giver's application is
  told.
- **Someone is getting files from the folder:** that copy goes on to its end, from the folder where it is now.
- **No journal is attached:** the folder is erased after step 5, file by file, and can't be brought back.

## Delete for good

The person wants the space now, or wants nothing of it to be left.

1. The person chooses *delete for good*. The application shows what will go, and that it can't be undone. If it wants
   the older contents of files in that folder gone too, it asks the library what is held for them.
2. They say yes. The application asks for one transaction: delete the folder, forget that, and forget the older contents
   that it chose.
3. The giver checks that the offer allows all of it, records what it is about to do, and moves the folder aside.
4. It records that the transaction is done, and answers.
5. It erases the folder and the rest, beside their places or in the keeper, and records that.

- **Something stops before 4:** the folder is put back, and nothing is forgotten.
- **Something stops after 4, or the keeper can't be reached:** the journal says what is still to be erased. The giver
  goes on until it is, and the application can say meanwhile that something is left.
- **The offer doesn't let the taker forget:** none of it is done, and the application says so at step 1.

## Change several files together

A program's settings are in three files that have to match.

1. The person changes them on their computer, and chooses to send them. The application asks for one transaction:
   replace each of the three, each with the etag of the one that it saw.
2. The giver gets all three, and writes each beside its place. Until it has them all, nothing that people see has
   changed.
3. It records what it is about to do, and swaps them one after another, looking each time at what it took out.
4. It records that the transaction is done, and answers. The person sees one change, and undoing it brings all three
   back.

- **One of them was changed by someone else:** the giver swaps back those that it had done, and says which one it was.
  None is replaced.
- **Something stops between two swaps:** when the giver starts again, it finds no record that the transaction is done,
  and swaps them back.
- **Another program reads the files during step 3:** it can see some new and some old, since a file system can't swap
  three at once.
- **Another program takes a name while the giver swaps back:** that file is left alone. The person is told which of
  theirs is still aside, and can put it back at another place.

## Undo a delete

1. The person looks at the changes that were made. The application gets them from the giver's journal.
2. They choose the delete, and *undo*.
3. The giver checks that nothing has the folder's name now. If a keeper has the folder, the giver gets it back first,
   beside its place, which can take long. The person can see how far that has got.
4. It records that it is about to undo the delete, moves the folder to its place in one step, and records that it is
   done.
5. The person sees the folder again, and can redo the delete.

- **Something else has that name now:** neither is touched. The application can ask the person for another place, and
  the folder is put back there.
- **The folder that it was in has gone too:** the person is told. If that was deleted here, undoing that comes first.
- **The keeper can't give it back:** nothing is changed, and the person is told. They can try again.

## Free the space of what was deleted

1. The application shows the changes that still take up space, and how much.
2. The person chooses some, and is told that they can't be undone after this.
3. The giver records each as forgotten, and then erases what was held for it, beside its place or in the keeper.

- **The offer doesn't let the taker forget:** the application doesn't show this. The giver's own application can still
  do it.
- **The program stops part-way:** when it starts again, it erases the rest.

## Look after what is held

1. The application asks the library what is held for a folder that it offers. The journal answers, whether or not the
   keeper can be reached.
2. It forgets what it no longer wants, by its own rule: what is older than a month, all but the last few, or what takes
   most space. The person needn't be asked, if the application says how it does this.
3. Now and then, or when something seems wrong, it has the library check the keeper against the journal.
4. The library erases what the keeper has and the journal doesn't. It records as lost what the journal has and the
   keeper doesn't.

- **Someone emptied the keeper by other means:** the check finds that, and the changes are shown as ones that can't be
  undone. An undo before the check finds it for that one change.
- **Several folders share a keeper:** each journal answers for its own. The check erases only what was held for this
  one.

## Put a new file

1. The person chooses a file on their computer and a place in the offered folder.
2. The taker's library offers the file to the giver, for this put alone, and asks for it to be put there.
3. The giver checks the place, gets the file from that offer, and writes it beside the place under a name of its own.
   The person sees how far it has got.
4. Once all of it is on the disk, the giver records that it is about to put it, moves it to its name in one step that
   fails if the name is taken, and records that it is done.
5. The person sees the file there.

- **The person stops it, or the connection is lost for good:** the giver deletes what it wrote. Nothing has the file's
  name.
- **Something has that name already:** the giver says so at step 3, or at step 4 if it came meanwhile. The application
  goes on as in the next walkthrough.
- **There is no room, or the name isn't one that the giver's system can have:** the person is told which.

## Replace a file

1. The person puts a file where there is one. The application gets what is there, shows its length and when it was last
   changed, and asks.
2. The person says yes. The application asks for the put again, with the etag of the file that it showed.
3. The new file comes as in the last walkthrough, beside the old one.
4. The giver records what it is about to do, swaps the two files, and looks at what it took out.
5. If that has the etag, it records that it is done. The old file is held as a deleted folder is, and the person can
   undo it.

- **The file changed after the person looked:** the giver swaps the two back, and says so. The application shows the
  file as it is now, and asks again.
- **It changed after the swap:** a program that had the old file open can still write to it. That goes into the old
  file, which is there to be undone until a keeper has it.

## Get a folder that can't all be read

1. The person chooses a folder, and where to save it.
2. The giver sends each entry, with what is in the files, and the library saves each as it comes.
3. Where the disk can't be read, the giver says how much is missing and where, and goes on. The library writes zeros
   there.
4. The library tells the application each file that is missing, has a gap, or has another name than it had, because this
   computer can't have that one. The person sees the list at the end.

- **The connection is lost for a while:** the copy goes on when it is back.
- **It is lost for good, part-way through:** in the next session, the application looks through the folder, and gets
  what it doesn't have, or what has another etag now. It goes on with the file that was cut off from where it stopped,
  if that file has the same etag.

## Let someone use a folder, and take it back

1. The person who has the folder chooses it, and whether the other may only read, or also put and delete, and forget.
2. Their application attaches a journal, and a keeper if they want one, offers the folder, and sends its description.
3. The other person uses it as in the walkthroughs above. The owner sees each change in the journal, and can undo it.
4. The owner takes the folder back. The giver ends what is under way, and answers nothing more in it. The journal stays,
   so the owner can still undo what was done.

- **The other side sends an old description:** it finds nothing, since the giver checks the offer each time.

## Restart the giver's computer

1. The person asks for a restart. The application lists what is being copied, and says that it will be cut off.
2. They say yes. The giver ends each get, and takes nothing new. A change that has been recorded is finished, and a put
   that isn't yet on the disk goes on, unless the application stops it.
3. If the journal doesn't outlast the program, nothing can be undone after this. Before step 2, the application sees
   what is held, and decides with the person whether to put it back, forget it, or leave it on the disk. What it leaves
   is under the giver's own names, and the library gives those to the application.
4. The computer restarts.

- **The keeper is still being given something:** the giver stops that, and starts it again when the journal is next
  opened.
