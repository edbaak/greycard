//! Random histories: a list read again and merged over many changes, in
//! the index, on the disk, and in the window's memory, against the same
//! list opened afresh at each step. Every merge is also checked to keep
//! what memory held: edits, the frames chosen, the one on screen, and
//! the pictures in hand.
//!
//! `GREYCARD_HISTORIES` is how many histories, `GREYCARD_HISTORY_SEED`
//! the first one's seed, and `GREYCARD_HISTORY_DUMP` a file each step's
//! whole state is hashed into, for two builds to be told apart.

use super::*;
use greycard_library::Library;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::hash::{Hash, Hasher};

const STEPS: usize = 25;

/// How many merges had their selection told, and how many lists were told
/// cell by cell against one opened: a run that skipped them all says so.
static CHOSEN_TOLD: AtomicUsize = AtomicUsize::new(0);
static CELLS_TOLD: AtomicUsize = AtomicUsize::new(0);

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        // splitmix64
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

/// A cell as told between two lists: its file and version.
type Told = (PathBuf, Option<String>);

struct Pair {
    app: App,
    state: Rc<Shared>,
    worker: Rc<Worker>,
}

struct Story {
    db: PathBuf,
    conn: rusqlite::Connection,
    rng: Rng,
    ours: Pair,
    fresh: Pair,
    /// Rows taken out of the index, to come back.
    away: Vec<(PathBuf, usize)>,
    /// Those followed while on screen.
    followed: RefCell<HashSet<PathBuf>>,
    /// Those that came back, under another id.
    back: HashSet<PathBuf>,
    offline: bool,
    next_version: usize,
    next_token: u32,
    log: Vec<String>,
    /// Last, so it goes when nothing under it is held.
    dir: crate::testing::Scratch,
}

fn pair(db: &Path, roots: &[PathBuf], stacks: &Path) -> Pair {
    let app = window(0);
    let (state, worker) = state_for(&app, Vec::new());
    {
        let mut st = state.borrow_mut();
        st.views.index_reader = Some(Library::open_read_only(db).unwrap());
        st.views.index_path = Some(db.to_path_buf());
        st.views.sort = crate::sort::Kept::by_name();
        st.views.stacks = crate::stacks::Store::load(stacks.to_path_buf());
        st.window.write_sidecars = true;
        for r in roots {
            st.views.library.roots.add(r).unwrap();
        }
    }
    Pair { app, state, worker }
}

fn insert(conn: &rusqlite::Connection, path: &Path, i: usize) {
    let folder = path.parent().unwrap();
    std::fs::create_dir_all(folder).unwrap();
    std::fs::write(path, []).unwrap();
    conn.execute(
        "INSERT INTO files (path, folder, folder_text, name, size, mtime, hash, camera, iso, \
         taken, rating, flag, label, keywords, edited, lift) \
         VALUES (?, ?, ?, ?, 1, 1, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0.0)",
        rusqlite::params![
            path.as_os_str().as_encoded_bytes(),
            folder.as_os_str().as_encoded_bytes(),
            folder.to_string_lossy(),
            path.file_name().unwrap().to_string_lossy(),
            format!("{i:060x}{}", path.extension().unwrap().to_string_lossy()),
            ["Canon EOS R5", "Canon EOS R6"][i % 2],
            [100, 400, 1600][i % 3],
            format!(
                "2024-{:02}-{:02} 10:{:02}:00",
                1 + i * 7 % 12,
                1 + i * 11 % 28,
                i % 60
            ),
            (i % 6) as i64,
            ["none", "pick", "reject"][i % 3],
            ["none", "red", "green"][i % 7 % 3],
            if i % 4 == 0 { "[\"sea\"]" } else { "[]" },
            i % 9 == 0,
        ],
    )
    .unwrap();
}

