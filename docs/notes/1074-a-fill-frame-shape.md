# §1074. A Fill frame shape (2026-12-24)

A mask over all of the picture had to be brushed in, or made by
inverting a shape too small to see. **Fill frame**, under **Add a
shape**, is a shape like the others: one everywhere, edge to edge, in
at one press with nothing to draw and nothing to set. It joins by its
mode and has its own switch and invert.

The use for it is an adjustment over the whole picture that is still in
a mask: a preset whose edits sit in one leaves the global sliders at the
baseline. Everything less a few shapes is not the reason: those shapes
added and the mask inverted already give the same mask.

**Why a shape, and not Invert on an empty mask.** That was the first
idea. §81 made an empty mask nothing, inverted or not, so that switching
the last shape off does not put the adjustment over the whole frame.
Making the invert of a mask with no shapes the whole frame would have
split that rule in two, changed the picture of any saved edit holding an
inverted empty mask, and filled the frame when an inverted mask's last
shape was deleted. A shape added to a filled mask would also have cut it
rather than joined it. A shape has none of that, and §81 stands.

**What it is.** `Shape::FillFrame`, `{"kind": "fill_frame"}`, with no
fields: no raster, no model, no handles. `Shape::at` is one, and the
shader has it as kind 8. It is unmoved by a turn or a crop, and goes to
another frame as it is.

**Joined by the other modes.** Intersect with it changes nothing and
Subtract takes away everything before it. Neither is refused: the row
that picks the mode is the same for every shape.

**Files.** An earlier build reads the kind as one it does not know and
would drop it on a write, so the shape holds a feature level
(`levels::FILL_FRAME_LEVEL`), and that build opens the file read-only.

**Not.** No key for it yet.
