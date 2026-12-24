//! What the book keeps its rows in.
//!
//! The standard maps are good at everything and pay for it here twice. Their
//! entries hold the rows, so a map that doubles copies every row it has
//! while a batch waits. And looking a row up twice costs two walks through
//! memory that is not in any cache.
//!
//! Here rows lie in the order they came, in [`Rows`], which grows by a block
//! at a time and never moves a full one. An [`Index`] finds them: eight bytes
//! a row, in 256 parts that grow each by itself and at different times. A
//! row has a number, so whoever has found it once need not look again.

use std::hash::{BuildHasher, RandomState};
use std::num::NonZero;
use std::ops::{Index as At, IndexMut as AtMut};
use std::sync::{Mutex, OnceLock};

/// Rows in a block.
const BLOCK: usize = 1 << 12;
/// Parts of an index.
const PARTS: usize = 1 << 8;

/// An array that grows without moving what it holds.
#[derive(Clone, Debug)]
pub(crate) struct Rows<T> {
    /// All but the last are full.
    blocks: Vec<Vec<T>>,
}

impl<T> Default for Rows<T> {
    fn default() -> Self {
        Rows { blocks: Vec::new() }
    }
}

impl<T> Rows<T> {
    pub(crate) fn len(&self) -> usize {
        self.blocks
            .last()
            .map_or(0, |last| (self.blocks.len() - 1) * BLOCK + last.len())
    }

    /// Adds a row and returns its number.
    pub(crate) fn push(&mut self, row: T) -> usize {
        let at = self.len();
        match self.blocks.last_mut() {
            Some(last) if last.len() < BLOCK => last.push(row),
            // The first block starts small, because most books are.
            None => self.blocks.push(vec![row]),
            Some(_) => {
                let mut block = Vec::with_capacity(BLOCK);
                block.push(row);
                self.blocks.push(block);
            }
        }
        at
    }

    /// The rows of all of `parts`, one part after the other, put in place by
    /// as many as `hands` threads.
    pub(crate) fn joined(parts: &[Vec<T>], hands: usize) -> Rows<T>
    where
        T: Clone + Send + Sync,
    {
        let mut starts = Vec::with_capacity(parts.len());
        let mut count = 0;
        for part in parts {
            starts.push(count);
            count += part.len();
        }
        let block = |n: usize| {
            let (from, to) = (n * BLOCK, ((n + 1) * BLOCK).min(count));
            let mut rows = Vec::with_capacity(BLOCK);
            let mut part = starts.partition_point(|start| *start <= from) - 1;
            while from + rows.len() < to {
                let rest = &parts[part][from + rows.len() - starts[part]..];
                rows.extend_from_slice(&rest[..rest.len().min(to - from - rows.len())]);
                part += 1;
            }
            rows
        };
        let blocks: Vec<usize> = (0..count.div_ceil(BLOCK)).collect();
        Rows {
            blocks: shared(blocks, hands, block),
        }
    }

    /// Takes the last row off again.
    pub(crate) fn pop(&mut self) -> Option<T> {
        let last = self.blocks.last_mut()?;
        let row = last.pop();
        if last.is_empty() {
            self.blocks.pop();
        }
        row
    }

    pub(crate) fn get(&self, at: usize) -> Option<&T> {
        self.blocks.get(at / BLOCK)?.get(at % BLOCK)
    }

    pub(crate) fn iter(&self) -> impl ExactSizeIterator<Item = &T> {
        (0..self.len()).map(|at| &self[at])
    }
}

impl<T> At<usize> for Rows<T> {
    type Output = T;
    fn index(&self, at: usize) -> &T {
        &self.blocks[at / BLOCK][at % BLOCK]
    }
}

impl<T> AtMut<usize> for Rows<T> {
    fn index_mut(&mut self, at: usize) -> &mut T {
        &mut self.blocks[at / BLOCK][at % BLOCK]
    }
}

/// How many threads can run at a time. Asking takes a while, and the answer
/// stays the same.
pub(crate) fn cores() -> usize {
    static CORES: OnceLock<usize> = OnceLock::new();
    *CORES.get_or_init(|| std::thread::available_parallelism().map_or(1, NonZero::get))
}

/// `f` of every one of `items`, in order, worked out by as many as `hands`
/// threads. Whoever is done takes the next, so that a slow one holds up
/// nobody for long.
pub(crate) fn shared<T: Send, U: Send>(
    items: Vec<T>,
    hands: usize,
    f: impl Fn(T) -> U + Sync,
) -> Vec<U> {
    shared_with(items, hands, |(), item| f(item))
}

