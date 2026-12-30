# §1076. The next frame is denoised ahead (2026-12-26)

(issue 970, and two reports of slow steps through a batch)

The frames around the open one are made ahead while the editor is idle,
so a step finds its base on the shelf. A frame whose edit asks for the
learned denoiser was skipped: its model runs for seconds, about 30 for
24 MP in small tiles on a 4 GB card. So the edits that open the slowest
were the ones never prepared, and even a frame denoised last week, its
answer in the disk cache, was read, demosaiced around, and developed
under the user's eyes.

## A frame denoised before

It is prepared as any neighbor is, on either side and as deep as the
shelf allows. The denoiser's answer is read from the disk cache by the
same lookup an open makes, which loads no model, and the walk goes on
from it.

Without an answer no base is made. The open's walk would have the
engine's own denoise stand in and say so; a stand-in made ahead would
sit on the shelf as if it were the frame. The walk ends at the denoiser
instead, and the decode is kept alone.

The shelf had no place for a decode without a base, so it has one now:
four at most, counted with the rest, let go after the learned pairs and
before any base. A decode kept alone never pushes a base out.

## The next frame, not denoised before

The network runs ahead for one frame: the next one the way the strip is
walked. Not the one behind, nor the second ahead. Those are guesses, and
a run is seconds of the card.

It runs in the worker's own idle slot, on its thread and with its
session. One worker makes one thing at a time, so there is never a
second run, and no export or mask can run beside it: they are jobs of
the same queue, and a job waiting there stops it. Its answer goes into
the disk cache the open reads, and the walk goes on to the base, so the
step is a shelf hit; with the base let go, it is a disk hit.

### What is idle

All of what a prefetch asks already: the open frame's develop landed,
nothing in the queue, no drag, no save waiting. And beyond that:

- the window quiet for the whole wait (1.5 s, doubled each time a run
  was cut off), never the 0.2 s a prefetch may take after a step;
- the open frame finished: no masks, fills, or whole sharpen to come;
- no set being exported, no person looked for across frames, no masks of
  other frames half made, and no merge running;
- no removal model held or being opened;
- the model loaded on this machine at least once, and not on the CPU. A
  first load compiles for many seconds on some systems and does not
  stop, and a run on the CPU is minutes of every core;
- room on the card, by a figure the card gave.

The run comes last. A next frame with no answer on disk goes behind the
other neighbors, which cost a fraction of a second each, and is taken up
once they are made. It first went ahead of them, and someone at work on
the open frame cut it off again and again while the cheap ones were never
made. Cut off three times, it is let go until the next open.

The app does not know whether it runs on a battery, so that is not asked.

### The card

An open's run may make room: it gives back the engine's working sets and
the other models. A run nobody waits on may not. It takes what is free:
its own tile, or the largest smaller one that fits, and beside another
model's session only with 4.5 GiB to spare over that. Short of it, it
does not run. Nothing is let go to make the room, its own load included,
and another tier the open frame loaded is not replaced. A short met here
is not told to the open frame's develop.

After a run, whole or cut off, the denoiser it loaded is let go where the
card has under 5 GiB free, and that session alone. The general give-back
after a fill was used here at first, and it lets everything go: with a
small card, a run, or only the asking for one, threw out the removal
model opened when Fill was picked. A denoiser the open frame loaded
stays.

Picking Fill opens that model ahead on a thread of its own, which reads
the card's free memory once. It has a run ahead stop first, and waits up
to 4 s for the card to be given back.

Where the free memory is not known, it does not run. An open's run takes
"not known" as room, since the user waits on it. That leaves out unified
memory under WebGPU, and an AMD card until its figure is read from the
kernel; Core ML and an NPU are not held to the card's memory and do run.

### A card lost in a run

A model whose run was under way when the device was lost is put off that
card for good, on record. A run ahead is no such evidence: the user would
lose the denoiser to a frame they never opened. It is not named under
way, neither its run's failure nor its load's goes on record, and no
other is run ahead for the rest of the session. The editor starts again
after a lost device, so that start, and the one Attempt to Re-Enable GPU
makes, run none ahead either.

### What cancels

Whatever makes a prefetch give way: any job sent, a slider or a tool
touched, a pan or a zoom, an export, a close, a lost device; and a merge
that starts, or the removal model being opened. A pan cancels on purpose:
it draws on the same card, and would drop frames for the tile in hand.
It is asked before the load and before each tile. A tile is a fraction of
a second on the cards we have, and up to about two on a small one. The
load, about a second, cannot be cut, nor can the writing of the answer
after the last tile, 0.2 to 0.4 s.

A run cut off writes nothing. The cache's file is written after the last
tile, beside its name, and renamed into place. The decode is kept, so
the next try starts at the network. It starts from its first tile: tiles
kept across a cancel would be a cache of their own.

A step onto the very frame being made cancels it too, unless its tiles so
far say it has half a second or less to go. The open then has its info
and as-shot white at once, from the decode kept, and runs the network
itself. Before, it waited out the run for all of it. The price is the
tiles thrown away, so its picture is later by as long as the run had
gone. Handing the open's first half through in the middle of a run would
have saved both, at the cost of an open in two halves on the worker; a
frame opened blank for four seconds is the worse of the two waits.

The time the network takes is left out of what the worker learns about
its longest stage, which decides whether a prefetch may start right
after a step. A run never starts there.

## Measured

Steps right through six 24 MP Bayer frames on an RTX 5070 Ti, in a
release build (`walk_timing`), resting 6 s on each under the fast tier
and 12 s under the best: the mean of the five steps after the first,
from the open sent to its develop. Before is no neighbor sent, which is
what the skip amounted to.

| | before | after |
| --- | --- | --- |
| fast, never denoised | 3.17 s | 0.13 s |
| fast, denoised before | 0.86 s | 0.21 s |
| best, never denoised | 7.62 s | 0.22 s |
| best, denoised before | 1.21 s | 0.41 s |

The machine was building other work meanwhile, most of all in the best
tier's 7.62 s: a quieter run gave 5.07 s.

A rest shorter than the run gains nothing: under the best tier with 1.5 s
on each frame, 5.07 s before and 5.04 s after, since a step onto the
frame being made begins its network again. Waiting for what was left of
the run gave 4.29 s there against 6.08 s, and a blank frame for all of
it.

What such a step waits for, by how long after the prefetch began it
comes, under the best tier (a run of about 3.7 s):

| step after | info and white | picture |
| --- | --- | --- |
| 0.3 s | 0.04 s | 5.71 s |
| 1.5 s | 0.09 s | 4.39 s |
| 3.0 s | 0.11 s | 4.64 s |
| 4.0 s, near its end | 0.37 s | 0.45 s |
| 4.5 s, done | 0.00 s | 0.07 s |

Before, a step 0.3 s into the network's run had its info after 4.15 s.

A 4 GB card was not at hand. Its 30 s run is only ahead of the step
where the rest is as long; a shorter one gains nothing.

## What it costs

- A step onto the frame being denoised, more than half a second from its
  end, has its picture as late as if nothing had been made ahead.
- The strip's edited thumbnails wait for a run as they do for any
  prefetch, for its seconds.
- The C library's exit can die in Dawn's teardown once a model was
  opened, run ahead or not, so the editor and the command line end by
  `_exit`; a test process does not, and may dump core. The worker itself
  stops within a tile with a run in hand.
- A machine whose memory holds one base makes nothing ahead, denoised or
  not.
- Someone who rests on each frame and never steps on pays for one
  network run a frame. We take that: it is one frame, and its answer is
  kept.
