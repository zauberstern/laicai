//! Rows packed by field, to the bit, any one of which can be read alone.
//!
//! The rows of a ledger are wide so that any of them can say anything, and
//! next to each other they say much the same: numbers of the same size, one
//! currency, no deadline. So a group of rows keeps, for each field, the
//! least value there is, and for each row how far above that it lies, in as
//! many bits as the greatest needs (frame of reference; Goldstein et al.,
//! ICDE 1998). A field that is the same in all of them takes no room at
//! all. Every value of a field has the same width, so where the hundredth is
//! follows from arithmetic, and reading it does not mean unpacking the rest.
//!
//! Two things are particular to a ledger. Identifiers and times mostly rise
//! with the place a movement has in history, so they may be kept as how far
//! they lie from it. And where rows are movements by account, the account is
//! written once for each stretch of them, along with where in history the
//! one before the first is. Between those, each row's predecessor is the row
//! before it, which need not be said.
//!
//! ```text
//! threads, if any | each field's width and least value | threads | rows, field by field
//! ```

/// Fields a row has at the most.
const FIELDS: usize = 16;
/// Rows a group holds at the most.
pub(crate) const MOST: usize = 1024;
/// Bits that say which of a group's rows a thread begins at.
const FIRST: usize = MOST.ilog2() as usize;
/// Bytes of a group that say how many threads there are.
const THREADS: usize = 2;
/// Set beside the length of a least value that is counted from the place.
const FROM_PLACE: u8 = 0x80;
/// More than one value reaches past the byte it starts in.
const MARGIN: usize = 16;

/// What a field is once for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Per {
    Row,
    /// The same, and may be kept as how far it lies from the row's place.
    Placed,
    /// The rows of one account that follow each other in history.
    Thread,
}

/// Bytes of a row that are one number.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Field {
    at: usize,
    width: usize,
    /// Most significant byte first, as in a key.
    big: bool,
    per: Per,
}

/// How a row is made up.
#[derive(Debug)]
pub(crate) struct Layout {
    fields: &'static [Field],
    /// Whether the first field is an account, the second a place in history
    /// and the last one more than the place before it, all of eight bytes
    /// but the account.
    threaded: bool,
    width: usize,
}

const PLACE: usize = 1;

impl Layout {
    /// Fields that follow each other, by width and what they are for. The
    /// first `keys` of them are parts of a key.
    pub(crate) const fn list<const N: usize>(widths: [(usize, Per); N], keys: usize) -> [Field; N] {
        let mut fields = [Field {
            at: 0,
            width: 0,
            big: false,
            per: Per::Row,
        }; N];
        let (mut at, mut n) = (0, 0);
        while n < N {
            let (width, per) = widths[n];
            fields[n] = Field {
                at,
                width,
                big: n < keys,
                per,
            };
            at += width;
            n += 1;
        }
        fields
    }

    pub(crate) const fn of(fields: &'static [Field], threaded: bool) -> Layout {
        assert!(fields.len() <= FIELDS);
        let last = fields[fields.len() - 1];
        Layout {
            fields,
            threaded,
            width: last.at + last.width,
        }
    }

    /// Bytes in a row.
    pub(crate) const fn width(&self) -> usize {
        self.width
    }

    /// The last field, if rows come in threads.
    fn before(&self) -> Option<Field> {
        self.fields.last().filter(|_| self.threaded).copied()
    }
}

impl Field {
    fn read(self, row: &[u8]) -> u128 {
        let bytes = &row[self.at..self.at + self.width];
        match self.width {
            1 => u128::from(bytes[0]),
            2 => number(bytes, self.big, u16::from_be_bytes, u16::from_le_bytes),
            4 => number(bytes, self.big, u32::from_be_bytes, u32::from_le_bytes),
            8 => number(bytes, self.big, u64::from_be_bytes, u64::from_le_bytes),
            16 => number(bytes, self.big, u128::from_be_bytes, u128::from_le_bytes),
            _ => unreachable!("fields are the size of an integer"),
        }
    }

    fn write(self, value: u128, row: &mut [u8]) {
        let bytes = &mut row[self.at..self.at + self.width];
        if self.big {
            bytes.copy_from_slice(&value.to_be_bytes()[16 - self.width..]);
        } else {
            bytes.copy_from_slice(&value.to_le_bytes()[..self.width]);
        }
    }

