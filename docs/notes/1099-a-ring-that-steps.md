# §1099. A ring that steps, and a view counted off the window (2026-12-27)

A log from a library of some 320,000 frames on a slow disk showed two
things: the window drew about 96 frames a second for as long as a root
was indexed, and opening a view of the roots held it for a moment.

## The ring

A root's first pass cannot say how far it is, so the jobs' ring turns.
It read `animation-tick()`, which asks for a new drawing at every
refresh of the screen, and each one draws the whole window. The bar of
the pass's row in the open list and the bar that stands for the ring
with the top bar put away did the same. The words a pass says are not
the cause: it says how far it is every two seconds.

One clock now moves all three, ten steps a second (`JobsClock`), run by
a timer only while something of the jobs' turns or slides. The ring
goes round in twelve steps, 1.2 s a turn where it was 1 s. A bar slides
in 28, half as fast as before, so that a step stays short. With a clock
each, the ring and a bar could step at different moments and draw the
window twice as often.

Counted on Slint's software window at a hundred refreshes a second, as
winit asks for them, with nothing else going on:

| In a second | Before | After |
|---|---|---|
| The ring turning | 100 drawings | 10 |
| The bar in its place, top bar put away | not counted | 10 |
| The ring and the open list | not counted | 10 |
| A pass that says how far it is | not counted | 0 |

## The count

Opening a view of the roots says "reading 300,000 frames..." before its
read, and that number was counted on the window's thread. It is now
counted on a thread of its own, as the roots' own counts are (§1091),
and the line is said when it lands. Until then the status line keeps
what it said. The count is not said when the read has landed first,
when another view was opened, or over a word said meanwhile.

We did not take the number from the roots' counts already held: a
folder of a root has none, and a root just added holds 0 until its own
lands.

On the made-up index of 400,000 rows under 20 roots (§1091), all the
roots opened, up to the read:

| | On the window's thread | Off it |
|---|---|---|
| Before (§1091) | 0.74 s | |
| After | 0.1 ms | 0.76 s |

## What is left

- The picture's bar steps by the jobs' clock while a card import
  runs, which can last as long as the card. The mask rows' throbber,
  and the bars on the picture while it develops, still draw at every
  refresh; those normally last seconds.
- The count and the read were timed together on 400,000 rows on a
  solid-state disk: neither waits for the other. A spinning disk may
  differ.
- A minimized window is not asked to draw by the jobs' clock; we read
  that from the windowing code and did not measure it.
- A pass that writes rows has the list read again every two seconds,
  which draws as well.
- Not seen on a real screen, nor measured on a battery.
