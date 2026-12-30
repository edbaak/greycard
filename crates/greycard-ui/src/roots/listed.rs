//! How many frames a view being opened lists, for the status line:
//! counted off the window's thread while the view's read is out, since
//! the count reads the index and held a large library's window for as
//! long as it took.

use std::path::PathBuf;
use std::time::Instant;

use greycard_library::Library;
#[cfg(not(test))]
use slint::ComponentHandle;

#[cfg(test)]
use super::tests;
use crate::{App, State, tr};

/// A view's frames to count off the window's thread.
pub(super) struct Count {
    index: PathBuf,
    under: Vec<PathBuf>,
    /// Only what is directly in the one folder.
    only: bool,
    /// A camera's JPEG beside its raw is counted as a frame of its own.
    apart: bool,
    /// The view's read, which the count is let go with.
    generation: u64,
    /// The status line as the count was sent: anything said since stays.
    was: slint::SharedString,
}

/// A count done, or why not.
pub(super) struct Landed {
    count: greycard_library::Result<usize>,
    roots: usize,
    generation: u64,
    was: slint::SharedString,
    seconds: f64,
}

/// The frames under `under` counted for the view whose read has just
/// been sent. The status line keeps what it says until the count lands.
/// A window with a reader and no index path (the tests') has none to
/// count by: it read the rows themselves.
pub(super) fn count(st: &State, app: &App, under: Vec<PathBuf>, only: bool) {
    let Some(index) = st.views.index_path.clone() else {
        return;
    };
    send(
        app,
        Count {
            index,
            under,
            only,
            apart: st.views.jpegs_apart,
            generation: st.views.view_generation,
            was: app.get_status(),
        },
    );
}

impl Count {
    pub(super) fn run(self) -> Landed {
        let started = Instant::now();
        let count = Library::open_read_only(&self.index).and_then(|mut lib| {
            lib.set_jpegs_apart(self.apart);
            // By the index's own ranges where it is one folder or root.
            match (self.only, self.under.as_slice()) {
                (true, [folder]) => lib.count_in_canonical(folder),
                (_, [one]) => lib.count_under_canonical(one),
                (_, under) => Ok(lib.counts_under_canonical(under)?.iter().sum()),
            }
        });
        Landed {
            count,
            roots: self.under.len(),
            generation: self.generation,
            was: self.was,
            seconds: started.elapsed().as_secs_f64(),
        }
    }
}

/// A count sent off the window's thread, landed on it when done.
#[cfg(not(test))]
fn send(app: &App, count: Count) {
    let app_weak = app.as_weak();
    let spawned = std::thread::Builder::new()
        .name("greycard view count".into())
        .spawn(move || {
            let landed = count.run();
            let _ = slint::invoke_from_event_loop(move || {
                let (Some(app), Some(state)) = (
                    app_weak.upgrade(),
                    crate::STATE.with(|s| s.borrow().clone()),
                ) else {
                    return;
                };
                land(&mut state.borrow_mut(), &app, landed);
            });
        });
    if let Err(e) = spawned {
        tracing::warn!("library: no thread to count the view on: {e}");
    }
}

/// In a test a count is queued, and the test runs and lands it
/// (`roots::land_sent`): there is no event loop to land it on.
#[cfg(test)]
fn send(_app: &App, count: Count) {
    tests::LISTED_SENT.with(|s| s.borrow_mut().push(count));
}

/// A count landed on the window's thread, and said while its view's read
/// is still out. One whose read has landed or was let go, or that finds
/// the status line taken by something said since, is only logged.
pub(super) fn land(st: &mut State, app: &App, landed: Landed) {
    let count = match landed.count {
        Ok(count) => count,
        Err(e) => {
            tracing::warn!("library: {e}; the view's frames not counted");
            return;
        }
    };
    tracing::info!(
        "library: {count} files under {} root(s), counted in {:.1} ms off the window's thread",
        landed.roots,
        landed.seconds * 1e3
    );
    if st.views.view_generation == landed.generation
        && st.views.library.loading
        && app.get_status() == landed.was
    {
        say(st, app, count);
    }
}

/// `count` frames being read, on the status line.
pub(super) fn say(st: &mut State, app: &App, count: usize) {
    let line = tr!("reading {n} frame..." | "reading {n} frames..." % count);
    app.set_status(line.as_str().into());
    // The pick's end clears it while it is still up, as it does a
    // pick's own reading line.
    st.views.reading_line = Some(line);
}

/// A test's turn at the counts sent off the window's thread: each run
/// and landed; how many.
#[cfg(test)]
pub(super) fn land_counts_sent(state: &std::rc::Rc<crate::Shared>, app: &App) -> usize {
    let counts: Vec<Count> = tests::LISTED_SENT.with(|s| s.borrow_mut().drain(..).collect());
    let n = counts.len();
    for count in counts {
        land(&mut state.borrow_mut(), app, count.run());
    }
    n
}
