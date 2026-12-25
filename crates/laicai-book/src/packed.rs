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
/// Eight bytes are written at a time.
const MARGIN: usize = 8;

/// What a field is once for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Per {
    Row,
    /// The same, and may be kept as how far it lies from the row's place.
    Placed,
    /// The rows of one account that follow each other in history.
    Thread,
}

/// One of the numbers a row is made of.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Field {
    /// Bytes it takes when nothing is known of it.
    width: usize,
    per: Per,
}

/// What rows are made of. A row is as many numbers as there are fields, the
/// first `keys` of which it is sorted by.
///
/// Where rows come in threads the first field is an account, the second a
/// place in history and the last one more than the place before it.
#[derive(Debug)]
pub(crate) struct Layout {
    pub(crate) keys: usize,
    pub(crate) fields: &'static [Field],
}

const PLACE: usize = 1;

impl Layout {
    fn threaded(&self) -> bool {
        self.fields[0].per == Per::Thread
    }

    /// Bytes of a key in an index.
    pub(crate) fn key_len(&self) -> usize {
        self.fields[..self.keys].iter().map(|f| f.width).sum()
    }

    /// Writes the key of `row` so that it sorts as bytes.
    pub(crate) fn write_key(&self, row: &[u128], out: &mut Vec<u8>) {
        for (field, value) in self.fields[..self.keys].iter().zip(row) {
            out.extend_from_slice(&value.to_be_bytes()[16 - field.width..]);
        }
    }

    /// Reads a key [`Layout::write_key`] has written.
    pub(crate) fn read_key(&self, mut bytes: &[u8]) -> Vec<u128> {
        let keys = self.fields[..self.keys].iter();
        keys.map(|field| {
            let (key, rest) = bytes.split_at(field.width);
            bytes = rest;
            key.iter().fold(0, |n, byte| n << 8 | u128::from(*byte))
        })
        .collect()
    }
}

impl Field {
    pub(crate) const fn new(width: usize, per: Per) -> Field {
        assert!(width <= 16);
        Field { width, per }
    }

