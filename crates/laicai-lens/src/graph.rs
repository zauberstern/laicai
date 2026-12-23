//! The holdings graph and its flattening.
//!
//! A fund holds instruments; some of those instruments are funds again. The
//! question every wealth report asks ("how much Apple do we *really* own?")
//! is a walk down that graph from each holding to the issuers at its leaves.
//! Written as linear algebra, with `W` the weighted adjacency matrix and `p`
//! the direct holdings, total exposure is `x = p + Wᵀx`, solved exactly by
//! one pass in topological order (Kepner and Gilbert, *Graph Algorithms in
//! the Language of Linear Algebra*, ch. 1-3).
//!
//! We precompute that pass once per graph: every instrument is *flattened*
//! into its list of `(issuer, weight)` leaves. Weights stay integers in parts
//! per billion, and each instrument's flattened weights are apportioned with
//! the largest-remainder method so they sum to exactly one billion. Nothing
//! is lost to rounding: weight a fund does not account for is assigned to
//! [`IssuerId::UNMAPPED`], visibly, instead of being dropped.
//!
//! Storage is compressed sparse row in structure-of-arrays form, so the hot
//! loop over a holding's leaves reads two flat, contiguous arrays.

use std::collections::BTreeMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use laicai_core::{Digest, Domain, InstrumentId, IssuerId, Ppb};

/// What an instrument is, as far as look-through cares.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Node {
    /// A direct claim on one issuer: a share, a bond, a deposit.
    Leaf(IssuerId),
    /// A basket of other instruments with their weights. Weights may sum to
    /// less than 100%; the remainder is unmapped, never ignored.
    Fund(Vec<(InstrumentId, Ppb)>),
}

/// Why a graph was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GraphError {
    /// Funds that (directly or not) hold themselves. Real data does this when
    /// a vendor file is wrong; we name the culprits instead of looping.
    Cycle(Vec<InstrumentId>),
    /// A fund names an instrument the graph does not define.
    UnknownConstituent {
        /// The fund.
        fund: InstrumentId,
        /// What it pointed at.
        missing: InstrumentId,
    },
    /// A fund's weights are negative or add up to more than 100%.
    BadWeights(InstrumentId),
}

/// A validated, flattened holdings graph.
#[derive(Clone, Debug)]
pub struct Graph {
    nodes: BTreeMap<InstrumentId, Node>,
    /// Dense index of each instrument into the CSR arrays.
    index: BTreeMap<InstrumentId, u32>,
    /// Instruments by dense index.
    ids: Vec<InstrumentId>,
    /// `flat_offsets[i]..flat_offsets[i + 1]` are instrument `i`'s leaves.
    flat_offsets: Vec<u32>,
    flat_issuers: Vec<IssuerId>,
    flat_weights: Vec<i64>,
    /// Each leaf's issuer as a dense slot, for the accumulation kernel.
    flat_slots: Vec<u32>,
    /// Issuers by slot.
    slots: Vec<IssuerId>,
    /// Instruments whose flattening reads instrument `i`: the reverse edges,
    /// used to find what an edit to one fund invalidates.
    parents: Vec<Vec<u32>>,
    /// Every instrument, after all it holds.
    order: Vec<u32>,
    digest: Digest,
}

/// Working space for [`Graph::exposure`], reused from one portfolio to the
/// next so that a query allocates nothing.
#[derive(Clone, Debug, Default)]
pub struct Sparse {
    acc: Vec<i128>,
    written: Vec<bool>,
    touched: Vec<u32>,
}

impl Sparse {
    /// Space for portfolios over `graph`.
    pub fn new(graph: &Graph) -> Sparse {
        let mut scratch = Sparse::default();
        scratch.clear(graph.slots.len());
        scratch
    }

    /// Forgets the last portfolio, at the cost of the slots it touched.
    fn clear(&mut self, slots: usize) {
        for slot in self.touched.drain(..) {
            self.acc[slot as usize] = 0;
            self.written[slot as usize] = false;
        }
        self.acc.resize(slots, 0);
        self.written.resize(slots, false);
    }

    fn add(&mut self, slot: u32, by: i128) {
        if !self.written[slot as usize] {
            self.written[slot as usize] = true;
            self.touched.push(slot);
        }
        self.acc[slot as usize] += by;
    }
}

