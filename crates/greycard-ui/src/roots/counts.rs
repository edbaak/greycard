//! Each root's count beside its row: read from the index off the
//! window's thread, all the roots in one query, and landed when done.
//! A count that leaves out the JPEGs beside raws reads the whole index,
//! so on the window's thread it held a large library for seconds after
//! every pass.

use std::path::PathBuf;
use std::time::Instant;

use greycard_library::Library;
#[cfg(not(test))]
use slint::ComponentHandle;

#[cfg(test)]
use super::tests;
use crate::{App, State};

/// The roots' counts as last landed, and the read out for newer ones.
#[derive(Default)]
pub(crate) struct Counted {
    /// The roots the counts are of, in the counts' order: what puts a
    /// count at its root's row again when the list of roots changes
    /// before the next read lands.
    of: Vec<PathBuf>,
    /// A read is out. One at a time, so none lands over a newer one's
    /// counts.
    out: bool,
    /// The counts were asked for again while a read was out, which may
    /// have read before what moved them: its landing sends another.
    again: bool,
}

/// Each root's count asked for, as the index holds it now: read off the
/// window's thread, and the roots' rows and the open root's tree brought
/// up to it when it lands. The counts held stay meanwhile. A window with
/// a reader and no index path (the tests') reads them here.
pub(crate) fn recount(st: &mut State, app: &App) {
    let Some(lib) = &st.views.index_reader else {
        return;
    };
    let roots = st.views.library.roots.list().to_vec();
    let Some(index) = st.views.index_path.clone() else {
        match lib.counts_under_canonical(&roots) {
            Ok(counts) => {
                place(st, &roots, &counts);
            }
            Err(e) => tracing::debug!("library: {e}; the roots' counts kept"),
        }
        return;
    };
    let (of, held) = (
        std::mem::take(&mut st.views.library.counted.of),
        std::mem::take(&mut st.views.library.counts),
    );
    place(st, &of, &held);
    let counted = &mut st.views.library.counted;
    if counted.out {
        counted.again = true;
        return;
    }
    counted.out = true;
    let read = Read {
        index,
        roots,
        apart: st.views.jpegs_apart,
    };
    if !send(app, read) {
        st.views.library.counted.out = false;
    }
}

/// `counts` of the roots `of` held, each at its root's place in the list
/// as it is now, none for a root they are not of. True when a count or a
/// place moved.
fn place(st: &mut State, of: &[PathBuf], counts: &[usize]) -> bool {
    let library = &mut st.views.library;
    let roots = library.roots.list();
    let now: Vec<usize> = roots
        .iter()
        .map(|r| of.iter().position(|o| o == r))
        .map(|at| at.and_then(|i| counts.get(i)).copied().unwrap_or(0))
        .collect();
    let moved = library.counts != now || library.counted.of != roots;
    library.counted.of = roots.to_vec();
    library.counts = now;
    moved
}

/// The roots' counts to read off the window's thread.
pub(super) struct Read {
    index: PathBuf,
    roots: Vec<PathBuf>,
    /// A camera's JPEG beside its raw is counted as a frame of its own.
    apart: bool,
}

/// A read done: the counts, or why not.
pub(super) struct Landed {
    roots: Vec<PathBuf>,
    apart: bool,
    counts: greycard_library::Result<Vec<usize>>,
    seconds: f64,
}

impl Read {
    pub(super) fn run(self) -> Landed {
        let started = Instant::now();
        let counts = Library::open_read_only(&self.index).and_then(|mut lib| {
            lib.set_jpegs_apart(self.apart);
            lib.counts_under_canonical(&self.roots)
        });
        Landed {
            roots: self.roots,
            apart: self.apart,
            counts,
            seconds: started.elapsed().as_secs_f64(),
        }
    }
}

/// A read sent off the window's thread, landed on it when done. False
/// when no thread could be had.
#[cfg(not(test))]
fn send(app: &App, read: Read) -> bool {
    let app_weak = app.as_weak();
    let spawned = std::thread::Builder::new()
        .name("greycard root counts".into())
        .spawn(move || {
            let landed = read.run();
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
    match spawned {
        Ok(_) => true,
        Err(e) => {
            tracing::warn!("library: no thread to count the roots on: {e}");
            false
        }
    }
}

/// In a test a read is queued, and the test runs and lands it
/// (`roots::land_sent`): there is no event loop to land it on.
#[cfg(test)]
fn send(_app: &App, read: Read) -> bool {
    tests::COUNTS_SENT.with(|s| s.borrow_mut().push(read));
    true
}

/// A read landed on the window's thread: its counts shown, and another
/// sent when they were asked for again meanwhile. One that counted the
/// JPEGs beside raws the way they no longer are is dropped, and one that
/// failed leaves the counts held.
pub(super) fn land(st: &mut State, app: &App, landed: Landed) {
    let counted = &mut st.views.library.counted;
    counted.out = false;
    let again = std::mem::take(&mut counted.again);
    match landed.counts {
        Ok(_) if landed.apart != st.views.jpegs_apart => {}
        Ok(counts) => {
            tracing::info!(
                "library: {} root(s) counted in {:.1} ms off the window's thread",
                counts.len(),
                landed.seconds * 1e3
            );
            if place(st, &landed.roots, &counts) {
                crate::tree::want(st, app);
                super::show(st, app);
            }
        }
        Err(e) => tracing::warn!("library: {e}; the roots' counts kept"),
    }
    if again {
        recount(st, app);
    }
}

/// A test's turn at the counts sent off the window's thread: each read
/// and landed; how many.
#[cfg(test)]
pub(crate) fn land_counts_sent(state: &std::rc::Rc<crate::Shared>, app: &App) -> usize {
    let reads: Vec<Read> = tests::COUNTS_SENT.with(|s| s.borrow_mut().drain(..).collect());
    let n = reads.len();
    for read in reads {
        land(&mut state.borrow_mut(), app, read.run());
    }
    n
}
