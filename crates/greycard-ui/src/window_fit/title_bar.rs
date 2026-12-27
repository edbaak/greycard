//! The Mac's title bar and the top bar as one row, an established
//! design pattern for macOS apps, which leaves the content the height
//! a title bar of its own would take.
//!
//! The window's content runs under a clear title bar with no title
//! drawn in it, and an empty `NSToolbar` in its compact style makes
//! the title bar 40 points, the top bar's height at 100 %. The close,
//! minimize, and zoom buttons are put on the top bar's middle line,
//! whatever its height: AppKit's title bar does not follow the theme or
//! the interface scale, and lays the buttons out again as the window is
//! resized, so they are put back after each event. Where the top bar is away (F5, the
//! lightbox) the toolbar goes too, and the plain title bar keeps a
//! strip of its own above the content. In full screen there is no
//! title bar: AppKit slides one down with the menu bar, and a toolbar
//! would stay over the content, so it goes there as well.
//!
//! AppKit moves a window by any part of its title bar that a clear
//! view is under, our buttons included. So winit's view is taught to
//! say no, and a press on the bar with no control under it moves the
//! window here, or does on a double click what System Settings has it
//! do. Elsewhere none of this runs and the top bar is as it was.

use crate::App;

/// Asks winit for a window whose content runs under its title bar.
#[cfg(target_os = "macos")]
pub(crate) fn attributes(
    attributes: slint::winit_030::winit::window::WindowAttributes,
) -> slint::winit_030::winit::window::WindowAttributes {
    use slint::winit_030::winit::platform::macos::WindowAttributesExtMacOS;
    attributes
        .with_titlebar_transparent(true)
        .with_title_hidden(true)
        .with_fullsize_content_view(true)
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn attributes(
    attributes: slint::winit_030::winit::window::WindowAttributes,
) -> slint::winit_030::winit::window::WindowAttributes {
    attributes
}

/// The title bar follows the top bar as it is put away and back.
#[cfg(target_os = "macos")]
pub(crate) fn install(app: &App) {
    use slint::ComponentHandle;
    use slint::winit_030::WinitWindowAccessor;
    let weak = app.as_weak();
    app.on_title_bar_changed(move || {
        if let Some(app) = weak.upgrade() {
            app.window().with_winit_window(|w| mac::follow(&app, w));
        }
    });
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn install(_app: &App) {}

/// The height in points a title bar outside the content takes, which a
/// window kept before the content ran under it left out of its size.
/// None where the title bar is still outside, or off the main thread.
#[cfg(target_os = "macos")]
pub(crate) fn outside_height() -> Option<f32> {
    use objc2_app_kit::{NSWindow, NSWindowStyleMask};
    use objc2_foundation::{NSPoint, NSRect, NSSize};
    let mtm = objc2::MainThreadMarker::new()?;
    let content = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(100.0, 100.0));
    let frame =
        NSWindow::frameRectForContentRect_styleMask(content, NSWindowStyleMask::Titled, mtm);
    Some((frame.size.height - content.size.height) as f32)
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn outside_height() -> Option<f32> {
    None
}

/// The title bar's height in points for its buttons to be in the
/// middle of the top bar: the bar's `top_h` in Slint's pixels, `points`
/// of them in a point, and no less than AppKit's own (`native`), which
/// it is where the top bar is away.
#[cfg(any(target_os = "macos", test))]
fn height_for(has_bar: bool, top_h: f32, points: f64, native: f64) -> f64 {
    if has_bar && points > 0.0 {
        (f64::from(top_h) / points).max(native)
    } else {
        native
    }
}

/// Each of the window's events, before Slint has it: the title bar
/// read again, and a press on it answered. The press goes on to Slint,
/// which shuts an open menu by it.
#[cfg(target_os = "macos")]
pub(crate) fn event(
    app: &App,
    window: &slint::Window,
    event: &slint::winit_030::winit::event::WindowEvent,
) {
    use slint::winit_030::WinitWindowAccessor;
    use slint::winit_030::winit::event::{ElementState, MouseButton, WindowEvent};
    window.with_winit_window(|w| {
        mac::follow(app, w);
        if let WindowEvent::MouseInput {
            state: ElementState::Pressed,
            button: MouseButton::Left,
            ..
        } = event
            && app.get_title_held()
        {
            mac::pressed(app, w);
        }
    });
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn event(
    _app: &App,
    _window: &slint::Window,
    _event: &slint::winit_030::winit::event::WindowEvent,
) {
}

/// What a double click on a title bar does.
#[cfg(any(target_os = "macos", test))]
#[derive(Debug, Clone, Copy, PartialEq)]
enum DoubleClick {
    Zoom,
    Minimize,
    Nothing,
}

/// The double click from `AppleActionOnDoubleClick`, unset until it is
/// changed in System Settings. "Fill" zooms, as "Maximize" does.
#[cfg(any(target_os = "macos", test))]
fn double_click(setting: Option<&str>) -> DoubleClick {
    match setting {
        Some("Minimize") => DoubleClick::Minimize,
        Some("None") => DoubleClick::Nothing,
        _ => DoubleClick::Zoom,
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use std::cell::Cell;

    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, Sel};
    use objc2::{MainThreadMarker, ffi, sel};
    use objc2_app_kit::{
        NSToolbar, NSView, NSWindow, NSWindowButton, NSWindowStyleMask, NSWindowToolbarStyle,
    };
    use objc2_foundation::ns_string;
    use slint::ComponentHandle;
    use slint::winit_030::winit;
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

    use super::DoubleClick;
    use crate::App;

    thread_local! {
        /// Whether winit's view has been taught not to move the window.
        static TAUGHT: Cell<bool> = const { Cell::new(false) };
    }

    fn ns_window(w: &winit::window::Window) -> Option<Retained<NSWindow>> {
        let handle = w.window_handle().ok()?;
        let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
            return None;
        };
        // SAFETY: winit's live NSView, borrowed for this call, on the
        // main thread, where winit hands out its handle.
        let view: &NSView = unsafe { handle.ns_view.cast().as_ref() };
        view.window()
    }

    /// Gives the window its toolbar or takes it off, and tells the
    /// layout the room the title bar has, in Slint's pixels.
    pub(super) fn follow(app: &App, w: &winit::window::Window) {
        let (Some(window), Some(mtm)) = (ns_window(w), MainThreadMarker::new()) else {
            return;
        };
        if !TAUGHT.replace(true) {
            hold_still();
        }
        let full = window.styleMask().contains(NSWindowStyleMask::FullScreen);
        let wants = !full && app.get_title_has_bar();
        if wants != window.toolbar().is_some() {
            if wants {
                window.setToolbarStyle(NSWindowToolbarStyle::UnifiedCompact);
                window.setToolbar(Some(&NSToolbar::new(mtm)));
            } else {
                window.setToolbar(None);
            }
        }
        let (height, buttons) = if full {
            (0.0, 0.0)
        } else {
            let buttons = window
                .standardWindowButton(NSWindowButton::ZoomButton)
                .map_or(0.0, |b| {
                    let at = b.convertRect_toView(b.bounds(), None);
                    at.origin.x + at.size.width
                });
            (
                window.frame().size.height - window.contentLayoutRect().size.height,
                buttons,
            )
        };
        // The system's points in Slint's pixels, which the interface
        // scale setting makes larger or smaller.
        let points = w.scale_factor() / f64::from(app.window().scale_factor());
        let native = height;
        let (height, buttons) = ((height * points) as f32, (buttons * points) as f32);
        if app.get_title_h() != height {
            app.set_title_h(height);
        }
        if app.get_title_buttons() != buttons {
            app.set_title_buttons(buttons);
        }
        if !full {
            let has_bar = app.get_title_has_bar();
            center(
                &window,
                super::height_for(has_bar, app.get_top_h(), points, native),
            );
        }
    }

    /// Puts the window's buttons in the middle of the top `height`
    /// points of it. The title bar's own view is made that high for
    /// them, as a view gets no clicks outside its parent; clicks beside
    /// the buttons still go to the content. Nothing where they are so.
    fn center(window: &NSWindow, height: f64) {
        let kinds = [
            NSWindowButton::CloseButton,
            NSWindowButton::MiniaturizeButton,
            NSWindowButton::ZoomButton,
        ];
        let buttons = kinds.map(|k| window.standardWindowButton(k));
        // SAFETY: the views' parents, read on the main thread and
        // retained for this call.
        let above = |v: &NSView| unsafe { v.superview() };
        let Some(bar) = buttons[0].as_ref().and_then(|b| above(b)) else {
            return;
        };
        let Some(holder) = above(&bar) else {
            return;
        };
        let Some(frame) = above(&holder) else {
            return;
        };
        let mut at = holder.frame();
        if (at.size.height - height).abs() > 0.25 {
            at.origin.y = frame.bounds().size.height - height;
            at.size.height = height;
            holder.setFrame(at);
        }
        let middle = window.frame().size.height - height / 2.0;
        for button in buttons.iter().flatten() {
            let now = button.convertRect_toView(button.bounds(), None);
            let up = middle - (now.origin.y + now.size.height / 2.0);
            if up.abs() > 0.25 {
                let mut origin = button.frame().origin;
                origin.y += if bar.isFlipped() { -up } else { up };
                button.setFrameOrigin(origin);
            }
        }
    }

    /// A press on the title bar: the window moves with the pointer, or
    /// a second click does what the system has it do.
    pub(super) fn pressed(app: &App, w: &winit::window::Window) {
        let (Some(window), Some(mtm)) = (ns_window(w), MainThreadMarker::new()) else {
            return;
        };
        let clicks = objc2_app_kit::NSApplication::sharedApplication(mtm)
            .currentEvent()
            .map_or(1, |e| e.clickCount());
        if clicks == 2 {
            match super::double_click(setting().as_deref()) {
                DoubleClick::Zoom => window.performZoom(None),
                DoubleClick::Minimize => window.performMiniaturize(None),
                DoubleClick::Nothing => {}
            }
        } else if let Err(e) = w.drag_window() {
            tracing::warn!("window: not moved by its title bar: {e}");
        }
        // AppKit may keep the button's release for itself, and Slint
        // would then hold the press on the bar.
        let weak = app.as_weak();
        slint::Timer::single_shot(std::time::Duration::ZERO, move || {
            if let Some(app) = weak.upgrade() {
                app.window()
                    .dispatch_event(slint::platform::WindowEvent::PointerReleased {
                        position: slint::LogicalPosition::new(0.0, 0.0),
                        button: slint::platform::PointerEventButton::Left,
                    });
            }
        });
    }

    fn setting() -> Option<String> {
        objc2_foundation::NSUserDefaults::standardUserDefaults()
            .stringForKey(ns_string!("AppleActionOnDoubleClick"))
            .map(|s| s.to_string())
    }

    /// Has winit's view answer `mouseDownCanMoveWindow` with no.
    fn hold_still() {
        unsafe extern "C-unwind" fn no(_this: &AnyObject, _cmd: Sel) -> Bool {
            Bool::NO
        }
        let Some(class) = AnyClass::get(c"WinitView") else {
            tracing::warn!("no winit view class; the top bar's buttons may move the window");
            return;
        };
        // SAFETY: the signature matches the encoding, a BOOL for self
        // and _cmd, and the class is a registered one. A class that
        // answers for itself is left alone (class_addMethod's word).
        let added = unsafe {
            let imp: Imp = std::mem::transmute::<
                unsafe extern "C-unwind" fn(&AnyObject, Sel) -> Bool,
                Imp,
            >(no);
            ffi::class_addMethod(
                std::ptr::from_ref(class).cast_mut(),
                sel!(mouseDownCanMoveWindow),
                imp,
                if cfg!(target_arch = "aarch64") {
                    c"B@:".as_ptr()
                } else {
                    c"c@:".as_ptr()
                },
            )
        };
        if !added.as_bool() {
            tracing::warn!("winit's view answers for moving the window itself");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{DoubleClick, double_click, height_for};
    use crate::testing::{TOP_BAR, by_id, settle, window};

    #[test]
    fn a_double_click_does_what_the_system_says() {
        assert_eq!(double_click(None), DoubleClick::Zoom);
        assert_eq!(double_click(Some("Maximize")), DoubleClick::Zoom);
        assert_eq!(double_click(Some("Fill")), DoubleClick::Zoom);
        assert_eq!(double_click(Some("Minimize")), DoubleClick::Minimize);
        assert_eq!(double_click(Some("None")), DoubleClick::Nothing);
    }

    /// The window's buttons are centered in the top bar at each
    /// interface scale and bar height, and in AppKit's own title bar
    /// where that is the taller or the top bar is away.
    #[test]
    fn the_buttons_follow_the_top_bars_height() {
        let app = window(2);
        for (scale, high) in [(1.0, 40.0), (1.25, 50.0), (2.0, 80.0), (0.8, 40.0)] {
            // Slint's pixels in a point, as `follow` has them.
            let points = 1.0 / scale;
            app.set_title_h((40.0 * points) as f32);
            settle(&app);
            assert!(app.get_top_h() >= app.get_title_h(), "at {scale}");
            let got = height_for(true, app.get_top_h(), points, 40.0);
            assert!((got - high).abs() < 0.01, "at {scale}: {got}");
        }
        assert_eq!(height_for(true, 52.0, 1.0, 40.0), 52.0, "a taller bar");
        assert_eq!(height_for(false, 52.0, 1.0, 32.0), 32.0, "none in it");
    }

    /// The top bar takes no more room for being in the title bar, its
    /// first button after the window's; put away, and in the lightbox,
    /// the title bar's strip stays above the content.
    #[test]
    fn the_top_bar_is_in_the_title_bar() {
        let app = window(2);
        app.invoke_workspace_asked("library".into());
        app.set_grid_open(true);
        settle(&app);
        let alone = by_id(&app, "TopBar::back-button").0.x;
        app.set_title_h(40.0);
        app.set_title_buttons(72.0);
        settle(&app);
        assert_eq!(app.get_top_h(), TOP_BAR);
        assert!(alone < 72.0);
        assert!(by_id(&app, "TopBar::back-button").0.x >= 72.0);

        app.set_title_h(32.0);
        app.set_top_hidden(true);
        settle(&app);
        assert!(!app.get_title_has_bar());
        let (at, size) = by_id(&app, "App::top-handle");
        assert_eq!((at.y, size.height), (0.0, 32.0), "in the strip");
        assert!(at.x > 72.0, "clear of the window's buttons");
        assert_eq!(app.get_top_h(), 32.0, "no taller than the title bar");
        app.set_top_hidden(false);

        app.invoke_lightbox_enter();
        settle(&app);
        assert_eq!(app.get_top_h(), 32.0);
    }

    /// The window moves by the bar's bare ground and not by a button,
    /// and by the title bar over a sheet; never with no title bar.
    #[test]
    fn the_window_is_held_by_the_bare_bar() {
        use slint::ComponentHandle;
        let app = window(2);
        let to = |x: f32, y: f32| {
            app.window()
                .dispatch_event(slint::platform::WindowEvent::PointerMoved {
                    position: slint::LogicalPosition::new(x, y),
                });
        };
        let wide = app.window().size().width as f32 / app.window().scale_factor();
        to(wide / 2.0, 20.0);
        assert!(!app.get_title_held(), "no title bar");
        app.set_title_h(40.0);
        app.set_title_buttons(72.0);
        settle(&app);
        to(wide / 2.0, 21.0);
        assert!(app.get_title_held());
        let (at, size) = by_id(&app, "TopBar::help");
        to(at.x + size.width / 2.0, at.y + size.height / 2.0);
        assert!(!app.get_title_held(), "a button");
        to(wide / 2.0, 200.0);
        assert!(!app.get_title_held(), "the content");
        app.set_top_hidden(true);
        settle(&app);
        to(wide / 4.0, 10.0);
        assert!(app.get_title_held(), "the strip");
        to(wide / 2.0, 10.0);
        assert!(!app.get_title_held(), "the top bar's handle");
        app.set_top_hidden(false);
        app.set_keys_open(true);
        settle(&app);
        to(wide / 2.0, 10.0);
        assert!(app.get_title_held(), "over a sheet");
    }
}
