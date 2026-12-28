# Brush Flow

This note records the decisions and checks from the supplied Brush
Flow Guide and Brush Flow Specification. Their "Softness" is the
control greycard calls Feather.

The mask brush has Opacity and Flow separately. A dab contributes
`opacity * flow * footprint` to the current stroke, capped at that
stroke's opacity. Dabs are spaced by a fifth of the radius in picture
coordinates; a stationary pointer does not add more. Flow is 1% to
100%: an ordinary brush starts at 100%, a new Quick Brush at 3%. A
Quick Brush keeps its next-stroke value with its image.

An Add stroke adds that contribution to the coverage beneath the
brush, capped at one. The existing Subtract operation continues to
scale the coverage beneath it down, and Erase continues to clear the
brush's own work. A separate whole-mask Erase is not implemented.

## Accumulation and sampling

For coverage `M0` below a stroke, Opacity `O`, Flow `F`, footprint
weight `H`, and the stroke's contribution `S`, all from zero to one,
an Add starts with `S = 0`. Each dab applies
`S = min(O, S + O * F * H)`, and the result is
`M = min(1, M0 + S)`. A later stroke starts a new `S` over that
result. Flow changes the mask, not the adjustment's slider values.
Changing brush settings affects later strokes, not recorded ones.

At Opacity 30% and Flow 15%, each fully weighted dab adds 4.5
percentage points: six reach 27%, the seventh reaches the 30% stroke
limit, and further dabs in that stroke add nothing. Another saturated
stroke can bring it to 60%. At Flow 1% and Opacity 100%, a fully
weighted dab adds 1%; accumulation is kept in floating point so small
contributions are not lost to per-dab rounding.

The first point makes a dab; later points are interpolated in picture
coordinates, carrying the remaining distance between events. Spacing
is a fifth of the radius (a tenth of the diameter), with a half-raster-
pixel minimum. It does not depend on event rate or zoom. The spacing
and repeated overlap's effect on feather are choices to assess against
smoothness and painting responsiveness, rather than fixed requirements.

## Compatibility and rendering

A Flow of 100% is no Flow: a stroke at it records none, takes no new
write floor, and is painted as it was before there was a Flow, by the
strongest dab at each spot rather than their sum. The sum is for a Flow
below that.

The old stroke field `flow` is Opacity. A new `dab_flow` distinguishes
Flow strokes from earlier opacity-only strokes, which must replay as
before. A sidecar with a Flow stroke or a changed Quick Brush Flow
holds write floor 43, so an older build cannot overwrite it.

Additive, capped paint is not the affine paint-and-cut map used for an
old brush over another shape. A Flow brush keeps the minimum of affine
lines instead: adding a contribution moves the lines up with a ceiling
of one; the old brush operations transform them. The CPU and GPU read
the same map. Accumulation stays in floating point until the raster is
read for display or sent to the GPU.

Checks include low Flow and the per-stroke cap, feather, repeated passes
without lifting, stationary input, event-rate-independent sampling,
incremental painting against replay, older strokes and Erase, and
CPU/GPU agreement. Flow belongs to each recorded stroke; Quick Brush
settings are saved per image. Save/reopen, changing settings, history,
and different zooms should continue to preserve the painted result.
