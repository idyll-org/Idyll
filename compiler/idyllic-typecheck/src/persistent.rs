//! Collections that are cheap to copy: a copy shares what it holds with the
//! one it was made from, and a change to either copies only the little of it
//! that changes.
//!
//! A context is copied wherever a scope is entered, and one copy of it is
//! kept for every top-level definition while a program is lowered. With a
//! `Vec` or a `HashMap` each of those copied every variable in scope, the
//! whole of Std's and the program's top level among them, and a program of
//! thousands of definitions took time and memory that grew with their
//! square: gigabytes, for a big one.
//!
//! [`PVec`] is a vector, the persistent vector of Clojure: its elements in
//! leaves of [`WIDTH`] under a tree of nodes of as many, with the last few
//! apart, in a tail of their own, where a push goes. Getting, pushing and
//! changing one take time in the tree's height, which is at most four for a
//! million elements. [`PMap`] is a map from uniques to values, the same kind
//! of tree, each level of it taking a few bits of the key, mixed first so
//! that keys made in a row spread.

use std::rc::Rc;

/// How many bits of an index each level of a tree takes.
const BITS: u32 = 5;
/// How many elements a leaf holds, and how many children a node has.
const WIDTH: usize = 1 << BITS;
const MASK: usize = WIDTH - 1;

/// A vector that is cheap to copy: see the module's docs.
pub struct PVec<T> {
    len: usize,
    /// how far the index is shifted at the root: what each of its children
    /// holds is `1 << shift` elements (0 when the root is a leaf)
    shift: u32,
    /// the first `len - tail.len()` elements, in full leaves
    root: Option<Rc<Node<T>>>,
    /// the rest: fewer than [`WIDTH`] of them
    tail: Rc<Vec<T>>,
}

enum Node<T> {
    Branch(Vec<Rc<Node<T>>>),
    Leaf(Vec<T>),
}

impl<T: Clone> Clone for Node<T> {
    fn clone(&self) -> Self {
        match self {
            Node::Branch(children) => Node::Branch(children.clone()),
            Node::Leaf(elems) => Node::Leaf(elems.clone()),
        }
    }
}

impl<T> Clone for PVec<T> {
    fn clone(&self) -> Self {
        PVec { len: self.len, shift: self.shift, root: self.root.clone(), tail: self.tail.clone() }
    }
}

impl<T> Default for PVec<T> {
    fn default() -> Self {
        PVec { len: 0, shift: 0, root: None, tail: Rc::new(Vec::new()) }
    }
}

impl<T: std::fmt::Debug> std::fmt::Debug for PVec<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries(self.iter()).finish()
    }
}

impl<T: PartialEq> PartialEq for PVec<T> {
    fn eq(&self, other: &Self) -> bool {
        self.len == other.len && self.iter().zip(other.iter()).all(|(a, b)| a == b)
    }
}

impl<T> PVec<T> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// How many elements are in the tree, rather than the tail.
    fn in_tree(&self) -> usize {
        self.len - self.tail.len()
    }

    pub fn get(&self, i: usize) -> Option<&T> {
        if i >= self.len {
            return None;
        }
        let tree = self.in_tree();
        if i >= tree {
            return self.tail.get(i - tree);
        }
        let mut node = self.root.as_deref()?;
        let mut shift = self.shift;
        loop {
            match node {
                Node::Leaf(elems) => return elems.get(i & MASK),
                Node::Branch(children) => {
                    node = &children[(i >> shift) & MASK];
                    shift -= BITS;
                }
            }
        }
    }

    pub fn last(&self) -> Option<&T> {
        self.len.checked_sub(1).and_then(|i| self.get(i))
    }

    /// The elements, first to last.
    pub fn iter(&self) -> Iter<'_, T> {
        Iter { vec: self, front: 0, back: self.len }
    }

    /// The elements from `from` on.
    pub fn iter_from(&self, from: usize) -> Iter<'_, T> {
        Iter { vec: self, front: from.min(self.len), back: self.len }
    }
}