/// The same, where each thread has something of its own that it uses for one
/// item after the other.
pub(crate) fn shared_with<S: Default, T: Send, U: Send>(
    items: Vec<T>,
    hands: usize,
    f: impl Fn(&mut S, T) -> U + Sync,
) -> Vec<U> {
    if hands < 2 || items.len() < 2 {
        let mut own = S::default();
        return items.into_iter().map(|item| f(&mut own, item)).collect();
    }
    let count = items.len();
    let left = Mutex::new(items.into_iter().enumerate());
    let next = || left.lock().ok()?.next();
    let work = || {
        let (mut own, mut done) = (S::default(), Vec::new());
        while let Some((n, item)) = next() {
            done.push((n, f(&mut own, item)));
        }
        done
    };
    let mut all: Vec<(usize, U)> = std::thread::scope(|scope| {
        let others: Vec<_> = (1..hands.min(count)).map(|_| scope.spawn(work)).collect();
        let mut all = work();
        for other in others {
            all.extend(
                other
                    .join()
                    .expect("a thread stops only if the work is wrong"),
            );
        }
        all
    });
    all.sort_unstable_by_key(|(n, _)| *n);
    all.into_iter().map(|(_, done)| done).collect()
}

/// Finds a row's number by its identifier.
///
/// Open addressing with linear probing. An entry is the upper half of the
/// identifier's hash and one more than the row's number; zero is an empty
/// place. The upper half says both where the entry belongs and, nearly
/// always, whether it is the one looked for, so neither growing nor passing
/// over an entry has to look at a row.
///
/// Identifiers are chosen by callers. The hash is keyed with a secret drawn
/// for each process, so that nobody can choose them to collide. Nothing
/// depends on the order the entries end up in.
#[derive(Clone, Debug)]
pub(crate) struct Index {
    keys: [u64; 2],
    parts: Vec<Part>,
}

#[derive(Clone, Debug, Default)]
struct Part {
    /// A power of two of them, or none.
    entries: Vec<u64>,
    used: usize,
}

/// An identifier's hash under one index's key.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Hash(u64);

impl Default for Index {
    fn default() -> Self {
        let secret = RandomState::new();
        Index {
            keys: [secret.hash_one(0), secret.hash_one(1)],
            parts: vec![Part::default(); PARTS],
        }
    }
}

impl Index {
    /// An empty index under the same key as `self`, with room for `rows`.
    pub(crate) fn another(&self, rows: usize) -> Index {
        // Parts are not filled evenly, and none is ever filled up.
        let room = (rows / PARTS * 2).next_power_of_two();
        let part = Part {
            entries: vec![0; if rows < PARTS { 0 } else { room }],
            used: 0,
        };
        Index {
            keys: self.keys,
            parts: vec![part; PARTS],
        }
    }

    /// Entries for rows that are numbered from zero, sorted by the part they
    /// belong to, for [`Index::filled`].
    pub(crate) fn entries(&self, ids: impl ExactSizeIterator<Item = u128>) -> Entries {
        let room = ids.len() / PARTS * 5 / 4;
        let mut parts: Vec<_> = (0..PARTS).map(|_| Vec::with_capacity(room)).collect();
        for (row, id) in ids.enumerate() {
            let (part, tag) = split(self.hash(id));
            parts[part].push(entry(tag, row));
        }
        Entries(parts)
    }

    /// An index under the same key as `self`, filled by as many as `hands`
    /// threads. The rows of each of `some` are numbered on from the number
    /// given with it, and no two are the same.
    pub(crate) fn filled(&self, some: &[(usize, Entries)], hands: usize) -> Index {
        let fill = |part: usize| {
            let used = some.iter().map(|(_, all)| all.0[part].len()).sum::<usize>();
            let mut filled = Part {
                entries: vec![0; (used * 3 / 2 + 1).next_power_of_two().max(8)],
                used,
            };
            for (base, all) in some {
                for one in &all.0[part] {
                    let (tag, row) = opened(*one);
                    filled.place(entry(tag, base + row));
                }
            }
            filled
        };
        Index {
            keys: self.keys,
            parts: shared((0..PARTS).collect(), hands, fill),
        }
    }

    pub(crate) fn hash(&self, id: u128) -> Hash {
        let [low, high] = halves(id);
        // Each multiplication spreads every bit over both halves of the
        // product, and the halves are folded together.
        let folded = |a: u64, b: u64| {
            let [low, high] = halves(u128::from(a) * u128::from(b));
            low ^ high
        };
        let once = folded(low ^ self.keys[0], high ^ self.keys[1]);
        Hash(folded(once ^ self.keys[1], 0x9E37_79B9_7F4A_7C15) ^ low.rotate_left(32))
    }

