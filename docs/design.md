# Design

One Cargo package without any crates: two binaries, plus a page of HTML, CSS and JavaScript that
is compiled in.

| Module | Work |
|---|---|
| `core` | from a photo to clean pages; knows nothing of files or devices |
| `px`, `par`, `buf` | inner loops (NEON on arm64, plain code elsewhere), thread pool, reuse of large buffers |
| `jpeg`, `fax`, `pdf`, `text` | JPEG through libjpeg-turbo, CCITT G4, PDF with a layer of invisible text |
| `ocr` | text recognition, in a child process that ends when there is nothing to read; Core ML on macOS, OpenVINO or ONNX Runtime elsewhere |
| `device` | USB through libusb, the scanner's protocol, and the helper for macOS |
| `app` | books on disk, scanner state, and the HTTP interface on the loopback address |
| `os`, `window.m`, `sys`, `lang` | what differs between systems |

## From a photo to pages

1. **Outline.** The pages are found in a small copy as what is brighter than the background, each
   compared with the light around it, so that one page may lie in the shade. If the desk is not
   dark, the picture is flooded from its rim and from its middle instead, gentle slopes of
   brightness and color first, and the floods meet along the edge of the paper
   (`core/contour.rs`). On a dark desk, dark covers and brown pages are found as what is a little
   brighter than the rim of the picture, if it has the shape of a book. A page may also run out of
   the picture, lie askew or upside down.

   What sticks out beside or below a page may be print (a black header, a tab) or another sheet of
   the stack. The evidence is weighed: a sheet lies lower, casts a shadow, ends in a straight edge
   parallel to the page and has its own margin; print ends where the paper ends. Hands are told by
   colour, relative to white paper under the same lamps and to how much light there is, so that
   dark skin and hands in the shade are found and printed red is not. The edge of the page is
   drawn across a hand along a curve that most of the visible edge agrees on; the curves of all
   borders share one warp, and both pages are equally tall at the gutter.

   Not all that has the colour of skin is a hand. A hand reaches in from the rim of the picture; a
   printed face does not, even with a finger on it. Whether it was a face is checked once the page
   is found: if most of it lies beside the page it was a hand, and the page is looked for again. A
   printed frame near the edge is not the edge of the paper, which has nothing but desk beyond it.

   The spine is the valley between the pages; the laser lines have a kink there, which decides
   where they can be seen. Two pages are made if there is a gutter, not because the picture is wide.
2. **Height.** The scanner takes a second picture with three laser lines across the book. Where
   the paper is higher, a line moves up. The maker's calibration, read from the scanner, turns
   that into millimetres for every column (`core/laser.rs`). Without it the values of a typical
   scanner serve. The middle of a line is burnt out to white between two bands of red, and the
   bands are as bright as the print they lie on; so the white core is measured, not the red. Every
   place then gets the widest parabola that still agrees with all narrower ones: flat covers come
   out flat, and the drop into the gutter stays sharp. At the side of a thick book the line falls
   off a cliff; which light belongs to which of the three lines is settled there by the order they
   lie in. The laser picture is taken a moment after
   the photo; where the two show different print, the page was already being turned, and its
   heights are not used (`core/blur.rs`).
3. **Unrolling.** The surface between the lines is taken as straight, and the page is unrolled
   along its arc length with perspective and lens distortion removed (`core/surface.rs`). Photos
   without laser lines are unrolled from the curve of the page edges.

   Paper bends but does not stretch, and a full solution of that was tried: a net of 33 by 25 points
   that keeps all its lengths, bends as little as it can and passes through the laser lines and the
   edges. It is right, and up to 15 times better on simulated sheets rolled askew. On 142 real
   pages of open books it left lines as bent as this simpler model does (0.13 and 0.10 mm in the
   median, before any text is used), so the simpler one stayed.

   The three lines never read the same paper equally long: with the maker's formula they differ by
   about 1 %, and by more where an edge is not seen well. Drawn out to one length, all of that
   tilts what stands upright beside the gutter. So the part that is the same on every page is
   taken off (`LONG`), and what is left stays beside the edges, two thirds of it at the gutter.
   Lines that still differ by more than 5 % have not met the same two edges, and are drawn out as
   they are. Measured on the pale boxes of one book, which nothing else in the program sees: on 76
   left pages they stood off upright by 0.27 mm instead of 0.57 in the median, 0.74 instead of
   1.78 for the worst tenth, and by more than 1 mm on 4 pages instead of 27; on 66 right pages,
   0.18 instead of 0.19 and 0.33 instead of 0.51. Four of the left pages got worse by more than 0.2
   mm. Where dark print stands beside the gutter it was upright before, thanks to step 4, and is
   so now: of 1,048 margins 15 got worse by more than 0.2 mm and 6 better. The numbers come from
   one scanner; without its calibration nothing of this is done.
