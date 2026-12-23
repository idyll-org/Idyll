//! Persistent (structurally shared) collections: a vector ([`PVec`]) and a
//! map keyed by small integers ([`PMap`]).
//!
//! A context is copied wherever a binder is opened, kept by every meta made
//! in it and by every snapshot the lowering takes, and a linked program's
//! context holds every top-level definition of Std, the dependencies and the
//! package. Held in a `Vec` or a `HashMap`, each copy costs the size of the
//! whole scope, and checking or lowering a program of `N` definitions costs
//! `N²`. These share all but the path they change: cloning is O(1), reading
//! and writing one element O(log₃₂ n).
//!
//! Both are 32-way tries with path copying ("bitmapped vector tries"): a
//! change copies the nodes from the root down to the element, sharing every
//! other node with the original. [`PVec`] holds its elements densely from
//! index 0; [`PMap`] indexes the same kind of trie by the key itself, which
//! suits keys handed out by a counter (the renamer's uniques), not arbitrary
//! large integers (each key costs a path as deep as `log₃₂` of the largest
//! one).

use std::fmt;
use std::rc::Rc;

const BITS: u32 = 5;
const WIDTH: usize = 1 << BITS;
const MASK: usize = WIDTH - 1;

/// A node of a [`PVec`]: a leaf holds up to [`WIDTH`] elements, a branch up
/// to [`WIDTH`] children, all full but the last (the vector is dense).
/// Elements are behind an `Rc` so that copying a leaf to change one element
/// costs reference counts, not clones of the others.
enum Node<T> {
    Branch(Vec<Rc<Node<T>>>),
    Leaf(Vec<Rc<T>>),
}

/// Room for one more, as a copy is usually made to push or set one.
fn copied<E: Clone>(v: &[E]) -> Vec<E> {
    let mut out = Vec::with_capacity((v.len() + 1).min(WIDTH));
    out.extend_from_slice(v);
    out
}

impl<T> Clone for Node<T> {
    fn clone(&self) -> Self {
        match self {
            Node::Branch(c) => Node::Branch(copied(c)),
            Node::Leaf(e) => Node::Leaf(copied(e)),
        }
    }
}

/// A persistent vector: [`Clone`] is O(1), and [`PVec::push_back`],
/// [`PVec::get`], setting an element and [`PVec::truncate`] are
/// O(log₃₂ n), sharing everything else with the copies it was cloned from
/// or to.
pub struct PVec<T> {
    len: usize,
    /// the bits of an index below the root's: the root holds
    /// `WIDTH << shift` elements when full, and is a leaf at 0
    shift: u32,
    root: Option<Rc<Node<T>>>,
}

impl<T> Clone for PVec<T> {
    fn clone(&self) -> Self {
        PVec { len: self.len, shift: self.shift, root: self.root.clone() }
    }
}

impl<T> Default for PVec<T> {
    fn default() -> Self {
        PVec::new()
    }
}

impl<T: fmt::Debug> fmt::Debug for PVec<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.iter()).finish()
    }
}

impl<T: PartialEq> PartialEq for PVec<T> {
    fn eq(&self, other: &Self) -> bool {
        self.len == other.len && self.iter().eq(other.iter())
    }
}