    /// The value as a number of this width that wraps.
    fn cut(self, value: u128) -> u128 {
        if self.width == 16 {
            value
        } else {
            value & ((1 << (8 * self.width)) - 1)
        }
    }
}

fn number<const N: usize, T: Into<u128>>(
    bytes: &[u8],
    big: bool,
    most_first: fn([u8; N]) -> T,
    least_first: fn([u8; N]) -> T,
) -> u128 {
    let bytes = bytes.try_into().expect("as long as the field is wide");
    if big {
        most_first(bytes)
    } else {
        least_first(bytes)
    }
    .into()
}

/// The range a field's values lie in.
#[derive(Clone, Copy, Debug)]
struct Span {
    least: u128,
    greatest: u128,
}

impl Span {
    const NONE: Span = Span {
        least: u128::MAX,
        greatest: 0,
    };

    fn holds(self, value: u128) -> bool {
        self.least <= value && value <= self.greatest
    }

    fn with(self, value: u128) -> Span {
        Span {
            least: self.least.min(value),
            greatest: self.greatest.max(value),
        }
    }

    fn bits(self) -> usize {
        (u128::BITS - self.greatest.saturating_sub(self.least).leading_zeros()) as usize
    }

    /// Bytes its least value takes, without the zeros in front.
    fn len(self) -> usize {
        (u128::BITS - self.least.leading_zeros()).div_ceil(8) as usize
    }
}

/// What a group takes: so many bytes, and so many bits for each row and for
/// each thread.
#[derive(Clone, Copy, Debug, Default)]
struct Cost {
    fixed: usize,
    row: usize,
    thread: usize,
}

impl Cost {
    fn bytes(self, rows: usize, threads: usize) -> usize {
        self.fixed + (self.row * rows + self.thread * threads).div_ceil(8)
    }
}

type Spans = [Span; FIELDS];

/// A group of rows being put together.
#[derive(Clone, Debug)]
pub(crate) struct Group {
    layout: &'static Layout,
    /// The rows as they came.
    rows: Vec<u8>,
    count: usize,
    /// The row each thread begins at.
    firsts: Vec<usize>,
    spans: Spans,
    /// The same for fields counted from the place.
    placed: Spans,
    cost: Cost,
}

