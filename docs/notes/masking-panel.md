# Masking panel

The optional combined layout puts the existing mask list above the
Develop sections. Global and a chosen mask still use their own edits;
switching rows saves the old target before showing the new one. The
list stays in view while the sections scroll, and its selected row
identifies the target, so section headings need no mask-name prefix.

The separate Develop and Masks layout remains the default. The
preference changes the presentation, not a picture's edit or the way
its masks are rendered.

The chosen mask's name follows MASK in the combined section heading.
Whole-mask inversion is an icon in that heading, distinct from the
invert controls on individual shapes.
Its list row is the name editor: double-click or press F2 to rename,
and a newly made mask starts there. The separate layout keeps its name
field in the section.

In the combined layout, a brush's settings and operation choices open
beside the panel, from an icon in its shape row. Before the first
stroke creates the shape row, the icon stands in its place. The
settings are non-modal: painting outside them does not require
dismissing them. The separate layout keeps the settings in the mask
section.

While a brush is in hand, its settings, operation, and modifier hints
are also shown in the top toolbar beside the mask-display dropdown.
They disappear when the brush is put down; the bottom status line is
unchanged. Option/Alt temporarily
subtracts and Command/Ctrl temporarily erases; the operation is captured
at the start of the stroke. The choices remain in the brush settings
for use without modifiers.

The chosen mask's row has a plus that opens the shape choices and join
mode together. Model downloads are marked there; People and Landscape
continue to offer their own choices. The separate layout keeps its
shape buttons.

The combined layout keeps mask viewing above the picture, separate from
the mask's edit controls. A text dropdown names Automatic, Off, Overlay,
or Grayscale. Automatic retains the existing editing and hover previews;
explicit modes follow the selected mask and override automatic hiding
and hover previews. The dropdown lives in the top toolbar, not over the
photo. Grayscale shows the displayed photo in gray tones, multiplied by
mask coverage and Opacity; it preserves detail instead of showing a
white coverage silhouette. The renderer's coverage-only path remains
separate for GPU parity checks. O hides an explicit visible mode and
restores it on the next press.