impl<T: Clone> PVec<T> {
    pub fn push(&mut self, x: T) {
        Rc::make_mut(&mut self.tail).push(x);
        self.len += 1;
        if self.tail.len() == WIDTH {
            let full = std::mem::replace(&mut self.tail, Rc::new(Vec::new()));
            let leaf = Rc::try_unwrap(full).unwrap_or_else(|rc| (*rc).clone());
            self.push_leaf(leaf);
        }
    }

    /// Put a full leaf at the end of the tree.
    fn push_leaf(&mut self, leaf: Vec<T>) {
        let at = self.len - WIDTH;
        match &mut self.root {
            None => {
                self.root = Some(Rc::new(Node::Leaf(leaf)));
                self.shift = 0;
            }
            // full: a level more, the old tree its first child
            Some(root) if at == 1 << (self.shift + BITS) => {
                let old = root.clone();
                let path = Self::path(leaf, self.shift);
                *root = Rc::new(Node::Branch(vec![old, path]));
                self.shift += BITS;
            }
            Some(root) => Self::push_into(root, self.shift, at, leaf),
        }
    }

    /// A leaf under as many nodes as there are levels below `shift`.
    fn path(leaf: Vec<T>, shift: u32) -> Rc<Node<T>> {
        let mut node = Rc::new(Node::Leaf(leaf));
        let mut s = 0;
        while s < shift {
            node = Rc::new(Node::Branch(vec![node]));
            s += BITS;
        }
        node
    }

    fn push_into(node: &mut Rc<Node<T>>, shift: u32, at: usize, leaf: Vec<T>) {
        let Node::Branch(children) = Rc::make_mut(node) else { unreachable!("a full leaf has no room") };
        let i = (at >> shift) & MASK;
        if i < children.len() {
            Self::push_into(&mut children[i], shift - BITS, at, leaf);
        } else {
            children.push(Self::path(leaf, shift - BITS));
        }
    }

    /// The element at `i`, to change: what it is in, and only that, is
    /// copied first if anything else shares it.
    pub fn get_mut(&mut self, i: usize) -> Option<&mut T> {
        if i >= self.len {
            return None;
        }
        let tree = self.in_tree();
        if i >= tree {
            return Rc::make_mut(&mut self.tail).get_mut(i - tree);
        }
        let mut node = Rc::make_mut(self.root.as_mut()?);
        let mut shift = self.shift;
        loop {
            match node {
                Node::Leaf(elems) => return elems.get_mut(i & MASK),
                Node::Branch(children) => {
                    node = Rc::make_mut(&mut children[(i >> shift) & MASK]);
                    shift -= BITS;
                }
            }
        }
    }

    pub fn last_mut(&mut self) -> Option<&mut T> {
        let i = self.len.checked_sub(1)?;
        self.get_mut(i)
    }

    /// Only the first `len` elements.
    pub fn truncate(&mut self, len: usize) {
        if len >= self.len {
            return;
        }
        let tree = self.in_tree();
        if len >= tree {
            let keep = len - tree;
            match Rc::get_mut(&mut self.tail) {
                Some(tail) => tail.truncate(keep),
                None => self.tail = Rc::new(self.tail[..keep].to_vec()),
            }
            self.len = len;
            return;
        }
        // the tail is now what the leaf `len` is in holds before it, and the
        // tree is cut to the leaves before that
        let kept = len & !MASK;
        let tail: Vec<T> = (kept..len).map(|i| self.get(i).expect("in the vector").clone()).collect();
        self.tail = Rc::new(tail);
        self.len = len;
        if kept == 0 {
            self.root = None;
            self.shift = 0;
            return;
        }
        let root = self.root.take().expect("a tree");
        let mut root = Self::cut(&root, self.shift, kept);
        // (a root with one child is a level too many)
        while self.shift > 0 {
            let Node::Branch(children) = &*root else { break };
            if children.len() > 1 {
                break;
            }
            root = children[0].clone();
            self.shift -= BITS;
        }
        self.root = Some(root);
    }