impl Group {
    pub(crate) fn new(layout: &'static Layout) -> Group {
        Group {
            layout,
            rows: Vec::new(),
            count: 0,
            firsts: Vec::new(),
            spans: [Span::NONE; FIELDS],
            placed: [Span::NONE; FIELDS],
            cost: Cost::default(),
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.count
    }

    /// The rows as they came, end to end.
    pub(crate) fn rows(&self) -> &[u8] {
        &self.rows
    }

    pub(crate) fn clear(&mut self) {
        self.rows.clear();
        self.firsts.clear();
        self.count = 0;
        self.spans = [Span::NONE; FIELDS];
        self.placed = [Span::NONE; FIELDS];
    }

    /// Takes in a row, unless the group would then be more than `room`
    /// bytes or [`MOST`] rows.
    pub(crate) fn add(&mut self, row: &[u8], room: usize) -> bool {
        let fields = self.layout.fields;
        let place = self.place(row);
        let begins = self.begins(row);
        let mut values = [(0, 0); FIELDS];
        let mut same = true;
        for (n, field) in fields.iter().enumerate() {
            if field.per == Per::Thread && !begins {
                // Holds whatever a thread's row says of it.
                values[n].0 = self.spans[n].least;
                continue;
            }
            let value = field.read(row);
            same &= self.spans[n].holds(value);
            values[n].0 = value;
            if field.per == Per::Placed {
                let beside = field.cut(value.wrapping_sub(place));
                same &= self.placed[n].holds(beside);
                values[n].1 = beside;
            }
        }
        let threads = self.firsts.len() + usize::from(begins);
        if same {
            if self.count == MOST || self.cost.bytes(self.count + 1, threads) > room {
                return false;
            }
        } else {
            let (mut spans, mut placed) = (self.spans, self.placed);
            for (n, (value, beside)) in values.iter().enumerate().take(fields.len()) {
                spans[n] = spans[n].with(*value);
                if fields[n].per == Per::Placed {
                    placed[n] = placed[n].with(*beside);
                }
            }
            let cost = self.cost_of(&spans, &placed);
            if self.count == MOST || cost.bytes(self.count + 1, threads) > room {
                return false;
            }
            (self.spans, self.placed, self.cost) = (spans, placed, cost);
        }
        if begins {
            self.firsts.push(self.count);
        }
        self.rows.extend_from_slice(row);
        self.count += 1;
        true
    }

    fn place(&self, row: &[u8]) -> u128 {
        let place = self.layout.fields.get(PLACE);
        place
            .filter(|_| self.layout.threaded)
            .map_or(0, |f| f.read(row))
    }

    /// Whether `row` begins a thread: it is another account's than the last,
    /// or its predecessor is not the last.
    fn begins(&self, row: &[u8]) -> bool {
        let Some(before) = self.layout.before() else {
            return false;
        };
        let Some(start) = self.rows.len().checked_sub(self.layout.width) else {
            return true;
        };
        let last = &self.rows[start..];
        let account = self.layout.fields[0].width;
        last[..account] != row[..account] || before.read(row) != self.place(last) + 1
    }

    fn cost_of(&self, spans: &Spans, placed: &Spans) -> Cost {
        let mut cost = Cost::default();
        if self.layout.threaded {
            cost.fixed = THREADS;
            cost.thread = FIRST;
        }
        for (n, field) in self.layout.fields.iter().enumerate() {
            let (span, _) = chosen(*field, spans[n], placed[n]);
            cost.fixed += 2 + span.len();
            match field.per {
                Per::Thread => cost.thread += span.bits(),
                Per::Row | Per::Placed => cost.row += span.bits(),
            }
        }
        cost
    }

    /// Writes the group onto the end of `out`. How many rows it has is for
    /// the caller to write down.
    pub(crate) fn write(&self, out: &mut Vec<u8>) {
        if self.count == 0 {
            return;
        }
        let Layout {
            fields, threaded, ..
        } = *self.layout;
        let start = out.len();
        if threaded {
            let threads = u16::try_from(self.firsts.len()).expect("no more than rows");
            out.extend_from_slice(&threads.to_le_bytes());
        }
        let mut spans = [(Span::NONE, false); FIELDS];
        for (n, field) in fields.iter().enumerate() {
            let (span, from_place) = chosen(*field, self.spans[n], self.placed[n]);
            spans[n] = (span, from_place);
            let bits = u8::try_from(span.bits()).expect("at most 128");
            let len = u8::try_from(span.len()).expect("at most 16");
            out.extend_from_slice(&[bits, len | if from_place { FROM_PLACE } else { 0 }]);
            out.extend_from_slice(&span.least.to_le_bytes()[..span.len()]);
        }
        let mut at = (out.len() - start) * 8;
        let end = start + self.cost.bytes(self.count, self.firsts.len());
        out.resize(end + MARGIN, 0);
        let bytes = &mut out[start..];
        if threaded {
            for first in &self.firsts {
                put(bytes, at, *first as u128, FIRST);
                at += FIRST;
            }
        }
        let width = self.layout.width;
        let of_threads = fields
            .iter()
            .zip(&spans)
            .filter(|(f, _)| f.per == Per::Thread);
        for (field, (span, _)) in of_threads {
            let bits = span.bits();
            for first in &self.firsts {
                put(
                    bytes,
                    at,
                    field.read(&self.rows[first * width..]) - span.least,
                    bits,
                );
                at += bits;
            }
        }
        let of_rows = fields
            .iter()
            .zip(&spans)
            .filter(|(f, _)| f.per != Per::Thread);
        for (field, (span, from_place)) in of_rows {
            let bits = span.bits();
            if bits == 0 {
                continue;
            }
            for row in self.rows.chunks_exact(width) {
                let mut value = field.read(row);
                if *from_place {
                    value = field.cut(value.wrapping_sub(self.place(row)));
                }
                put(bytes, at, value - span.least, bits);
                at += bits;
            }
        }
        debug_assert_eq!(start + at.div_ceil(8), end, "as reckoned");
        out.truncate(end);
    }
}

/// How a field is kept: as it is, or counted from the place if that is
/// narrower.
fn chosen(field: Field, whole: Span, placed: Span) -> (Span, bool) {
    if field.per == Per::Placed && placed.bits() < whole.bits() {
        (placed, true)
    } else {
        (whole, false)
    }
}

/// Writes the low `bits` of `value`, which has no others, `at` bits into
/// `bytes`, where there are zeros and [`MARGIN`] bytes to spare.
fn put(bytes: &mut [u8], at: usize, value: u128, bits: usize) {
    if bits > 64 {
        put(bytes, at, value & u128::from(u64::MAX), 64);
        return put(bytes, at + 64, value >> 64, bits - 64);
    }
    let there = bytes[at / 8..]
        .first_chunk_mut::<16>()
        .expect("the margin is as long");
    *there = (u128::from_le_bytes(*there) | value << (at % 8)).to_le_bytes();
}

/// Reads `bits` bits from `at` bits into `bytes`.
fn get(bytes: &[u8], at: usize, bits: usize) -> u128 {
    if bits == 0 {
        return 0;
    }
    if bits > 64 {
        return get(bytes, at, 64) | get(bytes, at + 64, bits - 64) << 64;
    }
    let from = &bytes[at / 8..];
    let word = from.first_chunk::<16>().copied().unwrap_or_else(|| {
        let mut word = [0; 16];
        word[..from.len()].copy_from_slice(from);
        word
    });
    u128::from_le_bytes(word) >> (at % 8) & ((1 << bits) - 1)
}

#[derive(Clone, Copy, Debug, Default)]
struct Column {
    least: u128,
    from_place: bool,
    bits: usize,
    /// Where the first value is, in bits.
    start: usize,
}

impl Column {
    fn get(&self, bytes: &[u8], n: usize) -> u128 {
        self.least
            .wrapping_add(get(bytes, self.start + n * self.bits, self.bits))
    }
}

/// Where everything is in a written group. The bytes are not kept: whoever
/// has a view of them passes them in.
#[derive(Clone, Debug)]
pub(crate) struct View {
    layout: &'static Layout,
    rows: usize,
    threads: usize,
    /// Which row each thread begins at.
    first: usize,
    columns: [Column; FIELDS],
    /// The bytes it takes.
    len: usize,
    /// The thread last read from. The next read is probably from there too.
    thread: usize,
}

impl View {
    /// A view of the group of `rows` rows that `bytes` begin with; `None` if
    /// it is not one.
    pub(crate) fn of(bytes: &[u8], layout: &'static Layout, rows: usize) -> Option<View> {
        let mut view = View {
            layout,
            rows,
            threads: 0,
            first: 0,
            columns: [Column::default(); FIELDS],
            len: 0,
            thread: 0,
        };
        if rows == 0 {
            return Some(view);
        }
        let mut rest = bytes;
        if layout.threaded {
            let (threads, after) = rest.split_first_chunk::<THREADS>()?;
            view.threads = usize::from(u16::from_le_bytes(*threads));
            rest = after;
            if view.threads == 0 || view.threads > rows {
                return None;
            }
        }
        for (field, column) in layout.fields.iter().zip(&mut view.columns) {
            let ([bits, len], after) = rest.split_first_chunk::<2>()?;
            column.bits = usize::from(*bits);
            column.from_place = len & FROM_PLACE != 0;
            let (least, after) = after.split_at_checked(usize::from(len & !FROM_PLACE))?;
            if column.bits > 8 * field.width || least.len() > field.width {
                return None;
            }
            let mut word = [0; 16];
            word[..least.len()].copy_from_slice(least);
            column.least = u128::from_le_bytes(word);
            rest = after;
        }
        let mut at = (bytes.len() - rest.len()) * 8;
        view.first = at;
        if layout.threaded {
            at += view.threads * FIRST;
        }
        for threads in [true, false] {
            let columns = layout.fields.iter().zip(&mut view.columns);
            for (_, column) in columns.filter(|(f, _)| (f.per == Per::Thread) == threads) {
                column.start = at;
                at += column.bits * if threads { view.threads } else { rows };
            }
        }
        view.len = at.div_ceil(8);
        (view.len <= bytes.len()).then_some(view)
    }