impl Story {
    fn new(seed: u64) -> Story {
        let mut rng = Rng(seed);
        let dir = scratch(&format!("history-{seed}"));
        let n = [20, 40, 90, 200][rng.below(4)];
        let db = dir.join("index").join("library.sqlite");
        drop(Library::open(&db).unwrap());
        let conn = rusqlite::Connection::open(&db).unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA synchronous = OFF;")
            .unwrap();
        conn.execute_batch("BEGIN").unwrap();
        for i in 0..n {
            let root = if i < n * 2 / 3 { "a" } else { "b" };
            let folder = dir.join(root).join(format!("day-{:02}", i / 15));
            insert(&conn, &folder.join(format!("IMG_{i:04}.CR3")), i);
            if i % 5 == 0 {
                insert(&conn, &folder.join(format!("IMG_{i:04}.JPG")), i);
            }
        }
        conn.execute_batch("COMMIT").unwrap();
        let roots = [dir.join("a"), dir.join("b")];
        let stacks = dir.join("stacks");
        std::fs::create_dir_all(&stacks).unwrap();
        let ours = pair(&db, &roots, &stacks);
        let fresh = pair(&db, &roots, &stacks);
        let mut story = Story {
            dir,
            db,
            conn,
            rng,
            ours,
            fresh,
            away: Vec::new(),
            followed: RefCell::default(),
            back: HashSet::new(),
            offline: false,
            next_version: 0,
            next_token: 0,
            log: Vec::new(),
        };
        open_view(
            &story.ours.state,
            &story.ours.app,
            &story.ours.worker,
            View::Roots(None),
        );
        story.land();
        story
    }

    fn ids(&self) -> Vec<(i64, PathBuf)> {
        use std::os::unix::ffi::OsStringExt;
        let mut stmt = self
            .conn
            .prepare_cached("SELECT id, path FROM files WHERE name LIKE '%.CR3' ORDER BY path")
            .unwrap();
        stmt.query_map([], |r| {
            Ok((
                r.get(0)?,
                PathBuf::from(std::ffi::OsString::from_vec(r.get::<_, Vec<u8>>(1)?)),
            ))
        })
        .unwrap()
        .map(Result::unwrap)
        .collect()
    }

    fn some(&mut self) -> Option<(i64, PathBuf)> {
        let ids = self.ids();
        (!ids.is_empty()).then(|| ids[self.rng.below(ids.len())].clone())
    }

    fn sql(&self, what: &str, with: impl rusqlite::Params) {
        self.conn.execute(what, with).unwrap();
    }

