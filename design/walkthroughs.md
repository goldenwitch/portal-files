<!-- SPDX-License-Identifier: BUSL-1.1 -->
# Walkthroughs

What happens, step by step, when a person does each of these. They are the [journeys](README.md) seen from inside. [How
it works](how-it-works.md) has the rules that they follow, and [the vocabulary](vocabulary.md) defines the words.

Unless a walkthrough says otherwise, the person uses the **taker's** computer, and the files are on the **giver's**. On
both, the application is what the person sees, and the library is what it calls.

- **Get:** [look through a folder](#look-through-a-folder), [get a file](#get-a-file), [get a folder](#get-a-folder)
- **Put:** [put a new file](#put-a-new-file), [replace a file](#replace-a-file), [edit a file](#edit-a-file), [make a
  folder](#make-a-folder), [put a folder](#put-a-folder)
- **Move:** [move or rename](#move-or-rename)
- **Delete:** [delete a file or a folder](#delete-a-file-or-a-folder), [delete for good](#delete-for-good)
- **Undo:** [undo and redo](#undo-and-redo), [settle a remainder](#settle-a-remainder), [look after what is
  held](#look-after-what-is-held)
- **Many at once:** [change several things together](#change-several-things-together)
- **Around them:** [let someone use a folder](#let-someone-use-a-folder-and-stop), [restart the giver's
  computer](#restart-the-givers-computer)

## In all of them

- **The person stops a get:** the giver stops sending. What was saved stays, under a name that says it is incomplete.
- **The person stops a put:** the list that it is in is not done, and the giver erases what it had written. If the operations have
  begun, the application chooses whether the list is finished or reversed, or asks the person.
- **The connection is lost, and the session goes on:** what is under way waits, and goes on when it is back.
- **The session ends:** each get ends, and so does each list whose operations haven't begun. If the person had asked for
  a change, they don't know yet whether it was made. In the next session, their application asks for the outcome, by the
  name that it gave the request.
- **The offer doesn't allow it, or isn't offered any more:** the giver says which, and does nothing. The application
  knows from the description what an offer allows, so it can leave out what isn't.
- **The giver's system refuses:** the change isn't made, and the person is told why.
- **Every change** is a list of operations, most often of one. The giver records it before it begins the operations and
  again once they are done, and then answers. [How it works](how-it-works.md#the-journal-and-the-keeper) says what
  becomes of one that is cut off between the two records.
- **Every outcome** is done, not done or not known yet. The first two can have a [remainder](how-it-works.md#outcomes).
  The application shows the person what is in it: "your old `notes.txt` is still held, and another program has saved a
  file by that name". It offers to put it somewhere else, or to forget it.
- **With no journal,** a change is made in the same way, and what it took out is then erased. The person is told
  beforehand that it can't be undone. If the program stops part-way through a list, nothing says what is left to
  reverse, and what was taken out stays aside. An application whose folder has no journal, or one that doesn't outlast
  the program, does best to send lists of one.

## Look through a folder

1. The person opens a folder that was offered. The application gets it without what is in the files.
2. The giver sends each entry: its name, what it is, and for a file its length, when it was last changed, and its etag.
3. The application shows them as they come. For a folder in it, the person opens that, and this starts again there.

- **An entry can't be read:** the giver says which, and goes on.
- **A link leads outside the folder:** it is shown as a link that can't be opened.

## Get a file

1. The person chooses a file, and where to save it. The application gets it with its contents.
2. The library writes it on this computer as it comes. The person sees how far it has got.
3. Once all of it has come, it gets its name here, and the time that it was last changed there.

- **They have it already:** the application sends the etag that it has. If the file is still the same, the giver says so
  and sends nothing.
- **It was cut off before:** the application asks for the rest, with the etag. If the file has changed since, it starts
  from the beginning.
- **This computer's disk is full:** the library stops, and the person can go on from there once there is room.
- **It changes while it is being sent:** the giver says so at the end. The application can get it again.
- **Part of it can't be read:** the giver says where and how much, and goes on. The library writes zeros there.
- **This computer can't have that name, or has a file by it:** the library gives it another, and says which.

## Get a folder

1. The person chooses a folder, and where to save it.
2. The giver sends each entry with what is in it, and the library saves each as a file is saved above.
3. At the end, the person sees what is missing, what has gaps, and what has another name here.

- **It was cut off before:** the application looks through the folder, and gets each file that it doesn't have, that had
  gaps, or that has another etag now.
- **The disk stops answering in one file:** the giver says that no more of it can be read, and goes on to the next.

## Put a new file

1. The person chooses a file and a place in the offered folder. The file can as well be a download, or anything else
   that the application can read.
2. The library offers it to the giver for this put alone, and asks for it to be put there.
3. The giver checks the place, gets the file from that offer, and writes it beside the place under a name of its own.
   The person sees how far it has got.
4. Once all of it is on the disk, the giver moves it to its name in one step that fails if the name is taken.

- **Something has that name already:** the giver says so, before it gets the file or at step 4. The application goes on
  as in the next one.
- **There is no room, or the giver's system can't have that name:** the person is told which.
- **What is sent can't be read to its end:** nothing is put, and the application is told, as it is its own file or
  download.

## Replace a file

1. The person puts a file where there is one. The application gets what is there, shows its length and when it was last
   changed, and asks.
2. They say yes. The application asks for the put, with the etag of the file that it showed.
3. The new file comes as above, beside the old one. The giver swaps the two, and looks at what it took out.
4. If that has the etag, the change is made, and the old file is held.

- **The file changed after the person looked:** the giver swaps the two back, and says so. If yet another has come to
  that place by then, it stays there, and the one that was taken out is the remainder. The application shows the file as
  it is now, and asks again.
- **A program has the old file open:** it can go on writing to it. That goes into the old file, which is held. The giver
  looks at it again before it erases it for a keeper, but what is written after that is lost.

## Edit a file

1. The person opens a file. The application gets it, and keeps its etag.
2. They change it on their own computer, for as long as they like.
3. They save. The application replaces the file, with the etag from step 1.

- **Someone else changed it meanwhile:** the giver puts nothing there. The person still has their own file, and can look
  at the other, save theirs under another name, or replace the other with its new etag.
- **They save again:** the giver gave the new file's etag with its answer, so the application uses that.

## Make a folder

1. The person gives a name, and the application asks for a folder there.
2. The giver makes it, in a step that fails if the name is taken.

- **There is a folder by that name:** the giver says so. An application that only wanted one to be there goes on.

## Put a folder

1. The person chooses a folder on their computer, and a place where there is nothing.
2. The library offers it to the giver for this put alone. The giver gets it as in *Get a folder*, and writes all of it
   beside the place.
3. Once it has all of it, it moves the folder to its name in one step. It is one change, and undoing it takes the whole
   folder out.

- **There is a folder there already:** the two are put together a file at a time, as the application decides: it looks
  through the one that is there, and puts or replaces each file. Each is a change of its own.
- **Something in it can't be read, or can't be written there:** nothing is put. The application is told what it was, and
  can leave that out and ask again.

## Move or rename

1. The person gives a file or a folder another name, or moves it to another folder. The application asks for one move,
   with the etag if it is a file.
2. The giver ends each put under way in a folder that is moved, as for a delete.
3. It moves it in one step that fails if the new name is taken. That takes as long for a large folder as for a small
   file, and nothing goes between the computers.
4. The person sees it at its new place. Nothing is held, since nothing was replaced or deleted.

- **The new name is taken:** nothing is moved. The application shows what is there, and asks for another name, or
  deletes that first.
- **The file changed after the person looked:** it stays where it was, and the application shows it again and asks.
- **The new place is on another disk:** it can't be done in one step, and the person is told that it takes as long as a
  copy. It is still one change, and nothing goes between the computers:
  1. The giver copies it to the new disk, beside the new place. The person sees how far it has got, and can stop it.
  2. It moves the new one to its name, and then the first one aside. If a file in it has another etag than it had as it
     was copied, or files have come or gone, the giver reverses both and says so.
  3. It records, in one record, that it has been moved. The first one is held, as with any change, and takes up space
     until that is forgotten. An application that wants the space at once sends the move and forgetting it in one list.
     Until the record, anything that stops it leaves the first one in its place, and the new one is erased.
- **Part of it can't be read, or the new disk can't hold all that it is:** nothing is moved.
- **The new place is in another of the giver's offers:** it is the same as within one, if the two have the same journal
  and the second allows putting. If they have journals of their own, no one record can say that it is done, and the
  giver refuses.
- **The new place is on the taker's computer:** the giver's journal has no record of what is saved there. So the
  application gets it, and asks for the delete once all of it is there. If something stops between, there is one on each
  computer. Undoing the delete puts the giver's back, and leaves the taker's where it is.
- **A link in the folder led to something outside it:** it can lead elsewhere from the new place, since the link itself
  isn't changed.

## Delete a file or a folder

1. The person chooses it, and *delete*. For a folder, the application gets what is in it, as far down as it wants to
   say, and shows what will go.
2. They say yes. The application asks for the delete, with the etag if it is a file.
3. The giver ends each put under way in that folder. Those puts are told that their folder has gone.
4. It moves the file or the folder aside in one step, with all that is in it. That takes as long for a million files as
   for one, and there is no time at which part of a folder is deleted.
5. The person sees that it has gone. If a keeper is attached, the giver gives it what was deleted, which can take long,
   and then erases what it moved aside.

- **It changed after the person looked:** a file is left as it was, and the application shows it again and asks. A
  folder has no etag, so what was added to it goes too. Undoing brings it back.
- **The space isn't free yet:** it is once a keeper has the folder, or the change is forgotten. The application can say
  so.
- **The keeper fails:** what was deleted stays aside on that disk. It can still be undone, and the giver's application
  is told.
- **Someone is getting files from the folder:** that copy goes on to its end.

## Delete for good

The person wants the space now, or wants nothing of it to be left.

1. The person chooses *delete for good*. The application shows what will go, and that it can't be undone. If it wants
   the older contents of files in that folder gone too, it asks the library what is held for them.
2. They say yes. The application sends one list: delete the folder, forget that, and forget the older contents that it
   chose.
3. The giver checks that the offer allows all of it, and moves the folder aside.
4. It records, in one record, that the folder is deleted and all of that is forgotten, and answers.
5. It erases the folder and the rest, aside or in the keeper, and records that. What is held in the folder for changes
   that aren't forgotten, it first moves out, and holds on.

- **Something stops before 4:** the folder is put back, and nothing is forgotten.
- **Something stops after 4, or the keeper can't be reached:** the journal says what is still to be erased. The giver
  goes on until it is, and the application can say meanwhile that something is left.

## Change several things together

The person selects forty photos and deletes them, or sends three settings files that have to match.

1. The application asks itself what the person would want if one of them can't be done. If the rest should still be, it
   sends a request for each, and shows which failed. If not, it sends one list, and the rest of this follows.
2. The giver checks that the offer allows every operation, and gets every file that the list puts. If one doesn't come,
   nothing is done.
3. It checks that each file that the list changes has the etag that was sent. If one doesn't, nothing is done, and the
   application is told which.
4. It does the operations in order, looking each time at what it took out.
5. It records, in one record, that all of it is done, and answers. The person sees one change, and undoing it takes back
   all of it.

- **One can't be done after others were:** the giver reverses those, and says which one it was. The person sees the
  photos where they were.
- **Another program takes a name while the giver reverses:** its file is left alone, and what belongs there is the
  remainder. The outcome is still *not done*, and the rest is where it was.
- **Another program looks during step 4:** it can see some done and some not, since a file system can't change several
  names at once.

## Undo and redo

1. The person looks at the changes that they made. The application gets those from the giver's journal, if the offer
   allows undoing.
2. They choose one, and *undo*. The giver looks at whether what the change left is still there, and does the reverse of
   each operation, the last one first. As with any list, they are done as a whole:

   - a file or a folder that was put is taken out, and held. A folder goes with all that is in it now
   - a folder that was made is taken out. If something is in it now, the undo is not done
   - a file that was replaced is swapped with the old one, and the new one is held
   - what was moved is moved back, in the same way
   - what was deleted is put back

3. The person sees it as it was, and can redo the change, which is the same the other way.

- **A part of it was forgotten:** the change can't be undone, and the application doesn't offer that.
- **What the change left has been changed since,** by them or by someone else: nothing is touched. The application shows
  what is there now. If the later change is theirs, they can undo that first. If it isn't, it stays, and they can have
  what is held put back at another place.
- **Something else has the name of what was deleted:** neither is touched. It can be put back at another place.
- **The folder that it was in has gone, or is somewhere else now:** the person is told. If they deleted or moved it
  themselves, undoing that comes first.
- **A keeper has it:** the giver gets it back first, beside its place, which can take long. The person can see how far
  that has got.
- **The keeper can't give it back:** nothing is changed, and the person can try again.

## Settle a remainder

The person asked for forty photos to be deleted. One couldn't be, so the others were put back. Meanwhile, another
program had saved a new file by the name of one of those.

1. The outcome is *not done*, with one thing in its remainder. The application says which photo couldn't be deleted, and
   that `beach.jpg` has no place to go back to, because there is another file by that name.
2. The person can look at both. They choose one of these, now or later:

   - have it put back at another address, or by another name
   - have it put back at its own, once the other file has gone from there
   - forget it, if they want the other one

3. The journal records what they chose, and the remainder has one thing less.

- **They close the application without choosing:** it stays held, and is among what is held the next time that they
  look.
- **The offer doesn't let the taker undo or forget:** the taker's application says that something was left, and the
  giver's own application settles it.

## Look after what is held

1. The application asks the library what is held for a folder that it offers, or for one offered to it that allows
   undoing, where it is told of the person's own changes alone. Remainders are among it. The journal answers, with how
   large each is, whether or not the keeper can be reached.
2. The person chooses what to forget, or the application does by its own rule: what is older than a month, all but the
   last few, or what takes most space.
3. The giver records each as forgotten, and then erases it.
4. Now and then, or when something seems wrong, the giver's application has the library check the keeper against the
   journal. The library erases what the keeper has and the journal doesn't, and records as lost what the journal has and
   the keeper doesn't.

- **Someone emptied the keeper by other means:** the check finds that, and those changes are shown as ones that can't be
  undone. An undo before the check finds it for that one change.
- **Several folders share a keeper:** each journal answers for its own. The check erases only what was held for this
  one.

## Let someone use a folder, and stop

The person here is the folder's owner, at the giver's computer.

1. The owner chooses the folder, who may use it, and what each of them may do: get, put, delete, undo, forget.
2. Their application attaches a journal, and a keeper if they want one. It offers the folder in the session with each
   person's computer, and sends each the description.
3. Those people use it as above. The owner sees each change in the journal, with who asked for it. *Undo* offers the
   changes that the owner made through the application. To reverse someone else's, the owner chooses that change, and
   the application says whose it is.
4. The owner stops offering the folder to one of them, or to all. The giver ends what is under way, and answers nothing
   more in it. The journal stays, so the owner can still undo what was done.

- **Someone uses an old description:** they find nothing, since the giver looks at the offer each time.

## Restart the giver's computer

1. Someone asks for the giver's computer to restart, at that computer or at a taker's. The giver's application lists
   each get under way, from every taker, and whichever application they are at says that those will be cut off.
2. If the journal doesn't outlast the program, nothing can be undone after this. The application sees what is held, and
   decides with the person whether to put it back, forget it, or leave it on the disk. What it leaves is under the
   giver's own names, which the library gives to the application.
3. They say yes. The giver ends each get, and takes nothing new. A put that isn't yet on the disk goes on, unless the
   application stops it, and a change that was begun is finished.
4. The computer restarts.

- **The keeper is still being given something:** the giver stops that, and starts it again when the journal is next
  opened.
