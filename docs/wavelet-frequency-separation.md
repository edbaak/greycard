# Wavelet frequency separation: design for discussion

This is a proposal, not an accepted Greycard design or a pull request.
I built the branch as an exploratory prototype before asking for review;
the choices and code are open to change or removal. Further feature
work is paused until the approach and small reviewable steps are agreed.

## Aim

I would like to explore non-destructive tone and texture retouching
without a round trip through another editor. The first proposed step is
an independently testable CPU decomposition and reconstruction, not
an editing tool or a GPU implementation.

## Experiment

- The core uses the separable hat transform and reflected boundaries
  from [darktable's CPU retouch decomposition at
  `bc1c87af`](https://github.com/darktable-org/darktable/blob/bc1c87af7a22fb3920799fa7f7a2e84f5dd9af70/src/common/dwt.c).
  The source credits Marco Rossini's GIMP Wavelet Decompose plugin.
  Greycard's existing denoiser is unchanged.
- The engine accepts linear Rec.2020 interleaved RGB working images or
  monochrome planes. It visits successive signed detail components and
  the residual, and reconstructs the result; adjacent detail scales
  can be grouped. It does not depend on UI, a look, or an edit schema.
- For experimentation, a worker copies the kept post-Retouch picture,
  before lens blur and Detail, and decomposes the whole image at full
  resolution. The Retouch panel can show a diagnostic detail range or
  residual, or restore Normal. Detail is automatically contrasted about
  neutral grey. This is a viewport preview, not a frequency edit.
- The diagnostic uses a neutral view rather than applying the photo's
  look; this makes the residual appear darker than the normal image.
  The UI currently offers up to five scales for the preview. Neither
  the number nor the panel design is proposed as final.

## What remains

The preview is designed to stay out of edit history and exports, but
dedicated end-to-end checks for isolation and stale results are still
needed. There are no frequency-specific adjustments, saved parameters,
mask integration, or GPU wavelet processing. A visible overlay while
the preview is being made is a possible UI improvement.

Whole-image previews are slow in a debug build and memory-intensive.
An isolated one-scale synthetic 45.7 MP core test used about 1.54 GiB
peak resident memory, including the test process and input; this is not
an app-wide or production benchmark. Grouping needs an additional
image-sized buffer. A running decomposition cannot be cancelled yet;
pending requests are coalesced, and stale results are rejected.

Synthetic text fixtures compare the CPU output with the pinned
darktable reference; focused core, preview renderer, and range-control
tests have passed. The app builds and the diagnostic was tried on macOS.
The full affected-crate suites, end-to-end isolation checks, production
performance, and CPU/GPU equivalence have not been established.

## Questions and proposed steps

1. Is this transform and its placement after Retouch a good starting
   point, or should the integration point or decomposition differ?
2. Would a CPU-only core with reference tests be an appropriate first
   contribution, separate from the diagnostic prototype?
3. How should preview work be bounded and cancelled, and where should
   any component cache live? A cropped or tiled optimization must
   preserve full-image scale and boundary behavior.
4. Once the CPU behavior is agreed, what GPU design and parity tests
   would fit Greycard? The prototype uploads its preview to the
   existing viewport but does not decompose on the GPU.
5. Only after those foundations are agreed: design the actual
   adjustment, its masks, persistence, undo, and export behavior.