impl<T> PVec<T> {
    pub const fn new() -> Self {
        PVec { len: 0, shift: 0, root: None }
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// The leaf holding index `i` (which is in bounds), and the index of
    /// its first element.
    fn leaf(&self, i: usize) -> (&[Rc<T>], usize) {
        let mut node = self.root.as_deref().expect("in bounds");
        let mut shift = self.shift;
        loop {
            match node {
                Node::Branch(c) => {
                    node = &c[(i >> shift) & MASK];
                    shift -= BITS;
                }
                Node::Leaf(e) => return (e, i & !MASK),
            }
        }
    }

    pub fn get(&self, i: usize) -> Option<&T> {
        (i < self.len).then(|| {
            let (leaf, base) = self.leaf(i);
            &*leaf[i - base]
        })
    }

    pub fn last(&self) -> Option<&T> {
        self.get(self.len.checked_sub(1)?)
    }

    /// The same as [`PVec::last`].
    pub fn back(&self) -> Option<&T> {
        self.last()
    }

    pub fn push_back(&mut self, v: T) {
        self.push_rc(Rc::new(v));
    }

    fn push_rc(&mut self, v: Rc<T>) {
        fn path<T>(shift: u32, v: Rc<T>) -> Node<T> {
            if shift == 0 {
                Node::Leaf(vec![v])
            } else {
                Node::Branch(vec![Rc::new(path(shift - BITS, v))])
            }
        }
        fn push<T>(node: &mut Rc<Node<T>>, shift: u32, i: usize, v: Rc<T>) {
            match Rc::make_mut(node) {
                Node::Leaf(e) => e.push(v),
                Node::Branch(c) => {
                    let k = (i >> shift) & MASK;
                    if k == c.len() {
                        c.push(Rc::new(path(shift - BITS, v)));
                    } else {
                        push(&mut c[k], shift - BITS, i, v);
                    }
                }
            }
        }
        let i = self.len;
        match &mut self.root {
            None => self.root = Some(Rc::new(Node::Leaf(vec![v]))),
            Some(root) if i == WIDTH << self.shift => {
                // full: a level more, the old root its first child
                let old = root.clone();
                *root = Rc::new(Node::Branch(vec![old, Rc::new(path(self.shift, v))]));
                self.shift += BITS;
            }
            Some(root) => push(root, self.shift, i, v),
        }
        self.len += 1;
    }

    /// Keep the first `n` elements.
    pub fn truncate(&mut self, n: usize) {
        fn trim<T>(node: &mut Rc<Node<T>>, shift: u32, last: usize) {
            let k = (last >> shift) & MASK;
            let fits = match &**node {
                Node::Leaf(e) => e.len() == k + 1,
                Node::Branch(c) => c.len() == k + 1 && {
                    // whether the last child is already as short as wanted
                    let mut node = &*c[k];
                    let mut s = shift - BITS;
                    loop {
                        match node {
                            Node::Leaf(e) => break e.len() == (last & MASK) + 1,
                            Node::Branch(c) => {
                                let k = (last >> s) & MASK;
                                if c.len() != k + 1 {
                                    break false;
                                }
                                node = &c[k];
                                s -= BITS;
                            }
                        }
                    }
                },
            };
            if fits {
                return;
            }
            match Rc::make_mut(node) {
                Node::Leaf(e) => e.truncate(k + 1),
                Node::Branch(c) => {
                    c.truncate(k + 1);
                    trim(&mut c[k], shift - BITS, last);
                }
            }
        }
        if n >= self.len {
            return;
        }
        self.len = n;
        if n == 0 {
            self.root = None;
            self.shift = 0;
            return;
        }
        let Some(mut root) = self.root.take() else { unreachable!() };
        // fewer levels while the first child alone holds them all
        while self.shift > 0 && n <= WIDTH << (self.shift - BITS) {
            let Node::Branch(c) = &*root else { unreachable!() };
            root = c[0].clone();
            self.shift -= BITS;
        }
        trim(&mut root, self.shift, n - 1);
        self.root = Some(root);
    }

    pub fn pop_back(&mut self) {
        if self.len > 0 {
            self.truncate(self.len - 1);
        }
    }

    /// Keep only the elements `keep` holds of, in order.
    pub fn retain(&mut self, mut keep: impl FnMut(&T) -> bool) {
        let Some(first) = self.iter().position(|x| !keep(x)) else { return };
        let rest: Vec<Rc<T>> = (first + 1..self.len)
            .filter_map(|i| {
                let (leaf, base) = self.leaf(i);
                let x = &leaf[i - base];
                keep(x).then(|| x.clone())
            })
            .collect();
        self.truncate(first);
        for x in rest {
            self.push_rc(x);
        }
    }

    pub fn iter(&self) -> Iter<'_, T> {
        self.range(0..self.len)
    }

