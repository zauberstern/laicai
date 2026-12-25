//! What every part of the market race shares: the file of asks, and the
//! digest that says two engines traded the same.

use std::io::{self, Read, Write};

/// One ask of a market, as the race file holds it: 32 bytes, little end
/// first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Op {
    pub kind: Kind,
    /// `true` buys.
    pub buy: bool,
    pub instrument: u16,
    /// In thousandths of a dollar, 1 to 999.
    pub price: u32,
    /// In hundredths of a share.
    pub quantity: u64,
    /// The order's own number, or for a cancellation the order's it cancels.
    pub id: u64,
    pub trader: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Trades what it can and waits with the rest. The flow never sends one
    /// that trades.
    Limit,
    /// Trades what it can and drops the rest.
    Take,
    Cancel,
}

pub const OP_BYTES: usize = 32;

impl Op {
    pub fn write(&self, out: &mut impl Write) -> io::Result<()> {
        let mut b = [0u8; OP_BYTES];
        b[0] = match self.kind {
            Kind::Limit => 0,
            Kind::Take => 1,
            Kind::Cancel => 2,
        };
        b[1] = u8::from(self.buy);
        b[2..4].copy_from_slice(&self.instrument.to_le_bytes());
        b[4..8].copy_from_slice(&self.price.to_le_bytes());
        b[8..16].copy_from_slice(&self.quantity.to_le_bytes());
        b[16..24].copy_from_slice(&self.id.to_le_bytes());
        b[24..28].copy_from_slice(&self.trader.to_le_bytes());
        out.write_all(&b)
    }

    pub fn read(b: &[u8]) -> Op {
        let kind = match b[0] {
            0 => Kind::Limit,
            1 => Kind::Take,
            _ => Kind::Cancel,
        };
        Op {
            kind,
            buy: b[1] == 1,
            instrument: u16::from_le_bytes([b[2], b[3]]),
            price: u32::from_le_bytes(b[4..8].try_into().unwrap()),
            quantity: u64::from_le_bytes(b[8..16].try_into().unwrap()),
            id: u64::from_le_bytes(b[16..24].try_into().unwrap()),
            trader: u32::from_le_bytes(b[24..28].try_into().unwrap()),
        }
    }
}

/// The first `most` asks of a file.
pub fn load(path: &str, most: usize) -> io::Result<Vec<Op>> {
    let mut bytes = Vec::new();
    let most = most.saturating_mul(OP_BYTES) as u64;
    std::fs::File::open(path)?
        .take(most)
        .read_to_end(&mut bytes)?;
    Ok(bytes.chunks_exact(OP_BYTES).map(Op::read).collect())
}

/// Every trade, folded into one number: FNV-1a over four 64-bit words a
/// trade, kept for each instrument apart and folded together at the end.
/// Two engines with the same digest matched the same orders at the same
/// prices for the same quantities, in the same order within every
/// instrument. Across instruments no order is asked for, so that an engine
/// may work on several at once.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Digest {
    per: Vec<u64>,
    pub trades: u64,
    pub quantity: u64,
}

const FNV: u64 = 0xcbf2_9ce4_8422_2325;
const PRIME: u64 = 0x0000_0100_0000_01b3;

/// Something trades are told to.
pub trait Tally {
    fn trade(&mut self, instrument: u16, maker: u64, taker: u64, price: u64, quantity: u64);
}

/// The digest of one instrument.
#[derive(Clone, Debug)]
pub struct Line {
    hash: u64,
    trades: u64,
    quantity: u64,
}

impl Default for Line {
    fn default() -> Line {
        Line {
            hash: FNV,
            trades: 0,
            quantity: 0,
        }
    }
}

impl Tally for Line {
    #[inline]
    fn trade(&mut self, _: u16, maker: u64, taker: u64, price: u64, quantity: u64) {
        for word in [maker, taker, price, quantity] {
            self.hash = (self.hash ^ word).wrapping_mul(PRIME);
        }
        self.trades += 1;
        self.quantity = self.quantity.wrapping_add(quantity);
    }
}

