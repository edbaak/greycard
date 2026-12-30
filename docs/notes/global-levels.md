# Global Levels

**The adjustment.** Levels offers input black, midpoint, and white, and
output black and white, on RGB or independently on red, green, and blue.
The individual channels run first, then RGB, on the encoded working-space
picture before Curves. The midpoint is relative to the input endpoints,
and maps to the middle of the output endpoints. It uses Curves' monotone
spline; its endpoint slopes continue beyond the input points until the
output range is reached. A neutral or disabled Levels leaves the picture
unchanged. The CPU finish and the viewport use the same mapping.

**The interaction.** The histogram shows the picture entering Levels.
Its handles and numeric fields change the same ordered points; a
double-click resets one handle. The section switch retains the settings,
and its reset restores all channels. Changes participate in history.

**Auto.** Auto reads a separate histogram after the individual channel
adjustments, resets the RGB midpoint and outputs, and sets its input
endpoints. It preserves the individual channels. The two thresholds in
Settings exclude 0.10% of pooled RGB channel samples at each end by
default; either may be set from 0.00% to 10.00%. A boundary shared by
many samples is kept whole. The percentages are of channel samples, not
necessarily of pixels. An empty or insufficiently varied histogram
leaves the edit unchanged. An Auto request snapshots the edit and
thresholds, and refuses a result for a changed frame or edit.

**Left.** Individual-channel Auto, pixel-based clipping percentages, and
pickers remain outside the current implementation. Levels can be included
in presets, synchronisation and paste operations.

**Testing.** The model checks ordered points, the spline, channel order,
thresholds, and sidecar history. Viewport tests compare GPU output and
histograms with CPU references. Panel tests exercise the controls, Auto,
undo, and settings.