    /// The elements from `range.start` to before `range.end`, as
    /// `&v[range]` is of a slice.
    pub fn range(&self, range: std::ops::Range<usize>) -> Iter<'_, T> {
        assert!(range.start <= range.end && range.end <= self.len, "{range:?} is out of bounds of a vector of {}", self.len);
        Iter { vec: self, front: range.start, back: range.end, front_leaf: (&[], 0), back_leaf: (&[], 0) }
    }
}

impl<T: Ord> PVec<T> {
    /// As [`slice::binary_search`], the elements being sorted.
    pub fn binary_search(&self, x: &T) -> Result<usize, usize> {
        let (mut lo, mut hi) = (0, self.len);
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            match self[mid].cmp(x) {
                std::cmp::Ordering::Less => lo = mid + 1,
                std::cmp::Ordering::Greater => hi = mid,
                std::cmp::Ordering::Equal => return Ok(mid),
            }
        }
        Err(lo)
    }
}

impl<T: Clone> PVec<T> {
    /// The element at `i`, to change: the path to it is copied first if it
    /// is shared, and the element itself if it is.
    pub fn get_mut(&mut self, i: usize) -> Option<&mut T> {
        if i >= self.len {
            return None;
        }
        let mut node = self.root.as_mut().expect("in bounds");
        let mut shift = self.shift;
        loop {
            match Rc::make_mut(node) {
                Node::Branch(c) => {
                    node = &mut c[(i >> shift) & MASK];
                    shift -= BITS;
                }
                Node::Leaf(e) => return Some(Rc::make_mut(&mut e[i & MASK])),
            }
        }
    }

    pub fn back_mut(&mut self) -> Option<&mut T> {
        self.get_mut(self.len.checked_sub(1)?)
    }
}

impl<T> std::ops::Index<usize> for PVec<T> {
    type Output = T;
    fn index(&self, i: usize) -> &T {
        match self.get(i) {
            Some(x) => x,
            None => panic!("index {i} out of bounds of a vector of {}", self.len),
        }
    }
}

impl<T: Clone> std::ops::IndexMut<usize> for PVec<T> {
    fn index_mut(&mut self, i: usize) -> &mut T {
        let len = self.len;
        match self.get_mut(i) {
            Some(x) => x,
            None => panic!("index {i} out of bounds of a vector of {len}"),
        }
    }
}

impl<T> Extend<T> for PVec<T> {
    fn extend<I: IntoIterator<Item = T>>(&mut self, iter: I) {
        for x in iter {
            self.push_back(x);
        }
    }
}

impl<T> FromIterator<T> for PVec<T> {
    fn from_iter<I: IntoIterator<Item = T>>(iter: I) -> Self {
        let mut v = PVec::new();
        v.extend(iter);
        v
    }
}

impl<'a, T> IntoIterator for &'a PVec<T> {
    type Item = &'a T;
    type IntoIter = Iter<'a, T>;
    fn into_iter(self) -> Iter<'a, T> {
        self.iter()
    }
}

/// The elements of a [`PVec`] in order, from either end: each end reads a
/// leaf at a time.
pub struct Iter<'a, T> {
    vec: &'a PVec<T>,
    /// the next index from the front, and one past the next from the back
    front: usize,
    back: usize,
    /// the leaf last read from each end, and the index of its first element
    front_leaf: (&'a [Rc<T>], usize),
    back_leaf: (&'a [Rc<T>], usize),
}

impl<'a, T> Iter<'a, T> {
    fn at(vec: &'a PVec<T>, cached: &mut (&'a [Rc<T>], usize), i: usize) -> &'a T {
        if !(cached.1..cached.1 + cached.0.len()).contains(&i) {
            *cached = vec.leaf(i);
        }
        &cached.0[i - cached.1]
    }
}