impl Graph {
    /// Validates and flattens a graph, on as many cores as there are.
    pub fn build(nodes: BTreeMap<InstrumentId, Node>) -> Result<Graph, GraphError> {
        Graph::build_on(nodes, 0)
    }

    /// The same with `workers` threads; zero means one per available core.
    /// The graph does not depend on how many there are.
    pub fn build_on(
        nodes: BTreeMap<InstrumentId, Node>,
        workers: usize,
    ) -> Result<Graph, GraphError> {
        let ids: Vec<InstrumentId> = nodes.keys().copied().collect();
        let edges = Edges::resolve(&ids, &nodes)?;
        let mut parents = edges.parents();
        let levels = levels(&ids, &edges, &parents)?;
        for held_by in &mut parents {
            held_by.dedup();
        }

        let leaves = nodes.values().filter_map(|node| match node {
            Node::Leaf(issuer) => Some(*issuer),
            Node::Fund(_) => None,
        });
        let mut slots: Vec<IssuerId> = leaves.chain([IssuerId::UNMAPPED]).collect();
        slots.sort_unstable();
        slots.dedup();
        let slot = |issuer| dense(slots.binary_search(&issuer).expect("collected above"));
        let flat: Vec<OnceLock<Leaves>> = nodes
            .values()
            .map(|node| match node {
                Node::Leaf(issuer) => vec![(slot(*issuer), Ppb::ONE.0)].into(),
                Node::Fund(_) => OnceLock::new(),
            })
            .collect();
        let work = Flatten {
            edges: &edges,
            flat: &flat,
            slots: slots.len(),
            unmapped: slot(IssuerId::UNMAPPED),
        };
        work.run(&levels, workers);

        let mut graph = Graph {
            index: ids.iter().copied().zip(0..).collect(),
            nodes,
            ids,
            flat_offsets: Vec::new(),
            flat_issuers: Vec::new(),
            flat_weights: Vec::new(),
            flat_slots: Vec::new(),
            slots,
            parents,
            order: levels.concat(),
            digest: Digest::ZERO,
        };
        graph.pack(flat);
        graph.digest = graph.compute_digest();
        Ok(graph)
    }

    fn pack(&mut self, flat: Vec<OnceLock<Leaves>>) {
        let done = |leaves: OnceLock<Leaves>| leaves.into_inner().expect("every level is done");
        let flat: Vec<Leaves> = flat.into_iter().map(done).collect();
        let count = flat.iter().map(Vec::len).sum();
        self.flat_offsets = Vec::with_capacity(flat.len() + 1);
        self.flat_issuers = Vec::with_capacity(count);
        self.flat_weights = Vec::with_capacity(count);
        self.flat_slots = Vec::with_capacity(count);
        self.flat_offsets.push(0);
        for leaves in &flat {
            for (slot, w) in leaves {
                self.flat_issuers.push(self.slots[*slot as usize]);
                self.flat_weights.push(*w);
                self.flat_slots.push(*slot);
            }
            self.flat_offsets.push(dense(self.flat_issuers.len()));
        }
        // It was given a slot, the last one, in case a fund needed it.
        if !self.flat_issuers.contains(&IssuerId::UNMAPPED) {
            self.slots.pop();
        }
    }

    fn compute_digest(&self) -> Digest {
        let mut h = Domain::Graph.hasher();
        for (id, node) in &self.nodes {
            h.update(&id.0.to_le_bytes());
            match node {
                Node::Leaf(issuer) => {
                    h.update(&[0]);
                    h.update(&issuer.0.to_le_bytes());
                }
                Node::Fund(parts) => {
                    h.update(&[1]);
                    h.update(&(parts.len() as u64).to_le_bytes());
                    for (c, w) in parts {
                        h.update(&c.0.to_le_bytes());
                        h.update(&w.0.to_le_bytes());
                    }
                }
            }
        }
        Digest(*h.finalize().as_bytes())
    }

    /// A digest of the graph's definition. Two graphs with the same digest
    /// flatten identically.
    pub fn digest(&self) -> Digest {
        self.digest
    }

    /// The node for an instrument.
    pub fn node(&self, id: InstrumentId) -> Option<&Node> {
        self.nodes.get(&id)
    }

