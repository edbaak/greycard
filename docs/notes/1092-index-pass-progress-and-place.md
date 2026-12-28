# §1092. An index pass says how far it is and keeps its place (2026-12-27)

A library of some hundred thousand frames on a slow disk is checked for
hours at every launch. The jobs list showed a sliding bar the whole
time, and a quit had the next launch begin again at the first folder,
so the last ones might never be reached.

**The bar.** A root walked whole before has a known end, near enough:
the files the index holds under it when the walk begins. The row's bar
is the files looked at over that number. A root that grew sits full for
its last files, and one that shrank ends short and then fills. Shares
below the root, walked as their own, are left out of the count. A first
walk's end is not known, so its bar slides as before. The walked marks
were seeded once from rows alone, so a root whose first walk was never
finished by then can sit full early, once. A number beside the bar
needs words and waits for them. The top bar's ring leaves these walks
out while other work can say how far it is, so an export's ring is its
own.

**The place.** A root's walk writes the folder it has reached into the
library's `meta` once a minute, and takes it out when it reaches its
end. The next launch begins there, goes to the last folder, and comes
round to those before it.

We do not skip those folders. Nothing watches while greycard is closed,
so a folder checked yesterday may have changed since, and only a look
says so. A full check costs as much as it did; what changes is that a
root too large for one session is got through over several, and that a
first index goes on to new files at once. The bar starts from empty
each launch, since the whole is owed again. A change in an early folder
is found later in the pass than it was. A folder deleted whole is still
marked missing only when a walk reaches its end in one session.

The order is the one a walk from the root has, turned to begin at the
place: at each folder above it, the subfolders that sort before it go
to the bottom of the walk's stack. The place is kept when the disk
drops under a walk, for the walk that follows. Tests stop walks at each
folder of a tree in turn, and at random in random trees, change files
and folders while nothing runs, and compare the rows with those of a
walk from the root.

**What is left: folder renames on a long walk.** The two halves of a
rename wait ten minutes for each other. The new folder is met when the
walk reaches it, and the old one is found gone only at the walk's end.
So a walk of over ten minutes recognizes a rename only if it meets the
new folder in its last ten, and which folders those are now depends on
where the walk began. A rename not recognized leaves the old rows
missing and adds the new ones, which is right, but the folder's stacks
do not follow it. The fault is older than the place; the cure is for
the halves to wait for the end of the walk that found them.

**What would make the check short** is skipping a folder whose own time
has not changed (issue 389). It is not built. A folder's time does not
move when a file in it is rewritten in place, and some file systems do
not keep it for folders at all, so it needs a rule for those, and a
place in the schema for the times.
