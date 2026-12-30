# §1095. Tethering over our own PTP (2026-12-27)

*2026-12-27*

A photographer in a studio wants each frame on the screen as it is shot.
`greycard-tether` is the layer for that: a camera on a cable, its frames
fetched, and its shutter released from here. Nothing in the editor uses
it yet.

**Ours, in Rust.** Cameras speak PTP (ISO 15740) over USB, with each
maker's operations beside the standard's. libgphoto2 knows more cameras
than we ever will, but it is a C library with its own plugins, its own
USB library under it, and a build for each platform we ship. What we
need of it is small: a session, an event queue, a partial read, and a
release. We wrote those over `nusb`, which is USB in Rust alone. It adds
four crates: `nusb` and, on macOS only, `core-foundation`, `io-kit-sys`,
and `mach2`.

**Credit.** The makers' operation codes, record layouts, and order of
calls are known because libgphoto2's authors worked them out. The code
is ours, but it follows theirs, and each file that does names the source
and the authors (`packaging/notices/ported.txt`).

**Layers.** A `Transport` does one PTP transaction and knows nothing of
cameras; a `Session` knows the standard; `canon` and `fuji` know their
maker. macOS and Windows hold a camera themselves, so each may need a
transport over its own service, and the trait is cut so that one fits.
Everything a camera sends is untrusted. Lengths are checked before use,
one answer has a limit and so has what is kept between answers, a frame
is no larger than the caller allows, and a camera's file name is not a
path until it is checked.

**Canon first.** On an EOS R6 Mark II (firmware 1.7.0) over Linux:

- A frame is announced about 1.2 to 1.5 seconds after the button, the
  first in a new folder after two, and read from the card at 22 to 24
  MB/s, five megabytes in under a quarter second. The one frame sent to
  the computer alone came at 18.
- Release with and without focus, an ISO change, frames to the card, and
  frames to the computer alone all work, and the destination is put
  back at the end.
- With two cards recording the same, each frame is announced twice. We
  tell of the second as a copy. The same name, format, and size on
  another card make it one, made within the camera clock's two-second
  step. How long after the first it is announced says nothing: at once
  in some shots and nearly half a second later in others. A raw and a
  C-RAW of one shot differ in size and stay two frames.
- A frame that goes to the computer alone is announced with an empty
  name. libgphoto2 reads the name four bytes too soon there and makes up
  its own. We ask the body for the object's information instead, and
  fall back to the handle.
- Where the body picks the shutter speed, its list of speeds is one
  number, 0x1500, that is no speed. We take a list without the current
  value in it to mean that the setting is not ours to change.

**No switch yet.** No crate depends on this one, which keeps it and
`nusb` out of every package; the layering test holds that. A feature or
an environment variable would switch nothing until the editor has
something to show. When it does, the editor's dependency goes behind a
feature. Until then the way in is the example, `tether_probe`, which
opens no camera unless told to.

**Not done.**

- What a body answers when it is asked the name of a frame in its
  memory. We have the question and its fallback, not the answer.
- The EOS R6 Mark III and R5 Mark II, whose records differ and are
  written from libgphoto2 alone.
- Fujifilm: written from the same source and tried on no camera. Other
  makers: nothing.
- A deadline or a cancel for a whole call, wanted before the editor uses
  the crate.
- Live view, and anything in the editor.
- macOS and Windows: the crate compiles there and has met no camera. On
  Linux a desktop may hold the camera first, and it must be told to let go.