    /// Every node, by instrument.
    pub fn nodes(&self) -> &BTreeMap<InstrumentId, Node> {
        &self.nodes
    }

    /// An instrument's flattened leaves as two parallel slices: issuers and
    /// weights in parts per billion. Empty if the instrument is unknown.
    pub fn leaves(&self, id: InstrumentId) -> (&[IssuerId], &[i64]) {
        match self.index.get(&id) {
            Some(&i) => {
                let lo = self.flat_offsets[i as usize] as usize;
                let hi = self.flat_offsets[i as usize + 1] as usize;
                (&self.flat_issuers[lo..hi], &self.flat_weights[lo..hi])
            }
            None => (&[], &[]),
        }
    }

    /// An instrument's leaves as the batch kernel wants them: issuer slots
    /// and weights. `None` if the graph does not know the instrument.
    pub(crate) fn row(&self, id: InstrumentId) -> Option<(&[u32], &[i64])> {
        let i = *self.index.get(&id)? as usize;
        let (lo, hi) = (
            self.flat_offsets[i] as usize,
            self.flat_offsets[i + 1] as usize,
        );
        Some((&self.flat_slots[lo..hi], &self.flat_weights[lo..hi]))
    }

    /// Issuers in slot order; `accumulate` writes exposure to `slots()[k]`
    /// into `acc[k]`.
    pub fn slots(&self) -> &[IssuerId] {
        &self.slots
    }

    /// The hot loop: adds `value × weight` for every leaf of every holding
    /// into a dense accumulator indexed by issuer slot. No allocation, no
    /// hashing, two sequential reads per leaf; the accumulator for a few
    /// thousand issuers sits in L1/L2. Holdings of instruments the graph
    /// does not know are skipped, and returned as their total value so the
    /// caller can book them as unmapped.
    ///
    /// # Panics
    ///
    /// If `acc` is shorter than `slots()`.
    pub fn accumulate(&self, holdings: &[(InstrumentId, i128)], acc: &mut [i128]) -> i128 {
        assert!(
            acc.len() >= self.slots.len(),
            "accumulator smaller than issuer slots"
        );
        let mut unknown = 0;
        for (inst, value) in holdings {
            let Some(&i) = self.index.get(inst) else {
                unknown += value;
                continue;
            };
            let lo = self.flat_offsets[i as usize] as usize;
            let hi = self.flat_offsets[i as usize + 1] as usize;
            for (slot, w) in self.flat_slots[lo..hi]
                .iter()
                .zip(&self.flat_weights[lo..hi])
            {
                acc[*slot as usize] += value * i128::from(*w);
            }
        }
        unknown
    }

