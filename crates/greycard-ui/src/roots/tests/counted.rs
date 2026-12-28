//! The roots' counts, read off the window's thread.

use greycard_library::Library as Index;

use super::*;

/// Two roots indexed, `a` with a raw, the JPEG beside it, and a frame,
/// and `b` with one frame, in a window whose counts are read off its
/// thread: the index's path known.
struct Counted {
    dir: crate::testing::Scratch,
    a: PathBuf,
    b: PathBuf,
    writer: Index,
    app: App,
    state: Rc<Shared>,
    _worker: Rc<Worker>,
}

impl Counted {
    fn new(what: &str) -> Counted {
        let dir = scratch(what);
        let (a, b) = (dir.join("a"), dir.join("b"));
        for root in [&a, &b] {
            std::fs::create_dir_all(root).unwrap();
        }
        std::fs::write(a.join("p.CR3"), b"no raw").unwrap();
        std::fs::write(a.join("p.JPG"), b"no picture").unwrap();
        frames(&a, &["x.tif"]);
        frames(&b, &["y.tif"]);
        let db = dir.join("index").join("library.sqlite");
        let mut writer = Index::open(&db).unwrap();
        writer.index_tree(&dir, &mut |_| {}).unwrap();
        let app = window(0);
        let (state, _worker) = state_for(&app, Vec::new());
        {
            let mut st = state.borrow_mut();
            st.views.index_reader = Some(Index::open_read_only(&db).unwrap());
            st.views.index_path = Some(db);
            st.views.library.roots.add(&a).unwrap();
            st.views.library.roots.add(&b).unwrap();
        }
        crate::STATE.with(|s| *s.borrow_mut() = Some(state.clone()));
        Counted {
            dir,
            a,
            b,
            writer,
            app,
            state,
            _worker,
        }
    }

    fn ask(&self) {
        recount(&mut self.state.borrow_mut(), &self.app);
    }

    /// A frame more in `b`, in the index.
    fn frame_in_b(&mut self, name: &str) {
        frames(&self.b, &[name]);
        self.writer.index_folder(&self.b, &mut |_| {}).unwrap();
    }

    fn land(&self) -> usize {
        counts::land_counts_sent(&self.state, &self.app)
    }

    fn held(&self) -> Vec<usize> {
        self.state.borrow().views.library.counts.clone()
    }

    /// The counts the rows show.
    fn rows(&self) -> Vec<i32> {
        use slint::Model;
        self.app
            .get_library_roots()
            .iter()
            .map(|r| r.count)
            .collect()
    }

    fn end(self) {
        crate::STATE.with(|s| *s.borrow_mut() = None);
        self.state.borrow_mut().views.index_reader = None;
        drop((self.state, self.writer));
        crate::testing::remove_dir_retry(&self.dir);
    }
}

/// The counts' reads out.
fn counts_out() -> usize {
    COUNTS_SENT.with(|s| s.borrow().len())
}

/// A pass's last word reads no count on the window's thread, whatever it
/// found: one read goes out for all the roots, the rows keep what they
/// said, and they follow when it lands.
#[test]
fn a_passs_last_word_counts_the_roots_off_the_windows_thread() {
    let mut w = Counted::new("counts-off");
    w.ask();
    assert_eq!(
        (counts_out(), w.held()),
        (1, vec![0, 0]),
        "nothing read here"
    );
    assert_eq!(w.land(), 1);
    assert_eq!(w.held(), [2, 1], "the JPEG is its raw's");
    assert_eq!(w.rows(), [2, 1]);
    assert_eq!(w.app.get_library_all_count(), 3);
    w.frame_in_b("z.tif");
    for report in [
        greycard_library::Report::default(),
        greycard_library::Report {
            added: 1,
            ..Default::default()
        },
    ] {
        let word = crate::library::Told::Background {
            path: w.b.clone(),
            launch: false,
            report,
            seconds: 0.0,
            error: None,
        };
        crate::library::told(&w.app, word);
        assert_eq!(counts_out(), 1, "one read, however many ask");
        assert_eq!((w.held(), w.rows()), (vec![2, 1], vec![2, 1]));
    }
    assert_eq!(w.land(), 1);
    assert_eq!((w.held(), w.rows()), (vec![2, 2], vec![2, 2]));
    assert_eq!(w.land(), 1, "asked again under the first");
    assert_eq!((w.held(), counts_out()), (vec![2, 2], 0));
    w.end();
}

/// A pass that lands while a read is out: the read, which saw the index
/// before it, is followed by another, never lands after it, and the
/// newer counts stand.
#[test]
fn a_read_from_before_a_pass_never_lands_over_a_newer_one() {
    let mut w = Counted::new("counts-stale");
    w.ask();
    let old = COUNTS_SENT.with(|s| s.borrow_mut().pop().unwrap()).run();
    w.frame_in_b("z.tif");
    w.ask();
    w.ask();
    assert_eq!(counts_out(), 0, "one out at a time");
    counts::land(&mut w.state.borrow_mut(), &w.app, old);
    assert_eq!(w.held(), [2, 1]);
    assert_eq!(counts_out(), 1, "sent at the landing");
    assert_eq!(w.land(), 1);
    assert_eq!((w.held(), w.rows()), (vec![2, 2], vec![2, 2]));
    assert_eq!(counts_out(), 0);
    w.end();
}

