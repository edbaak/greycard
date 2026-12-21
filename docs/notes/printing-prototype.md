# Printing prototype

This branch explores a print layout and submission workflow for discussion,
not a qualified printing implementation. It adapts the Evoque prototype to
greycard's export menu and current shared engine. It does not settle the
design of greycard's planned print module.

The shared renderer fits a single image or a grid of images onto A4, A3, or
A2 paper. It makes 300-ppi, 16-bit Adobe RGB TIFF pages with their profiles.
The sheet previews the layout and can soft-proof it against a selected
printer profile. Multi-image previews reuse reduced-resolution renders while
the user adjusts the layout.

The sheet's labels and some status messages are marked for translation;
other messages still need that work. The catalogs are left for the
maintainer to refresh at merge, as in the contribution guide.

On macOS, the prototype can read local CUPS queues and driver choices, save
printer presets, and submit all prepared pages as a single job. An explicitly
off driver color setting allows either an application-managed ICC transform
or calibration without that transform. Other settings leave color management
to the printer system. Driver classification, option constraints, the native
filter chain, and actual printed output remain unverified. AirPrint and
unidentified drivers are reported to the user. On other platforms, direct
printing is unavailable; page TIFF export remains available.

Calibration uses a temporary default edit without the user's crop, rotation,
masks, or retouching; the saved edit is not changed. Its preview uses the same
default edit. The normal input and output conversions still run and can
change chart values, so this is not a chart-value-preserving workflow. Untagged
PDF output and a driver-off choice do not prove that macOS or the driver
performs no further conversion. Do not rely on it for profiling before the
end-to-end path is qualified.

The backlog describes a system print dialog as a possible destination; the
prototype's direct macOS CUPS submission is an alternative to review, not
an established replacement. Page sizes, color handling, platform support,
proofing, and physical output all need discussion and validation.
