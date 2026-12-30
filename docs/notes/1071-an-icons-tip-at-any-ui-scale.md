# §1071. An icon's tip clear of the pointer at any UI scale (2026-12-26)

2026-12-26. Follows [An icon's tip clear of the
pointer](an-icons-tip-clear-of-the-pointer.md), whose 22 px are lengths
of ours: the UI scale shrinks them with everything else, but the system
draws the pointer at its own size. At 50 % on Windows the tip went half
as far down as the arrow reaches, and "Hide panel" read "panel".

The window now sets `Tips.pointer-hangs` to 22 px divided by the UI
scale it started at: 44 px at 50 %, 11 px at 200 %. An icon's tip and a
top bar icon's card both read it, so both follow. The least gap under
the icon itself is as it was.

A scale set by hand through `SLINT_SCALE_FACTOR` is taken as 100 %. It
stands in for the system's scale too, and we cannot tell the two apart.
A pointer the user has made larger can still reach the tip.
