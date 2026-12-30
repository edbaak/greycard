# §1096. A frame's creator and rights (2026-12-28)

The first step of the IPTC fields: who made a frame, its rights, and how
to reach whoever holds them, kept a frame at a time, in the XMP, and in
exports. The fields, the XMP names, and their place in a join are from
Alan Chen's metadata presets (#254); the usage terms, the exports, and
the catch-up of XMPs read before are new. Presets and the window's
fields are later steps, so nothing in the window changes: METADATA
stays as it is until it has its views.

**The credit, one group in the meta.** `Meta::credit` holds the creators
in order, the copyright notice, its status (unknown, copyrighted, public
domain), the usage terms, the web page they are on, and the creator's
e-mail and website, each left out of the file while empty. It is one
field of §233's join, `Field::Credit`: one person's notice beside
another's terms is a statement nobody made, so two credits set on two
copies are one choice, the later. A save that finds another program
changed the XMP meanwhile treats it as one field too.

**A file level.** A build before this reads the meta without the credit
and would drop it on its next save, so a file that holds one, or the time
one was cleared at, is written at `levels::CREDIT_LEVEL`: an older build
opens it read-only (§724). A frame with none is written as before.

**XMP.** `dc:creator`, `dc:rights`, `xmpRights:Marked`,
`xmpRights:UsageTerms`, `xmpRights:WebStatement`, and `CiEmailWork` and
`CiUrlWork` in `Iptc4xmpCore:CreatorContactInfo`. They follow the
location's rule rather than #254's, which left a property the meta did
not say in the file unless it was cleared here: since then a save merges
with what another program wrote, and the meta says what the file says.
What that leaves is a file an earlier build marked as read without
reading its credit. The mark now says whether the credit was read
(`Adopted::credit`); where it was not, the credit is taken once, unless
one was set here, and a write under such a mark leaves the file's alone.
The contact's other fields, an address or a phone, are not ours, and
stay in the struct when ours change.

A consequence: opening a frame whose XMP carries a creator or a notice,
as Lightroom writes on every frame under an import preset that says one, and then saving
it, writes the `.gcd` at the new level.

**Exports.** The frame's creators and notice go over the settings' author
and copyright, which go over the camera's, as §652 has it, each on its
own. The status, the terms, and the contact are the frame's alone, and
the XMP's alone, since EXIF has no tag for them. Under Metadata None
none is written. The command line's `--author` and `--copyright` go
over the frame's own, as the most deliberate choice (Jess Olmstead at the
review), and a blank one leaves the frame's out for the run as it does
the settings'. The status, the terms, and the contact stay the frame's
under either flag. The four texts of the terms and the contact share 3,000
bytes of the packet, escaped, so every field at its most still fits a
JPEG's segment; one that does not fit is left out whole, since half an
address is another address.

**Not done.** The credit inside a picture's own packet is not read into
the frame (§868 reads its title, caption, keywords, and label).
