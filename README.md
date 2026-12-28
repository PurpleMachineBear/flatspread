# Flatspread

[繁體中文](README.zh-TW.md)

Lay a book under a CZUR overhead scanner, turn the pages, and get a flat, clean, searchable PDF.

Everything happens on your computer: no account, no cloud, no network access.

Flatspread is an independent project. It is not made, endorsed or supported by CZUR, whose name and
trademarks belong to their owner.

![A curved book with laser lines, and the two flat pages made from it](docs/images/flattening.jpg)

*A computer-generated book from the `demo` folder, processed by Flatspread.*

## Compared with the official app

CZUR Scanner flattens with the lasers too, and captures by itself when you turn a page. These
numbers are from one Mac (M4 Pro); the notes below say how they were measured and where the
comparison falls short.

| | Flatspread | Official CZUR Scanner 5.5.5 |
|---|---|---|
| Pages flattened by the official app: lines of text off straight, per 100 mm | **0.02 mm** after Flatspread has taken over | 0.43 mm ¹ |
| Time for one photo of two pages | **about 0.1 s** | about 2.1 s ² |
| Size of the app | **85 MB**, with text recognition | 2.6 GB |
| After you quit | **nothing keeps running** | background programs keep running as root ³ |
| Source code | **open**, MIT license | closed |

- **Flatter.** The lasers measure the paper along three lines only; between them its shape has to be
  inferred, so flattened lines still bend a little. Flatspread takes one more step and uses all lines of
  text on the page to solve for what is left.
- **Faster.** The image processing is written from scratch, decodes each photo on all cores at once, and
  uses their vector instructions. You scan as fast as you can turn pages.
- **Smaller.** No built-in browser, no big libraries. Most of the 85 MB are the text recognition models.
- **Lets go of the scanner.** After you disconnect, nothing of it is left in the system.

Also good to know:

- Works on light, wooden and colored desks too, not only on a dark background, and with dark covers.
- Fingers at the edge of a page are removed. Where one may hide text the page is marked; move the finger,
  press R, and the words it hid come from the second photo. The same goes for print that is lost in the
  glare of the lamps.
- Blurred captures are taken again automatically.
- Tells you when the printed page numbers jump, so that a page you skipped is noticed before the
  book is back on the shelf. New captures can be inserted at that place. This uses text recognition;
  on Linux it only knows after a searchable PDF was exported.
- Pencil, pale ruled lines and tints stay; what shines through from the other side of the paper goes.
  In black and white, pictures and colored areas keep their tones as small dots, as in a newspaper.
- Export the whole book, the pages you select, or some by their numbers, such as 1-20, 35: PDF in full quality or as a small file (about
  150 dpi), or one JPEG per page. Leave out, remove or rearrange pages, or move them to another book,
  many at a time if you like: draw a frame around them with the mouse, or press Select and click them.
  The two pages of a photo are selected together; one page alone is left out by the button on it.
  The right mouse button shows what else can be done with a page.
- Any page, or all that are selected, can have its own colors and be turned by itself; “Original”
  keeps the color of the paper. Pages can be worked on by keyboard alone, and what happens is
  announced to screen readers. Every step can be undone and redone, the pages it concerned are
  shown, and removed pages wait in a list
  from which they can be put back.
- See a page beside the photo it came from. Enlarged, both show the same place and move together. The
  wheel turns the pages, and Ctrl or ⌘ with the wheel, or a pinch, enlarges them.
- Drag the lines between the live picture, the last capture and the pages to give each the room you want.
- Margins upright, covers and picture pages flat as well, and all pages of a book on one size.
- Searchable PDF in the original paper size. Chinese, English and Japanese are recognized on your
  computer, at about three pages a second.
- Light on the computer: with a book of 300 pages open and nothing to do, it takes about 180 MB of memory,
  window included, and no processor time.
- The photos are always kept. A book is a plain folder; change a setting and the whole book is made
  again without scanning it again. If the disk is full, photos and changes wait in memory, the window
  says so, and they are saved as soon as there is room.
- Projector mode with turn, zoom, freeze and pen. Without a scanner, drop photos into the window, between two pages
  if they belong there: JPEG,
  or whatever else the system can show, such as PNG, and HEIC on a Mac.
- The interface speaks English, 繁體中文 and 简体中文.

### Where the official app is stronger

Word, Excel and TXT output, formulas and barcodes, watermarks, TIFF, printing, projector recording and
cloud storage: Flatspread has none of these, and has only been tried with the ET26 Pro. If you need them, or have
another model, use the official software. Both can be installed; only one at a time can connect to the
scanner.

<sub>¹ We took finished pages that the official app had flattened, measured how far lines of text stray
from a level straight line, then ran the same pages through Flatspread and measured again. 167 of 198 pages had
enough text to measure, and all 167 improved. So the official result still holds bends that Flatspread can
remove; a comparison of both from the same original photo is still to be done.<br>
² The official figure is the median of 121 captures in its own log, ours the average of 286 real photos
(0.12 s). They were not measured in exactly the same way.<br>
³ As seen on our Mac in December 2026. One of them keeps hold of the scanner, so that no other software can
use it.</sub>

![The window](docs/images/window.jpg)

## Status