    /// The number of the row with this hash for which `is_it` holds.
    pub(crate) fn find(&self, hash: Hash, is_it: impl Fn(usize) -> bool) -> Option<usize> {
        let (part, tag) = split(hash);
        let entries = &self.parts[part].entries;
        let mask = entries.len().wrapping_sub(1);
        let mut at = tag;
        loop {
            // An empty part has no places and a mask of all ones.
            let entry = *entries.get(at & mask)?;
            if entry == 0 {
                return None;
            }
            let (its, row) = opened(entry);
            if its == tag && is_it(row) {
                return Some(row);
            }
            at += 1;
        }
    }

    /// Enters a row that is not in it.
    pub(crate) fn insert(&mut self, hash: Hash, row: usize) {
        let (at, tag) = split(hash);
        let part = &mut self.parts[at];
        // Each part grows at a fullness of its own, between five eighths and
        // seven. They fill alike, and would otherwise all grow at once.
        let room = part.entries.len();
        if part.used >= room / 8 * 5 + room / 4 * at / PARTS {
            part.grow();
        }
        part.place(entry(tag, row));
        part.used += 1;
    }

    /// Takes a row out again.
    pub(crate) fn remove(&mut self, hash: Hash, row: usize) {
        let (part, tag) = split(hash);
        let part = &mut self.parts[part];
        let mask = part.entries.len() - 1;
        let mut hole = tag & mask;
        while opened(part.entries[hole]) != (tag, row) {
            assert!(part.entries[hole] != 0, "it is in here");
            hole = (hole + 1) & mask;
        }
        part.used -= 1;
        // What was pushed past this place may be looked for from here.
        let mut at = hole;
        loop {
            at = (at + 1) & mask;
            let entry = part.entries[at];
            if entry == 0 {
                break;
            }
            let belongs = opened(entry).0 & mask;
            let from = |start: usize| at.wrapping_sub(start) & mask;
            if from(belongs) >= from(hole) {
                part.entries[hole] = entry;
                hole = at;
            }
        }
        part.entries[hole] = 0;
    }
}

impl Part {
    fn place(&mut self, entry: u64) {
        let mask = self.entries.len() - 1;
        let mut at = opened(entry).0 & mask;
        while self.entries[at] != 0 {
            at = (at + 1) & mask;
        }
        self.entries[at] = entry;
    }

    fn grow(&mut self) {
        let larger = vec![0; (self.entries.len() * 2).max(8)];
        for entry in std::mem::replace(&mut self.entries, larger) {
            if entry != 0 {
                self.place(entry);
            }
        }
    }
}

/// The part a hash belongs to, and its upper half.
fn split(hash: Hash) -> (usize, usize) {
    let part = hash.0 % PARTS as u64;
    let fits = |n| usize::try_from(n).expect("it has 32 bits at the most");
    (fits(part), fits(hash.0 >> 32))
}

/// Rows on their way into an [`Index`].
pub(crate) struct Entries(Vec<Vec<u64>>);

fn entry(tag: usize, row: usize) -> u64 {
    let row = u32::try_from(row + 1).expect("memory ends long before");
    ((tag as u64) << 32) | u64::from(row)
}

/// The upper half of a hash, and the row.
fn opened(entry: u64) -> (usize, usize) {
    let fits = |n| usize::try_from(n).expect("it has 32 bits");
    (
        fits(entry >> 32),
        fits(entry & u64::from(u32::MAX)).wrapping_sub(1),
    )
}

