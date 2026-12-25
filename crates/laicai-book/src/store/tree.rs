//! Sorted pages with an index above them, written once from left to right.
//!
//! A tree is built from rows that arrive in key order. Rows fill pages; the
//! first key, place and digest of every page fill the pages of the level
//! above; and so on up to one page, whose digest is the [`Root`]. Each page
//! is written as soon as it is full, so building a tree of any size holds
//! one page a level in memory.
//!
//! A page of rows is packed by field, so how many it holds depends on how
//! alike they are, and nobody above this module can tell. It is never
//! unpacked: whoever wants a row has that row read out of it.
//!
//! A page carries no checksum of its own. Whoever points at a page knows its
//! digest, so what is read is either exactly the page that was meant or an
//! error: a flipped bit, a page written in another's place and an older file
//! of the same name are all the same mistake. A root vouches for everything
//! under it (Merkle, 1987; ZFS does this for a file system).

use std::sync::Arc;

use laicai_core::{Digest, Domain};

use super::StoreError;
use crate::packed::{Group, Layout, View};

/// Bytes in a page.
pub(crate) const PAGE: usize = 4096;
/// Kind, a zero, rows.
const HEADER: usize = 4;
const ROWS: u8 = 1;
const INDEX: u8 = 2;
const FILTER: u8 = 3;
/// What an index row holds beside the key: a place and a digest.
const POINTER: usize = 8 + 32;

/// A page as read, shared with whoever else is reading it.
pub(crate) type Page = Arc<[u8]>;

/// The top of a tree, and everything needed to trust the rest of it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Root {
    /// Where its page is, counted in pages from the start of the file.
    pub(crate) page: u64,
    /// That page's digest.
    pub(crate) digest: Digest,
    /// Levels of index above the rows.
    pub(crate) height: u8,
    /// Rows, which is zero for a tree without any page.
    pub(crate) rows: u64,
}

/// Pages on their way to a file.
#[derive(Debug, Default)]
pub(crate) struct Output {
    /// Pages finished and not yet taken.
    pub(crate) bytes: Vec<u8>,
    /// Pages finished in all.
    pub(crate) pages: u64,
}

impl Output {
    fn add(&mut self, page: &[u8]) -> (u64, Digest) {
        self.bytes.extend_from_slice(page);
        self.pages += 1;
        (self.pages - 1, digest(page))
    }
}

fn digest(page: &[u8]) -> Digest {
    Domain::Page.hash(page)
}

/// A page of rows being filled.
#[derive(Debug)]
struct Leaf {
    rows: Group,
    /// Used again for every page.
    page: Vec<u8>,
}

impl Leaf {
    /// Hands the page over and starts another.
    fn seal(&mut self, layout: &Layout, out: &mut Output) -> (Vec<u8>, u64, Digest) {
        let mut first = Vec::with_capacity(layout.key_len());
        layout.write_key(self.rows.rows(), &mut first);
        self.page.clear();
        self.page.extend_from_slice(&header(ROWS, self.rows.len()));
        self.rows.write(&mut self.page);
        self.page.resize(PAGE, 0);
        self.rows.clear();
        let (page, digest) = out.add(&self.page);
        (first, page, digest)
    }
}

fn header(kind: u8, rows: usize) -> [u8; HEADER] {
    let rows = u16::try_from(rows).expect("a page holds fewer");
    let [low, high] = rows.to_le_bytes();
    [kind, 0, low, high]
}

/// A page of index being filled.
#[derive(Debug)]
struct Filling {
    bytes: Vec<u8>,
    rows: usize,
}

impl Filling {
    fn new() -> Filling {
        let mut bytes = Vec::with_capacity(PAGE);
        bytes.extend_from_slice(&[0; HEADER]);
        Filling { bytes, rows: 0 }
    }

    /// Adds a pointer if there is room for it.
    fn add(&mut self, key: &[u8], page: u64, digest: &Digest) -> bool {
        if self.bytes.len() + key.len() + POINTER > PAGE {
            return false;
        }
        self.bytes.extend_from_slice(key);
        self.bytes.extend_from_slice(&page.to_le_bytes());
        self.bytes.extend_from_slice(&digest.0);
        self.rows += 1;
        true
    }

    /// Hands the page over and starts another.
    fn seal(&mut self, key: usize, out: &mut Output) -> (Vec<u8>, u64, Digest) {
        self.bytes[..HEADER].copy_from_slice(&header(INDEX, self.rows));
        let first = self.bytes[HEADER..HEADER + key].to_vec();
        self.bytes.resize(PAGE, 0);
        let (page, digest) = out.add(&self.bytes);
        self.bytes.truncate(HEADER);
        self.rows = 0;
        (first, page, digest)
    }
}