impl<'a, T> Iterator for Iter<'a, T> {
    type Item = &'a T;
    fn next(&mut self) -> Option<&'a T> {
        if self.front >= self.back {
            return None;
        }
        let x = Self::at(self.vec, &mut self.front_leaf, self.front);
        self.front += 1;
        Some(x)
    }

    fn nth(&mut self, n: usize) -> Option<&'a T> {
        self.front = self.front.saturating_add(n).min(self.back);
        self.next()
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let n = self.back - self.front;
        (n, Some(n))
    }
}

impl<T> DoubleEndedIterator for Iter<'_, T> {
    fn next_back(&mut self) -> Option<Self::Item> {
        if self.front >= self.back {
            return None;
        }
        self.back -= 1;
        Some(Self::at(self.vec, &mut self.back_leaf, self.back))
    }

    fn nth_back(&mut self, n: usize) -> Option<Self::Item> {
        self.back = self.back.saturating_sub(n).max(self.front);
        self.next_back()
    }
}

impl<T> ExactSizeIterator for Iter<'_, T> {}

/// A node of a [`PMap`]: [`WIDTH`] places, each a child or a value or
/// nothing.
#[derive(Clone)]
enum MapNode<V> {
    Branch([Option<Rc<MapNode<V>>>; WIDTH]),
    Leaf([Option<V>; WIDTH]),
}

impl<V> MapNode<V> {
    fn branch() -> Self {
        MapNode::Branch(std::array::from_fn(|_| None))
    }
    fn leaf() -> Self {
        MapNode::Leaf(std::array::from_fn(|_| None))
    }
}

/// A persistent map from small integers (uniques handed out by a counter):
/// [`Clone`] is O(1), [`PMap::get`] and [`PMap::insert`] O(log₃₂ of the
/// largest key). It is not iterated: what it holds cannot depend on the
/// order of anything.
pub struct PMap<V> {
    /// the bits of a key below the root's: the root holds the keys below
    /// `WIDTH << shift`, and is a leaf at 0
    shift: u32,
    root: Option<Rc<MapNode<V>>>,
}

impl<V> Clone for PMap<V> {
    fn clone(&self) -> Self {
        PMap { shift: self.shift, root: self.root.clone() }
    }
}

impl<V> Default for PMap<V> {
    fn default() -> Self {
        PMap::new()
    }
}

impl<V> PMap<V> {
    pub const fn new() -> Self {
        PMap { shift: 0, root: None }
    }

    pub fn get(&self, k: &usize) -> Option<&V> {
        let k = *k;
        if self.shift < usize::BITS - BITS && k >= WIDTH << self.shift {
            return None;
        }
        let mut node = self.root.as_deref()?;
        let mut shift = self.shift;
        loop {
            match node {
                MapNode::Branch(c) => {
                    node = c[(k >> shift) & MASK].as_deref()?;
                    shift -= BITS;
                }
                MapNode::Leaf(e) => return e[k & MASK].as_ref(),
            }
        }
    }
}

impl<V: Clone> PMap<V> {
    pub fn insert(&mut self, k: usize, v: V) {
        // more levels until the root holds `k`
        while self.shift < usize::BITS - BITS && k >= WIDTH << self.shift {
            if let Some(old) = self.root.take() {
                let mut b = MapNode::branch();
                let MapNode::Branch(c) = &mut b else { unreachable!() };
                c[0] = Some(old);
                self.root = Some(Rc::new(b));
            }
            self.shift += BITS;
        }
        let mut shift = self.shift;
        let mut node = self.root.get_or_insert_with(|| Rc::new(if shift == 0 { MapNode::leaf() } else { MapNode::branch() }));
        loop {
            match Rc::make_mut(node) {
                MapNode::Branch(c) => {
                    let below = shift - BITS;
                    node = c[(k >> shift) & MASK].get_or_insert_with(|| Rc::new(if below == 0 { MapNode::leaf() } else { MapNode::branch() }));
                    shift = below;
                }
                MapNode::Leaf(e) => {
                    e[k & MASK] = Some(v);
                    return;
                }
            }
        }
    }
}

