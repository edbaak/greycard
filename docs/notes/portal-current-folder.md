# The file chooser's starting folder in Flatpak

Open folder asks the chooser to start in the folder already open.
In Flatpak that can be `/run/flatpak/doc/<id>/Photos`, a path the
document portal gave greycard inside the sandbox. The chooser runs
on the host, where GNOME reports that it cannot find the folder.

For the document portal mount and everything under it, greycard
leaves `current_folder` out of the request. The chooser picks where
to start. That covers `/run/flatpak/doc`, `/run/user/<uid>/doc`, and
`$XDG_RUNTIME_DIR/doc`. The folder greycard uses to read the photos
stays as it was.
