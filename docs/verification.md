# What is proven, and what is tried

Pages are captured, removed, put back, moved, marked and taken again in any order, several things
happen at once, and all of it can be undone. No list of examples covers that. So the rules are
checked for **every** order, as far as a computer can go through them, and tried at random beyond.

## Every order: `src/app/proofs.rs`

Each check starts with a small book, does everything that can be done to it, does everything to
what comes of that, and so on, until nothing new appears. A rule is checked in every state. If one
is broken, the check prints the shortest way there. This is called explicit-state model checking,
which is what TLC does for TLA+. Here it runs the functions that the app itself uses, so there is
no second description of them that could differ from the program.

| Rule | How far it goes | What is run |
|---|---|---|
| Removed pages come back to their place, and no photo is lost or doubled | 4 photos, steps without limit | the code of the app |
| What was decided about a page stays with it, however the photo is divided or turned; undo brings back what held | one photo with one or two pages | the code of the app |
| Undo and redo give back the very order there was; a book made for something goes with it when that is undone, but never with a page that somebody removed | 4 photos, 4 steps that are remembered | the code for the book; the list of steps is rewritten, as it is JavaScript in the app |
| Undo and redo give back all settings and looks, also of pages taken out or taken again meanwhile | 2 photos, 2 retakes, 3 steps | the same |
| Pages that move to another book while they are marked or made again are neither lost, doubled nor outdated, and somebody makes those that are still to be made | 3 photos, 2 marks, 2 changes of their looks or retakes, 2 moves | the code of the app; the work itself is a model |
| The files of a page are there as long as somebody needs them, and gone afterwards | one photo; worker, text recognition, export and user, in every order of their steps | the threads are a model, written by hand; what they do to the book is the code of the app |

The number of steps is the one real limit: a mistake that needs a longer way than that is not
found. `PROOF_DEPTH=5` goes one further for the order of the pages and for moves, through twenty million
states. It takes some minutes and 1 GB, and is done with every upload. Of each state only two sums
of 64 bits are kept; that two states share both and one is therefore skipped is possible in theory.

**A check that cannot fail proves nothing.** So `every_precaution_is_needed` takes the precautions
away one by one, and a mistake has to be found each time.

## Any order: `tests/walk.mjs`

Wanders through the real interface in a real browser, with a simulated scanner, and does whatever
can be done there. After each undo and redo everything visible has to be exactly as it was noted
before, and the files on the disk have to fit the books. Every second walk is in a hurry and waits
for nothing. This is no proof, but it includes all that the checks above leave out: the interface,
the server, the disk and the clock. A walk that fails prints its number, which repeats it:

    node tests/walk.mjs target/release/flatspread demo 1 NUMBER

## What neither tells

Whether something looks right, reads well or is easy to find, and how a real scanner behaves.
Nor whether the pictures are good: that is what the tests in `src/core` measure.

## The rule

All of this runs with every upload, and a failure is mended before anything else goes in. Whoever
changes how books, files, threads or undo work

1. says in `proofs.rs` what must always hold, and lets the check use the function of the app;
2. shows that it fails without the change, or without the precaution that the change adds;
3. adds a new action of the interface to `tests/walk.mjs`.

A mistake that somebody finds by hand gets a rule that would have found it, not just an example.