/// A value shared between copies until one of them changes it, when that
/// copy is given its own ([`Rc::make_mut`]): what [`Clone`] costs is a
/// reference count, however large the value. The checker is copied whole
/// to try a meaning of an overloaded name or an instance, and its tables of
/// the package's constructors and names, which a try seldom changes, were
/// copied with it: `N` tries in a package of `N` definitions cost `N²`.
pub struct Shared<T>(Rc<T>);

impl<T> Shared<T> {
    pub fn new(value: T) -> Self {
        Shared(Rc::new(value))
    }
}

impl<T: Clone> Shared<T> {
    /// The value, this copy's own: shared no longer.
    pub fn into_inner(self) -> T {
        Rc::unwrap_or_clone(self.0)
    }
}

impl<T> Clone for Shared<T> {
    fn clone(&self) -> Self {
        Shared(self.0.clone())
    }
}

impl<T: Default> Default for Shared<T> {
    fn default() -> Self {
        Shared::new(T::default())
    }
}

impl<T: fmt::Debug> fmt::Debug for Shared<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl<T> From<T> for Shared<T> {
    fn from(value: T) -> Self {
        Shared::new(value)
    }
}

impl<T> std::ops::Deref for Shared<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}

impl<T: Clone> std::ops::DerefMut for Shared<T> {
    fn deref_mut(&mut self) -> &mut T {
        Rc::make_mut(&mut self.0)
    }
}

