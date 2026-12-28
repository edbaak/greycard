# §1086. Color harmony for the grading wheels (2026-12-27)

COLOR GRADING gets a Harmony menu. A rule (Monochromatic, Analogous,
Complementary, Split complementary, Triad) sets the hues of the other
two wheels from one wheel, the anchor, and keeps them linked while the
wheels are edited. Asked for in
[discussion 769](https://github.com/jessolmstead/greycard/discussions/769).

## The rules

`crates/greycard-edit/src/harmony.rs` holds one table,
`Rule::offsets`: for each rule, the degrees from the anchor's hue to
each of its hues. Everything else (the hues, the offsets the panel
writes, a turn, a swap) is worked out from it. It is there for the color
harmonizer and a guide on the vectorscope to read later, so the three
can never disagree on what a triad is. One table of an anchor and its
offsets is darktable's idea (`dt_color_harmony_get_sector_angles` in
`src/common/color_harmony.h`); no code of it was ported.

The rules are measured on the Oklab hue the wheels already use (§26).
Opposite hues there are opponent colors: shadows and highlights at the
same strength in complementary hues add to nothing at the middle of the
lightness range, so the mid-tones stay neutral, and a wheel's angle
means one thing in the whole section. The cost is that an Oklab
complement is not the painter's: orange, about 58°, stands against an
azure at about 238°, where a painter's wheel would say blue. A second
wheel (RYB) would be a second table of hues, not a change to this one.

## The rule is stored, and takes a level

The link has to survive a reopen, a paste, and a preset, so it is in the
edit: `Grading::harmony`, `None` for Off, with the rule, the anchor, and
whether it is swapped. The hues stay on the wheels as they always were.
Nothing that draws the picture reads the rule: `shift_at`, the baked
table, the shader, and the export are unchanged, and Off leaves every
hue where it is.

An older build would read such an edit, show the same picture, and drop
the link on its next write. So a grading with a rule, the picture's or a
mask's, holds a feature level (`HARMONY_LEVEL`), and an older build
opens the file read-only. A grading with the rule Off is written as it
was before, at the same floor. A rule a newer build adds reads as Off in
a file that build wrote.

## One swap flag

The two wheels beside the anchor take the rule's other two hues in the
panel's order, or the other way round. Every rule but Monochromatic has
exactly those two placements. Under Complementary there is one hue for
two wheels, so the other way round pairs the other wheel: the same flag,
and the freed wheel keeps the hue it had. The panel's button says which
of the two it will do. An order menu would have listed the same two
choices in more words.

## The anchor stays

The anchor is the wheel in use when the rule is chosen, and stays it
until a rule is chosen again. The wheel in use changes with every press,
so an anchor that followed it would move the offsets under the names
each time a wheel is touched, and a swap would mean something else after
a click.

A turn does not depend on it: a new hue on any linked wheel gives the
anchor's hue (less that wheel's offset), and every linked wheel is set
again from that. Each turn starts from the table, so ten thousand of
them leave the spacing where the first had it. Strengths stay each
wheel's own.

## A double click

A double click puts a wheel back to nothing, its hue and its strength.
On a linked wheel that hue would turn the rest to 0°, so there it takes
the strength alone. That is not enough by itself: the first press of the
double click has already put the point at the pointer and turned every
linked wheel with it. The panel keeps the hues from before its last two
presses, and the double click puts them back. A free wheel, or any wheel
with no rule, is cleared whole as before.

## One wheel pasted

The copy sheet and a preset can carry one wheel. The rule goes only with
the whole section, as its switch does. A wheel laid on a grading that
has a rule lands as it was copied, and where that changes a linked
wheel's hue, the rule ends: kept, it would stand over hues that break
it, with offsets under the names that are not so. A wheel whose hue
already fits, a free wheel, and the Balance leave the rule.

## What the history says

"Color grading harmony Triad", "Color grading harmony swapped", and
"Color grading harmony off"; and a turn by the anchor's new hue, "Color
grading harmony 60°", as a single wheel's step has its own.

## Drawing

The tick at a linked wheel's rim shows its hue where the marker, near
the center at a low strength, says little of it. Rust works out its ends
in the wheel's own coordinates, as it does the guide's (§682), and the
window strokes it twice, white over dark, in the marker's inks (§804).
Slint fits a stroked path to its box less the stroke's width, which put
the two strokes on different lines, so each stroke's box is wider by its
own width.

The offsets' line is always there, empty on a free wheel, so the section
keeps its height as rules come and go.
