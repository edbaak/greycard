# §1098. A long list opened and read again (2026-12-28)

Opening every frame of a library of three hundred thousand held the
window for 119 s as we measured it, and each read of the list after it
held it again for some three seconds. We took it for the layout of the
list. It was not: the grid lays out only what it shows.

## What was measured

An index of 300,000 raws in folders of sixty, one in five with its
JPEG beside it, rated, flagged, labeled, and keyworded in turn, made by
SQL with no pictures behind it (`a_long_list_opened_and_read_again` in
`roots/tests/long.rs`, run by hand in release). The first 32 files are
pipes nobody writes to, so the thumbnails' threads wait on them as they
wait on a slow disk. What the window's thread is held for:

| 300,000 frames | Before | After |
|---|---|---|
| Opened | 119,000 ms | 270 to 300 ms |
| Read again, nothing moved | 3,100 ms | 80 to 90 ms |
| Read again, one gone and one rated | 3,000 ms | 450 to 500 ms |

| 3,000 frames | Before | After |
|---|---|---|
| Opened | 32 ms | 12 to 31 ms |
| Read again, nothing moved | 8 ms | 2 to 3 ms |
| Read again, one gone and one rated | 34 ms | 16 to 25 ms |

The machine was busy with other builds, and more so before than after.
Measured again on a quieter one, the old open held the window for about
20 s and the old read with nothing moved for about 1 s; the figures after
came out the same.

The read itself, off the window's thread, does more of the work now: on
an open it takes about 2.6 s where it took about 1.8 s.

**Nearly all of it was the thumbnails' queue.** The list asked for each
thumbnail in turn, and each ask looked at the whole queue for itself
first (`Pool::push`): 114 s of the 119 s. On a fast disk the threads
empty the queue as it fills and nothing shows; on a slow one it grows to
the length of the list, and the work is its square.

The rest grew only with the list: a gigabyte of sidecars moved from one
list to another, the settings' start laid on every frame again, tables
of every path made to compare two lists nearly the same, and every
tile's names made again.

## What we chose

**The queue is looked at once for a whole list** (`Pool::push_all`). A
number the queue has nothing for is new with nothing else asked. The
same goes for a root back online, whose frames were asked for in turn
too.

**What is only made from the read is made with it**, off the window's
thread: the sidecars taken apart from their rows, the tiles' names, the
rows in the list's order, the companions, and which frames' camera crops
the index has read anew.

**Each sidecar is boxed** (`sidecar_list`), so a merge moves pointers,
in place where the order stays.

**Two lists are gone down side by side** (`roots/align.rs`), with a
table only where they part ways.

**A row that says what is held already is told by comparing**, not by
making the frame's stand-in again to compare it. That is a look at
memory no longer at hand for every frame, so in a list past ten thousand
it is done on up to four threads of its own. We did not use the shared
pool: the window would wait behind whatever that is busy with.

**A frame standing in from its row follows the settings only when they
moved** since the read was sent. Otherwise it was made under them, its
line and its sidecar's own start both (`held::from_row`), and following
them again would change nothing.

A list let go is freed on a thread of its own when it is a long one.

## What is tested

- The queue asked for a list at once, two lists aligned, a list
  rearranged, cells found again, and a row compared: each against the
  plain way it replaces, most over random cases.
- Rows compared on several threads against the same rows one at a time.
- A stand-in from a row against the same one following the settings.
- A list merged over random histories (`roots/tests/histories.rs`: rows
  changed, gone, back, and moved, versions, a root offline, stacks,
  sorts, a filter, and edits in memory) against the list opened afresh at
  each step: the files, what each is held as, the cells, and the tiles.
  The frames chosen, the one on screen, the pictures in hand, and the
  edits in memory are told to have been kept.
- That an open, a merge, and a root back online look at the queue a few
  times and not once a frame.

Not tested: where the grid is scrolled to, the camera crops told off the
window's thread (the histories' rows have none), and what happens when no
thread can be had. The names kept for the tiles have no test of their
own, only the histories' tiles. We measured nothing on a real library or
a real slow disk.

## What is left

The browser's rows are still made in one go (`rebuild_browser`), about
a quarter of a second for 300,000, near half of it the tiles'
own values. It is what a filter costs too. To bring it under 100 ms the
rows would be made as they are shown, which every reader of
`get_thumbs` would have to allow for.

Before a view of the roots is read, its frames are counted for the status
line on the window's thread: 60 to 280 ms.
