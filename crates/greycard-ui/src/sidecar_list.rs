//! Every file's sidecar, in the list's order (`State::sidecars`).
//!
//! A sidecar is some kilobytes, so each is boxed: a list of three
//! hundred thousand renumbered by a merge moves pointers and not a
//! gigabyte, which held the window for most of a second.

use std::ops::{Index, IndexMut};

use greycard_edit::Sidecar;

#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Sidecars(Vec<Box<Sidecar>>);

impl Sidecars {
    pub(crate) fn len(&self) -> usize {
        self.0.len()
    }

    pub(crate) fn get(&self, file: usize) -> Option<&Sidecar> {
        self.0.get(file).map(|s| &**s)
    }

    pub(crate) fn get_mut(&mut self, file: usize) -> Option<&mut Sidecar> {
        self.0.get_mut(file).map(|s| &mut **s)
    }

    pub(crate) fn iter(&self) -> impl ExactSizeIterator<Item = &Sidecar> {
        self.0.iter().map(|s| &**s)
    }

    /// As the functions over a list of them take it.
    pub(crate) fn as_mut_slice(&mut self) -> &mut [Box<Sidecar>] {
        &mut self.0
    }

    /// Put in the order of a new list ([`rearrange`]).
    pub(crate) fn rearrange(
        &mut self,
        from: &[Option<usize>],
        mut new: impl FnMut(usize) -> Sidecar,
    ) {
        rearrange(&mut self.0, from, |at| Box::new(new(at)));
    }
}

#[cfg(test)]
impl<'a> IntoIterator for &'a mut Sidecars {
    type Item = &'a mut Box<Sidecar>;
    type IntoIter = std::slice::IterMut<'a, Box<Sidecar>>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.iter_mut()
    }
}

#[cfg(test)]
impl Sidecars {
    pub(crate) fn iter_mut(&mut self) -> impl Iterator<Item = &mut Sidecar> {
        self.0.iter_mut().map(|s| &mut **s)
    }

    pub(crate) fn clear(&mut self) {
        self.0.clear();
    }

    pub(crate) fn swap(&mut self, a: usize, b: usize) {
        self.0.swap(a, b);
    }
}

impl Index<usize> for Sidecars {
    type Output = Sidecar;

    fn index(&self, file: usize) -> &Sidecar {
        &self.0[file]
    }
}

impl IndexMut<usize> for Sidecars {
    fn index_mut(&mut self, file: usize) -> &mut Sidecar {
        &mut self.0[file]
    }
}

impl<'a> IntoIterator for &'a Sidecars {
    type Item = &'a Box<Sidecar>;
    type IntoIter = std::slice::Iter<'a, Box<Sidecar>>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}

impl FromIterator<Sidecar> for Sidecars {
    fn from_iter<I: IntoIterator<Item = Sidecar>>(sidecars: I) -> Self {
        Sidecars(sidecars.into_iter().map(Box::new).collect())
    }
}

impl From<Vec<Sidecar>> for Sidecars {
    fn from(sidecars: Vec<Sidecar>) -> Self {
        sidecars.into_iter().collect()
    }
}

/// `list` put in the order of a new one: what was at `from[at]` goes to
/// `at`, and `new` makes what is at `at` where `from` has none. No place
/// is named twice in `from`. Those that stay in their order, as they do
/// but for a sort, are moved where they are, with no second list made.
pub(crate) fn rearrange<T: Default>(
    list: &mut Vec<T>,
    from: &[Option<usize>],
    mut new: impl FnMut(usize) -> T,
) {
    if !from.iter().flatten().is_sorted_by(|a, b| a < b) {
        let mut old = std::mem::take(list);
        *list = (from.iter().enumerate())
            .map(|(at, f)| match f {
                Some(i) => std::mem::take(&mut old[*i]),
                None => new(at),
            })
            .collect();
        return;
    }
    let mut kept = 0;
    for &i in from.iter().flatten() {
        if i != kept {
            list.swap(i, kept);
        }
        kept += 1;
    }
    list.truncate(kept);
    list.resize_with(from.len(), T::default);
    // From the end, each to its place, the blanks coming down.
    for (at, f) in from.iter().enumerate().rev() {
        if kept == at + 1 {
            // As many as there are places left: in place already.
            break;
        }
        match f {
            Some(_) => {
                kept -= 1;
                list.swap(kept, at);
            }
            None => list[at] = new(at),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each where a list made over puts it: gone, new, both, sorted
    /// otherwise, emptied, and filled.
    #[test]
    fn a_list_rearranged_is_as_one_made_over() {
        let old = [10, 11, 12, 13, 14];
        let ways: [&[Option<usize>]; 9] = [
            &[Some(0), Some(1), Some(2), Some(3), Some(4)],
            &[Some(1), Some(3)],
            &[
                None,
                Some(0),
                Some(1),
                None,
                Some(2),
                Some(3),
                Some(4),
                None,
            ],
            &[Some(0), None, Some(4)],
            &[None, Some(2), None, Some(3)],
            &[Some(4), None, Some(0), Some(2)],
            &[],
            &[None, None],
            &[None, None, None, None, None, None, Some(4)],
        ];
        for from in ways {
            let over: Vec<i32> = (from.iter().enumerate())
                .map(|(at, f)| f.map_or(-1 - at as i32, |i| old[i]))
                .collect();
            let mut list = old.to_vec();
            rearrange(&mut list, from, |at| -1 - at as i32);
            assert_eq!(list, over, "{from:?}");
        }
    }

    /// Any order, in place or not, with any of it gone or new.
    #[test]
    fn any_rearranging_is_as_one_made_over() {
        // splitmix64, so a failure names its round.
        let mut seed = 7u64;
        let mut next = |n: usize| {
            seed = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = seed;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            ((z ^ (z >> 31)) % n as u64) as usize
        };
        for round in 0..50_000 {
            let n = next(30);
            let old: Vec<String> = (0..n).map(|i| format!("old {i}")).collect();
            let mut stay: Vec<usize> = (0..n).filter(|_| next(4) > 0).collect();
            if next(3) == 0 && stay.len() > 1 {
                let (a, b) = (next(stay.len()), next(stay.len()));
                stay.swap(a, b);
            }
            let mut from: Vec<Option<usize>> = stay.into_iter().map(Some).collect();
            for _ in 0..next(12) {
                let at = next(from.len() + 1);
                from.insert(at, None);
            }
            let over: Vec<String> = (from.iter().enumerate())
                .map(|(at, f)| f.map_or(format!("new {at}"), |i| old[i].clone()))
                .collect();
            let mut list = old;
            let mut made = 0;
            rearrange(&mut list, &from, |at| {
                made += 1;
                format!("new {at}")
            });
            assert_eq!(list, over, "round {round}: {from:?}");
            assert_eq!(made, from.iter().filter(|f| f.is_none()).count());
        }
    }
}
