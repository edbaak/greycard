//! A list of hundreds of thousands of frames opened and read again:
//! what the window's thread is held for.

use super::*;
use greycard_library::Library;

/// An index of `n` raws in folders of sixty (each made, empty, so the
/// read finds it there), one in five with its camera's JPEG beside it,
/// rated, flagged, labeled, and keyworded in turn; as a library after a
/// long import is. By SQL: the library adds a row only from a file.
fn long_index(dir: &Path, n: usize) -> PathBuf {
    let db = dir.join("index").join("library.sqlite");
    drop(Library::open(&db).unwrap());
    let mut conn = rusqlite::Connection::open(&db).unwrap();
    let tx = conn.transaction().unwrap();
    {
        let mut file = tx
            .prepare(
                "INSERT INTO files (path, folder, folder_text, name, size, mtime, hash, camera, \
                 iso, taken, rating, flag, label, keywords, edited, lift) \
                 VALUES (?, ?, ?, ?, 1, 1, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0.0)",
            )
            .unwrap();
        for i in 0..n {
            let folder = dir.join("photos").join(format!("day-{:05}", i / 60));
            if i % 60 == 0 {
                std::fs::create_dir_all(&folder).unwrap();
            }
            let exts: &[&str] = if i % 5 == 0 {
                &["CR3", "JPG"]
            } else {
                &["CR3"]
            };
            for ext in exts {
                let name = format!("IMG_{i:06}.{ext}");
                file.execute(rusqlite::params![
                    folder.join(&name).as_os_str().as_encoded_bytes(),
                    folder.as_os_str().as_encoded_bytes(),
                    folder.to_string_lossy(),
                    name,
                    format!("{i:064x}{ext}"),
                    ["Canon EOS R5", "Canon EOS R6"][i % 2],
                    [100, 400, 1600][i % 3],
                    format!(
                        "2024-{:02}-{:02} {:02}:{:02}:00",
                        1 + i * 7 % 12,
                        1 + i * 11 % 28,
                        i % 24,
                        i % 60
                    ),
                    (i % 6) as i64,
                    ["none", "pick", "reject"][i % 3],
                    ["none", "red", "green"][i % 7 % 3],
                    if i % 4 == 0 {
                        "[\"sea\",\"Coast\"]"
                    } else {
                        "[]"
                    },
                    i % 9 == 0,
                ])
                .unwrap();
            }
        }
    }
    tx.commit().unwrap();
    db
}

/// A window on the library at `db` with the photos under `dir` its one
/// root, as a session is: each frame standing in from its row.
fn window_on(dir: &Path, db: &Path) -> (App, Rc<Shared>, Rc<Worker>) {
    let app = window(0);
    let (state, worker) = state_for(&app, Vec::new());
    {
        let mut st = state.borrow_mut();
        st.views.index_reader = Some(Library::open_read_only(db).unwrap());
        st.views.index_path = Some(db.to_path_buf());
        st.views.sort = crate::sort::Kept::by_name();
        st.window.write_sidecars = true;
        st.views.library.roots.add(&dir.join("photos")).unwrap();
    }
    (app, state, worker)
}

/// The reads sent, each run and landed.
fn read_in(state: &Rc<Shared>, app: &App, worker: &Rc<Worker>) {
    let looks: Vec<Look> = SENT.with(|s| s.borrow_mut().drain(..).collect());
    for look in looks {
        land(state, app, worker, look.run());
    }
}

/// All the window holds and shows of each frame, in the list's order.
fn held_of(state: &Rc<Shared>, app: &App) -> Vec<String> {
    use slint::Model;
    let st = state.borrow();
    let n = st.files.len();
    assert_eq!(
        (st.sidecars.len(), st.from_row.len(), st.cells.len()),
        (n, n, n)
    );
    assert_eq!(app.get_thumbs().row_count(), n);
    (0..n)
        .map(|i| {
            let tile = app.get_thumbs().row_data(i).unwrap();
            format!(
                "{:?} {:?} {:?} {:?} {:?} {:?}",
                st.files[i],
                st.sidecars[i],
                st.from_row[i],
                st.views.index_ids[i],
                st.views.companions.get(&st.files[i]),
                (
                    tile.name,
                    tile.stem,
                    tile.kind,
                    tile.paired,
                    tile.rating,
                    tile.flag,
                    tile.label,
                    tile.edited
                ),
            )
        })
        .collect()
}

