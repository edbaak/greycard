# §1078. The top bar in the Mac's title bar (2026-12-26)

On a Mac the window had a title bar with only its name in it, and the top
bar under it: two rows where one does. They are now one row, with close,
minimize, and zoom at the left, then back and forward, and the rest at the
right. The height of the old title bar goes to the photographs and the
panels. A toolbar in the title bar is also an established design pattern for
macOS apps, so the window looks at home there. Windows and Linux keep their
own title bars.

## How

The window's content runs under a clear title bar with its title hidden
(winit's attributes). A plain title bar is 32 points on macOS 27 and its
buttons would sit high in our 40, so the window has an empty `NSToolbar` in
the compact style, which makes the title bar 40 points. The height and the
buttons' reach are read from the window, not assumed, and turned into Slint's
pixels under the interface scale setting.

AppKit's title bar does not follow our theme or the interface scale: at 125 %
the top bar is 50 points and the buttons would sit 5 too high. So they are put
on the middle line of the top bar as it is laid out, and `Theme.top-bar` stays
the one height to change. AppKit lays them out again as the window is resized,
so this is checked at each of the window's events.

- **Top bar hidden, or the lightbox:** the toolbar goes, and the plain title
  bar keeps a strip above the content, 32 points. The handle that brings the
  top bar back is in the middle of that strip rather than under it, so
  hiding the bar still gains height; the window moves by the rest.
- **Full screen:** no title bar and no toolbar, which AppKit would otherwise
  leave over the content.

## The window's size

The title bar is now inside the size a window is kept with. A record from
before is made taller by the old title bar's height, once, and marked
(`title_inside`), so the window opens as large as it looked and the content
has the room. The fit no longer leaves a title bar's height free on a Mac.

## Moving the window

AppKit would move the window by any part of the title bar over a clear view,
our buttons included. So winit's view is given a `mouseDownCanMoveWindow`
that says no, added to its class as the Finder's open is to its delegate, and
a press on the bar with no control under it starts the move here. A second
click does what System Settings has a title bar's double click do. Over an
open sheet the top 24 points still move the window.
