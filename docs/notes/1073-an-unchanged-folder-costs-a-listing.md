# §1073. An unchanged folder costs a listing (2026-12-26)

A library of 44,000 frames, most with another program's XMP beside
them, took over half an hour to pass over at every launch, and a save
in the middle started the folder again. Three causes, three changes.

**No raw is opened for an unchanged XMP.** A pass used to parse every
foreign XMP again, and one that named an orientation made us read the
whole NEF, ARW, RW2, ORF, or DNG for the raw's own. Now the row
stands when the sidecar's hash matches and the row already holds the
camera's stars and words; a row whose EXIF or maker's tags were read
again takes the old way. Where the orientation is still wanted, it
comes from the metadata pieces (66 to 238 KB a file by format, 1.15
MB for an ORF), and the whole file only when the pieces do not
answer. On 137 sample raws the pieces and the whole file agree.

**A stopped walk takes up at the file it reached.** A walk stopped by
a save, a folder opened, a root added, or a catalog import keeps the
files of its folder whose rows were written, and the next leg passes
over those still listed with a live row. A file added while it was
stopped is found by that leg, and a removed one is marked missing
when the folder is done. A file changed after it was settled waits
for the next full pass, as files in folders already walked always
have. A stop for a network read that never answered still redoes its
folder, and a watcher's pass of one folder starts over.

**A folder is listed once a pass.** Each frame with an `IMG.xmp`
listed its folder again to learn who shares the stem, which is
quadratic: 10.6 ms a file at 56,000 names. The pass's own listing now
answers. Takes and saves write only sidecars, which never count as
sharers, and a Lightroom take still asks the disk before it writes. A
picture added or removed mid-pass is put right by the next pass.

Measured on 28,000 NEF and XMP pairs in one folder (release build,
files cached, NVMe): the second pass went from 297 s to 0.46 s and
the first from 818 s to 131 s. Not measured on a hard disk, a real
share, macOS, or Windows.
