# §1091. The roots' counts off the window's thread (2026-12-27)

On a library of some 400,000 frames under 20 or so roots, the window
stood still for over 20 seconds after every index pass that landed. At
launch each root has a pass, so it was still for minutes.

A pass's last word has the roots counted again, for the number on each
root's row. We counted them on the window's thread, a query a root. A
count leaves out a raw's own JPEG (§332), and to know those it gathers
the raws of the whole index first, so a root of one file cost what a
large one does.

Measured on a made-up index of 400,000 rows under 20 roots, eight rows
in ten a raw or the JPEG beside it (the dev profile, a desktop, the
file in memory):

| On the window's thread | Before | After |
|---|---|---|
| The counts, at a pass's last word | 6.6 to 6.8 s | under 0.1 ms to ask, 0.2 ms to land |
| All of that word | 6.6 to 6.8 s | 0.3 ms, the first 72 ms |
| All the roots opened, up to the read | 6.7 to 6.8 s | 0.74 s |

With JPEGs as separate frames the counts took 42 ms before. The counts
were 99% of the word, so they are the cause; that a slower machine
takes 20 s for them is our inference.

## What we chose

- **One query.** `Library::counts_under_canonical` counts by folder over
  the whole index once and sums the folders by root: 0.73 s against 8.3
  s for a query a root, run side by side. A test holds it to the old
  count of each root, both ways of listing JPEGs.
- **Off the window's thread**, on a connection of its own, as the folder
  tree's counts are (`roots/counts.rs`). The rows keep the counts they
  have until the read lands.
- **One read out at a time.** A pass that lands meanwhile has the read
  followed by one more, so an older read never lands over a newer one,
  and 20 passes in a row do not start 20 reads. A read that counted the
  JPEGs the other way is dropped.
- **A count stays with its root** when the list of roots changes before
  the next read lands. At launch, and for a root just added, the row shows 0 until then.
- A read that fails keeps the counts. Before, a root whose count failed
  showed 0.

Opening all the roots counts them too, for the line that says how many
frames are being read. That had the same query a root, and has the one
query now.

## What is left

- Opening a view of the roots still counts on the window's thread: 0.74
  s here for all of them, 0.37 s for one of a single file. The number is
  for the status line and for knowing the view is empty.
- With a root open, a pass that adds files builds its folder tree twice:
  at the word, and when the new count lands. Both are off the window's
  thread.
- Not timed on Windows or on a slow disk.