    /// How far `value` lies from the place of `row`, which it is in.
    fn beside(self, row: &[u128], value: u128) -> u128 {
        self.cut(value.wrapping_sub(row[PLACE]))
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

/// The range a field's values lie in, or could without taking more bits.
#[derive(Clone, Copy, Debug)]
struct Span {
    least: u128,
    limit: u128,
}

impl Span {
    const NONE: Span = Span {
        least: u128::MAX,
        limit: 0,
    };

    fn holds(self, value: u128) -> bool {
        self.least <= value && value <= self.limit
    }

    /// The span that also holds `value`, given all it holds already.
    fn with(self, value: u128, held: impl Iterator<Item = u128>) -> Span {
        let (least, greatest) = if value < self.least {
            (value, held.max().map_or(value, |held| held.max(value)))
        } else if value > self.limit {
            (self.least, value)
        } else {
            return self;
        };
        Span::of(least, greatest)
    }

    fn of(least: u128, greatest: u128) -> Span {
        let bits = u128::BITS - (greatest - least).leading_zeros();
        let more = u128::MAX.checked_shr(u128::BITS - bits).unwrap_or(0);
        Span {
            least,
            limit: least.saturating_add(more),
        }
    }

    fn bits(self) -> usize {
        (u128::BITS - self.limit.saturating_sub(self.least).leading_zeros()) as usize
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
    /// The rows as they came, end to end.
    rows: Vec<u128>,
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
    pub(crate) fn rows(&self) -> &[u128] {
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
    pub(crate) fn add(&mut self, row: &[u128], room: usize) -> bool {
        let begins = self.begins(row);
        let threads = self.firsts.len() + usize::from(begins);
        if self.holds(row, begins) {
            if self.count == MOST || self.cost.bytes(self.count + 1, threads) > room {
                return false;
            }
        } else {
            let (spans, placed) = self.spans_with(row, begins);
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

    /// Makes this the group of `rows` and no others, which is the one that
    /// adding them one after another would make. All rows being known, each
    /// field is gone through once.
    pub(crate) fn fill<const N: usize>(&mut self, rows: impl Iterator<Item = [u128; N]>) {
        assert_eq!(self.layout.fields.len(), N);
        assert!(self.layout.fields.iter().all(|f| f.per == Per::Row));
        self.clear();
        for row in rows {
            self.rows.extend_from_slice(&row);
        }
        let rows = self.rows.as_chunks::<N>().0;
        self.count = rows.len();
        assert!(self.count <= MOST);
        let Some(first) = rows.first() else {
            return;
        };
        // Most fields of a batch are the same in every row, and that is
        // quicker to see than where they lie.
        let mut varies = [0; N];
        for row in rows {
            for ((varies, value), first) in varies.iter_mut().zip(row).zip(first) {
                *varies |= value ^ first;
            }
        }
        for (n, varies) in varies.into_iter().enumerate() {
            let (mut least, mut greatest) = (first[n], first[n]);
            if varies != 0 {
                for row in rows {
                    least = least.min(row[n]);
                    greatest = greatest.max(row[n]);
                }
            }
            self.spans[n] = Span::of(least, greatest);
        }
        self.cost = self.cost_of(&self.spans, &self.placed);
    }

    /// Whether no field needs more bits for `row`. That is so for nearly
    /// every row, and there are a great many of them.
    fn holds(&self, row: &[u128], begins: bool) -> bool {
        let fields = self.layout.fields.iter().zip(row);
        let mut held = true;
        for ((field, value), (span, placed)) in fields.zip(self.spans.iter().zip(&self.placed)) {
            held &= match field.per {
                Per::Row => span.holds(*value),
                Per::Placed => span.holds(*value) & placed.holds(field.beside(row, *value)),
                Per::Thread => !begins | span.holds(*value),
            };
        }
        held
    }

    fn spans_with(&self, row: &[u128], begins: bool) -> (Spans, Spans) {
        let (mut spans, mut placed) = (self.spans, self.placed);
        let rows = || self.rows.chunks_exact(row.len());
        for (n, (field, value)) in self.layout.fields.iter().zip(row).enumerate() {
            if field.per != Per::Thread || begins {
                spans[n] = spans[n].with(*value, rows().map(|row| row[n]));
            }
            if field.per == Per::Placed {
                let held = rows().map(|row| field.beside(row, row[n]));
                placed[n] = placed[n].with(field.beside(row, *value), held);
            }
        }
        (spans, placed)
    }

    /// Whether `row` begins a thread: it is another account's than the last,
    /// or its predecessor is not the last.
    fn begins(&self, row: &[u128]) -> bool {
        if !self.layout.threaded() {
            return false;
        }
        let Some(start) = self.rows.len().checked_sub(row.len()) else {
            return true;
        };
        let last = &self.rows[start..];
        last[0] != row[0] || row[row.len() - 1] != last[PLACE] + 1
    }

    fn cost_of(&self, spans: &Spans, placed: &Spans) -> Cost {
        let mut cost = Cost::default();
        if self.layout.threaded() {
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
        let fields = self.layout.fields;
        let start = out.len();
        if self.layout.threaded() {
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
        let end = start + self.cost.bytes(self.count, self.firsts.len());
        out.reserve(end - out.len() + MARGIN);
        let mut bits = Bits::new(out);
        if self.layout.threaded() {
            for first in &self.firsts {
                bits.put(*first as u128, FIRST);
            }
        }
        let width = fields.len();
        for (n, (span, _)) in spans.iter().enumerate().take(width) {
            if fields[n].per == Per::Thread {
                for first in &self.firsts {
                    bits.put(self.rows[first * width + n] - span.least, span.bits());
                }
            }
        }
        for (n, (span, from_place)) in spans.iter().enumerate().take(width) {
            let field = fields[n];
            let wide = span.bits();
            if field.per == Per::Thread || wide == 0 {
                continue;
            }
            for row in self.rows.chunks_exact(width) {
                let value = if *from_place {
                    field.beside(row, row[n])
                } else {
                    row[n]
                };
                bits.put(value - span.least, wide);
            }
        }
        bits.finish();
        debug_assert_eq!(out.len(), end, "as reckoned");
    }
}

/// Bits on their way onto the end of some bytes.
struct Bits<'a> {
    out: &'a mut Vec<u8>,
    /// Those not written yet, fewer than 64.
    held: u64,
    some: usize,
}

impl Bits<'_> {
    fn new(out: &mut Vec<u8>) -> Bits<'_> {
        Bits {
            out,
            held: 0,
            some: 0,
        }
    }

    /// Adds the low `bits` of `value`, which has no others.
    fn put(&mut self, value: u128, bits: usize) {
        let halves = value.to_le_bytes();
        let half = |at: usize| u64::from_le_bytes(halves.as_chunks::<8>().0[at]);
        let (low, high) = (half(0), half(1));
        self.put_half(low, bits.min(64));
        if bits > 64 {
            self.put_half(high, bits - 64);
        }
    }

    fn put_half(&mut self, value: u64, bits: usize) {
        self.held |= value << self.some;
        self.some += bits;
        if self.some >= 64 {
            self.out.extend_from_slice(&self.held.to_le_bytes());
            self.some -= 64;
            // None of it is left if it ended where the eight bytes did.
            let left = u32::try_from(bits - self.some).unwrap_or_default();
            self.held = value.checked_shr(left).unwrap_or_default();
        }
    }

    fn finish(self) {
        self.out
            .extend_from_slice(&self.held.to_le_bytes()[..self.some.div_ceil(8)]);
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

/// Reads `bits` bits from `at` bits into `bytes`.
fn get(bytes: &[u8], at: usize, bits: usize) -> u128 {
    if bits == 0 {
        return 0;
    }
    if bits > 64 {
        return get(bytes, at, 64) | get(bytes, at + 64, bits - 64) << 64;
    }
    let from = &bytes[at / 8..];
    // Eight bytes hold all of it unless it is very wide.
    if bits <= 57
        && let Some(word) = from.first_chunk::<8>()
    {
        return u128::from(u64::from_le_bytes(*word) >> (at % 8) & ((1 << bits) - 1));
    }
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
    /// Calls `with` for every row and how much more than the least it has.
    fn each(&self, bytes: &[u8], rows: usize, mut with: impl FnMut(usize, u128)) {
        let end = (self.start + rows * self.bits) / 8;
        if self.bits == 0 || self.bits > 57 || bytes.len() < end + 8 {
            for at in 0..rows {
                with(at, get(bytes, self.start + at * self.bits, self.bits));
            }
            return;
        }
        // As `get`, with everything decided that is the same for all rows.
        let mask = (1 << self.bits) - 1;
        let mut place = self.start;
        for at in 0..rows {
            let word = bytes[place / 8..]
                .first_chunk()
                .map_or(0, |w| u64::from_le_bytes(*w));
            with(at, u128::from(word >> (place % 8) & mask));
            place += self.bits;
        }
    }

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
        if layout.threaded() {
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
            if column.bits > 8 * field.width || least.len() > 16 {
                return None;
            }
            let mut word = [0; 16];
            word[..least.len()].copy_from_slice(least);
            column.least = u128::from_le_bytes(word);
            rest = after;
        }
        let mut at = (bytes.len() - rest.len()) * 8;
        view.first = at;
        if layout.threaded() {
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

    /// No value of field `n` is less. This and what follows is only for
    /// fields that are kept row by row, and as they are.
    pub(crate) fn least(&self, n: usize) -> u128 {
        self.columns[n].least
    }

    /// No value of field `n` is greater.
    pub(crate) fn greatest(&self, n: usize) -> u128 {
        let Column { least, bits, .. } = self.columns[n];
        // Shifting all of it away is asked for where there are no bits.
        let more = u32::try_from(bits).map_or(0, |bits| u128::BITS.saturating_sub(bits));
        least.saturating_add(u128::MAX.checked_shr(more).unwrap_or(0))
    }

    /// Calls `with` for every row and its field `n`.
    pub(crate) fn column(&self, bytes: &[u8], n: usize, mut with: impl FnMut(usize, u128)) {
        let column = self.columns[n];
        column.each(bytes, self.rows, |at, more| {
            with(at, column.least.wrapping_add(more));
        });
    }

    /// Which rows have `value` in one of some fields.
    pub(crate) fn rows_with(&self, bytes: &[u8], fields: &[usize], value: u128) -> Vec<usize> {
        let mut found = Vec::new();
        for n in fields {
            if self.least(*n) <= value && value <= self.greatest(*n) {
                let column = self.columns[*n];
                let wanted = value - column.least;
                column.each(bytes, self.rows, |at, more| {
                    if more == wanted {
                        found.push(at);
                    }
                });
            }
        }
        found.sort_unstable();
        found.dedup();
        found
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
    pub(crate) fn read(&mut self, bytes: &[u8], at: usize, row: &mut [u128]) {
        let columns = &self.columns;
        if !self.layout.threaded() {
            for (value, column) in row.iter_mut().zip(columns) {
                *value = column.get(bytes, at);
            }
            return;
        }
        let place = columns[PLACE].get(bytes, at);
        let last = row.len() - 1;
        for ((value, column), field) in row.iter_mut().zip(columns).zip(self.layout.fields) {
            if field.per != Per::Thread {
                let found = column.get(bytes, at);
                *value = if column.from_place {
                    field.cut(found.wrapping_add(place))
                } else {
                    found
                };
            }
        }
        let thread = self.thread_of(bytes, at);
        row[0] = self.columns[0].get(bytes, thread);
        row[last] = if at > self.first(bytes, thread) {
            self.columns[PLACE].get(bytes, at - 1) + 1
        } else {
            self.columns[last].get(bytes, thread)
        };
    }

    /// Reads every row, end to end, a field at a time.
    pub(crate) fn read_all(&self, bytes: &[u8], rows: &mut Vec<u128>) {
        let fields = self.layout.fields;
        let width = fields.len();
        rows.clear();
        rows.resize(self.rows * width, 0);
        for (n, column) in self.columns.iter().enumerate().take(width) {
            if fields[n].per == Per::Thread {
                continue;
            }
            let values = rows.iter_mut().skip(n).step_by(width);
            if column.bits == 0 {
                values.for_each(|value| *value = column.least);
            } else {
                for (at, value) in values.enumerate() {
                    *value = column.get(bytes, at);
                }
            }
            if column.from_place {
                for row in rows.chunks_exact_mut(width) {
                    row[n] = fields[n].cut(row[n].wrapping_add(row[PLACE]));
                }
            }
        }
        for thread in 0..self.threads {
            let account = self.columns[0].get(bytes, thread);
            let mut before = self.columns[width - 1].get(bytes, thread);
            let (from, to) = (self.first(bytes, thread), self.first(bytes, thread + 1));
            let of = rows.get_mut(from * width..to * width).unwrap_or_default();
            for row in of.chunks_exact_mut(width) {
                row[0] = account;
                row[width - 1] = before;
                before = row[PLACE] + 1;
            }
        }
    }

    /// How many rows have a key up to `key`.
    pub(crate) fn up_to(&self, bytes: &[u8], key: &[u128]) -> usize {
        let wanted = key[0];
        let column = self.columns[0];
        if !self.layout.threaded() {
            return first_not(0, self.rows, |n| column.get(bytes, n) <= wanted);
        }
        // An account may have several threads, one after the other.
        let from = first_not(0, self.threads, |n| column.get(bytes, n) < wanted);
        let to = first_not(from, self.threads, |n| column.get(bytes, n) == wanted);
        let places = self.columns[PLACE];
        let (first, last) = (self.first(bytes, from), self.first(bytes, to));
        first_not(first, last, |n| places.get(bytes, n) <= key[PLACE])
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

    const PLAIN: Layout = Layout {
        keys: 1,
        fields: &[
            Field::new(16, Per::Row),
            Field::new(1, Per::Row),
            Field::new(2, Per::Row),
            Field::new(4, Per::Row),
            Field::new(8, Per::Row),
            Field::new(16, Per::Row),
        ],
    };
    const THREADED: Layout = Layout {
        keys: 2,
        fields: &[
            Field::new(16, Per::Thread),
            Field::new(8, Per::Row),
            Field::new(16, Per::Placed),
            Field::new(8, Per::Placed),
            Field::new(16, Per::Row),
            Field::new(8, Per::Thread),
        ],
    };

    fn cut(layout: &Layout, values: &[u128]) -> Vec<u128> {
        let fields = layout.fields.iter().zip(values);
        fields.map(|(field, value)| field.cut(*value)).collect()
    }

    /// Writes `rows` in groups of at most `room` bytes and reads them back.
    fn there_and_back(layout: &'static Layout, rows: &[Vec<u128>], room: usize) {
        let mut group = Group::new(layout);
        let mut written: Vec<(Vec<u8>, Vec<Vec<u128>>)> = Vec::new();
        let mut held = Vec::new();
        let mut seal = |group: &mut Group, held: &mut Vec<Vec<u128>>| {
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
            let mut all = vec![9];
            view.read_all(bytes, &mut all);
            assert_eq!(all, held.concat());
            let mut row = vec![0; layout.fields.len()];
            // On, back, and all over the place.
            let all = 0..held.len();
            let jumps = all.clone().map(|n| n * 7919 % held.len().max(1));
            for at in all.clone().chain(all.clone().rev()).chain(jumps) {
                view.read(bytes, at, &mut row);
                assert_eq!(row, held[at]);
            }
            for at in all {
                for by in [0, 1, -1] {
                    let mut key = held[at][..layout.keys].to_vec();
                    let last = key.last_mut().unwrap();
                    *last = last.saturating_add_signed(by);
                    let up_to = held.iter().filter(|r| r[..layout.keys] <= key[..]).count();
                    assert_eq!(view.up_to(bytes, &key), up_to);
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
            let mut rows: Vec<_> = rows.iter().map(|row| cut(&PLAIN, row)).collect();
            rows.sort();
            rows.dedup_by_key(|row| row[0]);
            there_and_back(&PLAIN, &rows, room);
        }

        #[test]
        fn filling_a_group_is_adding_to_it(
            rows in proptest::collection::vec(proptest::collection::vec(some_number(), 6), 0..80),
        ) {
            let rows: Vec<_> = rows.iter().map(|row| cut(&PLAIN, row)).collect();
            let (mut added, mut filled) = (Group::new(&PLAIN), Group::new(&PLAIN));
            for row in &rows {
                assert!(added.add(row, usize::MAX));
            }
            // Nothing is left of what was in it before.
            filled.fill([[u128::MAX; 6], [0; 6]].into_iter());
            filled.fill(rows.iter().map(|row| *row.first_chunk::<6>().unwrap()));
            let (mut one, mut other) = (Vec::new(), Vec::new());
            added.write(&mut one);
            filled.write(&mut other);
            assert_eq!(filled.len(), rows.len());
            assert_eq!(one, other);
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
                    cut(&THREADED, &[account, place, id, at, amount, before])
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
                    let mut row = vec![0; layout.fields.len()];
                    for at in 0..rows {
                        view.read(&bytes, at, &mut row);
                    }
                    view.up_to(&bytes, &row);
                    view.read_all(&bytes, &mut row);
                }
            }
        }
    }

    #[test]
    fn what_all_rows_share_takes_no_room() {
        let mut group = Group::new(&PLAIN);
        let row = |n: u128| [n + (9 << 90), 3, 3, 3, 3, 3];
        for n in 0..1024 {
            assert!(group.add(&row(n), usize::MAX));
        }
        assert!(!group.add(&row(1024), usize::MAX), "a group ends somewhere");
        let mut out = Vec::new();
        group.write(&mut out);
        // Ten bits for each identifier, and what is said once.
        assert!(out.len() < 1024 * 10 / 8 + 60, "{}", out.len());
    }
}
