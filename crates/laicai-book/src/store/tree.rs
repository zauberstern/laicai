//! Sorted pages with an index above them, written once from left to right.
//!
//! A tree is built from rows that arrive in key order. Rows fill pages; the
//! first key, place and digest of every page fill the pages of the level
//! above; and so on up to one page, whose digest is the [`Root`]. Each page
//! is written as soon as it is full, so building a tree of any size holds
//! one page a level in memory.
//!
//! A page of rows is packed by column on the disk and laid out in full once
//! read, so how many rows it holds depends on how alike they are, and nobody
//! above this module can tell.
//!
//! A page carries no checksum of its own. Whoever points at a page knows its
//! digest, so what is read is either exactly the page that was meant or an
//! error: a flipped bit, a page written in another's place and an older file
//! of the same name are all the same mistake. A root vouches for everything
//! under it (Merkle, 1987; ZFS does this for a file system).

use std::cmp::Ordering;
use std::sync::Arc;

use laicai_core::{Digest, Domain};

use super::StoreError;
use crate::planes::{self, Varying};

/// Bytes in a page.
pub const PAGE: usize = 4096;
/// Kind, bytes in a row if they are packed, rows.
const HEADER: usize = 4;
const ROWS: u8 = 1;
const INDEX: u8 = 2;
const FILTER: u8 = 3;
/// Rows that vary little are read a whole page at a time all the same.
const MOST_ROWS: usize = 1024;
/// What an index row holds beside the key: a place and a digest.
const POINTER: usize = 8 + 32;

/// A page as read, shared with whoever else is reading it.
pub type Page = Arc<[u8]>;

/// How wide a row's two halves are. Keys compare as bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shape {
    /// Bytes of the key.
    pub key: usize,
    /// Bytes of the value.
    pub value: usize,
}

impl Shape {
    const fn row(self) -> usize {
        self.key + self.value
    }

    const fn index(self) -> Shape {
        Shape {
            key: self.key,
            value: POINTER,
        }
    }
}

/// The top of a tree, and everything needed to trust the rest of it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Root {
    /// Where its page is, counted in pages from the start of the file.
    pub page: u64,
    /// That page's digest.
    pub digest: Digest,
    /// Levels of index above the rows.
    pub height: u8,
    /// Rows, which is zero for a tree without any page.
    pub rows: u64,
}

/// Pages on their way to a file.
#[derive(Debug, Default)]
pub struct Output {
    /// Pages finished and not yet taken.
    pub bytes: Vec<u8>,
    /// Pages finished in all.
    pub pages: u64,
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

/// A page being filled.
#[derive(Debug)]
struct Filling {
    bytes: Vec<u8>,
    rows: usize,
    /// Which columns vary, in a page that will be packed.
    varying: Varying,
}

impl Filling {
    fn new(kind: u8) -> Filling {
        let mut bytes = Vec::with_capacity(PAGE);
        bytes.extend_from_slice(&[kind, 0, 0, 0]);
        Filling {
            bytes,
            rows: 0,
            varying: Varying::default(),
        }
    }

    /// Adds a row if there is room for it.
    fn add(&mut self, key: &[u8], value: &[&[u8]]) -> bool {
        let end = self.bytes.len();
        self.bytes.extend_from_slice(key);
        for part in value {
            self.bytes.extend_from_slice(part);
        }
        let fits = if self.bytes[0] == ROWS {
            let (before, row) = self.bytes[HEADER..].split_at(end - HEADER);
            let first = before.get(..row.len()).unwrap_or(row);
            self.rows < MOST_ROWS
                && self
                    .varying
                    .add_within(first, row, self.rows + 1, PAGE - HEADER)
        } else {
            self.bytes.len() <= PAGE
        };
        if fits {
            self.rows += 1;
        } else {
            self.bytes.truncate(end);
        }
        fits
    }

