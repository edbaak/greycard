//! Which file of the list the window has each file of a list just read
//! is. The two are nearly the same list, in the same order, so they are
//! gone down side by side: a table of three hundred thousand paths is
//! made only when they part ways.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Where a file of the new list was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Was {
    /// At this place in the old list.
    At(usize),
    /// Nowhere: new to the list.
    New,
    /// The new list has it already, further up.
    Again,
}

/// How far down the old list a file is looked for from where the last
/// one was: past the few gone from between two that stay.
const NEAR: usize = 8;

/// How many files in a row are not found near before the table is made.
const LOST: usize = 64;

/// Each file of `next` in `old`, which holds no path twice.
pub(super) fn align(next: &[PathBuf], old: &[PathBuf]) -> Vec<Was> {
    // By their bytes: two spellings of one path are told by the table.
    let same = |a: &Path, b: &Path| a.as_os_str() == b.as_os_str();
    let table = |used: &[bool]| -> HashMap<&Path, usize> {
        (old.iter().enumerate())
            .filter(|(i, _)| !used[*i])
            .map(|(i, p)| (p.as_path(), i))
            .collect()
    };
    let mut was = Vec::with_capacity(next.len());
    let mut used = vec![false; old.len()];
    // Not found near, before there was a table to ask.
    let mut unfound: Vec<usize> = Vec::new();
    let mut at = 0;
    let mut lost = 0;
    let mut all: Option<HashMap<&Path, usize>> = None;
    for (n, path) in next.iter().enumerate() {
        let near = (at..old.len().min(at + NEAR)).find(|&i| same(&old[i], path));
        let found = match (near, &all) {
            (Some(i), _) => Some(i),
            (None, Some(all)) => all.get(path.as_path()).copied(),
            (None, None) if lost < LOST => {
                lost += 1;
                unfound.push(n);
                was.push(Was::New);
                continue;
            }
            (None, None) => all
                .insert(table(&vec![false; old.len()]))
                .get(path.as_path())
                .copied(),
        };
        match found {
            Some(i) if used[i] => was.push(Was::Again),
            Some(i) => {
                used[i] = true;
                at = i + 1;
                lost = 0;
                was.push(Was::At(i));
            }
            None => was.push(Was::New),
        }
    }
    // Those not found near are among the files nothing took, or new.
    if !unfound.is_empty() {
        let left = all.unwrap_or_else(|| table(&used));
        for n in unfound {
            if let Some(&i) = left.get(next[n].as_path())
                && !used[i]
            {
                used[i] = true;
                was[n] = Was::At(i);
            }
        }
    }
    // Or named twice: the first is the one, wherever it was found.
    let new: HashSet<&Path> = (was.iter().zip(next))
        .filter(|(w, _)| **w == Was::New)
        .map(|(_, p)| p.as_path())
        .collect();
    if !new.is_empty() {
        let mut first: HashMap<&Path, usize> = HashMap::with_capacity(new.len());
        for (n, path) in next.iter().enumerate() {
            if !new.contains(path.as_path()) || was[n] == Was::Again {
                continue;
            }
            if let Some(&f) = first.get(path.as_path()) {
                let again = std::mem::replace(&mut was[n], Was::Again);
                if was[f] == Was::New {
                    was[f] = again;
                }
            } else {
                first.insert(path, n);
            }
        }
    }
    was
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As a table of the whole old list says, each path once.
    fn plainly(next: &[PathBuf], old: &[PathBuf]) -> Vec<Was> {
        let at: HashMap<&PathBuf, usize> = old.iter().enumerate().map(|(i, p)| (p, i)).collect();
        let mut listed = HashSet::new();
        next.iter()
            .map(|p| match at.get(p) {
                _ if !listed.insert(p) => Was::Again,
                Some(&i) => Was::At(i),
                None => Was::New,
            })
            .collect()
    }

    fn paths(of: impl IntoIterator<Item = usize>) -> Vec<PathBuf> {
        of.into_iter()
            .map(|i| PathBuf::from(format!("/r/d{}/IMG_{i:04}.CR3", i / 60)))
            .collect()
    }

    #[test]
    fn side_by_side_is_as_by_a_table() {
        let old = paths(0..1000);
        let mut lists: Vec<(&str, Vec<PathBuf>)> = vec![
            ("the same", old.clone()),
            ("empty", Vec::new()),
            ("one gone", paths((0..1000).filter(|i| *i != 7))),
            ("a folder gone", paths((0..1000).filter(|i| i / 60 != 4))),
            ("some new", paths((0..1000).flat_map(|i| [i, 5000 + i]))),
            ("a folder new in front", paths((2000..2200).chain(0..1000))),
            ("the other way", paths((0..1000).rev())),
            ("all new", paths(3000..3500)),
            ("mixed", paths((0..1000).map(|i| i * 7 % 1300))),
            ("twice", paths((0..1000).chain(0..10).chain([4000, 4000]))),
            (
                "first where it is not looked for",
                paths([900, 4000].into_iter().chain(0..1000).chain([4000])),
            ),
        ];
        // Another spelling of one path is that path.
        let mut spelled = old.clone();
        spelled[500] = PathBuf::from("/r/d8//IMG_0500.CR3");
        lists.push(("spelled otherwise", spelled));
        for (what, next) in lists {
            assert_eq!(align(&next, &old), plainly(&next, &old), "{what}");
        }
        assert_eq!(align(&old, &[]), plainly(&old, &[]));
    }

    /// Any two lists, near and far apart, with paths twice in the new.
    #[test]
    fn any_two_lists_align_as_by_a_table() {
        // splitmix64, so a failure names its round.
        let mut seed = 7u64;
        let mut next = |n: usize| {
            seed = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = seed;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            ((z ^ (z >> 31)) % n as u64) as usize
        };
        for round in 0..20_000 {
            let n = 1 + next(400);
            let old: Vec<usize> = (0..n).filter(|_| next(10) > 0).collect();
            let mut new: Vec<usize> = old.clone();
            for _ in 0..next(6) {
                let at = next(new.len() + 1);
                match next(6) {
                    0 => new.truncate(at),
                    1 => new.rotate_left(at),
                    2 => {
                        let k = next(120);
                        new.splice(at..at, 1000..1000 + k);
                    }
                    3 => {
                        let to = (at + next(100)).min(new.len());
                        new.drain(at..to);
                    }
                    4 if !new.is_empty() => {
                        let again = new[next(new.len())];
                        new.insert(at, again);
                    }
                    _ if new.len() > 1 => {
                        let (a, b) = (next(new.len()), next(new.len()));
                        new.swap(a, b);
                    }
                    _ => {}
                }
            }
            let (new, old) = (paths(new), paths(old));
            assert_eq!(align(&new, &old), plainly(&new, &old), "round {round}");
        }
    }
}
