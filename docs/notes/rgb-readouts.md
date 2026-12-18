# Pinned RGB readouts

RGB readouts indicate the color and luminance at chosen points on the
picture.

The scope's picture is already read back in the export color space.
Pinned readouts use a pixel of that reduced picture, independently of
the mask selection, rather than starting a full-resolution GPU readback
for every point after every edit. They are approximate, as the pointer's
scope readout is; they are not a 3×3 average of full-resolution pixels.
R, G, B and L are shown as 0–255 levels and update as the edit changes.
L is the scope's Rec.709 luma of the encoded channels.

Points are held in source coordinates so they follow the picture through
zoom, pan, and geometry changes. They belong to the open photo only and
are not written into its edit or sidecar. In Develop, the picture's
right-click menu adds a readout; a readout's right-click menu removes
that readout or all of them, or switches all readouts between luminance
only and RGBL. The display choice applies to new readouts and remains
in effect across photos for the current run. Multiple readouts can be
pinned at once. Dragging the card or crosshair moves the sampled
point; moves outside the picture leave the last valid point.