    /// A change to the index or the disk.
    fn outside(&mut self) {
        match self.rng.below(12) {
            0..=2 => {
                for _ in 0..1 + self.rng.below(5) {
                    let Some((id, _)) = self.some() else { return };
                    let (r, f, l) = (self.rng.below(6), self.rng.below(3), self.rng.below(3));
                    self.sql(
                        "UPDATE files SET rating = ?, flag = ?, label = ? WHERE id = ?",
                        (
                            r as i64,
                            ["none", "pick", "reject"][f],
                            ["none", "red", "blue"][l],
                            id,
                        ),
                    );
                    self.log.push(format!("rate {id}"));
                }
            }
            3 => {
                let Some((id, _)) = self.some() else { return };
                let v = self.rng.below(16) as i64;
                self.sql(
                    "UPDATE files SET edited = ?, exported = ?, turns = ?, edit_marks = ?, \
                     develop_key = ?, sidecar_hash = ?, iso = ?, lift = ? WHERE id = ?",
                    (
                        v & 1,
                        v >> 1 & 1,
                        v % 8,
                        v >> 2,
                        v * 7,
                        format!("s{v}"),
                        100 * v,
                        [0.0, 0.5, 1.0][v as usize % 3],
                        id,
                    ),
                );
                self.log.push(format!("row {id} {v}"));
            }
            4 | 5 => {
                // Gone, a few or a third.
                let few = self.rng.below(3) > 0;
                let k = if few {
                    1 + self.rng.below(3)
                } else {
                    self.ids().len() / 3
                };
                for _ in 0..k {
                    let Some((id, path)) = self.some() else {
                        return;
                    };
                    self.gone(id, &path);
                }
            }
            6 | 7 => {
                let back = 1 + self.rng.below(self.away.len() + 1);
                for _ in 0..back {
                    if self.away.is_empty() {
                        return;
                    }
                    let at = self.rng.below(self.away.len());
                    let (path, i) = self.away.swap_remove(at);
                    let root = if path.starts_with(self.dir.join("b")) {
                        "b"
                    } else {
                        "a"
                    };
                    if self.offline && root == "b" {
                        self.away.push((path, i));
                        return;
                    }
                    if !path.exists() {
                        insert(&self.conn, &path, i);
                        self.back.insert(path.clone());
                        self.log.push(format!("back {}", path.display()));
                    }
                }
            }
            8 | 9 => {
                // Moved to another folder, or renamed; the one on screen
                // often.
                let on = {
                    let st = self.ours.state.borrow();
                    st.current.and_then(|c| st.path_at(c)).cloned()
                };
                let ids = self.ids();
                let on = on.and_then(|on| ids.iter().find(|(_, p)| *p == on).cloned());
                let pick = if self.rng.below(2) == 0 { on } else { None };
                let Some((id, path)) = pick.or_else(|| self.some()) else {
                    return;
                };
                if !path.exists() {
                    return;
                }
                let to = self
                    .dir
                    .join("a")
                    .join(format!("day-{:02}", self.rng.below(12)));
                let name = if self.rng.below(3) == 0 {
                    format!(
                        "Z{:03}_{}",
                        self.rng.below(999),
                        path.file_name().unwrap().to_string_lossy()
                    )
                } else {
                    path.file_name().unwrap().to_string_lossy().into_owned()
                };
                let target = to.join(&name);
                if target.exists() || self.away.iter().any(|(p, _)| *p == target) {
                    return;
                }
                std::fs::create_dir_all(&to).unwrap();
                greycard_core::testing::rename_retry(&path, &target);
                self.sql(
                    "UPDATE files SET path = ?, folder = ?, folder_text = ?, name = ? WHERE id = ?",
                    (
                        target.as_os_str().as_encoded_bytes(),
                        to.as_os_str().as_encoded_bytes(),
                        to.to_string_lossy(),
                        &name,
                        id,
                    ),
                );
                self.log
                    .push(format!("moved {} to {}", path.display(), target.display()));
            }
            10 => {
                // Versions made, renamed, and taken out, in the row.
                let Some((id, _)) = self.some() else { return };
                match self.rng.below(4) {
                    0 => self.sql("DELETE FROM versions WHERE file = ?", [id]),
                    1 => self.sql(
                        "UPDATE versions SET name = name || '+' WHERE file = ?",
                        [id],
                    ),
                    2 => self.sql(
                        "UPDATE versions SET position = -position WHERE file = ?",
                        [id],
                    ),
                    _ => {
                        for _ in 0..1 + self.rng.below(3) {
                            self.next_version += 1;
                            let v = self.next_version;
                            self.sql(
                                "INSERT INTO versions (file, version, name, made, position, edited) \
                                 VALUES (?, ?, ?, ?, ?, ?)",
                                (id, format!("v{v}"), format!("N{v}"), v as i64, v as i64, (v % 2) as i64),
                            );
                        }
                    }
                }
                self.log.push(format!("versions of {id}"));
            }
            _ => {
                // The second root's disk pulled, or back.
                let (b, away) = (self.dir.join("b"), self.dir.join("b-away"));
                if self.offline {
                    greycard_core::testing::rename_retry(&away, &b);
                } else {
                    greycard_core::testing::rename_retry(&b, &away);
                }
                self.offline = !self.offline;
                self.log.push(format!("offline {}", self.offline));
            }
        }
    }

    fn gone(&mut self, id: i64, path: &Path) {
        if self.offline && path.starts_with(self.dir.join("b")) {
            return;
        }
        let i = path
            .file_stem()
            .unwrap()
            .to_string_lossy()
            .rsplit('_')
            .next()
            .unwrap()
            .parse()
            .unwrap();
        self.sql("DELETE FROM files WHERE id = ?", [id]);
        let _ = std::fs::remove_file(path);
        self.away.push((path.to_path_buf(), i));
        self.log.push(format!("gone {}", path.display()));
    }