/// The levels of index above some pages.
#[derive(Debug)]
struct Index {
    key: usize,
    /// The page being filled at each level, lowest first.
    levels: Vec<Filling>,
}

impl Index {
    fn new(key: usize) -> Index {
        Index {
            key,
            levels: Vec::new(),
        }
    }

    /// Points at a page of the level below `level`.
    fn push(&mut self, level: usize, below: (Vec<u8>, u64, Digest), out: &mut Output) {
        if self.levels.len() == level {
            self.levels.push(Filling::new());
        }
        let (first, page, digest) = below;
        if !self.levels[level].add(&first, page, &digest) {
            let full = self.levels[level].seal(self.key, out);
            self.push(level + 1, full, out);
            let added = self.levels[level].add(&first, page, &digest);
            assert!(added, "a page holds more than one row");
        }
    }

    /// Writes what is left, given the last page below, and returns the root
    /// over `rows` rows.
    fn finish(mut self, last: (Vec<u8>, u64, Digest), rows: u64, out: &mut Output) -> Root {
        let (mut top, mut height) = (last, 0);
        while height < self.levels.len() {
            self.push(height, top, out);
            top = self.levels[height].seal(self.key, out);
            height += 1;
        }
        let (_, page, digest) = top;
        Root {
            page,
            digest,
            height: u8::try_from(height).expect("a tree is a few levels high"),
            rows,
        }
    }
}

/// Builds a tree.
#[derive(Debug)]
pub(crate) struct Builder {
    layout: &'static Layout,
    leaf: Leaf,
    index: Index,
    rows: u64,
}

impl Builder {
    /// A tree without rows.
    pub(crate) fn new(layout: &'static Layout) -> Builder {
        Builder {
            layout,
            leaf: Leaf {
                rows: Group::new(layout),
                page: Vec::new(),
            },
            index: Index::new(layout.key_len()),
            rows: 0,
        }
    }

    /// Adds a row. Its key must be greater than the last one's.
    pub(crate) fn push(&mut self, row: &[u128], out: &mut Output) {
        debug_assert!(
            {
                let last = self.leaf.rows.rows().rchunks_exact(row.len()).next();
                last.is_none_or(|last| last[..self.layout.keys] < row[..self.layout.keys])
            },
            "rows arrive in order"
        );
        if !self.leaf.rows.add(row, PAGE - HEADER) {
            let full = self.leaf.seal(self.layout, out);
            self.index.push(0, full, out);
            let added = self.leaf.rows.add(row, PAGE - HEADER);
            assert!(added, "a page holds more than one row");
        }
        self.rows += 1;
    }

    /// Writes what is left and returns the root.
    pub(crate) fn finish(mut self, out: &mut Output) -> Root {
        if self.rows == 0 {
            return Root::default();
        }
        let last = self.leaf.seal(self.layout, out);
        self.index.finish(last, self.rows, out)
    }
}

/// Keys to a page of filter, at ten bits each.
const PER_FILTER: usize = (PAGE - HEADER) * 8 / 10;
/// Bits looked at for a key.
const PROBES: u64 = 7;

/// Builds a filter: for each stretch of a tree's keys, one page of bits that
/// says of most absent keys that they are absent (Bloom, 1970). The pages
/// are indexed by first key like any others, so that a filter need not be in
/// memory to be used.
#[derive(Debug)]
pub(crate) struct FilterBuilder {
    index: Index,
    page: Vec<u8>,
    first: Vec<u8>,
    /// Keys in the page being filled, and in all.
    keys: usize,
    all: u64,
}

impl FilterBuilder {
    /// A filter over keys of `key` bytes.
    pub(crate) fn new(key: usize) -> FilterBuilder {
        FilterBuilder {
            index: Index::new(key),
            page: Vec::new(),
            first: Vec::new(),
            keys: 0,
            all: 0,
        }
    }

    /// Adds a key, greater than the last.
    pub(crate) fn push(&mut self, key: &[u8], out: &mut Output) {
        if self.keys == PER_FILTER {
            let full = self.seal(out);
            self.index.push(0, full, out);
        }
        if self.keys == 0 {
            self.page.clear();
            self.page.extend_from_slice(&header(FILTER, 0));
            self.page.resize(PAGE, 0);
            self.first = key.to_vec();
        }
        self.keys += 1;
        self.all += 1;
        for bit in bits(key) {
            self.page[HEADER + bit / 8] |= 1 << (bit % 8);
        }
    }

