# §1100. Tethering Nikon and Sony (2026-12-27)

*2026-12-27*

[Our own PTP](1095-tether-ptp-in-rust.md) had Canon on one tried body
and Fujifilm on none. Now it has Nikon and Sony too, for testers to try
with the probe. **None of the new code has met a camera.** Everything
below is what libgphoto2 says of them, read in its source on 2026-12-27
(`camlibs/ptp2`, commit 303aa8e9), or our guess, and we say which.

**No list of models.** The USB vendor id says who made a camera, and
the device information may object. What it can do is asked of its own
list of operations, so a body newer than the source is tried all the
same, and what it lacks goes to the log. The product ids only put a
name in the probe's list.

**One face.** `Tether` is what a caller may ask of a Canon, a Nikon, or
a Sony alike: what is new, a release, a frame, three settings, and
where frames go. Fujifilm stays apart until its part goes that far.

**Nikon.** Written for the Z bodies, with the DSLRs' older releases
beside them.

- From the source: the release and its two parameters, the two event
  queues and their layouts, which answers mean "ask again", no focusing
  in live view, the shutter speed as a fraction, and one handle for all
  frames in the camera's memory.
- A frame goes to the card or to the computer, never both, and that is
  a parameter of each release and not a setting. A frame on the card can
  still be fetched, so the card is the default and loses nothing.
- Ours: the memory is freed with Nikon's own operation alone, since the
  standard's delete could reach a card, and only while the handle still
  answers with the frame we saved. The next frame there is not asked
  about until the first is done with.
- Ours: the camera is put in the computer's mode at the first release
  and not before, so that following a shoot leaves its controls alone.
- Not known: whether that mode locks the controls, where a frame shot by
  the camera's own button goes, and whether the wide ISO property
  matters above 65,535.

**Sony.** For an Alpha set to PC Remote.

- From the source: the three-phase start, both versions of the protocol,
  the layout of its properties with the second list of the newest
  bodies, the two buttons pressed and let go, three seconds before the
  first release, and the count of waiting frames in 0xD215.
- The camera drops a frame as it is read, and cannot be asked for a part
  of one. **A transfer that breaks off may lose a frame that is nowhere
  else**, so a tester is told to send frames to the card and the
  computer.
- Asked for a frame when none waits, the camera crashes. We ask only
  when the last count says there is one, and after a read we wait for
  the count to move, two seconds at most. The two seconds are ours.
- A frame that came whole is kept though it is not the size it was said
  to be. The camera has let it go, so there is no second try, and the
  difference goes to the log.
- A frame left over from before is offered as any other. libgphoto2
  throws it away.
- Without focusing means the camera in manual focus: its release is the
  button, and the button focuses.
- The camera is given the computer's priority at the start, as the
  source does, and its own is put back at the end. What that does to the
  body's dials is not known.
- Older bodies are walked to a setting step by step, one step for each
  answer. libgphoto2 jumps first and corrects after.

**The camera as it was.** The probe reads ISO, aperture, and shutter
speed first and puts back the ones it changed, with the destination, at
the end and after an error. A setting it cannot read it does not change.
Enter ends a run early by the same way out. Catching Ctrl-C would take a
dependency, so that still puts nothing back. Nor is a Canon's image
format put back.

**A trace to send us.** The probe can write every exchange to a file. A
tester passes it on, so it must not carry who they are. We do not search
it for what is private, for we would miss one. We show what we know to
be numbers and codes, and anything else only by its length: the serial
number, every text, every list of bytes, file names, and whatever an
operation we do not know brings. A number can be private too, a serial
or a place, so a property we have no name for shows its code and type
and not its value. A dataset we cannot read is hidden from
where the reading failed. Photos are counted and never recorded.

**Left.** Everything a camera has to say to this. Then a transfer on
Nikon in the larger parts its newer bodies offer, Sony's older bodies
that announce a frame by an event alone, live view, and bulb.
