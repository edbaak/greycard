# §1075. A develop refuses a hard link to its source (2026-12-26)

2026-12-26, issue 1019, which §1031 left out. `greycard develop` compared
an output with the file being developed by their canonical paths. A hard
link has a canonical path of its own, so with `--on-exists overwrite` it
was taken for another file and written over.

On Linux and macOS the two are now also compared by device and inode,
which a hard link shares with its source, and the run is refused. The
paths are still compared first: they answer where a file cannot be
looked at.

**Left out.**
- **Windows.** The standard library has no stable call for a file's
  identity there, and one check is not worth a dependency.
- **The merge's check,** which has the same gap.