    pub(crate) fn len(&self) -> usize {
        self.len
    }

    pub(crate) fn rows(&self) -> usize {
        self.rows
    }

    /// Which row thread `n` begins at, or the end of the last.
    fn first(&self, bytes: &[u8], n: usize) -> usize {
        if n == self.threads {
            return self.rows;
        }
        let first = get(bytes, self.first + n * FIRST, FIRST);
        usize::try_from(first).map_or(self.rows, |first| first.min(self.rows))
    }

    /// Which thread row `at` is of.
    fn thread_of(&mut self, bytes: &[u8], at: usize) -> usize {
        // Reading goes on where it left off, or a row on or back.
        for near in [self.thread, self.thread + 1, self.thread.wrapping_sub(1)] {
            if near < self.threads
                && self.first(bytes, near) <= at
                && at < self.first(bytes, near + 1)
            {
                self.thread = near;
                return near;
            }
        }
        self.thread = first_not(0, self.threads, |n| self.first(bytes, n) <= at).saturating_sub(1);
        self.thread
    }

    /// Reads row `at` of the group in `bytes` into `row`.
    pub(crate) fn read(&mut self, bytes: &[u8], at: usize, row: &mut [u8]) {
        let fields = self.layout.fields;
        let (mut thread, mut place, mut continues) = (0, 0, None);
        if self.layout.threaded {
            thread = self.thread_of(bytes, at);
            let column = self.columns[PLACE];
            place = column.get(bytes, at);
            if at > self.first(bytes, thread) {
                continues = Some(column.get(bytes, at - 1).wrapping_add(1));
            }
        }
        for (n, (field, column)) in fields.iter().zip(&self.columns).enumerate() {
            let value = match field.per {
                Per::Thread if n > 0 && continues.is_some() => continues.unwrap_or_default(),
                Per::Thread => column.get(bytes, thread),
                Per::Row => column.get(bytes, at),
                Per::Placed => {
                    let value = column.get(bytes, at);
                    if column.from_place {
                        value.wrapping_add(place)
                    } else {
                        value
                    }
                }
            };
            field.write(value, row);
        }
    }