/// The JPEGs beside raws made frames of their own while a read is out:
/// its counts, of the raws alone, are dropped for the next one's.
#[test]
fn a_read_that_counted_the_jpegs_the_other_way_is_dropped() {
    let w = Counted::new("counts-apart");
    w.ask();
    let old = COUNTS_SENT.with(|s| s.borrow_mut().pop().unwrap()).run();
    w.state.borrow_mut().views.jpegs_apart = true;
    w.ask();
    counts::land(&mut w.state.borrow_mut(), &w.app, old);
    assert_eq!(w.held(), [0, 0], "dropped");
    assert_eq!(w.land(), 1);
    assert_eq!((w.held(), w.rows()), (vec![3, 1], vec![3, 1]));
    w.end();
}

/// A root taken out while a read is out: each count stays with its own
/// root, before the read lands and as it does.
#[test]
fn a_count_stays_with_its_root_when_the_list_changes() {
    let w = Counted::new("counts-list");
    w.ask();
    w.land();
    w.ask();
    let old = COUNTS_SENT.with(|s| s.borrow_mut().pop().unwrap()).run();
    w.state.borrow_mut().views.library.roots.remove(&w.a);
    w.ask();
    assert_eq!(w.held(), [1], "b's, not a's");
    show(&w.state.borrow(), &w.app);
    assert_eq!(w.rows(), [1]);
    counts::land(&mut w.state.borrow_mut(), &w.app, old);
    assert_eq!((w.held(), w.rows()), (vec![1], vec![1]));
    assert_eq!(w.land(), 1);
    assert_eq!(w.held(), [1]);
    w.end();
}

/// A read that fails keeps the counts, and the next one asked for goes.
#[test]
fn a_failed_read_keeps_the_counts() {
    let w = Counted::new("counts-failed");
    w.ask();
    w.land();
    let db = w.state.borrow().views.index_path.clone();
    w.state.borrow_mut().views.index_path = Some(w.dir.join("gone").join("library.sqlite"));
    w.ask();
    assert_eq!(w.land(), 1);
    assert_eq!(w.held(), [2, 1]);
    w.state.borrow_mut().views.index_path = db;
    w.ask();
    assert_eq!(w.land(), 1);
    assert_eq!(w.held(), [2, 1]);
    w.end();
}

/// The measurement of what a landed pass holds the window's thread for:
/// 400,000 made-up rows under 20 roots, a pass over the root of one file
/// said as the indexer says it. Run by hand with
/// `cargo test -p greycard-ui --bin greycard-ui -- --ignored --nocapture
/// a_landed_pass_over_four_hundred_thousand_rows`.
#[test]
#[ignore = "a measurement over 400,000 rows; run by hand"]
fn a_landed_pass_over_four_hundred_thousand_rows() {
    let dir = scratch("counts-400k");
    let db = dir.join("index").join("library.sqlite");
    let roots = greycard_library::fixture::write_index(&db, &dir, 20, 400_000).unwrap();
    let app = window(0);
    let (state, worker) = state_for(&app, Vec::new());
    {
        let mut st = state.borrow_mut();
        st.views.index_reader = Some(greycard_library::Library::open_read_only(&db).unwrap());
        st.views.index_path = Some(db.clone());
        st.views.library.roots = Roots::from_list(roots.clone());
    }
    crate::STATE.with(|s| *s.borrow_mut() = Some(state.clone()));
    let ms = |f: &mut dyn FnMut()| {
        let t = Instant::now();
        f();
        t.elapsed().as_secs_f64() * 1e3
    };
    for apart in [false, true] {
        {
            let mut st = state.borrow_mut();
            st.views.jpegs_apart = apart;
            let lib = st.views.index_reader.as_mut().unwrap();
            lib.set_jpegs_apart(apart);
        }
        for turn in 0..3 {
            let count = ms(&mut || recount(&mut state.borrow_mut(), &app));
            let told = ms(&mut || {
                let word = crate::library::Told::Background {
                    path: roots[1].clone(),
                    launch: true,
                    report: greycard_library::Report::default(),
                    seconds: 0.0,
                    error: None,
                };
                crate::library::told(&app, word);
            });
            let open = ms(&mut || {
                open_view(&state, &app, &worker, View::Roots(None));
            });
            SENT.with(|s| s.borrow_mut().clear());
            let mut land = 0.0;
            while let Some(read) = COUNTS_SENT.with(|s| s.borrow_mut().pop()) {
                let landed = read.run();
                land += ms(&mut {
                    let mut landed = Some(landed);
                    let (state, app) = (&state, &app);
                    move || {
                        let landed = landed.take().expect("landed once");
                        counts::land(&mut state.borrow_mut(), app, landed);
                    }
                });
            }
            eprintln!(
                "apart {apart}, turn {turn}, on the window's thread: the recount {count:.1} ms, \
                 the whole word {told:.1} ms, all the roots opened {open:.1} ms, the counts \
                 landed {land:.1} ms"
            );
        }
    }
    crate::STATE.with(|s| *s.borrow_mut() = None);
    state.borrow_mut().views.index_reader = None;
    drop(state);
    crate::testing::remove_dir_retry(&dir);
}