    fn seal(&mut self, out: &mut Output) -> (Vec<u8>, u64, Digest) {
        let (page, digest) = out.add(&self.page);
        self.keys = 0;
        (std::mem::take(&mut self.first), page, digest)
    }

    /// Writes what is left and returns the root.
    pub(crate) fn finish(mut self, out: &mut Output) -> Root {
        if self.keys == 0 {
            return Root::default();
        }
        let last = self.seal(out);
        self.index.finish(last, self.all, out)
    }
}

/// The bits a key sets. Keys are chosen by callers, who can at worst choose
/// ones that cost a read.
fn bits(key: &[u8]) -> impl Iterator<Item = usize> {
    let (mut a, mut b) = (0x9e37_79b9_7f4a_7c15_u64, 0xc2b2_ae3d_27d4_eb4f_u64);
    for part in key.chunks(8) {
        let mut word = [0; 8];
        word[..part.len()].copy_from_slice(part);
        let word = u64::from_le_bytes(word);
        a = mix(a ^ word);
        b = mix(b.wrapping_add(word));
    }
    let step = b | 1;
    let all = ((PAGE - HEADER) * 8) as u64;
    (0..PROBES).map(move |i| {
        let at = a.wrapping_add(i.wrapping_mul(step)) >> 7;
        usize::try_from(at % all).expect("less than a page of bits")
    })
}

/// The finaliser of `SplitMix64`.
fn mix(z: u64) -> u64 {
    let z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    let z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// Where pages come from.
pub(crate) trait Pages {
    /// The page at `at`, which is refused unless `digest` is its digest.
    fn page(&self, at: u64, digest: &Digest) -> Result<Page, StoreError>;

    /// What to say of a page that is not what it should be.
    fn damaged(&self, at: u64) -> StoreError;
}

/// Whether `page` is what `wanted` is the digest of.
pub(crate) fn is_meant(page: &[u8], wanted: &Digest) -> bool {
    digest(page) == *wanted
}

fn rows(page: &[u8]) -> usize {
    usize::from(u16::from_le_bytes([page[2], page[3]]))
}

/// Row `at` of a page of index over keys of `key` bytes.
fn entry(page: &[u8], key: usize, at: usize) -> (&[u8], &[u8]) {
    let from = HEADER + at * (key + POINTER);
    page[from..from + key + POINTER].split_at(key)
}

/// How many of a page of index's rows have a key up to `key`.
fn up_to(page: &[u8], key: &[u8]) -> usize {
    let (mut low, mut high) = (0, rows(page));
    while low < high {
        let middle = usize::midpoint(low, high);
        if entry(page, key.len(), middle).0 <= key {
            low = middle + 1;
        } else {
            high = middle;
        }
    }
    low
}

fn pointer(page: &[u8], key: usize, at: usize) -> (u64, Digest) {
    let (place, digest) = entry(page, key, at).1.split_at(8);
    (
        u64::from_le_bytes(place.try_into().expect("eight bytes")),
        Digest(digest.try_into().expect("the rest is a digest")),
    )
}

/// A page of rows being read.
#[derive(Clone, Debug)]
struct Reading {
    page: Page,
    view: View,
    at: usize,
}

/// How much is going to be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sweep {
    /// A few rows here and there, each read out of its page alone.
    Some,
    /// All rows in order, which goes faster a page at a time.
    All,
}

/// A place in a tree, from which rows can be read in either direction.
#[derive(Clone, Debug)]
pub(crate) struct Cursor {
    layout: &'static Layout,
    root: Root,
    sweep: Sweep,
    /// The page of index at each level from the root down, and the row in it.
    path: Vec<(Page, usize)>,
    /// The page below them. None when the cursor is past either end.
    leaf: Option<Reading>,
    /// The row the cursor is at, or all of its page.
    rows: Vec<u128>,
}

impl Cursor {
    /// At no row yet.
    pub(crate) fn new(layout: &'static Layout, root: Root, sweep: Sweep) -> Cursor {
        Cursor {
            layout,
            root,
            sweep,
            path: Vec::new(),
            leaf: None,
            rows: vec![0; layout.fields.len()],
        }
    }

    /// Goes to the first row.
    pub(crate) fn first(&mut self, pages: &impl Pages) -> Result<(), StoreError> {
        self.descend(pages, |_| Some(0), |_, _| Some(0))
    }