    /// Hands the page over and starts another.
    fn seal(&mut self, key: usize, out: &mut Output) -> (Vec<u8>, u64, Digest) {
        let rows = u16::try_from(self.rows).expect("a page holds fewer");
        self.bytes[2..4].copy_from_slice(&rows.to_le_bytes());
        let first = self.bytes[HEADER..HEADER + key].to_vec();
        if self.bytes[0] == ROWS {
            let (header, rows) = self.bytes.split_at(HEADER);
            let width = rows.len() / self.rows;
            let mut packed = Vec::with_capacity(PAGE);
            packed.extend_from_slice(header);
            packed[1] = u8::try_from(width).expect("rows are narrower");
            planes::pack_columns(rows, width, &self.varying, &mut packed);
            self.varying.clear();
            self.bytes = packed;
        }
        self.bytes.resize(PAGE, 0);
        let (page, digest) = out.add(&self.bytes);
        self.bytes[1] = 0;
        self.bytes.truncate(HEADER);
        self.rows = 0;
        (first, page, digest)
    }
}

/// Builds a tree.
#[derive(Debug)]
pub struct Builder {
    shape: Shape,
    /// The page being filled at each level, rows first.
    levels: Vec<Filling>,
    rows: u64,
}

impl Builder {
    /// A tree without rows.
    pub fn new(shape: Shape) -> Builder {
        Builder {
            shape,
            levels: Vec::new(),
            rows: 0,
        }
    }

    /// Adds a row. Its key must be greater than the last one's.
    pub fn push(&mut self, key: &[u8], value: &[u8], out: &mut Output) {
        self.rows += 1;
        self.push_at(0, key, &[value], out);
    }

    fn push_at(&mut self, level: usize, key: &[u8], value: &[&[u8]], out: &mut Output) {
        if self.levels.len() == level {
            let kind = if level == 0 { ROWS } else { INDEX };
            self.levels.push(Filling::new(kind));
        }
        let filling = &mut self.levels[level];
        debug_assert!(
            filling.rows == 0 || {
                let row = key.len() + value.iter().map(|part| part.len()).sum::<usize>();
                let last = filling.bytes.len() - row;
                &filling.bytes[last..last + key.len()] < key
            },
            "rows arrive in order"
        );
        if !filling.add(key, value) {
            self.seal(level, out);
            let added = self.levels[level].add(key, value);
            assert!(added, "a page holds more than one row");
        }
    }

    /// Writes out a level's page and points at it from the level above.
    fn seal(&mut self, level: usize, out: &mut Output) {
        let (first, page, digest) = self.levels[level].seal(self.shape.key, out);
        self.push_at(level + 1, &first, &[&page.to_le_bytes(), &digest.0], out);
    }

