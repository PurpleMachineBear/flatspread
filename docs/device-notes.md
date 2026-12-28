# CZUR ET26 Pro (ET Max): device notes

How the scanner talks over USB, worked out so that other software can use it.

- USB 04fc:6333. UVC 1.0, MJPEG. Live picture 1536x1152 at 20 fps, photo 7424x5568.
- Each capture yields two JPEGs: the photo, then a 1536x1152 image of the same page with three
  laser lines across it.
- Commands go to a UVC extension unit. Payloads are framed `7a <op> <cmd> <args> a7`.

| Selector | Payload | Purpose |
|---|---|---|
| 0x03 | GET 8 bytes | keys: 7a 60 while the shutter key is down, else 7a 00 a7 and the last bytes of the command sent before, e.g. d0 07 a7 after brightness 2000 |
| 0x0a | 7a 10 a9 00 a7 | take photo |
| 0x0b | GET 256 bytes | pending sizes: photo u32le, laser u32le |
| 0x0d | 7a 20 a9 00 a7 (ok), 7a 30 a9 00 a7 (resend) | acknowledge the pair |
| 0x0f | 7a 10 99 MODE a7 | who sets the exposure: 02 by hand, 00 the scanner; goes before the value |
| 0x0f | 7a 30 b9 LO HI a7 | manual exposure, u16le: smaller is brighter, usually 2000 |
| 0x12 | 7a 90 MODE 00 a7 | image quality mode |
| 0x14 | 7a 10 9e 01 a7, 256 bytes | enable the button and pedal |
| 0x17 | 7a 21 I WH WL HH HL a7 | photo resolution |
| 0x18 | 00 10 (length), 00 20 (data), 4096 bytes | laser calibration, 41508 bytes |
| 0x1d | 7a 10, 64 bytes | firmware version |

The exposure value has an effect only after the switch to exposure by hand. White paper then has
these brightnesses (0 to 255) in photos: 47 at 3750, 209 at 2000, 237 at 950, and it is burnt out at
250. A new value shows in the live picture after about a second.

GET 0x1a, 256 bytes, gives back the last command as 0x03 does, and not the exposure in use. The +
and - keys have not been seen in 0x03. Every change of 0x03, and unknown packets of the control
endpoint, are written to `device.log` in the library.

On macOS only root may take a UVC device away from the system driver. If CZUR's own software is
installed, its background program `com.czur.device.helper` holds the scanner all the time, even
with that software closed; it has to be stopped first.

## Laser lines

At desk level the lines cross the middle of the picture at y = 0.2126, 0.3460 and 0.4658, as
fractions of the picture width. Paper that lies higher moves them up.

## Laser calibration

Measured by the maker for each scanner. 32-bit little-endian floats; most are zero.

| Index | Meaning |
|---|---|
| 0 | format version, 0.1 |
| 1-4 | year, month, day, hour |
| 5-7 | accuracy of the lines in mm |
| 8-17 | ten coefficients of the top line |
| 18-27 | the middle line: all zero, so not calibrated |
| 28-37 | the bottom line |

With X = (x - 768) / 768 and Y = (y - 576) / 576 for a point of a line in the 1536x1152 image, and
the coefficients c0 to c9 of that line, the paper is this high in mm:

    (Y (c0 X + c1) + c2 X + c3) (c4 y + c5) + c6 X^3 + c7 X^2 + c8 Y^3 + c9 Y^2

The camera is 351.5 mm above its zero level. The desk the scanner stands on lies about 15 mm
below that level.