    /// A change in the window.
    fn inside(&mut self) {
        let Pair { app, state, worker } = &self.ours;
        let cells = state.borrow().cells.len();
        if cells == 0 {
            return;
        }
        let what = self.rng.below(12);
        self.log.push(format!("inside {what}"));
        match what {
            0 | 1 => {
                let mut st = state.borrow_mut();
                let set: BTreeSet<usize> = (0..1 + self.rng.below(6))
                    .map(|_| self.rng.below(cells))
                    .collect();
                st.views.picked = set.into_iter().collect();
                if let Some(c) = st.current.filter(|c| !st.views.picked.contains(c)) {
                    st.views.picked.push(c);
                }
            }
            2 => {
                // Another frame on screen, opened as a click has it one
                // time in four: that pick waits for a turn.
                let rows = state.borrow().views.shown.len();
                let row = self.rng.below(rows);
                if rows > 0 && self.rng.below(4) == 0 {
                    app.invoke_select(row as i32);
                } else if rows > 0 {
                    let mut st = state.borrow_mut();
                    let c = st.views.shown[row];
                    st.views.pick_pending = None;
                    st.current = Some(c);
                    st.views.picked = vec![c];
                }
            }
            3 | 4 => {
                // An edit in memory; not saved, half the time.
                let mut st = state.borrow_mut();
                let c = self.rng.below(cells);
                let f = st.file_of(c);
                self.next_token += 1;
                st.from_row[f] = rows::FromRow::read();
                st.sidecars[f].meta.title = format!("memory {}", self.next_token);
                let mut e = st.sidecars[f].line.current().clone();
                e.light.exposure = self.next_token as f32 / 100.0;
                if self.rng.below(2) == 0 {
                    st.sidecars[f].record(e);
                }
                if what == 3 {
                    let path = st.files[f].clone();
                    st.work.unsaved.edits.insert(path);
                }
            }
            5 | 6 => {
                // Pictures come in.
                let mut st = state.borrow_mut();
                for _ in 0..1 + self.rng.below(cells / 2 + 1) {
                    let c = self.rng.below(cells);
                    self.next_token += 1;
                    st.views.thumb_base[c] =
                        Some((self.next_token, 1, vec![0; self.next_token as usize * 3]));
                    st.views.thumb_made[c] = 178;
                }
            }
            7 | 8 => {
                // Stacked: two to four frames of one folder.
                let mut st = state.borrow_mut();
                let c = self.rng.below(cells);
                let folder = st.path_of(c).parent().map(Path::to_path_buf);
                let near: Vec<usize> = (0..cells)
                    .filter(|&o| st.path_of(o).parent().map(Path::to_path_buf) == folder)
                    .collect();
                let mut set = BTreeSet::from([c]);
                for _ in 0..self.rng.below(4) {
                    set.insert(near[self.rng.below(near.len())]);
                }
                st.views.picked = set.into_iter().collect();
                match self.rng.below(5) {
                    0 => crate::panel::stacks::unmake(&mut st, app, worker),
                    1 | 2 => crate::panel::stacks::toggle(&mut st, app, worker, None),
                    _ => crate::panel::stacks::make(&mut st, app, worker),
                }
            }
            9 => {
                let mut st = state.borrow_mut();
                st.window.lens_on_new = !st.window.lens_on_new;
                crate::panel::prefs::starts_changed(&mut st, app);
            }
            10 => {
                // Another sort chosen, a read out or not.
                let order = Self::order(&mut self.rng);
                {
                    let mut st = state.borrow_mut();
                    st.views.sort.roots = Some(order.key());
                    st.views.sort_reveal = true;
                }
                refresh_view(state, app, worker);
            }
            _ => {
                let stars = self.rng.below(4) as u8;
                state.borrow_mut().views.filter.stars = crate::filter::Stars::AtLeast(stars);
                crate::panel::cull::apply_filter(state, app);
            }
        }
        // The frame on screen is always one of those chosen.
        let mut st = state.borrow_mut();
        if let Some(c) = st.current.filter(|c| !st.views.picked.contains(c)) {
            st.views.picked.push(c);
        }
    }

    fn order(rng: &mut Rng) -> greycard_library::Order {
        use greycard_library::SortBy;
        greycard_library::Order {
            by: [SortBy::Rating, SortBy::Name, SortBy::Taken][rng.below(3)],
            descending: rng.below(2) == 0,
        }
    }

    fn told(st: &State, c: usize) -> Told {
        let key = st.key_of(c).unwrap();
        (key.path, key.version.map(|v| v.to_string()))
    }