    /// Goes to the first row whose key is `key` or greater, if there is one.
    pub(crate) fn at_least(&mut self, key: &[u128], pages: &impl Pages) -> Result<(), StoreError> {
        self.at_most(key, pages)?;
        match self.row() {
            None => self.first(pages),
            Some(row) if row[..key.len()] < *key => self.next(pages),
            Some(_) => Ok(()),
        }
    }

    /// Keys that divide the rows into about `parts` equal parts, in order;
    /// fewer if the tree is small.
    pub(crate) fn divide(
        &self,
        parts: usize,
        pages: &impl Pages,
    ) -> Result<Vec<Vec<u128>>, StoreError> {
        let key_len = self.layout.key_len();
        let mut level = vec![(self.root.page, self.root.digest)];
        let mut firsts: Vec<Vec<u128>> = Vec::new();
        for _ in 0..self.root.height {
            if firsts.len() >= 8 * parts {
                break;
            }
            firsts.clear();
            let mut next = Vec::new();
            for (at, digest) in level {
                let page = pages.page(at, &digest)?;
                for n in 0..rows(&page) {
                    firsts.push(self.layout.read_key(entry(&page, key_len, n).0));
                    next.push(pointer(&page, key_len, n));
                }
            }
            level = next;
        }
        let mut keys: Vec<_> = (1..parts)
            .map(|part| part * firsts.len() / parts)
            .filter(|at| *at > 0)
            .map(|at| firsts[at].clone())
            .collect();
        keys.dedup();
        Ok(keys)
    }

    /// Goes to the last row whose key is at most `key`, if there is one.
    pub(crate) fn at_most(&mut self, key: &[u128], pages: &impl Pages) -> Result<(), StoreError> {
        // A search that begins where the last one ended skips the descent.
        // Looking a sorted batch of keys up costs little more than reading.
        if let Some(leaf) = &mut self.leaf {
            let within = leaf.view.up_to(&leaf.page[HEADER..], key);
            if within > 0 && within < leaf.view.rows() {
                self.settle(within - 1);
                return Ok(());
            }
        }
        let mut bytes = Vec::with_capacity(self.layout.key_len());
        self.layout.write_key(key, &mut bytes);
        self.descend(
            pages,
            |page| up_to(page, &bytes).checked_sub(1),
            |view, page| view.up_to(page, key).checked_sub(1),
        )
    }

    /// Goes down from the root by the rows picked at each level, or to no
    /// row if one picks none.
    fn descend(
        &mut self,
        pages: &impl Pages,
        pick: impl Fn(&[u8]) -> Option<usize>,
        pick_row: impl Fn(&View, &[u8]) -> Option<usize>,
    ) -> Result<(), StoreError> {
        // As far as it is the way of the last search, the pages are here.
        let mut last = std::mem::take(&mut self.path).into_iter();
        self.leaf = None;
        if self.root.rows == 0 {
            return Ok(());
        }
        let (mut at, mut digest) = (self.root.page, self.root.digest);
        for _ in 0..self.root.height {
            let (page, was) = match last.next() {
                Some((page, n)) => (page, Some(n)),
                None => (pages.page(at, &digest)?, None),
            };
            let Some(n) = pick(&page) else {
                return Ok(());
            };
            if was != Some(n) {
                last = Vec::new().into_iter();
            }
            (at, digest) = pointer(&page, self.layout.key_len(), n);
            self.path.push((page, n));
        }
        self.open(pages, at, &digest, pick_row)
    }

    /// Goes to a page of rows, and to the one picked there.
    fn open(
        &mut self,
        pages: &impl Pages,
        at: u64,
        digest: &Digest,
        pick: impl FnOnce(&View, &[u8]) -> Option<usize>,
    ) -> Result<(), StoreError> {
        let page = pages.page(at, digest)?;
        let view = Some(&page)
            .filter(|page| page[0] == ROWS)
            .and_then(|page| View::of(&page[HEADER..], self.layout, rows(page)));
        let view = view.ok_or_else(|| pages.damaged(at))?;
        if let Some(n) = pick(&view, &page[HEADER..]) {
            if self.sweep == Sweep::All {
                view.read_all(&page[HEADER..], &mut self.rows);
            }
            self.leaf = Some(Reading { page, view, at: n });
            self.settle(n);
        }
        Ok(())
    }