    /// One portfolio's exposure by issuer, touching only the issuers it
    /// reaches.
    ///
    /// `accumulate` leaves its caller to read an accumulator as wide as
    /// the graph. That is the right trade for a few thousand issuers and
    /// the wrong one for a market of them, where a client reaches a few
    /// thousand out of hundreds of thousands and reading the rest costs
    /// more than the arithmetic. This remembers which slots it wrote and
    /// yields those, in the order first reached. Holdings of instruments
    /// the graph does not know come back under [`IssuerId::UNMAPPED`].
    pub fn exposure<'a>(
        &'a self,
        holdings: &[(InstrumentId, i128)],
        scratch: &'a mut Sparse,
    ) -> impl Iterator<Item = (IssuerId, i128)> + 'a {
        scratch.clear(self.slots.len());
        let mut unknown = 0;
        for (inst, value) in holdings {
            let Some((slots, weights)) = self.row(*inst) else {
                unknown += value;
                continue;
            };
            for (slot, w) in slots.iter().zip(weights) {
                scratch.add(*slot, value * i128::from(*w));
            }
        }
        let unknown = unknown * i128::from(Ppb::ONE.0);
        let unmapped = self.slots.binary_search(&IssuerId::UNMAPPED).ok();
        let beside = match unmapped {
            Some(slot) => {
                scratch.add(u32::try_from(slot).expect("slot fits u32"), unknown);
                None
            }
            None => Some((IssuerId::UNMAPPED, unknown)),
        };
        let Sparse { acc, touched, .. } = &*scratch;
        touched
            .iter()
            .map(|slot| (self.slots[*slot as usize], acc[*slot as usize]))
            .chain(beside)
            .filter(|(_, scaled)| *scaled != 0)
    }

    /// Number of instruments.
    pub fn len(&self) -> usize {
        self.ids.len()
    }

    /// True if the graph has no instruments.
    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    /// Total flattened leaves across all instruments.
    pub fn leaf_count(&self) -> usize {
        self.flat_issuers.len()
    }

    /// `changed` and every instrument whose flattening depends on it.
    pub fn dependents(&self, changed: &[InstrumentId]) -> Vec<InstrumentId> {
        let mut seen = vec![false; self.ids.len()];
        let mut stack: Vec<u32> = changed
            .iter()
            .filter_map(|c| self.index.get(c).copied())
            .collect();
        while let Some(i) = stack.pop() {
            if std::mem::replace(&mut seen[i as usize], true) {
                continue;
            }
            stack.extend(self.parents[i as usize].iter().copied());
        }
        seen.iter()
            .enumerate()
            .filter(|(_, s)| **s)
            .map(|(i, _)| self.ids[i])
            .collect()
    }

    /// Propagates a value up the graph through any semiring: each leaf gets
    /// `leaf(issuer)`, and each fund the semiring sum over its constituents
    /// of `edge(weight) ⊗ child`. Exposure is the (+, ×) case, done by
    /// [`Graph::leaves`]; this is for the others, such as "does this fund
    /// contain an excluded issuer at any depth?" (Boolean or, and).
    pub fn propagate<S: Semiring>(
        &self,
        leaf: impl Fn(IssuerId) -> S::T,
    ) -> BTreeMap<InstrumentId, S::T> {
        let mut values: Vec<Option<S::T>> = vec![None; self.ids.len()];
        for i in &self.order {
            let v = match &self.nodes[&self.ids[*i as usize]] {
                Node::Leaf(issuer) => leaf(*issuer),
                Node::Fund(parts) => parts.iter().fold(S::zero(), |acc, (c, w)| {
                    let child = values[self.index[c] as usize].clone().expect("child first");
                    S::add(acc, S::mul(S::edge(*w), child))
                }),
            };
            values[*i as usize] = Some(v);
        }
        self.ids
            .iter()
            .copied()
            .zip(values.into_iter().map(|v| v.expect("all visited")))
            .collect()
    }
}

/// An algebra for pushing values up the graph. Kepner and Gilbert's point is
/// that one traversal serves every question whose answer composes this way.
pub trait Semiring {
    /// The values propagated.
    type T: Clone;
    /// Identity of `add`.
    fn zero() -> Self::T;
    /// Combines siblings.
    fn add(a: Self::T, b: Self::T) -> Self::T;
    /// Combines an edge with the value below it.
    fn mul(edge: Self::T, child: Self::T) -> Self::T;
    /// Lifts an edge weight into the algebra.
    fn edge(w: Ppb) -> Self::T;
}

/// The Boolean semiring (or, and): "is there a path to a marked leaf through
/// edges of positive weight?"
#[derive(Debug)]
pub struct Reaches;

impl Semiring for Reaches {
    type T = bool;
    fn zero() -> bool {
        false
    }
    fn add(a: bool, b: bool) -> bool {
        a || b
    }
    fn mul(edge: bool, child: bool) -> bool {
        edge && child
    }
    fn edge(w: Ppb) -> bool {
        w.0 > 0
    }
}

/// An instrument's leaves while they are worked out: slots and weights.
type Leaves = Vec<(u32, i64)>;

fn dense(i: usize) -> u32 {
    u32::try_from(i).expect("fewer than 4 billion instruments and leaves")
}

/// What each fund holds, by dense index, in one array.
struct Edges {
    offsets: Vec<usize>,
    to: Vec<(u32, i64)>,
}