    /// What memory alone holds.
    fn kept(st: &State) -> Kept {
        Kept {
            edits: (0..st.files.len())
                .filter(|&f| st.from_row[f].read)
                .map(|f| (st.files[f].clone(), format!("{:?}", st.sidecars[f])))
                .collect(),
            picked: st.views.picked.iter().map(|&c| Self::told(st, c)).collect(),
            current: st.current.map(|c| Self::told(st, c)),
            files: st.files.iter().cloned().collect(),
            pending: st.views.pick_pending.is_some(),
            pictures: (0..st.cells.len())
                .filter_map(|c| Some((Self::told(st, c), st.views.thumb_base[c].as_ref()?.0)))
                .collect(),
        }
    }

    /// The reads sent, run, with `between` changes in the window while
    /// each is out, and landed, each checked for what it kept.
    fn land(&mut self) {
        self.land_with(0);
    }

    fn land_with(&mut self, between: usize) {
        for _ in 0..20 {
            let looks: Vec<Look> = SENT.with(|s| s.borrow_mut().drain(..).collect());
            let trees = crate::tree::land_sent(&self.ours.state, &self.ours.app);
            COUNTS_SENT.with(|c| c.borrow_mut().clear());
            if looks.is_empty() && trees == 0 {
                self.settle_versions();
                return;
            }
            for look in looks {
                let merge = matches!(look.purpose, Purpose::Merge);
                let found = look.run();
                for _ in 0..between {
                    self.inside();
                    if self.rng.below(3) == 0 {
                        self.outside();
                    }
                }
                let before = Self::kept(&self.ours.state.borrow());
                let Pair { app, state, worker } = &self.ours;
                land(state, app, worker, found);
                if merge {
                    self.check_kept(before);
                }
            }
        }
        panic!("reads without end");
    }

    fn settle_versions(&self) {
        let Pair { app, state, worker } = &self.ours;
        crate::versions::settle_pending(&mut state.borrow_mut(), app, worker);
    }

