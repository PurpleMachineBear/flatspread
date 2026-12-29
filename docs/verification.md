# What is proven, and what is tried

Pages are captured, removed, put back, moved, marked and taken again in any order, several things
happen at once, and all of it can be undone. No list of examples covers that. So the rules are
checked for **every** order, as far as a computer can go through them, and tried at random beyond.

## Every order: `src/app/proofs.rs`

Each check starts with a small book, does everything that can be done to it, does everything to
what comes of that, and so on, until nothing new appears. A rule is checked in every state. If one
is broken, the check prints the shortest way there. This is called explicit-state model checking,
which is what TLC does for TLA+. Here it runs the functions that the app itself uses wherever that
is possible. What had to be described a second time, and so could differ from the program, is named
in the table.

| Rule | How far it goes | What is run |
|---|---|---|
| An undone step was never done: the book is exactly as if there had been only the other steps, and after a redo as if there had been this one as well. No photo is lost or belongs to two pages, pages made meanwhile are not replaced by older ones, and all is there after a restart | begins with 2 photos; 1 more comes, 3 steps that are remembered; photos come and are taken again, pages are removed, put back, sorted, left out, accepted and turned; beyond that a sample, which proves nothing: 20,000 ways of 60 steps, with 7 photos and 12 steps remembered | the code of the app |
| The next photo goes where somebody wanted it, and turned pages are captured only when somebody wants that and the book lies open where it goes on | two books, a retake, a place to insert at, and a photo on its way, without limit | the code of the app |
| An order asked for by somebody who has not heard of the latest changes yet is still understood | 4 photos, every order, any of them taken again once or six times, one taken out | the code of the app |
| What was decided about a page stays with it, however the photo is divided or turned; undo brings back what held | one photo with one or two pages | the code of the app |
| The files of a page are there as long as somebody needs them, and gone afterwards | one photo; worker, export and user, in every order of their steps; reading the text is left out | the threads are a model, written by hand; what they do to the book is the code of the app |
| Only what somebody has seen is fine: whatever else turns out to be wrong with that page is told, and a jump of the numbers that was accepted is not told again, whichever pages beside it are left out, while the same jump elsewhere still is | every set of seven flaws seen first and found later, on either page or one over both, turned or not, after a restart as well; two gaps in a book of 9 pages, each page left out or not both times | the code of the app |
| An export harms nothing in the folder it goes to, neither what was there nor what somebody else puts there at any moment; and if it fails, nothing of it stays behind | a file or a folder of pictures; under each of four names a file, a folder, a broken link or nothing; at each step something new, a failure, the end of the app, or both | the code of the app; that others do not write over what is there is taken for granted |
| The panel for the folder of exports begins in one that is there, and makes none but our own for that | one chosen or not, there or away; our own there, not there, or impossible to make | the code of the app |
| Pages missing from a book are told by the numbers printed on the others, whichever of these are left out of the export; and nothing is told where none is missing, or before enough was read | books of 14 and 16 pages, every choice of pages left out or not yet read; any block of pages missing from books of up to 200 | the code of the app |

The number of steps is the one real limit: a mistake that needs a longer way than that is not found.
`PROOF_DEPTH=5` goes one further, through 4 million states for the undo. It takes five to ten minutes
and is done with every upload. Of each state only two sums of 64 bits are kept; that two states
share both and one is therefore skipped is possible in theory.

The undo was once kept in the window as a list of ways back, one for each kind of change, and three
rules with 14 million states watched over it. Mistakes kept turning up all the same. Now a step
keeps the book as it was, which shares all that did not change, and the way back is the same for
everything (`src/app/steps.rs`). There is less to check since there is less that can go wrong.

**A check that cannot fail proves nothing.** So `every_precaution_is_needed` takes the precautions
away one by one, and a mistake has to be found each time.

## Every step on the disk

The checks above know nothing of files. Three more let the app itself work on real folders, with
nothing rewritten, through every one or two of 12 actions after each other (three with
`PROOF_DEPTH=5`): capture, retake, undo, redo, remove, put back, leave out, sort, throw a book away
and bring it back.

- **It ends at any step.** Before every single write, renaming or deletion the app is stopped, and
  started again; that start is stopped at every step as well. Then every photo has to be there once,
  in its place, in the right book and marked as before, either as if the action had not begun or as
  if it had been done.
- **The disk refuses.** From every step on it is full, or cannot be written to, or just that one step
  fails. What reports a failure has changed nothing; what was done holds, and is saved as soon as
  that is possible, also if the book is thrown away, and got back from the trash; and if the app ends before, no photo is lost or doubled.
- **Another program changes the book** between two of these actions, at any place. What it wrote
  stays, whoever changes the book afterwards is told that it was not done, and no photo is lost. The app looks for that right before it writes a book. Between that
  look and the writing lies a moment, far less than a second, for which no system offers a remedy:
  what another program writes just then is lost.

Pages that can be made again give way to photos and books where the disk is full.

Here, too, precautions were taken away to see whether that is noticed, by hand: 11 of 12 were. Four of
these only after the checks had been extended for them. All rules hold without the last one as well,
which only tidies up at once what the next start would tidy up anyway.

What they leave out: they take it that the disk writes things in the order in which it is asked to.
After a power cut that need not be so. The app has the system write each file and folder out before
it goes on, but no test here cuts the power.

## Any order: `tests/walk.mjs`

Wanders through the real interface in a real browser, with a simulated scanner and in windows of
any size, and does whatever can be done there, exports included. After each step every book has to be
exactly as it was noted when it was at that step before, and all books are undone to the beginning
and redone to the end. The files on the disk have to fit the books. Every second walk is in a hurry and waits
for nothing. This is no proof, but it includes all that the checks above leave out: the interface,
the server, the disk and the clock. A walk that fails prints its number, which repeats it:

    node tests/walk.mjs target/release/flatspread demo 1 NUMBER

## What neither tells

Whether something looks right, reads well or is easy to find, and how a real scanner behaves.
Nor whether the pictures are good: that is what the tests in `src/core` measure. Two rules there are
about books as well: what a page lends to those after it does not depend on what was lent to it, so
that errors cannot add up; and a retake is only filled in from the same page. Both are tried on a few
photos.

## The rule

All of this runs with every upload, and a failure is mended before anything else goes in. Whoever
changes how books, files, threads or undo work

1. says in `proofs.rs` what must always hold, and lets the check use the function of the app;
2. shows that it fails without the change, or without the precaution that the change adds;
3. adds a new action of the interface to `tests/walk.mjs`.

A mistake that somebody finds by hand gets a rule that would have found it, not just an example.