impl Edges {
    /// Looks every constituent up once, and refuses what cannot be a fund.
    fn resolve(
        ids: &[InstrumentId],
        nodes: &BTreeMap<InstrumentId, Node>,
    ) -> Result<Edges, GraphError> {
        // Numbers given out in turn need no search, only a table.
        let most = ids.last().map_or(0, |id| id.0 as usize);
        let mut table = Vec::new();
        if most / 4 <= ids.len() {
            table.resize(most + 1, None);
            for (i, id) in ids.iter().enumerate() {
                table[id.0 as usize] = Some(dense(i));
            }
        }
        let place = |id: InstrumentId| {
            if table.is_empty() {
                ids.binary_search(&id).ok().map(dense)
            } else {
                *table.get(id.0 as usize)?
            }
        };
        let mut edges = Edges {
            offsets: vec![0],
            to: Vec::new(),
        };
        for (fund, node) in nodes {
            if let Node::Fund(parts) = node {
                let mut total: i64 = 0;
                for (child, w) in parts {
                    let Some(c) = place(*child) else {
                        return Err(GraphError::UnknownConstituent {
                            fund: *fund,
                            missing: *child,
                        });
                    };
                    if w.0 < 0 {
                        return Err(GraphError::BadWeights(*fund));
                    }
                    total = total.saturating_add(w.0);
                    edges.to.push((c, w.0));
                }
                if total > Ppb::ONE.0 {
                    return Err(GraphError::BadWeights(*fund));
                }
            }
            edges.offsets.push(edges.to.len());
        }
        Ok(edges)
    }

    fn of(&self, i: usize) -> &[(u32, i64)] {
        &self.to[self.offsets[i]..self.offsets[i + 1]]
    }

    fn len(&self) -> usize {
        self.offsets.len() - 1
    }

    /// Who holds each instrument, in order, once for every time they do.
    fn parents(&self) -> Vec<Vec<u32>> {
        let mut parents = vec![Vec::new(); self.len()];
        for i in 0..self.len() {
            for (child, _) in self.of(i) {
                parents[*child as usize].push(dense(i));
            }
        }
        parents
    }
}

/// Kahn's algorithm, a level at a time: everything in a level holds only
/// what is in the levels before it, so a level can be worked out in any
/// order and by any number of threads.
fn levels(
    ids: &[InstrumentId],
    edges: &Edges,
    parents: &[Vec<u32>],
) -> Result<Vec<Vec<u32>>, GraphError> {
    let mut pending: Vec<usize> = (0..edges.len()).map(|i| edges.of(i).len()).collect();
    let mut level: Vec<u32> = (0..pending.len())
        .filter(|i| pending[*i] == 0)
        .map(dense)
        .collect();
    let mut levels = Vec::new();
    let mut ordered = 0;
    while !level.is_empty() {
        ordered += level.len();
        let mut next = Vec::new();
        for i in &level {
            for p in &parents[*i as usize] {
                pending[*p as usize] -= 1;
                if pending[*p as usize] == 0 {
                    next.push(*p);
                }
            }
        }
        levels.push(std::mem::replace(&mut level, next));
    }
    if ordered < ids.len() {
        return Err(GraphError::Cycle(ring(ids, edges, &pending, parents)));
    }
    Ok(levels)
}

/// The funds to blame for a cycle. Everything that holds a ring, at any
/// remove, is stuck behind it, and naming all of that sends whoever
/// reads the refusal to a dozen funds that are fine. What is left once
/// the stuck funds nobody stuck holds are taken away, and then the ones
/// only they held, is the ring itself and anything strung between two
/// rings.
fn ring(
    ids: &[InstrumentId],
    edges: &Edges,
    pending: &[usize],
    parents: &[Vec<u32>],
) -> Vec<InstrumentId> {
    let mut stuck: Vec<bool> = pending.iter().map(|left| *left > 0).collect();
    let mut holders: Vec<usize> = parents
        .iter()
        .map(|held_by| held_by.iter().filter(|p| stuck[**p as usize]).count())
        .collect();
    let mut outside: Vec<usize> = (0..ids.len())
        .filter(|i| stuck[*i] && holders[*i] == 0)
        .collect();
    while let Some(i) = outside.pop() {
        stuck[i] = false;
        for (child, _) in edges.of(i) {
            let c = *child as usize;
            if stuck[c] {
                holders[c] -= 1;
                if holders[c] == 0 {
                    outside.push(c);
                }
            }
        }
    }
    (0..ids.len())
        .filter(|i| stuck[*i])
        .map(|i| ids[i])
        .collect()
}