    /// `node` with only its first `keep` elements, a multiple of [`WIDTH`]
    /// and more than none.
    fn cut(node: &Rc<Node<T>>, shift: u32, keep: usize) -> Rc<Node<T>> {
        match &**node {
            Node::Leaf(_) => node.clone(),
            Node::Branch(children) => {
                let each = 1 << shift;
                let n = keep.div_ceil(each);
                let mut kept: Vec<Rc<Node<T>>> = children[..n - 1].to_vec();
                kept.push(Self::cut(&children[n - 1], shift - BITS, keep - (n - 1) * each));
                Rc::new(Node::Branch(kept))
            }
        }
    }
}

impl<T> std::ops::Index<usize> for PVec<T> {
    type Output = T;
    fn index(&self, i: usize) -> &T {
        match self.get(i) {
            Some(x) => x,
            None => panic!("index {i} out of a vector of {}", self.len),
        }
    }
}

impl<T: Clone> std::ops::IndexMut<usize> for PVec<T> {
    fn index_mut(&mut self, i: usize) -> &mut T {
        let len = self.len;
        match self.get_mut(i) {
            Some(x) => x,
            None => panic!("index {i} out of a vector of {len}"),
        }
    }
}

impl<T: Clone> Extend<T> for PVec<T> {
    fn extend<I: IntoIterator<Item = T>>(&mut self, xs: I) {
        for x in xs {
            self.push(x);
        }
    }
}

impl<T: Clone> FromIterator<T> for PVec<T> {
    fn from_iter<I: IntoIterator<Item = T>>(xs: I) -> Self {
        let mut v = PVec::new();
        v.extend(xs);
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

/// The elements of a [`PVec`], by reference.
pub struct Iter<'a, T> {
    vec: &'a PVec<T>,
    front: usize,
    back: usize,
}

impl<'a, T> Iterator for Iter<'a, T> {
    type Item = &'a T;
    fn next(&mut self) -> Option<&'a T> {
        if self.front == self.back {
            return None;
        }
        self.front += 1;
        self.vec.get(self.front - 1)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.back - self.front, Some(self.back - self.front))
    }
}

impl<T> DoubleEndedIterator for Iter<'_, T> {
    fn next_back(&mut self) -> Option<Self::Item> {
        if self.front == self.back {
            return None;
        }
        self.back -= 1;
        self.vec.get(self.back)
    }
}

impl<T> ExactSizeIterator for Iter<'_, T> {}

/// A map from uniques to values that is cheap to copy: see the module's
/// docs.
pub struct PMap<V> {
    root: Option<Rc<MapNode<V>>>,
}

/// What a node holds: one entry for each bit set in `bitmap`, in order,
/// each a key's value or a node for the keys that agree that far.
struct MapNode<V> {
    bitmap: u32,
    entries: Vec<MapEntry<V>>,
}

enum MapEntry<V> {
    Leaf(usize, V),
    Node(Rc<MapNode<V>>),
}

impl<V: Clone> Clone for MapEntry<V> {
    fn clone(&self) -> Self {
        match self {
            MapEntry::Leaf(k, v) => MapEntry::Leaf(*k, v.clone()),
            MapEntry::Node(n) => MapEntry::Node(n.clone()),
        }
    }
}

impl<V: Clone> Clone for MapNode<V> {
    fn clone(&self) -> Self {
        MapNode { bitmap: self.bitmap, entries: self.entries.clone() }
    }
}

impl<V> Clone for PMap<V> {
    fn clone(&self) -> Self {
        PMap { root: self.root.clone() }
    }
}

impl<V> Default for PMap<V> {
    fn default() -> Self {
        PMap { root: None }
    }
}

/// A key's bits, mixed (splitmix64's finish, which takes no two keys to the
/// same bits), so that uniques made in a row go to different places.
fn mix(k: usize) -> u64 {
    let mut x = k as u64;
    x ^= x >> 30;
    x = x.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

/// Which entry of a node at `shift` a key with bits `h` would be.
fn bit(h: u64, shift: u32) -> u32 {
    1 << ((h >> shift) as u32 & MASK as u32)
}

impl<V> PMap<V> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, k: &usize) -> Option<&V> {
        let h = mix(*k);
        let mut node = self.root.as_deref()?;
        let mut shift = 0;
        loop {
            let b = bit(h, shift);
            if node.bitmap & b == 0 {
                return None;
            }
            match &node.entries[(node.bitmap & (b - 1)).count_ones() as usize] {
                MapEntry::Leaf(k2, v) => return (k2 == k).then_some(v),
                MapEntry::Node(n) => {
                    node = n;
                    shift += BITS;
                }
            }
        }
    }

    pub fn contains_key(&self, k: &usize) -> bool {
        self.get(k).is_some()
    }
}