    /// How many rows come before `key`, or up to it if `including`.
    pub(crate) fn below(&mut self, bytes: &[u8], key: &[u8], including: bool) -> usize {
        let wanted = self.layout.fields[0].read(key);
        let column = self.columns[0];
        if !self.layout.threaded {
            return first_not(0, self.rows, |n| {
                let found = column.get(bytes, n);
                found < wanted || including && found == wanted
            });
        }
        // An account may have several threads, one after the other.
        let from = first_not(0, self.threads, |n| column.get(bytes, n) < wanted);
        let to = first_not(from, self.threads, |n| column.get(bytes, n) == wanted);
        let place = self.layout.fields[PLACE].read(key);
        let places = self.columns[PLACE];
        let (first, last) = (self.first(bytes, from), self.first(bytes, to));
        first_not(first, last, |n| {
            let found = places.get(bytes, n);
            found < place || including && found == place
        })
    }
}

/// The first of `from..to` for which `yes` is false, being true before that.
fn first_not(from: usize, to: usize, yes: impl Fn(usize) -> bool) -> usize {
    let (mut low, mut high) = (from, to);
    while low < high {
        let middle = usize::midpoint(low, high);
        if yes(middle) {
            low = middle + 1;
        } else {
            high = middle;
        }
    }
    low
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const PLAIN: Layout = Layout::of(
        &Layout::list(
            [
                (16, Per::Row),
                (1, Per::Row),
                (2, Per::Row),
                (4, Per::Row),
                (8, Per::Row),
                (16, Per::Row),
            ],
            1,
        ),
        false,
    );
    const THREADED: Layout = Layout::of(
        &Layout::list(
            [
                (16, Per::Thread),
                (8, Per::Row),
                (16, Per::Placed),
                (8, Per::Placed),
                (16, Per::Row),
                (8, Per::Thread),
            ],
            2,
        ),
        true,
    );

    /// Writes `rows` in groups of at most `room` bytes and reads them back.
    fn there_and_back(layout: &'static Layout, rows: &[Vec<u8>], room: usize) {
        let mut group = Group::new(layout);
        let mut written: Vec<(Vec<u8>, Vec<Vec<u8>>)> = Vec::new();
        let mut held = Vec::new();
        let mut seal = |group: &mut Group, held: &mut Vec<Vec<u8>>| {
            // Not at the start, and with something after it.
            let mut out = vec![7; 3];
            group.write(&mut out);
            assert!(out.len() - 3 <= room);
            out.extend_from_slice(&[0xFF; 5]);
            written.push((out, std::mem::take(held)));
            group.clear();
        };
        for row in rows {
            if !group.add(row, room) {
                seal(&mut group, &mut held);
                assert!(group.add(row, room), "one row fits");
            }
            held.push(row.clone());
        }
        seal(&mut group, &mut held);
        for (bytes, held) in written {
            let bytes = &bytes[3..];
            let mut view = View::of(bytes, layout, held.len()).unwrap();
            assert_eq!(view.len(), bytes.len() - 5);
            let mut row = vec![0; layout.width()];
            // On, back, and all over the place.
            let all = 0..held.len();
            let jumps = all.clone().map(|n| n * 7919 % held.len().max(1));
            for at in all.clone().chain(all.clone().rev()).chain(jumps) {
                view.read(bytes, at, &mut row);
                assert_eq!(row, held[at]);
            }
            let key = layout
                .fields
                .iter()
                .filter(|f| f.big)
                .map(|f| f.width)
                .sum();
            for at in all {
                let near = |by: i8| {
                    let mut key = held[at][..key].to_vec();
                    let last = key.last_mut().unwrap();
                    *last = last.wrapping_add_signed(by);
                    key
                };
                for wanted in [near(0), near(1), near(-1)] {
                    let less = held.iter().filter(|r| r[..key] < wanted[..]).count();
                    let up_to = held.iter().filter(|r| r[..key] <= wanted[..]).count();
                    assert_eq!(view.below(bytes, &wanted, false), less);
                    assert_eq!(view.below(bytes, &wanted, true), up_to);
                }
            }
        }
    }

    /// Numbers of every size, and often the same or side by side.
    fn some_number() -> impl Strategy<Value = u128> {
        prop_oneof![
            Just(0),
            Just(u128::MAX),
            0..9u128,
            (any::<u128>(), 0u32..128).prop_map(|(n, by)| n >> by),
        ]
    }

    proptest! {
        #[test]
        fn plain_rows_come_back(
            rows in proptest::collection::vec(proptest::collection::vec(some_number(), 6), 0..80),
            room in 100usize..2000,
        ) {
            let mut rows: Vec<_> = rows
                .into_iter()
                .map(|values| {
                    let mut row = vec![0; PLAIN.width()];
                    for (field, value) in PLAIN.fields.iter().zip(values) {
                        field.write(field.cut(value), &mut row);
                    }
                    row
                })
                .collect();
            rows.sort();
            rows.dedup_by(|a, b| a[..16] == b[..16]);
            there_and_back(&PLAIN, &rows, room);
        }

        /// Chains that hold, chains that skip rows and chains that lead out.
        #[test]
        fn threaded_rows_come_back(
            rows in proptest::collection::vec(
                (0u128..5, 0u128..200, some_number(), some_number(), some_number(), 0u8..8),
                0..80,
            ),
            far in any::<bool>(),
            room in 130usize..2000,
        ) {
            let mut rows = rows;
            rows.sort_unstable();
            rows.dedup_by_key(|r| (r.0, r.1));
            let mut last = None;
            let rows: Vec<_> = rows
                .into_iter()
                .map(|(account, place, id, at, amount, how)| {
                    let account = if far { account << 100 } else { account };
                    let before = match (last, how) {
                        (_, 0) => id,
                        (Some((of, place)), _) if of == account => place + 1,
                        _ => 0,
                    };
                    last = Some((account, place));
                    let (id, at) = if how < 5 { (place * 3 + 1, place + 9) } else { (id, at) };
                    let values = [account, place, id, at, amount, before];
                    let mut row = vec![0; THREADED.width()];
                    for (field, value) in THREADED.fields.iter().zip(values) {
                        field.write(field.cut(value), &mut row);
                    }
                    row
                })
                .collect();
            there_and_back(&THREADED, &rows, room);
        }

        #[test]
        fn no_bytes_are_too_strange_to_look_at(
            bytes in proptest::collection::vec(any::<u8>(), 0..300),
            rows in 0usize..1025,
        ) {
            for layout in [&PLAIN, &THREADED] {
                if let Some(mut view) = View::of(&bytes, layout, rows) {
                    let mut row = vec![0; layout.width()];
                    for at in 0..rows {
                        view.read(&bytes, at, &mut row);
                    }
                    view.below(&bytes, &row, true);
                }
            }
        }
    }

    #[test]
    fn what_all_rows_share_takes_no_room() {
        let mut group = Group::new(&PLAIN);
        let mut row = vec![3; PLAIN.width()];
        for n in 0..1024u128 {
            row[..16].copy_from_slice(&(n + (9 << 90)).to_be_bytes());
            assert!(group.add(&row, usize::MAX));
        }
        assert!(!group.add(&row, usize::MAX), "a group ends somewhere");
        let mut out = Vec::new();
        group.write(&mut out);
        // Ten bits for each identifier, and what is said once.
        assert!(out.len() < 1024 * 10 / 8 + 60, "{}", out.len());
    }
}
