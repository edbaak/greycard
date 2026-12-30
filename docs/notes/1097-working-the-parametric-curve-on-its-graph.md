# §1097. Working the parametric curve on its graph (2026-12-28)

Part of [discussion 303](https://github.com/jessolmstead/greycard/discussions/303).
The parametric curve could only be changed from its four sliders. The
graph showed the result and let you drag the three dividers. This lets
you change a region on the graph itself, shows which region the pointer
is on, and marks which curves have edits.

## Dragging a region

A press on the graph takes the region under the pointer, by the ordered
splits. Dragging up or down changes that region's amount so the curve's
node follows the pointer: the amount moves by the pointer's travel
divided by `REACH` times the region's width, which is how far the node
moves for a full amount. That span has a floor, `MIN_DRAG_SPAN` (0.05
of the graph's height), so a narrow region does not run its whole range
in a few pixels. The amount is kept to -1 to 1 like its slider. A
double-click puts the amount back to 0.

The drag starts once the pointer is more than 2 px above or below the
press, and measures from that edge, so a click that slips changes
nothing and the amount does not jump. That is half the sliders' 4 px,
since 0 to 100 is about 20 px of travel at the default panel width.

Shift held during the drag moves the amount a tenth as far, as it does
for a slider. When Shift goes down or up mid-drag, the drag measures
from the pointer's last height and the amount there, so the amount
carries on from where it is.

The 4 px and the tenth are in one place, the `ValueDrag` global in the
kit. The sliders, the histogram's tone drag, and this drag all read it,
and this drag takes half its dead zone. The histogram's tone drag had
only the dead zone before. It now slows down with Shift too, so all
three drags behave the same way.

`para_drag` in the Develop owner holds the region, the pointer's height
at the press, and the height and amount the drag measures from. Each
move computes the amount from that anchor and does not add to the last
move's, so a drag past the limit comes back along the same path.

The drag behaves as a slider drag does. Each move that changes the
amount is an edit, so the picture follows. The press takes `SliderHold`
with no clipping view, so Alt shows none during the drag. The release
ends the hold, so the history records one step when the drag
is let go and nothing while it is held. Leaving the frame or the tab
drops the hold as it does for a slider, and a drag whose hold has ended
moves nothing more.

## Where the dividers are taken

A press used to take a divider anywhere along its line. With regions
draggable that would leave a strip around every divider where a drag
moves the wrong thing. A divider is now taken only at its foot, the
bottom 14 percent of the graph (`SPLIT_HANDLE_Y`), where its handle is
drawn. Above that the press belongs to the region. The same rule
decides what a double-click puts back.

## The band, the name, and the value

`para-hover` is the region under the pointer, or -1. The editor reports
the pointer through `curve-hover`, and each parametric slider reports
through `para-slider-hover`, so the graph answers to either. Leaving a
slider clears the region only if it is the one shown.

For that region the graph draws a band between the curve with the
amount at -1 and the curve with it at 1, with the other three amounts
as they are. It is the range the drag or the slider can reach. At the
bottom of the graph are the region's name and its value, written as its
slider writes it.

Nothing is shown at a divider's foot, on the point curve, with the
section switched off, or once the pointer has left. While a drag is
held the editor does not report the pointer leaving, so the band stays
if the drag goes past the edge.

A tab change or a frame change can take the pointer's target away
without the pointer leaving it. So `para-hover` is reset when the
section is built, when it is switched off, when the other curve is
chosen, and when the editor's picture is drawn for a new layout.

## Dots on edited curves

`Segmented` takes `dots`, one flag for each option, and draws a small
dot after the label of a flagged one. A screen reader hears a flagged
option described as Edited, a word the thumbnails already use.

Parametric has its dot when any of the four amounts is not 0. The
dividers alone change nothing, so they do not count. On the point
curve, each channel has its dot when its curve is not the identity, so
an edited channel can be found without opening all six. Point has its
dot when any channel has one, which the section works out from the
channels' flags. The dots show stored edits, so they stay with the
section switched off.

A dot coming or going moves nothing, and where its room comes from
depends on the row. The Parametric and Point row has equal widths, so
its labels give up room for a dot on both sides and stay centered. The
channel row is sized by its words, six of them, and adding a dot's
room to each would push the row past a narrow panel in a language
with long color names. That row adds no width.

On the channel row a dot goes beside the label only while every option
has room for it: the 5 px dot, its 4 px gap, and 3 px of clear space
before the option's edge, 12 px on each side of the label. The row
shares its spare width equally among its options, so every option gets
the same spare room and all of the row's dots stand the same way. With
less room they are drawn smaller, at 4 px, under the labels, in space
the option already has, so the row is no taller.

## Tints on the channel curves

The Red, Green, and Blue point curves are drawn on a ground tinted
along the diagonal: the channel's color above it and the opposite
color below it (cyan, magenta, and yellow). Raising the curve adds the
first and lowering it adds the second. RGB, R/G, and B/Y are drawn as
before.

The tint's strength at each pixel is its distance from the diagonal
raised to `CHANNEL_TINT_FALLOFF` (1.6). A power above 1 keeps the
middle of the graph, where a curve mostly runs, near neutral and puts
the color in the two far corners. The tints are fixed colors chosen to
read on the dark ground. They show the direction of the change and are
not computed from the frame.

A channel's histogram used to be painted in the channel's color, which
covered the tint under it. On these three curves, each bar now lightens
the ground under it by `HISTOGRAM_LIFT` equally in red, green, and
blue, so the tint shows through. The data is unchanged: it is still
that channel's levels as the curve takes them in. R/G and B/Y already
drew their histogram this way. The RGB curve keeps its three colored
histograms, since its ground has no tint.

The diagonal on these three curves is drawn lighter than on the RGB
curve, the grey of the R/G and B/Y level line. On the diagonal the
ground has no tint, and the RGB curve's grey is within a few levels of
that ground once a histogram bar has lightened it.
