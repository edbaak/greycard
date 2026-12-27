# §1082. An export's Make and Model as the camera wrote them (2026-12-26)

An export carries what the camera said about the exposure (§40), and
the body is part of that. Ours wrote the decoder's tidied names
instead: "Pentax" and "KP" for a file that says "RICOH IMAGING COMPANY,
LTD." and "PENTAX KP". A photo server then filed the export under
another camera than the camera's own JPEG beside it (issue 1060).

**Two sets of names.** rawler gives both, and we had kept only the
tidied one. We need both. The tidied names are what we match by: the
index and its search, the lens database, the camera profiles, the
baselines, the file name tokens, and what the Info card shows. Those
stay as they were, on the frame and in rawler's metadata. The file's
own names are only for what we write, so they travel apart, as
`Shot::camera`, and nothing that matches a body reads them.

**Where they go.** `exif::name_camera` puts them into the copy of the
metadata an export is written from, as `name_lens` does with a lens, so
every format that carries EXIF gets them: JPEG, TIFF, PNG, WebP, and
JPEG XL. The padding after a name is dropped and nothing else is
changed. A name the file lacks leaves the tidied one. A picture that is
not a raw never had tidied names, and is unchanged. Our XMP names no
body, so there is nothing there to agree with.

**The DNG too.** A DNG is read back by its names, so we asked whether
the camera's own would still find the same body. They do: rawler looks
a DNG's `Make` and `Model` up in its table of cameras and tidies them,
as it must for a camera's own DNG. A test writes a DNG for every
camera in that table and reads the same tidied names back, from the
decode and from the header. `UniqueCameraModel`, which profiles are
matched by, keeps the tidied names it had. DNGs we wrote before read
as they did.

**What it leaves.** The few formats with no EXIF `Make` (a Leaf's
MOS, an ARRI's ARI) export the names the decoder looked the camera up
by, the nearest it has to the file's own.

An export of a DNG that an older build wrote keeps the tidied names:
that DNG holds no others.