fn halves(wide: u128) -> [u64; 2] {
    let half = |n| u64::try_from(n & u128::from(u64::MAX)).expect("it is one half");
    [half(wide), half(wide >> 64)]
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use proptest::prelude::*;

    use super::*;

    #[derive(Clone, Debug)]
    enum Step {
        Add(u128),
        Undo,
    }

    /// Few parts and few places, so that entries push each other about.
    fn crowded() -> impl Strategy<Value = Vec<Step>> {
        let step = prop_oneof![3 => (0..4000_u128).prop_map(Step::Add), 1 => Just(Step::Undo)];
        proptest::collection::vec(step, 0..4000)
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]

        #[test]
        fn an_index_finds_what_a_map_finds(steps in crowded(), room in 0..2000_usize) {
            let mut index = Index::default().another(room);
            // One part for all of them.
            let hash = |index: &Index, id| Hash(index.hash(id).0 & !0xFF);
            let mut rows = Rows::default();
            let mut model = HashMap::new();
            for step in steps {
                match step {
                    Step::Add(id) => {
                        let h = hash(&index, id);
                        let found = index.find(h, |row| rows[row] == id);
                        prop_assert_eq!(found, model.get(&id).copied());
                        if found.is_none() {
                            let row = rows.push(id);
                            index.insert(h, row);
                            model.insert(id, row);
                        }
                    }
                    Step::Undo => {
                        if let Some(id) = rows.pop() {
                            index.remove(hash(&index, id), rows.len());
                            model.remove(&id);
                        }
                    }
                }
            }
            for id in 0..4000 {
                let found = index.find(hash(&index, id), |row| rows[row] == id);
                prop_assert_eq!(found, model.get(&id).copied());
            }
        }
    }

    #[test]
    fn a_hash_is_not_taken_for_the_identifier() {
        let mut index = Index::default();
        let hash = index.hash(1);
        index.insert(hash, 0);
        index.insert(hash, 1);
        assert_eq!(index.find(hash, |row| row == 0), Some(0));
        assert_eq!(index.find(hash, |row| row == 1), Some(1));
        assert_eq!(index.find(hash, |row| row == 2), None);
        index.remove(hash, 0);
        assert_eq!(index.find(hash, |row| row == 0), None);
        assert_eq!(index.find(hash, |row| row == 1), Some(1));
    }

    #[test]
    fn rows_stay_where_they_are() {
        let mut rows = Rows::default();
        for i in 0..3 * BLOCK {
            assert_eq!(rows.push(i), i);
        }
        let first: *const usize = &raw const rows[BLOCK];
        for i in 3 * BLOCK..9 * BLOCK {
            rows.push(i);
        }
        assert!(std::ptr::eq(first, &raw const rows[BLOCK]));
        assert!(rows.iter().copied().eq(0..9 * BLOCK));
        assert_eq!(rows.get(9 * BLOCK), None);
        for i in (BLOCK - 1..9 * BLOCK).rev() {
            assert_eq!(rows.pop(), Some(i));
            assert_eq!(rows.len(), i);
        }
    }

    #[test]
    fn many_hands_build_what_one_does() {
        for sizes in [
            vec![],
            vec![0],
            vec![5],
            vec![BLOCK],
            vec![0, 3, 0, 2 * BLOCK + 1, BLOCK - 4, 0, 1],
            vec![30_000, 1, 50_000],
        ] {
            let mut ids = 0..;
            let mut part = |size: &usize| ids.by_ref().take(*size).collect::<Vec<u128>>();
            let parts: Vec<Vec<u128>> = sizes.iter().map(&mut part).collect();
            let all: Vec<u128> = parts.concat();
            for hands in [1, 3] {
                let rows = Rows::joined(&parts, hands);
                assert!(rows.iter().eq(&all));
                assert_eq!(rows.len(), all.len());
                let empty = Index::default();
                let mut base = 0;
                let entries: Vec<_> = parts
                    .iter()
                    .map(|part| {
                        let from = base;
                        base += part.len();
                        (from, empty.entries(part.iter().copied()))
                    })
                    .collect();
                let mut index = empty.filled(&entries, hands);
                for (row, id) in all.iter().enumerate() {
                    assert_eq!(index.find(index.hash(*id), |at| rows[at] == *id), Some(row));
                }
                // It goes on like any other.
                for id in (1 << 40)..(1 << 40) + 20_000 {
                    index.insert(index.hash(id), all.len());
                    assert!(index.find(index.hash(id), |at| at == all.len()).is_some());
                    index.remove(index.hash(id), all.len());
                    assert_eq!(index.find(index.hash(id), |_| true), None);
                }
            }
        }
    }

    /// The most entries moved while one is added, which is how long a batch
    /// can wait for it.
    #[test]
    fn an_index_grows_a_little_at_a_time() {
        let mut index = Index::default();
        let sizes = |index: &Index| -> Vec<usize> {
            index.parts.iter().map(|part| part.entries.len()).collect()
        };
        let (mut before, mut most) = (sizes(&index), 0);
        for (row, some) in (0..400_000).collect::<Vec<_>>().chunks(1000).enumerate() {
            for i in some {
                index.insert(index.hash(*i), row);
            }
            let after = sizes(&index);
            let moved: usize = before
                .iter()
                .zip(&after)
                .filter_map(|(b, a)| (a != b).then_some(*b))
                .sum();
            most = most.max(moved);
            before = after;
        }
        assert!(most < 40_000, "{most} entries moved for a thousand");
    }

    /// Identifiers in a row, and identifiers that differ only far up, are
    /// what callers send. Neither may crowd one part or one place.
    #[test]
    fn ordinary_identifiers_are_spread() {
        for shift in [0, 20, 64, 100] {
            let index = Index::default();
            let mut parts = vec![0_u32; PARTS];
            let mut places = vec![0_u32; 1 << 10];
            for i in 0..100_000_u128 {
                let (part, tag) = split(index.hash(i << shift));
                parts[part] += 1;
                places[tag % (1 << 10)] += 1;
            }
            // 391 and 98 on average; these are more than six deviations up.
            assert!(parts.iter().all(|n| *n < 520), "shift {shift}");
            assert!(places.iter().all(|n| *n < 170), "shift {shift}");
        }
    }
}