impl<V: Clone> PMap<V> {
    pub fn insert(&mut self, k: usize, v: V) {
        let root = self.root.get_or_insert_with(|| Rc::new(MapNode { bitmap: 0, entries: Vec::new() }));
        Self::insert_at(Rc::make_mut(root), 0, k, mix(k), v);
    }

    fn insert_at(node: &mut MapNode<V>, shift: u32, k: usize, h: u64, v: V) {
        let b = bit(h, shift);
        let i = (node.bitmap & (b - 1)).count_ones() as usize;
        if node.bitmap & b == 0 {
            node.bitmap |= b;
            node.entries.insert(i, MapEntry::Leaf(k, v));
            return;
        }
        match &mut node.entries[i] {
            MapEntry::Leaf(k2, v2) if *k2 == k => *v2 = v,
            MapEntry::Leaf(..) => {
                // two keys that agree this far: a node for both, a level down
                let empty = MapEntry::Node(Rc::new(MapNode { bitmap: 0, entries: Vec::new() }));
                let MapEntry::Leaf(k2, v2) = std::mem::replace(&mut node.entries[i], empty) else { unreachable!() };
                let mut below = MapNode { bitmap: 0, entries: Vec::new() };
                Self::insert_at(&mut below, shift + BITS, k2, mix(k2), v2);
                Self::insert_at(&mut below, shift + BITS, k, h, v);
                node.entries[i] = MapEntry::Node(Rc::new(below));
            }
            MapEntry::Node(n) => Self::insert_at(Rc::make_mut(n), shift + BITS, k, h, v),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_vector_is_what_a_vec_would_be() {
        let mut v = PVec::new();
        let mut w = Vec::new();
        let mut copies = Vec::new();
        for i in 0..40_000usize {
            v.push(i);
            w.push(i);
            if i % 997 == 0 {
                copies.push((v.clone(), w.clone()));
            }
        }
        assert_eq!(v.len(), w.len());
        assert!(v.iter().eq(w.iter()));
        assert!(v.iter().rev().eq(w.iter().rev()));
        // what was copied before is as it was
        for (v, w) in &copies {
            assert!(v.iter().eq(w.iter()));
        }
        // a change to one copy is not seen by another
        let mut u = v.clone();
        u[5] = 7;
        u[39_990] = 8;
        *u.last_mut().unwrap() = 9;
        assert_eq!((v[5], v[39_990], v[39_999]), (5, 39_990, 39_999));
        assert_eq!((u[5], u[39_990], u[39_999]), (7, 8, 9));
    }

    #[test]
    fn a_vector_cut_short_grows_again() {
        for len in [0, 1, 31, 32, 33, 64, 1023, 1024, 1025, 1056, 5000] {
            let mut v: PVec<usize> = (0..5000).collect();
            let whole = v.clone();
            v.truncate(len);
            assert!(v.iter().copied().eq(0..len), "cut to {len}");
            assert_eq!(v.get(len), None);
            v.extend(len..6000);
            assert!(v.iter().copied().eq(0..6000), "cut to {len}, then grown");
            assert!(whole.iter().copied().eq(0..5000));
        }
    }

    #[test]
    fn a_map_is_what_a_hash_map_would_be() {
        let mut m = PMap::new();
        let mut h = std::collections::HashMap::new();
        for k in (0..20_000usize).map(|i| i * 7 % 13_001) {
            m.insert(k, k * 2);
            h.insert(k, k * 2);
        }
        let before = m.clone();
        m.insert(3, 0);
        for k in 0..30_000 {
            assert_eq!(before.get(&k), h.get(&k));
        }
        assert_eq!(m.get(&3), Some(&0));
        assert!(!m.contains_key(&20_000));
    }
}