    /// Goes to row `at` of the page the cursor is in.
    fn settle(&mut self, at: usize) {
        if let Some(leaf) = &mut self.leaf {
            leaf.at = at;
            if self.sweep == Sweep::Some {
                leaf.view.read(&leaf.page[HEADER..], at, &mut self.rows);
            }
        }
    }

    /// The row the cursor is at.
    pub(crate) fn row(&self) -> Option<&[u128]> {
        let leaf = self.leaf.as_ref()?;
        let width = self.layout.fields.len();
        let from = match self.sweep {
            Sweep::Some => 0,
            Sweep::All => leaf.at * width,
        };
        Some(&self.rows[from..from + width])
    }

    /// Goes one row on.
    pub(crate) fn next(&mut self, pages: &impl Pages) -> Result<(), StoreError> {
        self.step(pages, |at, rows| (at + 1 < rows).then_some(at + 1), |_| 0)
    }

    /// Goes one row back.
    pub(crate) fn back(&mut self, pages: &impl Pages) -> Result<(), StoreError> {
        self.step(pages, |at, _| at.checked_sub(1), |rows| rows - 1)
    }

    fn step(
        &mut self,
        pages: &impl Pages,
        beside: impl Fn(usize, usize) -> Option<usize>,
        edge: impl Fn(usize) -> usize,
    ) -> Result<(), StoreError> {
        let Some(leaf) = &self.leaf else {
            return Ok(());
        };
        if let Some(next) = beside(leaf.at, leaf.view.rows()) {
            self.settle(next);
            return Ok(());
        }
        self.leaf = None;
        // Up to the lowest level that has a neighbour, and down its side.
        while let Some((page, at)) = self.path.last_mut() {
            if let Some(next) = beside(*at, rows(page)) {
                *at = next;
                break;
            }
            self.path.pop();
        }
        while let Some((page, at)) = self.path.last() {
            let (place, digest) = pointer(page, self.layout.key_len(), *at);
            if self.path.len() == usize::from(self.root.height) {
                return self.open(pages, place, &digest, |view, _| Some(edge(view.rows())));
            }
            let below = pages.page(place, &digest)?;
            let at = edge(rows(&below));
            self.path.push((below, at));
        }
        Ok(())
    }
}

/// Asks a filter about keys, which are best asked for in order.
#[derive(Debug)]
pub(crate) struct Filter {
    key: usize,
    root: Root,
    held: Option<Stretch>,
}

/// A page of a filter and the keys it speaks for.
#[derive(Debug)]
struct Stretch {
    page: Page,
    from: Vec<u8>,
    /// The first key it does not speak for, unless it is the last page.
    to: Option<Vec<u8>>,
}

impl Filter {
    /// A filter over keys of `key` bytes.
    pub(crate) fn new(key: usize, root: Root) -> Filter {
        Filter {
            key,
            root,
            held: None,
        }
    }

    /// False if `key` is certainly not among the keys.
    pub(crate) fn may_hold(&mut self, key: &[u8], pages: &impl Pages) -> Result<bool, StoreError> {
        let fits =
            |s: &Stretch| s.from.as_slice() <= key && s.to.as_deref().is_none_or(|to| key < to);
        if !self.held.as_ref().is_some_and(fits) {
            self.held = self.find(key, pages)?;
        }
        Ok(self
            .held
            .as_ref()
            .is_some_and(|s| bits(key).all(|b| s.page[HEADER + b / 8] & 1 << (b % 8) != 0)))
    }

