# §1089. A Heal over a gradient (2026-12-27)

Issue 1091: a Heal in a sky or on a plain wall left a visible step.

A Heal is the source less its low frequencies plus the destination's
(§36). The destination's are a blur weighted by what lies outside the
cover, so at the rim the blur is a mean of pixels to one side: the
picture's value at their center of weight, some way out, not at the
pixel. Over a slope that is too dark on the dark side and too light on
the light side, with a steeper ramp across the middle to join them.

Measured with a blemish healed on a synthetic picture, the most the
result is off from the true gradient, at a radius of 40 px:

| Picture | Blur alone | Along the slope |
|---|---|---|
| A ramp rising 0.06 over the radius | 0.022 | 0.001 at most |
| A round glow, 0.02 by the radius squared | 0.036 | 0.013 |
| A lamp's falloff | 0.065 | 0.030 |

At a radius of 5 px the figures are the same within a tenth. The ramp's
error is 37% of its rise over the radius whatever the size: the cause
is the blur, and neither the source nor noise.

## What changed

`low` in `greycard-core/src/develop/retouch.rs` takes the blur as it was
and adds the local slope times the way from the weight's center to the
pixel (`Tilt`). The slope is the weighted least squares plane's about
each pixel, over a blur 1.5 times as wide. The source's blur is taken
the same way, since the window's edge cuts it to one side too.

Where the weight lies evenly about a pixel, nothing is added, so the
source's texture and the middle of a round repair are what they were.

The slope is read on a grid of a tenth of sigma and interpolated, within a
hundredth of the blur's miss of the slope at every pixel. Sigma goes with the repair's extent, so the grid stays under 150 cells a side
at any size: on a 45 MP frame a repair at 2% of the width takes 39 ms
where it took 20, one at 10% 290 ms where it took 259, and a stroke
corner to corner what it took.

The result is held between the least and the most value around the
repair, so a slope read beside an edge never carries past either side.

## What we tried instead

- **One plane for the whole window.** As exact on a ramp, but a dark
  roof beside the repair tilts all of it: 0.022 rms off below a roof,
  against 0.013.
- **A plane fitted to leave outliers out.** It ignores the roof and is
  then the old blur there.
- **The slope at the blur's own width.** Better still on a glow, and
  beside a roof the source has none of (0.006 rms), but worse where the
  source has the roof too (0.012 against 0.005), and its most is worse
  on a lamp's falloff (0.035).

## How much existing Heals move

Every Heal over a slope renders differently, which is recorded in
process 18 with the engine's recipes, so kept thumbnails are made again.
The render gate's `retouch` picture moved by at most 9 levels of 255 (0.04
on average) and is kept anew under the same process, which no release
has had yet; no other case left the gate's tolerance.
Over an even field the low frequencies are the old ones to the bit.

On three raws, a grid of repairs at 1% and 3% of the width, healed where
there was no blemish and compared with the picture as it was. In the
quarter of places with the smoothest light, as a share of the local
brightness:

| Raw, repair | rms before | rms after | A pixel moves, typical | A pixel moves, most |
|---|---|---|---|---|
| 24 MP, 1% | 0.44% | 0.25% | 0.26% | 9.7% |
| 24 MP, 3% | 1.93% | 1.05% | 0.94% | 12.3% |
| 45 MP, 1% | 0.76% | 0.26% | 0.60% | 2.3% |
| 45 MP, 3% | 2.54% | 1.04% | 1.77% | 13.8% |
| 24 MP, another, 1% | 0.60% | 0.25% | 0.43% | 5.6% |
| 24 MP, another, 3% | 1.78% | 0.28% | 1.44% | 7.0% |

275 of those 276 came out nearer.

Elsewhere, over edges and texture, a Heal changes more, and is nearer
the picture in most places but not all: there the blur never had the
right answer, and the slope is a second guess at it.

A Heal has no GPU path, so there is none to keep in step.

## What is left

- A much brighter band just past the rim can tilt the slope too far and
  leave a dark, tinted smear where the blur alone was clean: each
  channel tilts by itself and stays inside the surroundings' range, so
  the hold does not catch it. Healing 2248 clean spots on three raws,
  the review found the slope visibly better at 253 and visibly worse at
  36. A limit on the slope where the surroundings are not a plane is
  the next step.
- A long stroke beside an edge, healed from clean sky, comes out darker
  along the side near the edge than before (largest error 0.126 to
  0.201 on a sky of 0.5).
- A glow is still off by a third to a half of what it was: the slope is a
  plane, and a glow curves.
- A long stroke's sigma follows its length, not its width (§847's
  windows), so its light still comes from far along it. A sigma from the
  stroke's width would follow the picture better, and is another change.

## Tests

`a_heal_follows_a_soft_gradient` holds a ramp, a noisy ramp, a glow, and
a repair at the picture's edge at three sizes; the blur alone fails it.
`a_heal_beside_an_edge_stays_within_its_surroundings`,
`an_even_field_is_blurred_as_it_was`, and
`the_tilt_on_a_grid_is_the_one_at_every_pixel` hold the rest.