    fn check_kept(&self, before: Kept) {
        let st = self.ours.state.borrow();
        let now = Self::kept(&st);
        let why = || self.log.join("\n");
        let (n, c) = (st.files.len(), st.cells.len());
        assert_eq!((st.sidecars.len(), st.from_row.len()), (n, n), "{}", why());
        assert_eq!(st.views.index_ids.len(), n);
        assert_eq!(
            (
                st.views.thumb_base.len(),
                st.views.thumb_made.len(),
                st.views.thumb_asked.len(),
                st.views.thumb_failed.len()
            ),
            (c, c, c, c)
        );
        let distinct: HashSet<&PathBuf> = st.files.iter().collect();
        assert_eq!(distinct.len(), n, "a path twice\n{}", why());
        let listed: HashSet<Told> = (0..c).map(|i| Self::told(&st, i)).collect();
        // The one on screen followed takes its edit and pictures along.
        let moved = match (&before.current, &now.current) {
            (Some((a, _)), Some((b, _)))
                if a != b && !distinct.contains(a) && !before.files.contains(b) =>
            {
                Some((a.clone(), b.clone()))
            }
            _ => None,
        };
        // A frame followed to another name where nothing else moved: its
        // tile says the old name until the rows are next made.
        if let Some((_, to)) = &moved {
            self.followed.borrow_mut().insert(to.clone());
        }
        let same_current = match (&before.current, &now.current) {
            (Some(a), Some(b)) => a.1 == b.1 && (a.0 == b.0 || moved.is_some()),
            (a, b) => a == b,
        };
        for (path, edit) in &before.edits {
            if distinct.contains(path) {
                // The one on screen is loaded, and may be opened anew.
                if !same_current && now.current.as_ref().is_some_and(|(p, _)| p == path) {
                    continue;
                }
                let held = now.edits.get(path).map_or("", String::as_str);
                assert!(
                    held == edit,
                    "{}: {}\n{}",
                    path.display(),
                    apart(held, edit),
                    why()
                );
            }
        }
        if !same_current {
            return;
        }
        assert!(
            now.current.as_ref().is_none_or(|k| listed.contains(k)),
            "{}",
            why()
        );
        for (key, mark) in &before.pictures {
            if listed.contains(key) {
                assert_eq!(now.pictures.get(key), Some(mark), "{key:?}\n{}", why());
            }
        }
        // A frame new to the list is never shown another's picture.
        for (key, mark) in &now.pictures {
            let was = before.pictures.get(key).or_else(|| {
                let (from, to) = moved.as_ref()?;
                (key.0 == *to).then(|| before.pictures.get(&(from.clone(), key.1.clone())))?
            });
            assert_eq!(was, Some(mark), "{key:?}\n{}", why());
        }
        // With none on screen, or the one there hidden by the filter, the
        // merge opens another row, which is then the one chosen.
        if now.current.is_none() || now.pending || before.pending {
            return;
        }
        // Those shown stay chosen, and nothing else is: a frame the filter
        // hides leaves the selection as the rows are made.
        let want: HashSet<Told> = before
            .picked
            .iter()
            .map(|(p, v)| match &moved {
                Some((a, b)) if a == p => (b.clone(), v.clone()),
                _ => (p.clone(), v.clone()),
            })
            .filter(|k| listed.contains(k))
            .collect();
        let chosen: HashSet<Told> = now.picked.iter().cloned().collect();
        assert_eq!(chosen.len(), now.picked.len(), "one twice\n{}", why());
        CHOSEN_TOLD.fetch_add(1, Ordering::Relaxed);
        let shown: HashSet<Told> = st.views.shown.iter().map(|&c| Self::told(&st, c)).collect();
        for k in &want {
            assert!(
                chosen.contains(k) || !shown.contains(k),
                "{k:?} let go, before {:?} on {:?}, now {:?} on {:?}, filter {:?}, status {}\n{}",
                before.picked,
                before.current,
                now.picked,
                now.current,
                st.views.filter.stars,
                self.ours.app.get_status(),
                why()
            );
        }
        for k in &chosen {
            assert!(
                want.contains(k),
                "{k:?} chosen; before {:?} on {:?}, now {:?} on {:?}, pending {:?}\n{}",
                before.picked,
                before.current,
                now.picked,
                now.current,
                st.views.pick_pending.is_some(),
                why()
            );
        }
    }

    fn tile(t: &crate::Thumb) -> String {
        format!(
            "{:?}",
            (
                (&t.name, &t.stem, &t.kind, &t.version),
                (t.rating, t.flag, t.label, t.paired, t.offline),
                (t.edited, t.exported, t.cropped, t.denoised),
            )
        )
    }

    /// The whole of what the window holds of the list, in words.
    fn whole(&self) -> String {
        use slint::Model;
        let st = self.ours.state.borrow();
        let mut out = String::new();
        for f in 0..st.files.len() {
            // Its start is told by `check_opened`.
            let sidecar = Sidecar {
                start: Default::default(),
                ..st.sidecars[f].clone()
            };
            writeln!(
                out,
                "{:?} {:?} {:?} {:?}",
                st.files[f], sidecar, st.from_row[f], st.views.index_ids[f]
            )
            .unwrap();
        }
        for c in 0..st.cells.len() {
            writeln!(
                out,
                "{:?} {:?} {} {} {}",
                Self::told(&st, c),
                st.views.thumb_base[c].as_ref().map(|b| b.0),
                st.views.thumb_made[c],
                st.views.thumb_asked[c],
                st.views.thumb_failed[c]
            )
            .unwrap();
        }
        let companions: BTreeMap<_, _> = st.views.companions.iter().collect();
        let unsaved: BTreeSet<_> = st.work.unsaved.edits.iter().collect();
        let owed: Vec<Told> = owed_thumbnails(&st)
            .into_iter()
            .map(|(c, _)| Self::told(&st, c))
            .collect();
        writeln!(
            out,
            "{:?} {:?} {:?} {companions:?} {unsaved:?} {owed:?} {:?} {} {} {}",
            st.current,
            st.views.picked,
            st.views.shown,
            st.views.sort_reveal,
            self.ours.app.get_selected(),
            self.ours.app.get_rows_held(),
            self.ours.app.get_status(),
        )
        .unwrap();
        for t in self.ours.app.get_thumbs().iter() {
            writeln!(out, "{} {}", Self::tile(&t), t.chosen).unwrap();
        }
        timeless(&out.replace(&*self.dir.to_string_lossy(), ""))
    }