/// Constituents a level needs before a second thread is worth starting.
const SHARED: usize = 4096;

/// The flattening of every fund.
struct Flatten<'a> {
    edges: &'a Edges,
    /// Each instrument's leaves, once its level is done.
    flat: &'a [OnceLock<Leaves>],
    slots: usize,
    unmapped: u32,
}

/// What one thread adds up in: a total for every slot, zero unless the slot
/// is among `touched`.
struct Scratch {
    totals: Vec<u64>,
    touched: Vec<u32>,
    rest: Vec<(u64, usize)>,
}

impl Scratch {
    fn new(slots: usize) -> Scratch {
        Scratch {
            totals: vec![0; slots],
            touched: Vec::new(),
            rest: Vec::new(),
        }
    }

    fn add(&mut self, slot: u32, by: u64) {
        let total = &mut self.totals[slot as usize];
        if *total == 0 && by != 0 {
            self.touched.push(slot);
        }
        *total += by;
    }
}

impl Flatten<'_> {
    fn run(&self, levels: &[Vec<u32>], workers: usize) {
        let workers = match workers {
            0 => thread::available_parallelism().map_or(1, usize::from),
            n => n,
        };
        let mut scratch = vec![Scratch::new(self.slots)];
        for level in levels {
            let is_fund = |i: &&u32| self.flat[**i as usize].get().is_none();
            let mut funds: Vec<u32> = level.iter().filter(is_fund).copied().collect();
            let size = |i: &u32| self.edges.of(*i as usize).len();
            if workers == 1 || funds.iter().map(size).sum::<usize>() < SHARED {
                for i in funds {
                    self.one(i, &mut scratch[0]);
                }
                continue;
            }
            // The largest first, so that nobody begins one as the others
            // finish.
            funds.sort_unstable_by_key(|i| std::cmp::Reverse(size(i)));
            scratch.resize_with(workers, || Scratch::new(self.slots));
            let next = AtomicUsize::new(0);
            thread::scope(|scope| {
                for scratch in &mut scratch {
                    let (next, funds) = (&next, &funds);
                    scope.spawn(move || {
                        while let Some(i) = funds.get(next.fetch_add(1, Ordering::Relaxed)) {
                            self.one(*i, scratch);
                        }
                    });
                }
            });
        }
    }

    /// Flattens one fund, whose constituents are flat.
    fn one(&self, fund: u32, scratch: &mut Scratch) {
        const ONE: u64 = Ppb::ONE.0.unsigned_abs();
        // Exact contributions at scale 10^18, a weight times a child's
        // weight. A child's come to 10^9 and so do the fund's own, with what
        // it leaves out, so the contributions come to 10^18 exactly.
        let mut left_out = ONE;
        for (child, weight) in self.edges.of(fund as usize) {
            let weight = weight.unsigned_abs();
            left_out -= weight;
            let leaves = self.flat[*child as usize].get();
            for (slot, share) in leaves.expect("a level below") {
                scratch.add(*slot, weight * share.unsigned_abs());
            }
        }
        scratch.add(self.unmapped, left_out * ONE);
        let Scratch {
            totals,
            touched,
            rest,
        } = scratch;
        touched.sort_unstable();
        // Back to 10^9 by the largest remainder, as `money::allocate` does.
        let mut left = ONE;
        let mut leaves: Leaves = Vec::with_capacity(touched.len());
        for (at, slot) in touched.drain(..).enumerate() {
            let exact = std::mem::take(&mut totals[slot as usize]);
            let share = exact / ONE;
            left -= share;
            rest.push((exact % ONE, at));
            leaves.push((slot, share.cast_signed()));
        }
        let left = usize::try_from(left).expect("less than one for each leaf");
        if left > 0 {
            // Which have the largest matters, and not in what order.
            let largest = |a: &(u64, usize), b: &(u64, usize)| b.0.cmp(&a.0).then(a.1.cmp(&b.1));
            rest.select_nth_unstable_by(left - 1, largest);
            for (_, at) in &rest[..left] {
                leaves[*at].1 += 1;
            }
        }
        rest.clear();
        leaves.retain(|(_, share)| *share != 0);
        self.flat[fund as usize].set(leaves).expect("once each");
    }
}