4. **Lines of text.** What is left over is measured on the text itself: neighbouring strips of the
   page are matched at several heights and widths, and one smooth surface is fitted to all the
   offsets at once (`Sheet::align`). Nothing is changed where there is nothing to read or where
   the offsets do not agree, so that pictures stay as they are. In the same way margins, frames
   and rules are set upright (`Sheet::plumb`). What text shows about the paper between the lasers
   changes little from page to page, so a page without text starts from what the pages near it
   have in common (`core/shape.rs`). A page passes on only what its own text shows, never what it was
   lent: before that was so, errors added up, and in a real book of 151 captures the last pages were
   off by 4 pixels on average and by 41 at worst (now 0.6 and 11). A statistical model of the whole book, which also weighs how much
   alike the laser lines are, was tried on 518 pages whose text was hidden from it: 0.12 mm off
   instead of 0.13 on average, 0.20 instead of 0.25 for the worst tenth. That is less than a pixel,
   so it was left out.
5. **Light.** How the two lamps light the desk was measured once, on 230 pages. With the height
   and the slope of the paper from the lasers this says how bright white paper would be at every
   place, to 1 % for half of it. What is left is one smooth surface per page, grown from squares
   that are surely white (`core/light.rs`). Two such surfaces are tried, one from what is as light
   as expected, one from what the edges alone tell to be paper; paper is the lightest thing on a
   page, so the better one has most of the page follow it and nothing brighter. Whatever ends at
   an edge and is even in itself is a printed tint and keeps its colour; what is not even is a
   picture and keeps its tones; what fades without an edge is shade and goes. A background that is
   printed with a gradient fades, too. The page beside it tells the two apart: the lamps shine on
   both, so if one gets darker towards the edge by a third more than the other, that is ink.
6. **Cleaning.** Fingers and finger cots are found at the edge by colour and shape and filled in
   with what goes on below: what lies on both sides of the finger, a band that runs out of the
   page, or the ground around it. A hand that hides much of a page stays, told from a printed
   picture by the arm that reaches in from outside the view. A page is flagged if they may cover
   text, if the photo is blurred compared with the laser picture, if print goes on where the photo
   ends (strokes with paper between them, right at its border), or if the file of the photo ends
   too early or is damaged: what is missing would else just be white. A blurred page keeps its tones:
   smeared print is so pale that it would be cleaned away as paper.
   Pencil and pale lines are told from what shines through the paper by their sharpness, as the
   other side is blurred by the paper itself; black and white pages use the same judgement. There,
   print becomes black by comparison with what is around it. That would leave nothing but outlines of
   pictures and of areas in one color, so those are made of dots (`clean::threshold`), in rows aslant
   that grow with the tone: that way the PDF stays small and prints well. Dust is
   a lone mark with less ink than any character, in square millimetres. A photo is blurred if it
   is less sharp than the laser picture in one direction, as a moved page is. A photo from a file has
   no laser picture, and a hand may have moved in both; a page is blurred as well if nothing on it is
   sharp, nor its outline. An empty page has a sharp outline.
   At the border, what is dark or shaded all the way out is junk and goes; what has paper around
   it, or runs in from the border as a line, is print and stays (`clean::tidy`). A line down the
   side is a printed rule if it is black, upright, straight and of one width, and the gutter if
   not. Where glossy paper mirrors the lamps, the scanner's own sharpening puts black specks
   between the burnt-out spots. The laser picture has none, so what is dark in the photo but not
   there was never printed, and what is burnt out in the photo but dark there is taken from it
   (`core/glare.rs`). A retake with the book moved a little shows what is still missing: both
   pages are flat by then, so the older one only needs a small shift and stretch, measured on the
   print around the gap, to fill it. Where that print does not agree, nothing is taken over, nor
   where the rest of the page is another one: two pages may share a picture (`core/mend.rs`).

None of the steps asks what kind of book it is. Some of their limits follow from geometry, some
were measured on this scanner (the lamps, the noise, the white balance), and some are tuned: how
even a tint has to be, how large a picture is at least, how much evidence makes a second sheet.
These were set on five books and tried on simulated ones and on photos altered in many ways, not
on every book there is; a photo that goes wrong is welcome as a report. The size of the paper is known from the height of
the camera, so PDFs print in the original size. Photos from files mostly do not say it: their pages
are as high as those of known size, or else as one another. Scans of one book differ by a few millimetres in
how much of the gutter can be seen; in a PDF they lie on sheets of one size, each at its outer
edge (`pdf::alike`).

## Files

A book is a folder in the library: `book.json`, `raw` (photos, never changed) and `pages` (results).
Photos never move and are never deleted. Whether one is in the book, was taken out or was replaced
says `book.json` alone, so there is one thing to save and nothing that could be half done
(`app/library.rs`). Pages can always be made again from `raw`; when the algorithms change, `ENGINE` in
`app/library.rs` is raised and the pages are rebuilt: the ones in view first, two photos at a time,
each on all cores. A photo that brings the app down twice is left out the third time.