| | |
|---|---|
| CZUR ET26 Pro on macOS (Apple silicon) | Works; used for more than 250 captures of two pages |
| Brightness buttons in the window | Work: confirmed in photos, from darker for glossy paper to brighter |
| + and − on the scanner itself | Do nothing. We have not seen the scanner send anything when they are pressed. For similar models the maker describes them as zoom keys for a display on HDMI |
| Light, wooden and colored desks | A white book on a white sheet was scanned for real; the other colors were tested with pictures put together on the computer |
| Linux | Builds and passes all tests on Ubuntu 22.04 (ARM), including those that work the whole interface. Not yet tried with a scanner; text recognition through ONNX Runtime was only tried on macOS |
| Other CZUR models | Unknown. Those with USB ID `04fc:6333` may work; please report |

### What it cannot do yet

- White gloves leave a trace at the edge of the page.
- An empty desk that fills the view may become a page.
- A printed background that fades gently from one tone to another may be taken for uneven light and
  come out white or even.
- A page without any text cannot be checked against its own lines. It stays off by 0.1 to 0.3
  millimeters.
- English words that are set very close may be joined in the searchable text. In real books that was
  fewer than one word in 500; in the small print of the demo pictures it is many more.
- Pictures taken by phone have no laser lines. They are flattened from the edges of the page and
  the lines of text, which is less exact.

If a page goes wrong, an issue with the photo from the `raw` folder is the best help. Please mind
that it becomes public, and send only pages that you may publish.

## Install on macOS

Needs macOS 12.3 or later (13 for text recognition) and Apple silicon. There is no ready-made app to download yet; building it
takes about a minute, with [Homebrew](https://brew.sh):

```sh
git clone https://github.com/PurpleMachineBear/flatspread
cd flatspread
brew install rust jpeg-turbo libusb
tools/models.sh   # text recognition, optional: downloads 170 MB and converts it for the Mac
./build.sh        # makes build/Flatspread.app
open build/Flatspread.app
```

### Why does it need an administrator password?

macOS shows a window asking for it when you connect the scanner. The reasons:

- To macOS the scanner is a camera, and the system's camera driver takes it as soon as it is
  plugged in. But the laser images, the calibration and the capture button need the scanner's own
  USB commands, which the camera functions of macOS do not offer.
- Only root, or a developer individually approved by Apple, may take such a device over from the
  system's driver.

The official software needs root as well. It asks once, when it is installed, and leaves background
programs in the system. Flatspread leaves nothing behind, so it asks each time you connect:

- Flatspread itself runs with your normal rights. Only a small USB helper runs as root. It accepts
  three commands (capture, brightness, quit) and ends when you disconnect.
- You type the password into a window of macOS. Flatspread never sees it.
- Nothing is installed in the system. If the official software is there, connecting stops its
  background program that holds the scanner; no file is removed.
- The code is in `src/bin/flatspread-usb.rs`, `src/device` and `src/os.rs`, for anyone to
  check.

Importing photos needs no password. Neither does Linux, once its USB rule is set.

## Install on Linux

Needs Rust 1.89 or later.

```sh
git clone https://github.com/PurpleMachineBear/flatspread
cd flatspread
sudo apt install build-essential libturbojpeg0-dev libusb-1.0-0-dev
tools/models.sh   # text recognition, optional; see below
./build.sh        # makes build/flatspread
sudo cp linux/70-czur.rules /etc/udev/rules.d/   # access to the scanner without root
```

Plug the scanner in again afterwards and start `build/flatspread`. It opens in a Chromium window if
there is one, else in your browser. Closing that window does not end it; Ctrl-C in the terminal does.

Text recognition also needs [ONNX Runtime](https://github.com/microsoft/onnxruntime/releases). Unless
your distribution has it, unpack a release and name its library:
`FLATSPREAD_ONNXRUNTIME=/path/to/libonnxruntime.so build/flatspread`

## Use

1. Lay the book under the scanner with all four corners in view. The desk should differ from the paper
   in color or brightness; a dark one is best.
2. Connect the scanner. The first capture starts a book by itself.
3. Press Space to capture, or let Flatspread capture after each page turn. A tick tells you that you
   may turn the page; two low tones mean that it needs another look.
4. Look at the pages marked for a retake, then export.

Books are in `~/Flatspread`: `raw` holds the photos, which are never changed, and `pages` the results.
PDFs go to `~/Flatspread/exports`, or to a folder that you choose when you export. Nothing that is there is ever written over.

To try it without a scanner, run `build/flatspread -simulate demo` on Linux or
`build/Flatspread.app/Contents/MacOS/Flatspread -simulate demo` on macOS.

| Option | |
|---|---|
| `-library DIR` | keep the books in another folder |
| `-simulate DIR` | play back JPEG files instead of using a scanner |
| `-no-window` | print the address instead of opening a window |

## Develop

`cargo test --release` runs all tests, without a scanner. `node tests/ui.mjs target/release/flatspread demo`
drives the whole interface in Chrome (Node 22 or later, no packages), `node tests/window.mjs target/release/flatspread demo`
tries it in the window of the Mac app with its menus, and `node tests/walk.mjs target/release/flatspread demo`
wanders through it at random. That nothing gets lost or mixed up is also checked for every order of events, as far as
a computer can go through them: see [what is proven, and what is tried](docs/verification.md). Changes to books, files,
threads or undo come with such a check. See also [how it works](docs/design.md) and
[how the scanner talks](docs/device-notes.md).

[MIT license](LICENSE), [third-party parts](THIRD-PARTY.md)