    /// Writes what is left and returns the root.
    pub fn finish(mut self, out: &mut Output) -> Root {
        if self.levels.is_empty() {
            return Root::default();
        }
        let mut level = 0;
        while level + 1 < self.levels.len() {
            self.seal(level, out);
            level += 1;
        }
        let (_, page, digest) = self.levels[level].seal(self.shape.key, out);
        Root {
            page,
            digest,
            height: u8::try_from(level).expect("a tree is a few levels high"),
            rows: self.rows,
        }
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
pub struct FilterBuilder {
    index: Builder,
    page: Vec<u8>,
    first: Vec<u8>,
    keys: usize,
}

impl FilterBuilder {
    /// A filter over keys of `key` bytes.
    pub fn new(key: usize) -> FilterBuilder {
        let mut index = Builder::new(Shape { key, value: 0 });
        // Level 0 is the pages of bits, and nothing is ever pushed there.
        index.levels.push(Filling::new(FILTER));
        FilterBuilder {
            index,
            page: Vec::new(),
            first: Vec::new(),
            keys: 0,
        }
    }

    /// Adds a key, greater than the last.
    pub fn push(&mut self, key: &[u8], out: &mut Output) {
        if self.keys == PER_FILTER {
            self.seal(out);
        }
        if self.keys == 0 {
            self.page.clear();
            self.page.extend_from_slice(&[FILTER, 0, 0, 0]);
            self.page.resize(PAGE, 0);
            self.first = key.to_vec();
        }
        self.keys += 1;
        self.index.rows += 1;
        for bit in bits(key) {
            self.page[HEADER + bit / 8] |= 1 << (bit % 8);
        }
    }

    fn seal(&mut self, out: &mut Output) {
        let (page, digest) = out.add(&self.page);
        self.keys = 0;
        self.index
            .push_at(1, &self.first, &[&page.to_le_bytes(), &digest.0], out);
    }

    /// Writes what is left and returns the root.
    pub fn finish(mut self, out: &mut Output) -> Root {
        if self.keys == 0 {
            return Root::default();
        }
        self.seal(out);
        let mut level = 1;
        while level + 1 < self.index.levels.len() {
            self.index.seal(level, out);
            level += 1;
        }
        let (_, page, digest) = self.index.levels[level].seal(self.first.len(), out);
        Root {
            page,
            digest,
            height: u8::try_from(level).expect("a tree is a few levels high"),
            rows: self.index.rows,
        }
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
pub trait Pages {
    /// The page at `at`, [`opened`], which is refused unless `digest` is the
    /// digest of what lies on the disk.
    fn page(&self, at: u64, digest: &Digest) -> Result<Page, StoreError>;
}

/// Whether `page` is what `wanted` is the digest of.
pub fn is_meant(page: &[u8], wanted: &Digest) -> bool {
    digest(page) == *wanted
}

/// A page as it is worked with, from one as it lies on the disk: `None` if it
/// is not one. Rows are laid out in full, and other pages are what they were.
pub fn opened(page: Page) -> Option<Page> {
    if page.first() != Some(&ROWS) {
        return Some(page);
    }
    let (header, packed) = page.split_at_checked(HEADER)?;
    let (width, rows) = (usize::from(header[1]), rows(&page));
    let mut out = Vec::with_capacity(HEADER + width * rows);
    out.extend_from_slice(header);
    planes::unpack(packed, width, rows, &mut out)?;
    Some(out.into())
}

fn rows(page: &[u8]) -> usize {
    usize::from(u16::from_le_bytes([page[2], page[3]]))
}

fn row(page: &[u8], shape: Shape, at: usize) -> &[u8] {
    let from = HEADER + at * shape.row();
    &page[from..from + shape.row()]
}

/// How many of a page's rows have a key below `key`, or up to it.
fn below(page: &[u8], shape: Shape, key: &[u8], including: bool) -> usize {
    let (mut low, mut high) = (0, rows(page));
    while low < high {
        let middle = usize::midpoint(low, high);
        let before = match row(page, shape, middle)[..shape.key].cmp(key) {
            Ordering::Less => true,
            Ordering::Equal => including,
            Ordering::Greater => false,
        };
        if before {
            low = middle + 1;
        } else {
            high = middle;
        }
    }
    low
}

fn pointer(page: &[u8], shape: Shape, at: usize) -> (u64, Digest) {
    let value = &row(page, shape.index(), at)[shape.key..];
    let (place, digest) = value.split_at(8);
    (
        u64::from_le_bytes(place.try_into().expect("eight bytes")),
        Digest(digest.try_into().expect("the rest is a digest")),
    )
}

/// A place in a tree, from which rows can be read in either direction.
#[derive(Clone, Debug)]
pub struct Cursor {
    shape: Shape,
    root: Root,
    /// The page at each level from the root down, and the row in it. Empty
    /// when the cursor is past either end.
    path: Vec<(Page, usize)>,
}

impl Cursor {
    /// At no row yet.
    pub fn new(shape: Shape, root: Root) -> Cursor {
        Cursor {
            shape,
            root,
            path: Vec::new(),
        }
    }

    /// Goes to the first row.
    pub fn first(&mut self, pages: &impl Pages) -> Result<(), StoreError> {
        self.descend(pages, |_, _| 0)
    }

    /// Goes to the first row whose key is `key` or greater, if there is one.
    pub fn at_least(&mut self, key: &[u8], pages: &impl Pages) -> Result<(), StoreError> {
        self.at_most(key, pages)?;
        match self.row() {
            None => self.first(pages),
            Some((found, _)) if found < key => self.next(pages),
            Some(_) => Ok(()),
        }
    }

    /// Keys that divide the rows into about `parts` equal parts, in order;
    /// fewer if the tree is small.
    pub fn divide(&self, parts: usize, pages: &impl Pages) -> Result<Vec<Vec<u8>>, StoreError> {
        let mut level = vec![(self.root.page, self.root.digest)];
        let mut firsts: Vec<Vec<u8>> = Vec::new();
        for _ in 0..self.root.height {
            if firsts.len() >= 8 * parts {
                break;
            }
            firsts.clear();
            let mut next = Vec::new();
            for (at, digest) in level {
                let page = pages.page(at, &digest)?;
                for n in 0..rows(&page) {
                    let first = &row(&page, self.shape.index(), n)[..self.shape.key];
                    firsts.push(first.to_vec());
                    next.push(pointer(&page, self.shape, n));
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
    pub fn at_most(&mut self, key: &[u8], pages: &impl Pages) -> Result<(), StoreError> {
        // A search that begins where the last one ended skips the descent.
        // Looking a sorted batch of keys up costs little more than reading.
        if let Some((leaf, _)) = self.path.last() {
            let within = below(leaf, self.shape, key, true);
            if within > 0 && within < rows(leaf) {
                self.path.last_mut().expect("just seen").1 = within - 1;
                return Ok(());
            }
        }
        let shape = self.shape;
        let mut none = false;
        self.descend(pages, |page, leaf| {
            let shape = if leaf { shape } else { shape.index() };
            let n = below(page, shape, key, true);
            none |= n == 0;
            n.saturating_sub(1)
        })?;
        if none {
            self.path.clear();
        }
        Ok(())
    }

    fn descend(
        &mut self,
        pages: &impl Pages,
        mut pick: impl FnMut(&[u8], bool) -> usize,
    ) -> Result<(), StoreError> {
        self.path.clear();
        if self.root.rows == 0 {
            return Ok(());
        }
        let (mut at, mut digest) = (self.root.page, self.root.digest);
        for level in (0..=usize::from(self.root.height)).rev() {
            let page = pages.page(at, &digest)?;
            let n = pick(&page, level == 0);
            if level > 0 {
                (at, digest) = pointer(&page, self.shape, n);
            }
            self.path.push((page, n));
        }
        Ok(())
    }

    /// The row the cursor is at.
    pub fn row(&self) -> Option<(&[u8], &[u8])> {
        let (leaf, at) = self.path.last()?;
        Some(row(leaf, self.shape, *at).split_at(self.shape.key))
    }

    /// Goes one row on.
    pub fn next(&mut self, pages: &impl Pages) -> Result<(), StoreError> {
        self.step(pages, |at, rows| (at + 1 < rows).then_some(at + 1), |_| 0)
    }

    /// Goes one row back.
    pub fn back(&mut self, pages: &impl Pages) -> Result<(), StoreError> {
        self.step(pages, |at, _| at.checked_sub(1), |rows| rows - 1)
    }

    fn step(
        &mut self,
        pages: &impl Pages,
        beside: impl Fn(usize, usize) -> Option<usize>,
        edge: impl Fn(usize) -> usize,
    ) -> Result<(), StoreError> {
        let full = self.path.len();
        // Up to the lowest level that has a neighbour, and down its side.
        while let Some((page, at)) = self.path.last_mut() {
            if let Some(next) = beside(*at, rows(page)) {
                *at = next;
                break;
            }
            self.path.pop();
        }
        while !self.path.is_empty() && self.path.len() < full {
            let (page, at) = self.path.last().expect("not empty");
            let (place, digest) = pointer(page, self.shape, *at);
            let below = pages.page(place, &digest)?;
            let at = edge(rows(&below));
            self.path.push((below, at));
        }
        Ok(())
    }
}

/// Asks a filter about keys, which are best asked for in order.
#[derive(Debug)]
pub struct Filter {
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
    pub fn new(key: usize, root: Root) -> Filter {
        Filter {
            key,
            root,
            held: None,
        }
    }

    /// False if `key` is certainly not among the keys.
    pub fn may_hold(&mut self, key: &[u8], pages: &impl Pages) -> Result<bool, StoreError> {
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
        let shape = Shape {
            key: self.key,
            value: 0,
        };
        let (mut at, mut digest) = (self.root.page, self.root.digest);
        let (mut from, mut to) = (Vec::new(), None);
        for _ in 0..self.root.height {
            let page = pages.page(at, &digest)?;
            let n = below(&page, shape.index(), key, true);
            let Some(chosen) = n.checked_sub(1) else {
                return Ok(None);
            };
            from = row(&page, shape.index(), chosen)[..self.key].to_vec();
            if n < rows(&page) {
                to = Some(row(&page, shape.index(), n)[..self.key].to_vec());
            }
            (at, digest) = pointer(&page, shape, chosen);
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

    const SHAPE: Shape = Shape { key: 4, value: 60 };

    impl Pages for Output {
        fn page(&self, at: u64, digest: &Digest) -> Result<Page, StoreError> {
            let from = usize::try_from(at).unwrap() * PAGE;
            let page = &self.bytes[from..from + PAGE];
            let meant = is_meant(page, digest).then(|| opened(page.into()));
            meant.flatten().ok_or(StoreError::Damaged {
                file: String::new(),
                page: at,
            })
        }
    }

    /// Rows whose keys are the odd numbers below `2 * n`.
    fn odd(n: u32) -> (Output, Root, Root) {
        let mut out = Output::default();
        let mut tree = Builder::new(SHAPE);
        let mut filter = FilterBuilder::new(4);
        for i in 0..n {
            let key = (2 * i + 1).to_be_bytes();
            tree.push(&key, &[u8::try_from(i % 251).unwrap(); 60], &mut out);
            filter.push(&key, &mut out);
        }
        let (tree, filter) = (tree.finish(&mut out), filter.finish(&mut out));
        (out, tree, filter)
    }

    fn at(cursor: &Cursor) -> Option<u32> {
        cursor
            .row()
            .map(|(key, _)| u32::from_be_bytes(key.try_into().unwrap()))
    }

    #[test]
    fn a_tree_reads_the_same_in_both_directions_and_from_anywhere() {
        // None, one, a page exactly, one more, two levels and three.
        for n in [0, 1, 63, 64, 2_000, 63 * 93 + 1, 20_000] {
            let (out, root, _) = odd(n);
            assert_eq!(root.rows, u64::from(n));
            let mut cursor = Cursor::new(SHAPE, root);
            cursor.first(&out).unwrap();
            for i in 0..n {
                assert_eq!(at(&cursor), Some(2 * i + 1));
                cursor.next(&out).unwrap();
            }
            assert_eq!(at(&cursor), None);
            cursor.at_most(&u32::MAX.to_be_bytes(), &out).unwrap();
            for i in (0..n).rev() {
                assert_eq!(at(&cursor), Some(2 * i + 1));
                cursor.back(&out).unwrap();
            }
            assert_eq!(at(&cursor), None);
            // Forwards, backwards and a fresh descent for each.
            for key in (0..2 * n + 2).chain((0..2 * n + 2).rev()) {
                let wanted = key.min(2 * n).checked_sub(1).map(|k| k | 1);
                let wanted = wanted.map(|k| if k > key { k - 2 } else { k });
                cursor.at_most(&key.to_be_bytes(), &out).unwrap();
                assert_eq!(at(&cursor), wanted, "{key} of {n}");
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
            let mut cursor = Cursor::new(SHAPE, root);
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