    fn find(&self, key: &[u8], pages: &impl Pages) -> Result<Option<Stretch>, StoreError> {
        if self.root.rows == 0 {
            return Ok(None);
        }
        let (mut at, mut digest) = (self.root.page, self.root.digest);
        let (mut from, mut to) = (Vec::new(), None);
        for _ in 0..self.root.height {
            let page = pages.page(at, &digest)?;
            let n = up_to(&page, key);
            let Some(chosen) = n.checked_sub(1) else {
                return Ok(None);
            };
            from = entry(&page, self.key, chosen).0.to_vec();
            if n < rows(&page) {
                to = Some(entry(&page, self.key, n).0.to_vec());
            }
            (at, digest) = pointer(&page, self.key, chosen);
        }
        Ok(Some(Stretch {
            page: pages.page(at, &digest)?,
            from,
            to,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packed::{Field, Per};

    const LAYOUT: Layout = Layout {
        keys: 1,
        fields: &[
            Field::new(4, Per::Row),
            Field::new(4, Per::Row),
            Field::new(16, Per::Row),
        ],
    };

    impl Pages for Output {
        fn page(&self, at: u64, digest: &Digest) -> Result<Page, StoreError> {
            let from = usize::try_from(at).unwrap() * PAGE;
            let page = &self.bytes[from..from + PAGE];
            let meant = is_meant(page, digest).then(|| page.into());
            meant.ok_or_else(|| self.damaged(at))
        }

        fn damaged(&self, page: u64) -> StoreError {
            let file = String::new();
            StoreError::Damaged { file, page }
        }
    }

    /// Rows whose keys are the odd numbers below `2 * n`.
    fn odd(n: u32) -> (Output, Root, Root) {
        let mut out = Output::default();
        let mut tree = Builder::new(&LAYOUT);
        let mut filter = FilterBuilder::new(4);
        for i in 0..n {
            let key = (2 * i + 1).to_be_bytes();
            // Wide enough that a tree of a few thousand has three levels.
            let noise = Domain::Page.hash(&key).0;
            let wide = u128::from_le_bytes(*noise.first_chunk().unwrap());
            tree.push(&[u128::from(2 * i + 1), wide >> 96, wide], &mut out);
            filter.push(&key, &mut out);
        }
        let (tree, filter) = (tree.finish(&mut out), filter.finish(&mut out));
        (out, tree, filter)
    }

    fn at(cursor: &Cursor) -> Option<u32> {
        cursor.row().map(|row| u32::try_from(row[0]).unwrap())
    }

    #[test]
    fn a_tree_reads_the_same_in_both_directions_and_from_anywhere() {
        // None, one, a page exactly, one more, two levels and three.
        for n in [0, 1, 63, 64, 2_000, 63 * 93 + 1, 20_000] {
            let (out, root, _) = odd(n);
            assert_eq!(root.rows, u64::from(n));
            for sweep in [Sweep::Some, Sweep::All] {
                let mut cursor = Cursor::new(&LAYOUT, root, sweep);
                cursor.first(&out).unwrap();
                for i in 0..n {
                    assert_eq!(at(&cursor), Some(2 * i + 1));
                    cursor.next(&out).unwrap();
                }
                assert_eq!(at(&cursor), None);
                cursor.at_most(&[u128::from(u32::MAX)], &out).unwrap();
                for i in (0..n).rev() {
                    assert_eq!(at(&cursor), Some(2 * i + 1));
                    cursor.back(&out).unwrap();
                }
                assert_eq!(at(&cursor), None);
                // Forwards, backwards and a fresh descent for each.
                for key in (0..2 * n + 2).chain((0..2 * n + 2).rev()) {
                    let wanted = key.min(2 * n).checked_sub(1).map(|k| k | 1);
                    let wanted = wanted.map(|k| if k > key { k - 2 } else { k });
                    cursor.at_most(&[u128::from(key)], &out).unwrap();
                    assert_eq!(at(&cursor), wanted, "{key} of {n}");
                }
            }
        }
    }

    #[test]
    fn a_filter_never_denies_a_key_and_seldom_admits_another() {
        for n in [0, 1, 3_273, 3_274, 20_000] {
            let (out, _, root) = odd(n);
            let mut filter = Filter::new(4, root);
            let mut wrong = 0;
            for key in 0..2 * n + 2 {
                let held = filter.may_hold(&key.to_be_bytes(), &out).unwrap();
                if key % 2 == 1 && key < 2 * n {
                    assert!(held, "{key} of {n}");
                } else {
                    wrong += u32::from(held);
                }
            }
            assert!(wrong * 50 <= n, "{wrong} of {n}");
        }
    }

    #[test]
    fn no_flipped_bit_is_read() {
        let (mut out, root, _) = odd(200);
        let all = |out: &Output| {
            let mut cursor = Cursor::new(&LAYOUT, root, Sweep::Some);
            cursor.first(out)?;
            while cursor.row().is_some() {
                cursor.next(out)?;
            }
            Ok::<(), StoreError>(())
        };
        all(&out).unwrap();
        // The tree's own pages; the filter's follow the root.
        let tree = usize::try_from(root.page + 1).unwrap() * PAGE;
        let mut refused = 0;
        for bit in (0..tree * 8).step_by(61) {
            out.bytes[bit / 8] ^= 1 << (bit % 8);
            refused += usize::from(all(&out).is_err());
            out.bytes[bit / 8] ^= 1 << (bit % 8);
        }
        assert_eq!(refused, (0..tree * 8).step_by(61).count());
    }
}