impl Tally for Digest {
    #[inline]
    fn trade(&mut self, instrument: u16, maker: u64, taker: u64, price: u64, quantity: u64) {
        Digest::trade(self, instrument, maker, taker, price, quantity);
    }
}

impl Digest {
    /// Takes in all that one instrument traded.
    pub fn put(&mut self, at: usize, line: &Line) {
        if line.trades == 0 {
            return;
        }
        if self.per.len() <= at {
            self.per.resize(at + 1, FNV);
        }
        self.per[at] = line.hash;
        self.trades += line.trades;
        self.quantity = self.quantity.wrapping_add(line.quantity);
    }

    #[inline]
    pub fn trade(&mut self, instrument: u16, maker: u64, taker: u64, price: u64, quantity: u64) {
        let at = usize::from(instrument);
        if self.per.len() <= at {
            self.per.resize(at + 1, FNV);
        }
        let mut hash = self.per[at];
        for word in [maker, taker, price, quantity] {
            hash = (hash ^ word).wrapping_mul(PRIME);
        }
        self.per[at] = hash;
        self.trades += 1;
        self.quantity = self.quantity.wrapping_add(quantity);
    }

    /// Takes in what another worker saw. No instrument is in both.
    pub fn absorb(&mut self, other: &Digest) {
        if self.per.len() < other.per.len() {
            self.per.resize(other.per.len(), FNV);
        }
        for (mine, theirs) in self.per.iter_mut().zip(&other.per) {
            if *theirs != FNV {
                *mine = *theirs;
            }
        }
        self.trades += other.trades;
        self.quantity = self.quantity.wrapping_add(other.quantity);
    }

    pub fn hash(&self) -> u64 {
        let mut all = FNV;
        for (instrument, hash) in self.per.iter().enumerate() {
            all = (all ^ instrument as u64).wrapping_mul(PRIME);
            all = (all ^ hash).wrapping_mul(PRIME);
        }
        all
    }
}

pub const MAKERS: u64 = 1_000;
pub const TAKERS: u64 = 100;

/// Who sent the limit order with this number: one of the makers, spread
/// over all of them.
#[inline]
pub fn maker(id: u64) -> u32 {
    (1 + (id.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 40) % MAKERS) as u32
}

/// Who sent the taking order with this number. Takers never wait, and
/// makers never take, so nobody can meet their own order and the engines'
/// different rules for that never come up.
#[inline]
pub fn taker(id: u64) -> u32 {
    (MAKERS + 1 + id % TAKERS) as u32
}

/// Times in nanoseconds, counted in buckets a sixteenth of a power of two
/// wide.
pub struct Times {
    buckets: Vec<u64>,
    pub max: u64,
    pub count: u64,
}

impl Default for Times {
    fn default() -> Times {
        Times {
            buckets: vec![0; 64 * 16],
            max: 0,
            count: 0,
        }
    }
}

impl Times {
    #[inline]
    pub fn add(&mut self, nanos: u64) {
        let n = nanos.max(1);
        let top = 63 - n.leading_zeros() as usize;
        let sub = if top >= 4 {
            (n >> (top - 4)) as usize & 15
        } else {
            0
        };
        self.buckets[top * 16 + sub] += 1;
        self.max = self.max.max(nanos);
        self.count += 1;
    }

    /// The time that `per_mille` of a thousand were at or under.
    pub fn at(&self, per_mille: u64, of: u64) -> u64 {
        let want = (self.count * per_mille).div_ceil(of).max(1);
        let mut seen = 0;
        for (i, n) in self.buckets.iter().enumerate() {
            seen += n;
            if seen >= want {
                let (top, sub) = (i / 16, i % 16);
                let low = if top >= 4 {
                    (16 + sub as u64) << (top - 4)
                } else {
                    1 << top
                };
                return low;
            }
        }
        self.max
    }
}
