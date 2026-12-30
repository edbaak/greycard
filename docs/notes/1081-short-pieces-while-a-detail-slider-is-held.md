# §1081. Short pieces while a Detail slider is held (2026-12-26)

(a report of sliders that stutter on a laptop, issue 972; the work
does not close it, since the report names Exposure)

While a slider is dragged the editor develops again and again, and the
window draws between the card's dispatches. Sharpen, Clarity, Texture,
the denoise, and the defringe each ran as a few long dispatches, so on
a slow card the window waited for a whole one: on the software
renderer at 24 MP, the 95th-percentile gap between frames during a
Sharpen drag was 362 to 517 ms.

## What we did

- A develop made for a held slider runs these ops in pieces sized to
  take about 8 ms, and the window draws between pieces. The picture is
  the same to the bit: the pieces are rows of the same passes.
- An op expected to take 33 ms or less is left whole. On a fast card
  short pieces only added waits: the 5070 Ti showed about half the
  pictures a drag at 45 MP, and with the rule it shows what it did
  before. Before an op has been timed it runs in short pieces.
- A piece's size comes from the op's own rate, measured once. Timing
  each piece took in the window's own frames, so a slow frame made the
  next piece shorter, and the one after shorter still: a develop of
  0.1 s grew to over a second under a heavy window.
  A held run as a whole may still mend the rate down, where it ran
  quicker than the rate said; it never raises it (`mended`, in
  `pace.rs`). A test that allowed no change at all failed on a busy
  CI runner, and now checks that promise.
- Clarity and Texture at fit are paced the same way. The denoise and
  the defringe always run short while held: each takes well over
  33 ms on the cards we have.

## What it costs

Each develop made while a slider is held takes longer, 9% in a quiet
run on the software renderer, more on a loaded machine. A develop made
after the slider is let go is not paced.

## Measured

Software renderer, 24 MP, 95th-percentile frame gap, before then
after: Sharpen 362–517 ms, then 25–38 ms; Clarity at fit 105–293 ms,
then 29–40 ms. On the 5070 Ti at 45 MP a Sharpen drag shows 33 to 34
pictures a second before and after.

## Not known

No slow real card and no Mac was timed, which is where the gain has to
show. An Exposure drag sends no such develop and was already smooth
here.