impl<'a, T> IntoIterator for &'a Shared<T>
where
    &'a T: IntoIterator,
{
    type Item = <&'a T as IntoIterator>::Item;
    type IntoIter = <&'a T as IntoIterator>::IntoIter;
    fn into_iter(self) -> Self::IntoIter {
        (&*self.0).into_iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small deterministic generator, for the operations to try.
    fn next(seed: &mut u64) -> u64 {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 7;
        *seed ^= *seed << 17;
        *seed
    }

    #[test]
    fn vector_agrees_with_vec() {
        let mut seed = 0x9e3779b97f4a7c15;
        let mut snapshots: Vec<(PVec<usize>, Vec<usize>)> = vec![(PVec::new(), Vec::new())];
        for step in 0..20_000 {
            let (mut p, mut v) = snapshots[next(&mut seed) as usize % snapshots.len()].clone();
            match next(&mut seed) % 10 {
                0 => {
                    let n = next(&mut seed) as usize % (v.len() + 1);
                    p.truncate(n);
                    v.truncate(n);
                }
                1 => {
                    p.pop_back();
                    v.pop();
                }
                2 if !v.is_empty() => {
                    let i = next(&mut seed) as usize % v.len();
                    p[i] = step;
                    v[i] = step;
                }
                3 => {
                    p.retain(|x| x % 3 != 0);
                    v.retain(|x| x % 3 != 0);
                }
                _ => {
                    for _ in 0..next(&mut seed) % 100 {
                        p.push_back(step);
                        v.push(step);
                    }
                }
            }
            assert_eq!(p.len(), v.len());
            assert!(p.iter().eq(v.iter()));
            assert!(p.iter().rev().eq(v.iter().rev()));
            if !v.is_empty() {
                let i = next(&mut seed) as usize % v.len();
                assert_eq!(p.get(i), v.get(i));
                assert!(p.iter().skip(i).eq(v.iter().skip(i)));
                assert_eq!(p.last(), v.last());
            }
            assert_eq!(p.get(v.len()), None);
            snapshots.push((p, v));
            if snapshots.len() > 50 {
                snapshots.remove(next(&mut seed) as usize % snapshots.len());
            }
        }
        // the ones kept are unchanged by what was done to their copies
        for (p, v) in &snapshots {
            assert!(p.iter().eq(v.iter()));
        }
    }

    #[test]
    fn vector_shares_on_clone() {
        let mut a: PVec<usize> = (0..10_000).collect();
        let b = a.clone();
        a[5] = 7;
        a.truncate(100);
        a.push_back(1);
        assert_eq!(b[5], 5);
        assert_eq!(b.len(), 10_000);
        assert!(b.iter().copied().eq(0..10_000));
        assert_eq!(a.len(), 101);
        assert_eq!(a[100], 1);
        let sorted: PVec<usize> = (0..1000).map(|x| x * 2).collect();
        assert_eq!(sorted.binary_search(&40), Ok(20));
        assert_eq!(sorted.binary_search(&41), Err(21));
        assert_eq!(sorted.binary_search(&5000), Err(1000));
    }

    #[test]
    fn map_agrees_with_hashmap() {
        let mut seed = 0x2545f4914f6cdd1d;
        let mut snapshots: Vec<(PMap<u64>, std::collections::HashMap<usize, u64>)> = vec![(PMap::new(), Default::default())];
        for _ in 0..20_000 {
            let (mut p, mut m) = snapshots[next(&mut seed) as usize % snapshots.len()].clone();
            let k = match next(&mut seed) % 4 {
                0 => next(&mut seed) as usize,
                _ => next(&mut seed) as usize % 5000,
            };
            let v = next(&mut seed);
            p.insert(k, v);
            m.insert(k, v);
            for _ in 0..10 {
                let k = next(&mut seed) as usize % 5000;
                assert_eq!(p.get(&k), m.get(&k));
            }
            for k in m.keys() {
                assert_eq!(p.get(k), m.get(k));
            }
            snapshots.push((p, m));
            if snapshots.len() > 20 {
                snapshots.remove(next(&mut seed) as usize % snapshots.len());
            }
        }
        assert_eq!(PMap::<u8>::new().get(&usize::MAX), None);
    }

    #[test]
    fn a_range_is_what_a_slice_of_it_is() {
        let p: PVec<usize> = (0..1000).collect();
        let v: Vec<usize> = (0..1000).collect();
        for (a, b) in [(0, 0), (0, 1000), (5, 37), (31, 33), (64, 64), (999, 1000), (100, 900)] {
            assert_eq!(p.range(a..b).copied().collect::<Vec<_>>(), v[a..b], "{a}..{b}");
            assert_eq!(p.range(a..b).rev().copied().collect::<Vec<_>>(), v[a..b].iter().rev().copied().collect::<Vec<_>>());
            assert_eq!(p.range(a..b).len(), b - a);
        }
    }

    #[test]
    #[should_panic(expected = "out of bounds")]
    fn a_range_past_the_end_is_refused() {
        let p: PVec<usize> = (0..10).collect();
        let _ = p.range(5..11);
    }

    #[test]
    fn a_shared_value_is_copied_only_when_a_copy_changes_it() {
        let mut a: Shared<Vec<usize>> = vec![1, 2, 3].into();
        let b = a.clone();
        // a copy reads what the original holds, without a copy of its own
        assert!(Rc::ptr_eq(&a.0, &b.0));
        assert_eq!(b.iter().sum::<usize>(), 6);
        // and changing one leaves the other as it was
        a.push(4);
        assert!(!Rc::ptr_eq(&a.0, &b.0));
        assert_eq!(*a, vec![1, 2, 3, 4]);
        assert_eq!(*b, vec![1, 2, 3]);
        assert_eq!((&b).into_iter().count(), 3);
        assert_eq!(b.into_inner(), vec![1, 2, 3]);
    }
}
