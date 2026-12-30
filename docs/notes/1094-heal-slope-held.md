# §1094. A Heal's slope, held to the rim (2026-12-27)

§1089 carries a Heal's light across along the slope of what surrounds
it. Its review healed clean spots on real raws and found it visibly
better than the blur alone at 253 of 2248, and visibly worse at 36: a
sunlit band a little way past the rim tilted the slope, each channel by
its own amount, and left a dark, blue smear. A long stroke beside a roof
also came out darker along the roof than before.

## The yardstick

We heal spots with nothing wrong with them and compare with the picture
as it was: a grid of 384 places at 1% and at 3% of the width on 16 raws,
eight to choose by and eight held back until the choice was made, 6144
spots each. Fine texture is blurred away before comparing. "Visibly"
is the review's: 1.3 times the other's error, and over 4% of the local
brightness. The review's own bad place comes out with its figures.

A clean spot flatters whatever reads the picture under the soft edge,
where a real blemish shows through. So we score again with a blemish
painted over the inner 0.8 of the radius.

## What we tried

On the first eight raws, clean spots, against the blur alone:

| Rule | Better | Worse |
|---|---|---|
| §1089 | 610 | 125 |
| Half the slope | 195 | 18 |
| Less slope the worse the plane fits, mildly | 435 | 65 |
| The same, more so | 229 | 27 |
| One tilt of brightness for all channels | 589 | 127 |
| Bright and dark outliers weighted down | 377 | 66 |
| The rim's own light alone | 1506 | 599 |
| **The slope, held to the rim's light** | **810** | **46** |

Anything that only limits the slope loses wins about as fast as losses:
how well a plane fits says little about whether it is right under the
cover. One tilt for all channels takes out some tint, not the smear.

The rim's own light is the destination less the source there, stretched
under the cover as a membrane is over a frame. A band past the rim has
no part in it and a ramp comes out exact, but it makes too much of a
twig on the rim. Let near the soft edge it scored best of all, 2451
against 301, on clean spots, and worst with a blemish, 774 against
3970: it was reading the answer.

## What we chose

Three answers for each pixel and channel: the blur's, the slope's, and
the rim's. We take the middle one (`Rim::hold`). The slope and the rim
go wrong for different reasons, so where they agree the light moves, and
where they do not it stays by the blur. The result always lies between
the blur's answer and the slope's, so the rim can never add a mistake of
its own. The rim is read from outside the cover and the outer half of
the soft edge only.

With runaways held, the slope can be read nearer: 1.2 times the blur's
width, where §1089 had 1.5. At 1.0 there are more wins, and twice the
places worse than §1089.

A stroke's sigma now goes with its width: 0.7 of its half width, and
never more than a quarter of its longer side, which is what it was, so a
spot's has not changed. At 0.5 a stroke let the blemish in through the
soft edge (about 125 worse, against 20). A stroke very long for its width has
a floor of a 25th of its radius, to bound the grid.

## Before and after

Against the blur alone, then against §1089:

| | §1089 better / worse | Now better / worse | Now against §1089 |
|---|---|---|---|
| Spots, first eight raws | 610 / 125 | 810 / 46 | 165 / 23 |
| Spots, held back | 595 / 76 | 768 / 25 | 179 / 20 |
| Blemished, first eight | 553 / 121 | 757 / 42 | 166 / 22 |
| Blemished, held back | 552 / 80 | 710 / 23 | 184 / 18 |
| Strokes of 1%, first eight | 8 / 1 | 1201 / 13 | 1110 / 9 |
| Strokes, held back | 18 / 0 | 1073 / 8 | 960 / 8 |
| Strokes, blemished, first eight | 8 / 1 | 1155 / 15 | 1054 / 36 |
| Strokes, blemished, held back | 19 / 1 | 983 / 63 | 869 / 88 |

The strokes are 2752 a set, ten radii from end to end.

The review's place, shaded grass under a sunlit slope: 8.7% off by the
blur, 15.3% by §1089, 7.2% now, and the smear is gone. Its stroke, a
roof 1.2 radii below the line: most off 0.26 of the sky by the blur,
0.39 by §1089, 0.23 now, and rms 0.22, 0.22, and 0.14. Ramps are as
exact as they were.

Time on a 45 MP frame, release, best of seven on a shared machine: a
spot at 2% 10 to 15 ms, at 10% 214 to 217, a stroke of ten radii 7 to
15, one corner to corner 1280 to 1210.

The render gate's `retouch` picture moves by at most 9 levels of 255 from
§1089's, 0.04 on average, and is kept anew; no other case left the
gate's tolerance.

Every Heal over a slope and every long stroke renders differently again,
so the engine's recipes are raised. The process stays 18, which no
release has had.

## What is left

- 46 and 25 places of 6144 are still visibly worse than the blur alone.
- An edge that touches the rim still pulls the repair toward it: a roof
  1.05 radii from a long stroke's line is 0.39 of the sky off at most
  where the blur was 0.34, though nearer over the whole stroke.
- A glow's most is as §1089 had it; its rms is a third less.
- A blemish that shows through the soft edge colors a stroke more than
  it did, since the stroke's light comes from nearer.

## Tests

`a_heal_near_a_bright_band_is_not_tilted_by_it` and
`a_long_stroke_beside_an_edge_takes_little_of_it` fail on §1089's code.
`a_strokes_width_is_not_its_length` holds a spot's sigma where it was,
and `a_heal_of_next_to_nothing_is_finite` the smallest windows.
