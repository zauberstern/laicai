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

use laicai_core::{Digest, Domain, InstrumentId, IssuerId, Ppb, money::allocate};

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
    /// Validates and flattens a graph.
    pub fn build(nodes: BTreeMap<InstrumentId, Node>) -> Result<Graph, GraphError> {
        let ids: Vec<InstrumentId> = nodes.keys().copied().collect();
        let index: BTreeMap<InstrumentId, u32> = ids
            .iter()
            .enumerate()
            .map(|(i, id)| {
                (
                    *id,
                    u32::try_from(i).expect("fewer than 4 billion instruments"),
                )
            })
            .collect();

        let mut parents = vec![Vec::new(); ids.len()];
        for (fund, node) in &nodes {
            if let Node::Fund(parts) = node {
                let mut total: i64 = 0;
                for (child, w) in parts {
                    let Some(&c) = index.get(child) else {
                        return Err(GraphError::UnknownConstituent {
                            fund: *fund,
                            missing: *child,
                        });
                    };
                    if w.0 < 0 {
                        return Err(GraphError::BadWeights(*fund));
                    }
                    total = total.saturating_add(w.0);
                    parents[c as usize].push(index[fund]);
                }
                if total > Ppb::ONE.0 {
                    return Err(GraphError::BadWeights(*fund));
                }
            }
        }
        for p in &mut parents {
            p.sort_unstable();
            p.dedup();
        }

        let order = topological(&ids, &nodes, &index)?;
        let mut flat: Vec<Vec<(IssuerId, i64)>> = vec![Vec::new(); ids.len()];
        for i in order {
            flat[i as usize] = flatten_one(&nodes[&ids[i as usize]], &index, &flat);
        }

        let mut graph = Graph {
            nodes,
            index,
            ids,
            flat_offsets: Vec::new(),
            flat_issuers: Vec::new(),
            flat_weights: Vec::new(),
            flat_slots: Vec::new(),
            slots: Vec::new(),
            parents,
            digest: Digest::ZERO,
        };
        graph.pack(&flat);
        graph.digest = graph.compute_digest();
        Ok(graph)
    }

    fn pack(&mut self, flat: &[Vec<(IssuerId, i64)>]) {
        self.slots = flat.iter().flatten().map(|(i, _)| *i).collect();
        self.slots.sort_unstable();
        self.slots.dedup();
        self.flat_offsets = Vec::with_capacity(flat.len() + 1);
        self.flat_offsets.push(0);
        for leaves in flat {
            for (issuer, w) in leaves {
                self.flat_issuers.push(*issuer);
                self.flat_weights.push(*w);
                let slot = self.slots.binary_search(issuer).expect("collected above");
                self.flat_slots
                    .push(u32::try_from(slot).expect("slot fits u32"));
            }
            let end = u32::try_from(self.flat_issuers.len()).expect("leaf count fits u32");
            self.flat_offsets.push(end);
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
        let order = topological(&self.ids, &self.nodes, &self.index).expect("validated at build");
        let mut values: Vec<Option<S::T>> = vec![None; self.ids.len()];
        for i in order {
            let v = match &self.nodes[&self.ids[i as usize]] {
                Node::Leaf(issuer) => leaf(*issuer),
                Node::Fund(parts) => parts.iter().fold(S::zero(), |acc, (c, w)| {
                    let child = values[self.index[c] as usize].clone().expect("child first");
                    S::add(acc, S::mul(S::edge(*w), child))
                }),
            };
            values[i as usize] = Some(v);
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

/// Kahn's algorithm, children before parents. Ties are broken by dense
/// index, so the order is a pure function of the graph.
fn topological(
    ids: &[InstrumentId],
    nodes: &BTreeMap<InstrumentId, Node>,
    index: &BTreeMap<InstrumentId, u32>,
) -> Result<Vec<u32>, GraphError> {
    let n = ids.len();
    let mut pending_children = vec![0usize; n];
    let mut parents: Vec<Vec<u32>> = vec![Vec::new(); n];
    for (i, id) in ids.iter().enumerate() {
        if let Node::Fund(parts) = &nodes[id] {
            pending_children[i] = parts.len();
            for (c, _) in parts {
                parents[index[c] as usize].push(u32::try_from(i).expect("index fits"));
            }
        }
    }
    let mut ready: std::collections::BTreeSet<u32> = (0..n)
        .filter(|i| pending_children[*i] == 0)
        .map(|i| u32::try_from(i).expect("index fits"))
        .collect();
    let mut order = Vec::with_capacity(n);
    while let Some(i) = ready.pop_first() {
        order.push(i);
        for &p in &parents[i as usize] {
            pending_children[p as usize] -= 1;
            if pending_children[p as usize] == 0 {
                ready.insert(p);
            }
        }
    }
    if order.len() < n {
        return Err(GraphError::Cycle(ring(
            ids,
            nodes,
            index,
            &pending_children,
            &parents,
        )));
    }
    Ok(order)
}

/// The funds to blame for a cycle. Everything that holds a ring, at any
/// remove, is stuck behind it, and naming all of that sends whoever
/// reads the refusal to a dozen funds that are fine. What is left once
/// the stuck funds nobody stuck holds are taken away, and then the ones
/// only they held, is the ring itself and anything strung between two
/// rings.
fn ring(
    ids: &[InstrumentId],
    nodes: &BTreeMap<InstrumentId, Node>,
    index: &BTreeMap<InstrumentId, u32>,
    pending_children: &[usize],
    parents: &[Vec<u32>],
) -> Vec<InstrumentId> {
    let mut stuck: Vec<bool> = pending_children.iter().map(|left| *left > 0).collect();
    let mut holders: Vec<usize> = parents
        .iter()
        .map(|held_by| held_by.iter().filter(|p| stuck[**p as usize]).count())
        .collect();
    let mut outside: Vec<usize> = (0..ids.len())
        .filter(|i| stuck[*i] && holders[*i] == 0)
        .collect();
    while let Some(i) = outside.pop() {
        stuck[i] = false;
        let Node::Fund(parts) = &nodes[&ids[i]] else {
            continue;
        };
        for (child, _) in parts {
            let c = index[child] as usize;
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

fn flatten_one(
    node: &Node,
    index: &BTreeMap<InstrumentId, u32>,
    flat: &[Vec<(IssuerId, i64)>],
) -> Vec<(IssuerId, i64)> {
    let parts = match node {
        Node::Leaf(issuer) => return vec![(*issuer, Ppb::ONE.0)],
        Node::Fund(parts) => parts,
    };
    // Exact contributions at scale 10^18 (weight times child weight), summed
    // per issuer, then apportioned back to 10^9 so they total exactly 100%.
    // Gathered and sorted, not kept in a map: a fund of a quarter of a
    // million lines is one sort, not a quarter of a million insertions.
    let mut exact: Vec<(IssuerId, i128)> = Vec::new();
    let mut mapped: i64 = 0;
    for (child, w) in parts {
        mapped += w.0;
        let leaves = &flat[index[child] as usize];
        exact.extend(
            leaves
                .iter()
                .map(|(issuer, cw)| (*issuer, i128::from(w.0) * i128::from(*cw))),
        );
    }
    let residual = Ppb::ONE.0 - mapped;
    if residual > 0 {
        exact.push((
            IssuerId::UNMAPPED,
            i128::from(residual) * i128::from(Ppb::ONE.0),
        ));
    }
    exact.sort_unstable_by_key(|(issuer, _)| *issuer);
    exact.dedup_by(|later, kept| {
        let same = later.0 == kept.0;
        if same {
            kept.1 += later.1;
        }
        same
    });
    exact.retain(|(_, v)| *v != 0);
    let issuers: Vec<IssuerId> = exact.iter().map(|(issuer, _)| *issuer).collect();
    let weights: Vec<i64> = exact
        .iter()
        .map(|(_, v)| i64::try_from(*v).expect("sum of products bounded by 10^18"))
        .collect();
    let shares = allocate(i128::from(Ppb::ONE.0), &weights).unwrap_or_default();
    issuers
        .into_iter()
        .zip(shares)
        .filter(|(_, s)| *s != 0)
        .map(|(i, s)| (i, i64::try_from(s).expect("share of 10^9 fits i64")))
        .collect()
}