    /// The list as it stands against one opened now.
    fn check_opened(&mut self) {
        use slint::Model;
        let Pair { app, state, worker } = &self.fresh;
        {
            let ours = self.ours.state.borrow();
            let mut st = state.borrow_mut();
            st.views.sort = ours.views.sort.clone();
            st.views.filter = ours.views.filter.clone();
            st.views.stacks = crate::stacks::Store::load(self.dir.join("stacks"));
            st.window.lens_on_new = ours.window.lens_on_new;
            st.window.read_starts(None);
        }
        open_view(state, app, worker, View::Roots(None));
        land_all(state, app, worker);
        crate::versions::settle_pending(&mut state.borrow_mut(), app, worker);
        let why = || self.log.join("\n");
        let (a, b) = (self.ours.state.borrow(), state.borrow());
        if b.files.is_empty() {
            return;
        }
        // The frame on screen stays where the list no longer has it (a
        // camera's JPEG whose raw came back, a frame moved out of reach).
        let on = a.current.and_then(|c| a.path_at(c)).cloned();
        if let Some(on) = on.filter(|on| !b.files.contains(on)) {
            let rest: Vec<PathBuf> = a.files.iter().filter(|f| **f != on).cloned().collect();
            assert_eq!(rest, b.files, "{}", why());
            return;
        }
        assert_eq!(a.files, b.files, "{}", why());
        assert_eq!(a.views.companions, b.views.companions, "{}", why());
        // A row taken out and put back between two reads that leave the
        // list as it was has another id, which such a merge does not take
        // in; the ids are otherwise the same rows'.
        for (f, (x, y)) in a.views.index_ids.iter().zip(&b.views.index_ids).enumerate() {
            let back = self.back.contains(&a.files[f]);
            assert!(
                x == y || back,
                "{}: {x:?} {y:?}\n{}",
                a.files[f].display(),
                why()
            );
        }
        // Those memory has its own say of, and the ones on screen.
        let mut own: HashSet<PathBuf> = [&a, &b]
            .iter()
            .filter_map(|st| Some(st.path_at(st.current?)?.clone()))
            .collect();
        for f in 0..a.files.len() {
            let odd = |r: &rows::FromRow| r.read || r.unread.is_some() || r.missing;
            if odd(&a.from_row[f]) || odd(&b.from_row[f]) {
                own.insert(a.files[f].clone());
            }
        }
        for f in 0..a.files.len() {
            if own.contains(&a.files[f]) {
                continue;
            }
            // A build from before a stand-in had its start (told apart by
            // its dump alone) is told without it.
            let of = |st: &State| {
                let mut s = st.sidecars[f].clone();
                if std::env::var_os("GREYCARD_HISTORY_NO_START").is_some() {
                    s.start = Default::default();
                }
                format!("{s:?}\n{:?}", st.from_row[f])
            };
            let (ours, opened) = (of(&a), of(&b));
            assert!(
                ours == opened,
                "{}: {}\n{}",
                a.files[f].display(),
                apart(&ours, &opened),
                why()
            );
        }
        // A frame loaded in memory may have versions of its own, which a
        // stack may name: the cells are told only with none such.
        let plain =
            |st: &State| -> Vec<Told> { (0..st.cells.len()).map(|c| Self::told(st, c)).collect() };
        if own.iter().all(|p| {
            let at = a.files.iter().position(|f| f == p);
            at.is_none_or(|f| {
                a.sidecars[f]
                    .versions
                    .iter()
                    .map(|v| &v.id)
                    .eq(b.sidecars[f].versions.iter().map(|v| &v.id))
            })
        }) {
            CELLS_TOLD.fetch_add(1, Ordering::Relaxed);
            assert_eq!(plain(&a), plain(&b), "{}", why());
            let followed = self.followed.borrow();
            let shown = |st: &State, app: &App| -> Vec<(Told, String)> {
                let thumbs = app.get_thumbs();
                assert_eq!(thumbs.row_count(), st.views.shown.len());
                st.views
                    .shown
                    .iter()
                    .enumerate()
                    .map(|(r, &c)| (Self::told(st, c), Self::tile(&thumbs.row_data(r).unwrap())))
                    .filter(|((p, _), _)| !own.contains(p) && !followed.contains(p))
                    .collect()
            };
            assert_eq!(shown(&a, &self.ours.app), shown(&b, app), "{}", why());
        }
    }
}

