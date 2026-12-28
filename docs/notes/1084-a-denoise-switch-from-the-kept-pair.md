# §1084. A Denoise switch from the kept pair (2026-12-27)

Switching the learned denoiser off and on again made the frame from its
raw both ways (issue 1067). The open frame keeps one state, and the
list without the denoiser differs from the demosaic on, so nothing kept
fit it and all of it went, the denoiser's pair included.

**The pair rests.** A walk with the denoiser off now keeps the pair when
its list is the pair's own with the denoiser taken out. The switch back
on, an undo, or a redo starts from the pair, and its base is a blend.
Changes made meanwhile to what follows the pair (the lens, the sharpen,
the Detail section) leave it. Any change before it lets it go: the raw's
settings, the white, the turn, the profiled denoise in its place, the
frame. A pair that rested also remembers the tiling and the precision
its network ran at, and serves again only while a run now would use the
same.

**Off starts from it too.** The pair's plain half is the frame's own
demosaic after the move into the working space, which is the
denoiser-off picture at that point, to the bit. Two cases go from the
raw as before, and there the pair goes first, before the walk begins:

- A step that ran somewhere other than where the new plan puts it: the
  device's demosaic never stands in for the CPU's, nor the CPU's for the
  device's.
- A CA correction with no noise measured. X-Trans's correction reads the
  measured noise, which the denoiser always asks for and an edit with
  hot pixels off and no blended demosaic does not.

**Not with a highlight fill.** The fill is made on the network's picture
and its rounds hold as few pictures as they can, so no pair rests there.

## Memory

A resting pair adds one picture where the denoiser-off base is its plain
half, two where a lens step or the defringe makes the base its own: 12
or 24 bytes a pixel, 540 MB or 1.08 GB at 45 MP. That is no more than
the frame held with the denoiser on, when the blend was a third picture.

A switch that starts from the pair peaks where a move of the strength
does. One that must go from the raw lets the pair go before it walks. At
first it did not: with the device gone, a 45 MP switch off peaked at
4197 MB, against 3305 MB with the pair dropped first. That is the case
where the device's demosaic gave way for want of room, so the worst one
to hold a pair in.

Once the worker is idle, the pair stays only in what the machine's
allowance has over the frame, a base made beside it, what a model holds,
and the shelf's whole budget (§421, §978), so it never costs a neighbor
its base. At 45 MP it stays on 16 GB with a card of its own and on 32 GB
of unified memory, and goes on 8 GB and on 16 GB unified. Until the
worker is idle nothing asks: the open frame's masks, its whole sharpen,
and jobs already queued run beside the pair, on an 8 GB machine too.
Masks and merges do not drop it.

It also goes before a removal, a filled corner, or an export runs, and
when the frame is left: the shelf never takes it. For a removal and a
corner it is freed in place, since the memory free is read next and on
unified memory sizes the removal. Elsewhere it is freed off the worker.
Each of these drops has a test on the worker.

## The wait before a switch's develop

A switch waited 300 ms like a typed number (§918). That rest dates from
develops that took seconds, and what it still does is fold a run of
clicks into one develop. The history does not need it: a step is
recorded on the save's own rest.

A section's switch is now sent at once when no develop is in flight.
One thrown while a develop runs waits for the rest as before, so a run
of clicks asks for one develop at its start and one after it. A double
click can therefore cost two develops, where the rest made it one or
none.

## Measured

A 45 MP Bayer raw, release build, a desktop with an RTX 5070 Ti, the
machine busy with other builds. Send to first picture, the median of
five switches each way, the binaries run in turn. Before, each switch
on read the network's answer from the disk cache.

| Tier, run | Off before | Off after | On before | On after |
|---|---|---|---|---|
| Fast, first | 1112 ms | 577 ms | 1667 ms | 657 ms |
| Fast, second | 1750 ms | 450 ms | 1854 ms | 441 ms |
| Best | 1387 ms | 292 ms | 2096 ms | 267 ms |

A switch with nothing in flight also starts 300 ms sooner in the
window, which these times leave out. `denoise_switch_timing` in the
worker's tests is the measurement, and refuses a run whose denoiser
stood aside.

## Who gains nothing

- A machine that drops the pair at idle: 8 GB, or 16 GB unified, at
  45 MP. It still gains the 300 ms, as every section's switch does.
- An edit with a highlight fill.
- A switch back on after a turn, an export, a removal, or a filled
  corner made while the denoiser was off.
- X-Trans with hot pixels off, a CA correction, and no blended demosaic.

## Checked, and not

On two 45 MP Bayer raws with the real network, off, on, off, and on
gave the base, the picture, and the measures of a fresh develop to the
bit, on the card and on the CPU. X-Trans was compared only with a test's
network, never a real one. The switch has not been tried by hand in the
window.
