# Brush Flow

The mask brush has Opacity and Flow separately. A dab contributes
`opacity * flow * footprint` to the current stroke, capped at that
stroke's opacity. Dabs are spaced by a fifth of the radius in picture
coordinates; a stationary pointer does not add more. Flow is 1% to
100%, initially 100%, and a Quick Brush keeps its next-stroke value
with its image.

An Add stroke adds that contribution to the coverage beneath the
brush, capped at one. The existing Subtract operation continues to
scale the coverage beneath it down, and Erase continues to clear the
brush's own work. An Erase Mask operation is separate work.

The old stroke field `flow` is Opacity. A new `dab_flow` distinguishes
Flow strokes from earlier opacity-only strokes, which must replay as
before. A sidecar with a Flow stroke or a changed Quick Brush Flow
holds write floor 22, so an older build cannot overwrite it.

Additive, capped paint is not the affine paint-and-cut map used for an
old brush over another shape. A Flow brush keeps the minimum of affine
lines instead: adding a contribution moves the lines up with a ceiling
of one; the old brush operations transform them. The CPU and GPU read
the same map. Accumulation stays in floating point until the raster is
read for display or sent to the GPU.
