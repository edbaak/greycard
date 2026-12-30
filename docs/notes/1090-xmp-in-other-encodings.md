# §1090. An XMP in another encoding (2026-12-27)

XMP may be in UTF-8, UTF-16, or UTF-32, and some programs write Latin-1
or Windows-1252, with or without saying so. Every read here took the
bytes for UTF-8: "Malmö" in Latin-1 came in as "Malm" and U+FFFD, and a
UTF-16 file did not parse at all, so its rating was lost as well.

`encoding.rs` in greycard-edit-io now makes the text for every read of an
XMP: the one beside a frame, the one inside a file, and a Lightroom
develop's.

- UTF-16 and UTF-32 are told by the byte order mark, or by where the
  zeros of the first `<` are.
- Bytes that are valid UTF-8 are read as it, whatever the declaration
  says: that is what a declaration left over from an older tool gets
  wrong most often.
- Others are read as Windows-1252, which has every letter of Latin-1,
  where the declaration names either, or where no letter past ASCII in
  the file is valid UTF-8. A UTF-8 file with one letter cut short has
  other letters that are, and keeps them.
- Any other encoding is not guessed at. It reads as before.

## Words already taken

A frame that lost its letters to an earlier build has the damaged words
in its `.gcd`, and a mark that says the XMP was read. While a word still
holds U+FFFD and is exactly what the old read gave, it is read again. One
typed over since stands.

The creator and rights, which a build before they were kept passed over
in a file it had taken, come in through the same text.

## Writing

Unchanged: greycard writes UTF-8 only, and leaves an XMP in any other
encoding as it is, with a line in the log.

## Left open

- A new rating or title on such a frame stays in the `.gcd`, and does not
  reach the XMP. Writing the file again in UTF-8 would mend that, and is
  another program's file changed throughout.
