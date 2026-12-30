# §1072. A long version name still exports (2026-12-26)

2026-12-26, from the backlog. An export's Name pattern is cut to 200
bytes, and so is a version's name, but the two were then joined with
nothing cutting the whole. Past 255 bytes the file system refused the
file, and the frame failed.

The joined name is now cut to the same 200, which leaves room for the
extension, a number, and the temporary name the file is written under.
The longer half gives way, and each keeps about half the room at least:
cutting only the end would lose the version's name, which is what tells
the file from the original's.

A joined name of 200 to about 235 bytes was written before and is cut
now, so its next export takes a new name beside the old file. Two frames
whose names differ only in what was cut are numbered in one export, as
any two of one name are.