Files are written under another name first and then put in place, photos before the entry in
`book.json`, so that a crash leaves either the old state or the new one. A photo that no book knows
had just come, and is entered at the next start. What another program has written to a book is never
overwritten. What the disk refuses stays in memory, is said in the window, and is tried again. Removed books go to the
system's trash when the app ends; until then the removal can be undone. Exports run on their own and
do not wait for the text recognition of other books. A file gets the pages as they were when its
export began: whatever is made again or removed meanwhile stays on disk until it is done.
They go into a folder that may be somebody's desktop, so nothing there may be harmed
(`library::put_new`): a name is taken by making something new with it, which the system lets only
one do, the file is written beside it as `.tmp`, and then takes the place of what holds its name.
Which folder it is can only be chosen in the system's own panel, never by a request to the server;
if that folder is away, as with its disk, it is not made anew.

Which pages are left out of exports, or are fine as they are, is noted by the half of the photo they
lie in, so that it holds when the order changes, the photo is turned, or has one page for a while.
What is fine is noted with the reason that was shown (`book::accept`): fingers beside the text say
nothing about a page that is missing before it, which may be known only later. A jump of the numbers is
accepted at the photo it leads to, as the same two numbers may jump again elsewhere.
There is one order of all photos of a book, and those that were removed keep their place in it
(`Book::rearrange`). So they come back to the right place whatever happened to the pages around
them.

The numbers printed on the pages say where some are missing (`app/numbers.rs`). They are those of
the paper: they still count while a page is made again in other colors, when it was turned on its
side, and when it is left out of the export. However large a jump is, it is told, unless the book
goes on where it was before a part with numbers of its own. What stands over the live picture is worked out anew
from the book each time, not kept as words, so that it cannot name a page that has moved since.

[Verification](verification.md) says which of this is checked for every order of events.

## Selecting

What is selected is a photo, with both of its pages, since only so can it be moved, removed or taken
again. What concerns one page alone is done at that page. A click beside the pages ends the
selection, a frame drawn from there makes one, and a click that just misses a photo is meant for it.

The right button of the mouse, or the key for it, shows what can be done with a photo, or with all
that is selected if it is one of these. It offers nothing that cannot be found elsewhere as well.

## Looking through

In the viewer the wheel turns the pages. A touchpad sends dozens of small steps for one push and
goes on for a second after the fingers have left, so what counts is not the way but the speed
(`push` in `ui/app.js`): one push is one photo until it slows down and speeds up again. Enlarged, the wheel
first moves the page. At its end another push goes on as one reads: to the other page of the photo,
unless that was in view already, and then to the next photo. When the viewer is closed, the list goes to the page that one saw last and points to it. A
mere look at the last capture moves nothing, as one goes on scanning then.

What one looks at stays where it is as long as nobody scrolls: when the window or the pages get
another size, when warnings come and go, and when a book is opened again. Only at its end a book
goes along with new pages. What the browser scrolls by itself while sizes change is not taken for
somebody's wish (`resizing` in `ui/app.js`).

## Undo

There are two kinds of steps (`app/steps.rs`). What somebody decides is taken back by returning to
the book as it was before, with whatever has come since. What came, a photo, is taken back by taking
it out again; it can still be put back. A book as it was shares all that did not change, so a
thousand steps cost little. The server keeps them for each book until the app ends; the window only
asks for an undo and says what came of it.

Undo first waits for a photo on its way, since that is what was done last, and takes back photos of
automatic capture as well. It works on the book that is open and never on another one. The button of
a message takes back what that message tells, also if photos came since. What an action means is
settled at the click: whatever changes until its turn comes, it does not reach other pages.

## Speed and memory

The scanner's photo has 41 million pixels. It is decoded at full size once, and everything that
only looks for shapes works on small copies. The inner loops use NEON on arm64. Large buffers go
back to the system through an allocator of our own (`sys.rs`), as macOS keeps what a program has
freed; without it the app would hold twice as much when idle. In the window most memory goes to
unpacked thumbnails, so small ones are sent at half the size. The text models run on the Neural
Engine of a Mac; two layers of the detector were too large for it and are split in parts.

## Access

The interface listens on this computer only (127.x.y.z), on a port that changes with each start and
on Linux an address that does, too, as browsers share cookies between ports. It answers only
to the token that the app hands to its own window. On macOS the helper runs as root, is started
through the system's password prompt, and accepts three commands: take a photo, set the
brightness, quit. An app made by `build.sh` compares the checksum of the helper just before it
starts, as root, from a copy that only root can change; a plain `cargo build` leaves that out.

## A further language

Add it to `LANGS` and `TABLES` in `ui/lang.js`, and to `ALL` and `choose` in `src/lang.rs`; the
compiler then points out the few texts outside the page. `cargo test` tells what is missing.