/// A list read again and merged, over frames gone, come, and changed in
/// the index, holds and shows of every frame what a window that opens
/// the list then does, and each frame that stays keeps its picture, its
/// place in the selection, and its edit in memory.
#[test]
fn a_list_merged_is_as_one_opened() {
    let dir = scratch("long-merged");
    let db = long_index(&dir, 600);
    let index = rusqlite::Connection::open(&db).unwrap();
    index
        .execute("CREATE TABLE all_files AS SELECT * FROM files", [])
        .unwrap();
    let (app, state, worker) = window_on(&dir, &db);
    open_view(&state, &app, &worker, View::Roots(None));
    read_in(&state, &app, &worker);
    assert_eq!(state.borrow().files.len(), 600);

    // Pictures on some, three chosen, one of them on screen, and one
    // edited in memory: none of them gone from the list below.
    let kept = |i: usize| {
        dir.join("photos")
            .join(format!("day-{:05}", i / 60))
            .join(format!("IMG_{i:06}.CR3"))
    };
    // The one on screen is looked for on the disk.
    std::fs::write(kept(250), []).unwrap();
    let marked = [101usize, 250, 251, 599];
    {
        let mut st = state.borrow_mut();
        for i in marked {
            let c = st.files.iter().position(|f| *f == kept(i)).unwrap();
            st.views.thumb_base[c] = Some((i as u32, 1, vec![0; i * 3]));
            st.views.picked.push(c);
        }
        let on = st.files.iter().position(|f| *f == kept(250)).unwrap();
        st.current = Some(on);
        st.from_row[on] = rows::FromRow::read();
        st.sidecars[on].meta.title = "in memory".into();
    }

    // Not the columns the table makes of the others.
    let columns: String = index
        .query_row(
            "SELECT group_concat(name) FROM pragma_table_info('files')",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let held_back = &*format!(
        "INSERT INTO files ({columns}) SELECT {columns} FROM all_files \
         WHERE id NOT IN (SELECT id FROM files)"
    );
    let by_rating = greycard_library::Order {
        by: greycard_library::SortBy::Rating,
        descending: true,
    };
    let rounds: [(&str, &[&str]); 8] = [
        ("nothing", &[]),
        (
            "one gone",
            &["DELETE FROM files WHERE name = 'IMG_000007.CR3'"],
        ),
        (
            "some rated, some labeled",
            &[
                "UPDATE files SET rating = 5 WHERE id % 13 = 0",
                "UPDATE files SET label = 'blue', edited = 1 - edited WHERE id % 31 = 0",
            ],
        ),
        (
            "a folder gone, and one in seven",
            &[
                "DELETE FROM files WHERE folder_text LIKE '%day-00003'",
                "DELETE FROM files WHERE id % 7 = 0 AND name NOT IN ('IMG_000101.CR3', \
                 'IMG_000250.CR3', 'IMG_000251.CR3', 'IMG_000599.CR3')",
            ],
        ),
        (
            "a JPEG gone from beside its raw",
            &["DELETE FROM files WHERE name LIKE '%5.JPG'"],
        ),
        ("all back", &[held_back]),
        (
            "the first folder gone and rows changed at once",
            &[
                "DELETE FROM files WHERE folder_text LIKE '%day-00000'",
                "UPDATE files SET flag = 'pick' WHERE id % 5 = 0",
            ],
        ),
        (
            "sorted by rating, some back",
            &[
                held_back,
                "DELETE FROM files WHERE id % 11 = 3 AND id < 100",
            ],
        ),
    ];
    for (what, changes) in rounds {
        for change in changes {
            index.execute(change, []).unwrap();
        }
        let sort = |st: &Rc<Shared>| {
            if what.starts_with("sorted") {
                st.borrow_mut().views.sort.roots = Some(by_rating.key());
            }
        };
        sort(&state);
        assert!(refresh_view(&state, &app, &worker));
        read_in(&state, &app, &worker);
        let mut merged = held_of(&state, &app);

        let (other_app, other, other_worker) = window_on(&dir, &db);
        sort(&other);
        open_view(&other, &other_app, &other_worker, View::Roots(None));
        read_in(&other, &other_app, &other_worker);
        let mut opened = held_of(&other, &other_app);
        other.borrow_mut().views.index_reader = None;

        let st = state.borrow();
        let on = st.current.expect(what);
        assert_eq!(st.files[on], kept(250), "{what}");
        assert_eq!(st.sidecars[on].meta.title, "in memory", "{what}");
        // The one the window has its own say of.
        merged.remove(on);
        opened.remove(on);
        assert_eq!(merged.len(), opened.len(), "{what}");
        for (m, o) in merged.iter().zip(&opened) {
            assert_eq!(m, o, "{what}");
        }
        let mut pictured: Vec<(PathBuf, u32)> = (0..st.cells.len())
            .filter_map(|c| {
                let (w, ..) = st.views.thumb_base[c].as_ref()?;
                Some((st.path_at(c)?.clone(), *w))
            })
            .collect();
        pictured.sort();
        assert_eq!(pictured, marked.map(|i| (kept(i), i as u32)), "{what}");
        let chosen: Vec<PathBuf> = (st.views.picked.iter())
            .map(|&c| st.path_at(c).unwrap().clone())
            .collect();
        assert_eq!(chosen.len(), marked.len(), "{what}");
        assert!(marked.iter().all(|&i| chosen.contains(&kept(i))), "{what}");
    }
    state.borrow_mut().views.index_reader = None;
    drop(state);
    drop(index);
    crate::testing::remove_dir_retry(&dir);
}

/// A list opened, merged, and with its root back online asks for its
/// thumbnails with a few looks at the pool's queue, not one a frame: on a
/// slow disk the queue is the list, and one a frame was a minute.
#[test]
fn a_list_is_asked_for_with_a_few_looks_at_the_queue() {
    let dir = scratch("long-asked");
    let db = long_index(&dir, 300);
    let (app, state, worker) = window_on(&dir, &db);
    let looks = |what: &str, act: &dyn Fn()| {
        let before = worker.thumbnail_asks_looked();
        act();
        let looked = worker.thumbnail_asks_looked() - before;
        assert!((1..20).contains(&looked), "{what}: {looked} looks");
    };
    looks("opened", &|| {
        open_view(&state, &app, &worker, View::Roots(None));
        read_in(&state, &app, &worker);
    });
    assert_eq!(state.borrow().files.len(), 300);
    looks("merged", &|| {
        let conn = rusqlite::Connection::open(&db).unwrap();
        conn.execute("DELETE FROM files WHERE name = 'IMG_000007.CR3'", [])
            .unwrap();
        refresh_view(&state, &app, &worker);
        read_in(&state, &app, &worker);
    });
    assert_eq!(state.borrow().files.len(), 299);
    looks("back online", &|| {
        let mut st = state.borrow_mut();
        st.views.thumb_failed.fill(true);
        st.views.thumb_base.fill(None);
        let was = HashSet::from([dir.join("photos")]);
        rows::roots_changed(&mut st, &worker, &was, &HashSet::new());
    });
    state.borrow_mut().views.index_reader = None;
    drop(state);
    crate::testing::remove_dir_retry(&dir);
}

/// What the kernel says this thread has run for, in milliseconds: a hold
/// told apart from what other work on the machine makes of it.
#[cfg(target_os = "linux")]
fn on_cpu() -> f64 {
    let stat = std::fs::read_to_string("/proc/thread-self/schedstat").unwrap_or_default();
    let ran = stat.split(' ').next().and_then(|n| n.parse::<f64>().ok());
    ran.unwrap_or(f64::NAN) / 1e6
}

#[cfg(not(target_os = "linux"))]
fn on_cpu() -> f64 {
    f64::NAN
}

/// The first frames of the list as pipes nobody writes to: the pool's
/// threads wait on them, as they wait on a slow disk, and the rest of
/// the list stays queued. Dropped, each is let go.
struct SlowDisk(Vec<PathBuf>);

impl SlowDisk {
    fn over(files: &[PathBuf]) -> Self {
        for f in files {
            let made = std::process::Command::new("mkfifo").arg(f).status();
            assert!(made.unwrap().success());
        }
        SlowDisk(files.to_vec())
    }
}

impl Drop for SlowDisk {
    fn drop(&mut self) {
        // Open at both ends, which waits for nobody, until no thread is
        // left at one.
        let ends: Vec<_> = self
            .0
            .iter()
            .filter_map(|f| {
                std::fs::OpenOptions::new()
                    .read(true)
                    .write(true)
                    .open(f)
                    .ok()
            })
            .collect();
        for f in &self.0 {
            let _ = std::fs::remove_file(f);
        }
        std::thread::sleep(Duration::from_millis(200));
        drop(ends);
    }
}

#[test]
#[ignore = "a measurement over 300,000 rows; run by hand, in release"]
fn a_long_list_opened_and_read_again() {
    let n: usize = std::env::var("GREYCARD_LONG_LIST")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(300_000);
    let dir = scratch("long");
    let db = long_index(&dir, n);
    let (app, state, worker) = window_on(&dir, &db);
    let slow = SlowDisk::over(
        &(0..32)
            .map(|i| dir.join("photos/day-00000").join(format!("IMG_{i:06}.CR3")))
            .collect::<Vec<_>>(),
    );
    worker.set_thumb_cache(Some(greycard_library::thumbs::Thumbs::at(
        dir.join("thumbs"),
        greycard_library::thumbs::DEFAULT_CAP,
    )));
    crate::WORKER.with(|w| *w.borrow_mut() = Some(worker.clone()));
    let turn = |what: &str| {
        let looks: Vec<Look> = SENT.with(|s| s.borrow_mut().drain(..).collect());
        for look in looks {
            let t = Instant::now();
            let found = look.run();
            let off = t.elapsed();
            let (t, cpu) = (Instant::now(), on_cpu());
            land(&state, &app, &worker, found);
            eprintln!(
                "{what}: {n} frames, {:.0} ms read off the window's thread, {:.0} ms held, \
                 {:.0} of them run",
                off.as_secs_f64() * 1e3,
                t.elapsed().as_secs_f64() * 1e3,
                on_cpu() - cpu
            );
        }
        crate::tree::land_sent(&state, &app);
        let t = Instant::now();
        crate::testing::settle(&app);
        eprintln!("{what}: settle {:.0} ms", t.elapsed().as_secs_f64() * 1e3);
    };
    let t = Instant::now();
    open_view(&state, &app, &worker, View::Roots(None));
    eprintln!("ask: {:.0} ms", t.elapsed().as_secs_f64() * 1e3);
    turn("open");
    assert_eq!(state.borrow().files.len(), n);
    // Read again, nothing moved.
    refresh_view(&state, &app, &worker);
    turn("read again, nothing moved");
    // A frame gone, one rated.
    {
        let conn = rusqlite::Connection::open(&db).unwrap();
        conn.execute("DELETE FROM files WHERE id = 7", []).unwrap();
        conn.execute("UPDATE files SET rating = 5 WHERE id = 100", [])
            .unwrap();
    }
    let t = Instant::now();
    refresh_view(&state, &app, &worker);
    eprintln!("ask again: {:.0} ms", t.elapsed().as_secs_f64() * 1e3);
    turn("read again, one gone");
    crate::WORKER.with(|w| *w.borrow_mut() = None);
    state.borrow_mut().views.index_reader = None;
    drop(state);
    drop(slow);
    crate::testing::remove_dir_retry(&dir);
}