/// `said` with no moment and no drawn id in it: a run of nine digits or
/// more is one, and so is a run of 32 hex digits.
fn timeless(said: &str) -> String {
    let mut out = String::with_capacity(said.len());
    let mut run = String::new();
    for c in said.chars().chain(['\n']) {
        if c.is_ascii_hexdigit() {
            run.push(c);
            continue;
        }
        let moment = run.len() >= 9 && run.chars().all(|c| c.is_ascii_digit());
        out.push_str(match run.len() {
            32 => "drawn",
            _ if moment => "then",
            _ => &run,
        });
        run.clear();
        out.push(c);
    }
    out
}

/// Where two of these first part, with what is around it.
fn apart(a: &str, b: &str) -> String {
    let at = a.bytes().zip(b.bytes()).take_while(|(a, b)| a == b).count();
    let near = |s: &str| {
        let bytes = &s.as_bytes()[at.saturating_sub(120).min(s.len())..s.len().min(at + 120)];
        String::from_utf8_lossy(bytes).into_owned()
    };
    format!("\n  merged: {}\n  opened: {}", near(a), near(b))
}

struct Kept {
    edits: HashMap<PathBuf, String>,
    picked: Vec<Told>,
    current: Option<Told>,
    pending: bool,
    files: HashSet<PathBuf>,
    pictures: HashMap<Told, u32>,
}

#[test]
fn random_histories_merge_as_they_open() {
    let env = |name: &str| std::env::var(name).ok();
    let number = |name: &str| env(name).and_then(|n| n.parse::<u64>().ok());
    let (first, many) = (
        number("GREYCARD_HISTORY_SEED").unwrap_or(1),
        number("GREYCARD_HISTORIES").unwrap_or(4),
    );
    let dump = env("GREYCARD_HISTORY_DUMP");
    let mut said = String::new();
    for seed in first..first + many {
        let mut story = Story::new(seed);
        for step in 0..STEPS {
            story.log.push(format!("-- seed {seed} step {step}"));
            for _ in 0..story.rng.below(4) {
                story.outside();
            }
            for _ in 0..story.rng.below(4) {
                story.inside();
            }
            if story.rng.below(6) == 0 {
                let order = Story::order(&mut story.rng);
                story.ours.state.borrow_mut().views.sort.roots = Some(order.key());
                story.log.push(format!("sort {order:?}"));
            }
            let Pair { app, state, worker } = &story.ours;
            if story.rng.0 % 13 == 0 {
                story.log.push("opened again".into());
                open_view(state, app, worker, View::Roots(None));
            } else {
                refresh_view(state, app, worker);
            }
            // Changes while the read is out, then one with none.
            let between = story.rng.below(3);
            story.land_with(between);
            let Pair { app, state, worker } = &story.ours;
            refresh_view(state, app, worker);
            story.land();
            if dump.is_some() {
                let whole = story.whole();
                let mut h = std::hash::DefaultHasher::new();
                whole.hash(&mut h);
                writeln!(said, "{seed} {step} {:016x}", h.finish()).unwrap();
                if number("GREYCARD_HISTORY_SHOW") == Some(seed * 1000 + step as u64) {
                    said.push_str(&whole);
                }
            }
            story.check_opened();
        }
        story.ours.state.borrow_mut().views.index_reader = None;
        story.fresh.state.borrow_mut().views.index_reader = None;
        let _ = &story.db;
    }
    let (chosen, cells) = (
        CHOSEN_TOLD.load(Ordering::Relaxed),
        CELLS_TOLD.load(Ordering::Relaxed),
    );
    eprintln!("{many} histories: {chosen} selections and {cells} lists of cells told");
    assert!(chosen > 0 && cells > 0);
    if let Some(to) = dump {
        std::fs::write(to, said).unwrap();
    }
}
