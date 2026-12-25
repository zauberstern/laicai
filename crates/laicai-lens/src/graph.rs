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

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use laicai_core::{Digest, Domain, InstrumentId, IssuerId, Ppb};

use crate::ring::Ring;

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
    /// Funds that hold nothing but each other, or a fund that holds nothing
    /// but itself: there is nothing at the bottom to look through to. All
    /// such funds are named, and none that merely holds one of them.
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
    /// What was corrected is not a fund of this graph.
    NotAFund(InstrumentId),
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
    /// Dense index of each fund, in order: funds are numbered by their
    /// place in it wherever only funds matter.
    funds: Vec<u32>,
    /// The funds that hold each fund, by number: what an edit to one
    /// invalidates.
    holders: Vec<Vec<u32>>,
    /// Every fund by number, after all it holds outside its own ring.
    order: Vec<u32>,
    /// The rings, by number.
    rings: Vec<Vec<u32>>,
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
    ///
    /// # Errors
    ///
    /// See [`GraphError`].
    pub fn build(nodes: BTreeMap<InstrumentId, Node>) -> Result<Graph, GraphError> {
        Graph::build_on(nodes, 0)
    }

    /// The same with `workers` threads; zero means one per available core.
    /// The graph does not depend on how many there are.
    ///
    /// # Errors
    ///
    /// See [`GraphError`].
    pub fn build_on(
        nodes: BTreeMap<InstrumentId, Node>,
        workers: usize,
    ) -> Result<Graph, GraphError> {
        let ids: Vec<InstrumentId> = nodes.keys().copied().collect();
        let leaves = nodes.values().filter_map(|node| match node {
            Node::Leaf(issuer) => Some(*issuer),
            Node::Fund(_) => None,
        });
        let mut slots: Vec<IssuerId> = leaves.chain([IssuerId::UNMAPPED]).collect();
        slots.sort_unstable();
        slots.dedup();

        let workers = match workers {
            0 => thread::available_parallelism().map_or(1, usize::from),
            n => n,
        };
        let mut funds = Vec::new();
        let mut parts = Vec::new();
        // Issuers mostly come in order, and then the next slot is the next
        // issuer's and need not be looked for.
        let mut next = 0;
        let code: Vec<Part> = nodes
            .iter()
            .zip(0..)
            .map(|((id, node), i)| match node {
                Node::Leaf(issuer) => {
                    if slots.get(next) != Some(issuer) {
                        next = slot_of(&slots, *issuer) as usize;
                    }
                    next += 1;
                    Part::issuer(dense(next - 1))
                }
                Node::Fund(holds) => {
                    funds.push(i);
                    parts.push((*id, holds));
                    Part::fund(dense(funds.len() - 1))
                }
            })
            .collect();
        let edges = Edges::resolve(&ids, &code, &parts, workers)?;
        let order = Order::of(&edges).map_err(|closed| {
            let id = |fund: u32| ids[funds[fund as usize] as usize];
            GraphError::Cycle(closed.into_iter().map(id).collect())
        })?;
        let flat = vec![OnceLock::new(); funds.len()];
        let work = Flatten {
            edges: &edges,
            flat: &flat,
            order: &order,
            slots: slots.len(),
            unmapped: slot_of(&slots, IssuerId::UNMAPPED),
        };
        // The digest is of the nodes and waits for nothing.
        let digest = beside(
            workers != 1 && edges.to.len() >= SHARED,
            || digest_of(&nodes),
            || work.run(workers),
        );

        let mut graph = Graph {
            index: ids.iter().copied().zip(0..).collect(),
            nodes,
            flat_offsets: vec![0; ids.len() + 1],
            ids,
            flat_issuers: Vec::new(),
            flat_weights: Vec::new(),
            flat_slots: Vec::new(),
            slots,
            funds,
            holders: order.holders,
            order: order.levels.concat(),
            rings: order.rings,
            digest,
        };
        graph.pack(&flat, &code, workers);
        Ok(graph)
    }

    /// Writes every instrument's leaves out: a fund's from `flat`, an
    /// issuer's from its own slot. With more than one worker the two arrays
    /// are written side by side.
    fn pack(&mut self, flat: &[OnceLock<Leaves>], code: &[Part], workers: usize) {
        let done = |fund: u32| flat[fund as usize].get().expect("every level is done");
        let mut count = 0;
        for (part, end) in code.iter().zip(&mut self.flat_offsets[1..]) {
            count += match part.place() {
                Place::Issuer(_) => 1,
                Place::Fund(fund) => done(fund).len(),
            };
            *end = dense(count);
        }
        let weights = || {
            let mut weights = Vec::with_capacity(count);
            for part in code {
                match part.place() {
                    Place::Issuer(_) => weights.push(Ppb::ONE.0),
                    Place::Fund(fund) => {
                        weights.extend(done(fund).iter().map(|(_, w)| i64::from(*w)));
                    }
                }
            }
            weights
        };
        let mut slots = Vec::with_capacity(count);
        let write = || {
            for part in code {
                match part.place() {
                    Place::Issuer(slot) => slots.push(slot),
                    Place::Fund(fund) => slots.extend(done(fund).iter().map(|(slot, _)| slot)),
                }
            }
        };
        let apart = workers != 1 && count >= SHARED;
        self.flat_weights = beside(apart, weights, write);
        self.flat_slots = slots;
        self.name_slots();
    }

    /// Names the issuer behind each leaf's slot. The last slot is there in
    /// case a fund leaves something out, and goes if none does.
    fn name_slots(&mut self) {
        let issuers = self
            .flat_slots
            .iter()
            .map(|slot| self.slots[*slot as usize]);
        self.flat_issuers = issuers.collect();
        if !self.flat_issuers.contains(&IssuerId::UNMAPPED) {
            self.slots.pop();
        }
    }

    /// Replaces what some funds hold, as a corrected filing does, and works
    /// out again those funds and the ones that hold them, at any remove.
    /// Every other fund's leaves are carried over as they are. The graph is
    /// then the one [`Graph::build`] would give. Returns the funds that were
    /// worked out again.
    ///
    /// # Errors
    ///
    /// See [`GraphError`]. The graph is then as it was.
    pub fn amend(
        &mut self,
        corrected: BTreeMap<InstrumentId, Vec<(InstrumentId, Ppb)>>,
    ) -> Result<Vec<InstrumentId>, GraphError> {
        let mut touched = Vec::new();
        for id in corrected.keys() {
            touched.push(self.fund(*id).ok_or(GraphError::NotAFund(*id))?);
        }
        let touched = self.held_at_any_remove(touched);
        let mut slots = self.slots.clone();
        if slots.last() != Some(&IssuerId::UNMAPPED) {
            slots.push(IssuerId::UNMAPPED);
        }
        // The funds to work out are numbered among themselves, and the
        // others, whose leaves are known, come after them.
        let ours = dense(touched.len());
        let theirs = |fund: u32| match touched.get(fund as usize) {
            Some(fund) => *fund,
            None => fund - ours,
        };
        let place = |id: InstrumentId| {
            let i = *self.index.get(&id)?;
            let Some(fund) = self.fund(id) else {
                return Some(Part::issuer(self.row_at(i).0[0]));
            };
            let again = touched.binary_search(&fund);
            Some(Part::fund(again.map_or(ours + fund, dense)))
        };
        let mut edges = Edges::new();
        for fund in &touched {
            let id = self.ids[self.funds[*fund as usize] as usize];
            let parts = corrected.get(&id).or(match &self.nodes[&id] {
                Node::Fund(parts) => Some(parts),
                Node::Leaf(_) => None,
            });
            edges.add(id, parts.into_iter().flatten(), place)?;
        }
        let named = |closed: Vec<u32>| {
            let id = |fund: u32| self.ids[self.funds[theirs(fund) as usize] as usize];
            GraphError::Cycle(closed.into_iter().map(id).collect())
        };
        let order = Order::of(&edges).map_err(named)?;
        let flat = vec![OnceLock::new(); touched.len() + self.funds.len()];
        for (_, child) in edges.between() {
            if child >= ours {
                flat[child as usize].get_or_init(|| {
                    let (slots, weights) = self.row_at(self.funds[(child - ours) as usize]);
                    let small = weights.iter().map(|w| small(w.unsigned_abs()));
                    slots.iter().copied().zip(small).collect()
                });
            }
        }
        let work = Flatten {
            edges: &edges,
            flat: &flat,
            order: &order,
            slots: slots.len(),
            unmapped: slot_of(&slots, IssuerId::UNMAPPED),
        };
        work.run(1);

        // Nothing can be refused any more.
        self.slots = slots;
        self.splice(&touched, &flat);
        let again = |fund: &u32| touched.binary_search(fund).is_ok();
        for held_by in &mut self.holders {
            held_by.retain(|fund| !again(fund));
        }
        for (fund, child) in edges.between() {
            self.holders[theirs(child) as usize].push(theirs(fund));
        }
        self.order.retain(|fund| !again(fund));
        self.order
            .extend(order.levels.iter().flatten().map(|f| theirs(*f)));
        self.rings.retain(|ring| !again(&ring[0]));
        for ring in &order.rings {
            self.rings.push(ring.iter().map(|f| theirs(*f)).collect());
        }
        self.rings.sort_unstable();
        for (id, parts) in corrected {
            self.nodes.insert(id, Node::Fund(parts));
        }
        self.digest = digest_of(&self.nodes);
        let id = |fund: &u32| self.ids[self.funds[*fund as usize] as usize];
        Ok(touched.iter().map(id).collect())
    }

    /// Puts the leaves of the funds `again` in place of the ones they had,
    /// and moves everything between them along.
    fn splice(&mut self, again: &[u32], flat: &[OnceLock<Leaves>]) {
        let offsets = std::mem::replace(&mut self.flat_offsets, vec![0]);
        let slots = std::mem::take(&mut self.flat_slots);
        let weights = std::mem::take(&mut self.flat_weights);
        let mut done = 0;
        let mut carry = |graph: &mut Graph, to: usize| {
            let from = offsets[done] as usize..offsets[to] as usize;
            let start = graph.flat_slots.len();
            graph.flat_slots.extend_from_slice(&slots[from.clone()]);
            graph.flat_weights.extend_from_slice(&weights[from.clone()]);
            let moved = |end: &u32| dense(start + *end as usize - from.start);
            graph
                .flat_offsets
                .extend(offsets[done + 1..=to].iter().map(moved));
            done = to + 1;
        };
        for (fund, leaves) in again.iter().zip(flat) {
            carry(self, self.funds[*fund as usize] as usize);
            for (slot, w) in leaves.get().expect("every level is done") {
                self.flat_slots.push(*slot);
                self.flat_weights.push(i64::from(*w));
            }
            self.flat_offsets.push(dense(self.flat_slots.len()));
        }
        carry(self, self.ids.len());
        self.name_slots();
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
        self.index.get(&id).map(|i| self.row_at(*i))
    }

    fn row_at(&self, i: u32) -> (&[u32], &[i64]) {
        let i = i as usize;
        let (lo, hi) = (
            self.flat_offsets[i] as usize,
            self.flat_offsets[i + 1] as usize,
        );
        (&self.flat_slots[lo..hi], &self.flat_weights[lo..hi])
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

    /// The number of a fund, if `id` is one.
    fn fund(&self, id: InstrumentId) -> Option<u32> {
        let i = self.index.get(&id)?;
        self.funds.binary_search(i).ok().map(dense)
    }

    /// `funds` and every fund that holds one of them, at any remove, in
    /// order.
    fn held_at_any_remove(&self, funds: Vec<u32>) -> Vec<u32> {
        let mut seen = vec![false; self.funds.len()];
        let mut stack = funds;
        while let Some(fund) = stack.pop() {
            if !std::mem::replace(&mut seen[fund as usize], true) {
                stack.extend(&self.holders[fund as usize]);
            }
        }
        (0..dense(seen.len()))
            .filter(|fund| seen[*fund as usize])
            .collect()
    }

    /// `changed` and every instrument whose flattening depends on it.
    pub fn dependents(&self, changed: &[InstrumentId]) -> Vec<InstrumentId> {
        let mut funds: Vec<u32> = changed.iter().filter_map(|id| self.fund(*id)).collect();
        let known = |id: &&InstrumentId| self.index.contains_key(id) && self.fund(**id).is_none();
        let issuers: BTreeSet<InstrumentId> = changed.iter().filter(known).copied().collect();
        // Who holds an issuer is not kept: there are many times more of
        // those lines than of funds holding funds, and it is seldom asked.
        if !issuers.is_empty() {
            for (fund, i) in (0..).zip(&self.funds) {
                if let Node::Fund(parts) = &self.nodes[&self.ids[*i as usize]]
                    && parts.iter().any(|(child, _)| issuers.contains(child))
                {
                    funds.push(fund);
                }
            }
        }
        let id = |fund: u32| self.ids[self.funds[fund as usize] as usize];
        let mut all: Vec<InstrumentId> =
            self.held_at_any_remove(funds).into_iter().map(id).collect();
        all.extend(issuers);
        all.sort_unstable();
        all
    }

    /// The funds that hold each other, ring by ring, each in order. A fund
    /// that holds itself is a ring of one.
    pub fn rings(&self) -> impl Iterator<Item = Vec<InstrumentId>> + '_ {
        let id = |fund: &u32| self.ids[self.funds[*fund as usize] as usize];
        self.rings
            .iter()
            .map(move |ring| ring.iter().map(id).collect())
    }

    /// The rings that looking through `held` goes round: those with one of
    /// `held` in them, and those that one of `held` holds at any remove.
    pub fn rings_behind(&self, held: &[InstrumentId]) -> Vec<Vec<InstrumentId>> {
        let held: Vec<u32> = held.iter().filter_map(|id| self.fund(*id)).collect();
        self.rings()
            .zip(&self.rings)
            .filter(|(_, ring)| {
                let above = self.held_at_any_remove((*ring).clone());
                held.iter().any(|fund| above.binary_search(fund).is_ok())
            })
            .map(|(named, _)| named)
            .collect()
    }

    /// Propagates a value up the graph through any semiring: each leaf gets
    /// `leaf(issuer)`, and each fund the semiring sum over its constituents
    /// of `edge(weight) ⊗ child`. Exposure is the (+, ×) case, done by
    /// [`Graph::leaves`]; this is for the others, such as "does this fund
    /// contain an excluded issuer at any depth?" (Boolean or, and). In a
    /// ring that is an equation, and [`Semiring::star`] solves it.
    pub fn propagate<S: Semiring>(
        &self,
        leaf: impl Fn(IssuerId) -> S::T,
    ) -> BTreeMap<InstrumentId, S::T> {
        let mut values: BTreeMap<InstrumentId, S::T> = self
            .nodes
            .iter()
            .filter_map(|(id, node)| match node {
                Node::Leaf(issuer) => Some((*id, leaf(*issuer))),
                Node::Fund(_) => None,
            })
            .collect();
        let id = |fund: u32| self.ids[self.funds[fund as usize] as usize];
        for fund in &self.order {
            if values.contains_key(&id(*fund)) {
                continue;
            }
            let ring = self.rings.iter().find(|ring| ring.contains(fund));
            let together = ring.map_or(std::slice::from_ref(fund), Vec::as_slice);
            let together: Vec<InstrumentId> = together.iter().map(|f| id(*f)).collect();
            let solved = self.solve::<S>(&together, &values);
            values.extend(together.into_iter().zip(solved));
        }
        values
    }

    /// The values of funds that may hold each other, given those of all
    /// else they hold (Gauss and Jordan's elimination, with `star` where
    /// they divide).
    fn solve<S: Semiring>(
        &self,
        funds: &[InstrumentId],
        values: &BTreeMap<InstrumentId, S::T>,
    ) -> Vec<S::T> {
        let n = funds.len();
        let mut inside = vec![S::zero(); n * n];
        let mut value = vec![S::zero(); n];
        for (i, fund) in funds.iter().enumerate() {
            let Node::Fund(parts) = &self.nodes[fund] else {
                unreachable!("only funds hold anything")
            };
            for (child, w) in parts.iter().filter(|(_, w)| w.0 != 0) {
                if let Some(known) = values.get(child) {
                    let through = S::mul(S::edge(*w), known.clone());
                    value[i] = S::add(value[i].clone(), through);
                } else {
                    let j = funds.binary_search(child).expect("of the ring");
                    inside[i * n + j] = S::add(inside[i * n + j].clone(), S::edge(*w));
                }
            }
        }
        for k in 0..n {
            let round = S::star(std::mem::replace(&mut inside[k * n + k], S::zero()));
            for cell in &mut inside[k * n..(k + 1) * n] {
                *cell = S::mul(round.clone(), cell.clone());
            }
            value[k] = S::mul(round, value[k].clone());
            for i in (0..n).filter(|i| *i != k) {
                let to = std::mem::replace(&mut inside[i * n + k], S::zero());
                for j in 0..n {
                    let through = S::mul(to.clone(), inside[k * n + j].clone());
                    inside[i * n + j] = S::add(inside[i * n + j].clone(), through);
                }
                value[i] = S::add(value[i].clone(), S::mul(to, value[k].clone()));
            }
        }
        value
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
    /// Lifts an edge weight into the algebra. An edge of no weight is no
    /// edge, and is not asked about.
    fn edge(w: Ppb) -> Self::T;
    /// `1 + a + a² + …`: going round a ring any number of times, and not
    /// at all.
    fn star(a: Self::T) -> Self::T;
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
    fn star(_: bool) -> bool {
        true
    }
}

/// An instrument's leaves while they are worked out: slots and weights.
///
/// A weight is at most one billion, and half the memory is half the wait.
pub(crate) type Leaves = Vec<(u32, u32)>;

/// A share of a fund as [`Leaves`] keeps it.
pub(crate) fn small(share: u64) -> u32 {
    u32::try_from(share).expect("no more than all of it")
}

fn dense(i: usize) -> u32 {
    u32::try_from(i).expect("fewer than 4 billion instruments and leaves")
}

fn slot_of(slots: &[IssuerId], issuer: IssuerId) -> u32 {
    dense(slots.binary_search(&issuer).expect("every issuer has one"))
}

/// Something a fund holds: an issuer by slot or a fund by number, told
/// apart by the top bit.
#[derive(Clone, Copy)]
struct Part(u32);

enum Place {
    Issuer(u32),
    Fund(u32),
}

impl Part {
    const FUND: u32 = 1 << 31;

    fn issuer(slot: u32) -> Part {
        assert!(slot < Part::FUND, "fewer than 2 billion issuers");
        Part(slot)
    }

    fn fund(number: u32) -> Part {
        assert!(number < Part::FUND, "fewer than 2 billion funds");
        Part(number | Part::FUND)
    }

    fn place(self) -> Place {
        if self.0 & Part::FUND == 0 {
            Place::Issuer(self.0)
        } else {
            Place::Fund(self.0 & !Part::FUND)
        }
    }
}

/// What each fund holds, by number, in one array.
struct Edges {
    offsets: Vec<usize>,
    to: Vec<(Part, u64)>,
    /// The funds each fund holds, once for every time it does, again.
    inner_offsets: Vec<usize>,
    inner: Vec<u32>,
}

impl Edges {
    fn new() -> Edges {
        Edges {
            offsets: vec![0],
            to: Vec::new(),
            inner_offsets: vec![0],
            inner: Vec::new(),
        }
    }

    /// Puts the funds of `more` after these.
    fn append(&mut self, more: &Edges) {
        let (from, inner_from) = (self.to.len(), self.inner.len());
        self.to.extend(&more.to);
        self.inner.extend(&more.inner);
        let ends = more.offsets[1..].iter().map(|end| from + end);
        self.offsets.extend(ends);
        let ends = more.inner_offsets[1..].iter().map(|end| inner_from + end);
        self.inner_offsets.extend(ends);
    }

    /// Looks every constituent up once, and refuses what cannot be a fund.
    /// `code` is what each of `ids` is, and `funds` which are funds.
    fn resolve(
        ids: &[InstrumentId],
        code: &[Part],
        funds: &[(InstrumentId, &Vec<(InstrumentId, Ppb)>)],
        workers: usize,
    ) -> Result<Edges, GraphError> {
        // Numbers given out in turn need no search, only a table.
        let most = ids.last().map_or(0, |id| id.0 as usize);
        let mut table = Vec::new();
        if most / 4 <= ids.len() {
            table.resize(most + 1, None);
            for (id, code) in ids.iter().zip(code) {
                table[id.0 as usize] = Some(*code);
            }
        }
        let place = |id: InstrumentId| {
            if table.is_empty() {
                ids.binary_search(&id).ok().map(|i| code[i])
            } else {
                *table.get(id.0 as usize)?
            }
        };
        let some = |funds: &[(InstrumentId, &Vec<(InstrumentId, Ppb)>)]| {
            let mut edges = Edges::new();
            for (fund, parts) in funds {
                edges.add(*fund, *parts, place)?;
            }
            Ok(edges)
        };
        let all: usize = funds.iter().map(|(_, parts)| parts.len()).sum();
        if workers == 1 || all < SHARED {
            return some(funds);
        }
        // As many constituents to each worker as to the next. What is wrong
        // with the first fund that is wrong is said, however many there are.
        let mut shares = Vec::new();
        let (mut from, mut size) = (0, 0);
        for (at, (_, parts)) in funds.iter().enumerate() {
            size += parts.len();
            if size >= all.div_ceil(workers) || at + 1 == funds.len() {
                shares.push(&funds[from..=at]);
                (from, size) = (at + 1, 0);
            }
        }
        let mut edges = Edges::new();
        edges.to.reserve_exact(all);
        thread::scope(|scope| {
            let some = &some;
            let work = |share| scope.spawn(move || some(share));
            let work: Vec<_> = shares.into_iter().map(work).collect();
            for share in work {
                edges.append(&share.join().expect("it does not panic")?);
            }
            Ok(edges)
        })
    }

    /// Adds the next fund. What it holds none of, it does not hold.
    fn add<'a>(
        &mut self,
        fund: InstrumentId,
        parts: impl IntoIterator<Item = &'a (InstrumentId, Ppb)>,
        place: impl Fn(InstrumentId) -> Option<Part>,
    ) -> Result<(), GraphError> {
        let mut total: u64 = 0;
        for (child, w) in parts {
            let part = place(*child).ok_or(GraphError::UnknownConstituent {
                fund,
                missing: *child,
            })?;
            let w = u64::try_from(w.0).map_err(|_| GraphError::BadWeights(fund))?;
            total = total.saturating_add(w);
            if w != 0 {
                self.to.push((part, w));
                if let Place::Fund(child) = part.place() {
                    self.inner.push(child);
                }
            }
        }
        if total > ONE {
            return Err(GraphError::BadWeights(fund));
        }
        self.offsets.push(self.to.len());
        self.inner_offsets.push(self.inner.len());
        Ok(())
    }

    fn of(&self, fund: u32) -> &[(Part, u64)] {
        &self.to[self.offsets[fund as usize]..self.offsets[fund as usize + 1]]
    }

    fn len(&self) -> usize {
        self.offsets.len() - 1
    }

    /// The funds a fund holds, once for every time it does.
    fn funds_in(&self, fund: u32) -> impl Iterator<Item = u32> + '_ {
        let at = fund as usize;
        self.inner[self.inner_offsets[at]..self.inner_offsets[at + 1]]
            .iter()
            .copied()
    }

    /// Every fund with each fund it holds.
    fn between(&self) -> impl Iterator<Item = (u32, u32)> + '_ {
        (0..dense(self.len())).flat_map(|fund| self.funds_in(fund).map(move |child| (fund, child)))
    }
}

/// The order funds are worked out in.
struct Order {
    /// Everything in a level holds, outside its own ring, only what is in
    /// the levels before it, so a level can be worked out in any order and
    /// by any number of threads. A ring is in one level, side by side.
    levels: Vec<Vec<u32>>,
    /// Funds that hold each other, each ring in order.
    rings: Vec<Vec<u32>>,
    /// Which ring each fund is in; empty if there are none.
    ring_of: Vec<Option<usize>>,
    /// The funds that hold each fund, once for every time they do.
    holders: Vec<Vec<u32>>,
}

impl Order {
    /// Kahn's algorithm, a level at a time. What it leaves behind is stuck
    /// on a ring; then the rings are found and each is taken as one. Funds
    /// `edges` names and does not have are known already.
    ///
    /// The error is every fund of a ring that holds nothing else.
    fn of(edges: &Edges) -> Result<Order, Vec<u32>> {
        let mut order = Order {
            levels: Vec::new(),
            rings: Vec::new(),
            ring_of: Vec::new(),
            holders: vec![Vec::new(); edges.len()],
        };
        // Funds held and not yet worked out; a ring keeps its count with
        // its first fund.
        let mut pending = vec![0usize; edges.len()];
        for (fund, child) in edges.between() {
            if let Some(held_by) = order.holders.get_mut(child as usize) {
                held_by.push(fund);
                pending[fund as usize] += 1;
            }
        }
        let ready = |pending: &[usize]| -> Vec<u32> {
            (0..dense(pending.len()))
                .filter(|fund| pending[*fund as usize] == 0)
                .collect()
        };
        order.go(ready(&pending), &mut pending);
        let stuck: Vec<bool> = pending.iter().map(|left| *left > 0).collect();
        if !stuck.contains(&true) {
            return Ok(order);
        }

        order.rings = rings(edges, &stuck);
        order.ring_of = vec![None; edges.len()];
        for (at, ring) in order.rings.iter().enumerate() {
            for fund in ring {
                order.ring_of[*fund as usize] = Some(at);
            }
        }
        let leaks = |ring: &Vec<u32>| {
            ring.iter().any(|fund| {
                let within = |(part, w): &(Part, u64)| match part.place() {
                    Place::Fund(child) if ring.binary_search(&child).is_ok() => *w,
                    _ => 0,
                };
                edges.of(*fund).iter().map(within).sum::<u64>() < ONE
            })
        };
        let closed: Vec<&Vec<u32>> = order.rings.iter().filter(|ring| !leaks(ring)).collect();
        if !closed.is_empty() {
            let mut closed: Vec<u32> = closed.into_iter().flatten().copied().collect();
            closed.sort_unstable();
            return Err(closed);
        }
        let mut left = vec![0; edges.len()];
        for (fund, child) in edges.between() {
            if stuck.get(child as usize) == Some(&true) && !order.together(fund, child) {
                left[order.first(fund) as usize] += 1;
            }
        }
        let first = |fund: &u32| stuck[*fund as usize] && order.first(*fund) == *fund;
        let level: Vec<u32> = ready(&left)
            .into_iter()
            .filter(first)
            .flat_map(|fund| order.all_of(fund))
            .collect();
        order.go(level, &mut left);
        Ok(order)
    }

    /// Goes on from `level` for as long as there is something to go on to.
    fn go(&mut self, mut level: Vec<u32>, pending: &mut [usize]) {
        while !level.is_empty() {
            let mut next = Vec::new();
            for child in &level {
                for fund in &self.holders[*child as usize] {
                    if self.together(*fund, *child) {
                        continue;
                    }
                    let first = self.first(*fund);
                    pending[first as usize] -= 1;
                    if pending[first as usize] == 0 {
                        next.extend(self.all_of(first));
                    }
                }
            }
            self.levels.push(std::mem::replace(&mut level, next));
        }
    }

    /// The ring `fund` is in, if it is in one.
    fn ring(&self, fund: u32) -> Option<&[u32]> {
        let at = (*self.ring_of.get(fund as usize)?)?;
        Some(&self.rings[at])
    }

    fn together(&self, a: u32, b: u32) -> bool {
        self.ring(a)
            .is_some_and(|ring| ring.binary_search(&b).is_ok())
    }

    fn first(&self, fund: u32) -> u32 {
        self.ring(fund).map_or(fund, |ring| ring[0])
    }

    /// What is worked out together with `first`, itself included.
    fn all_of(&self, first: u32) -> Vec<u32> {
        self.ring(first)
            .map_or_else(|| vec![first], <[u32]>::to_vec)
    }
}

/// The strongly connected components among the funds in `stuck` that are
/// rings: more than one fund, or one that holds itself (Tarjan, with the
/// stack written out, since a chain of funds may be longer than ours).
fn rings(edges: &Edges, stuck: &[bool]) -> Vec<Vec<u32>> {
    const UNSEEN: usize = usize::MAX;
    let mut seen_at = vec![UNSEEN; edges.len()];
    // The earliest fund still open that each one reaches.
    let mut reaches = vec![UNSEEN; edges.len()];
    let mut open = Vec::new();
    let mut is_open = vec![false; edges.len()];
    let mut seen = 0;
    let mut rings = Vec::new();
    for start in (0..dense(edges.len())).filter(|fund| stuck[*fund as usize]) {
        if seen_at[start as usize] != UNSEEN {
            continue;
        }
        let mut path = vec![(start, edges.funds_in(start))];
        while let Some((fund, children)) = path.last_mut() {
            let at = *fund as usize;
            if seen_at[at] == UNSEEN {
                (seen_at[at], reaches[at]) = (seen, seen);
                seen += 1;
                open.push(*fund);
                is_open[at] = true;
            }
            if let Some(child) = children.next() {
                if stuck.get(child as usize) != Some(&true) {
                    continue;
                }
                if seen_at[child as usize] == UNSEEN {
                    path.push((child, edges.funds_in(child)));
                } else if is_open[child as usize] {
                    reaches[at] = reaches[at].min(seen_at[child as usize]);
                }
                continue;
            }
            path.pop();
            if let Some((above, _)) = path.last() {
                let above = *above as usize;
                reaches[above] = reaches[above].min(reaches[at]);
            }
            if reaches[at] == seen_at[at] {
                let fund = dense(at);
                let from = open.iter().rposition(|f| *f == fund).expect("still open");
                let mut ring = open.split_off(from);
                for f in &ring {
                    is_open[*f as usize] = false;
                }
                if ring.len() > 1 || edges.funds_in(fund).any(|child| child == fund) {
                    ring.sort_unstable();
                    rings.push(ring);
                }
            }
        }
    }
    rings.sort_unstable();
    rings
}

/// The digest of a graph's definition.
fn digest_of(nodes: &BTreeMap<InstrumentId, Node>) -> Digest {
    // Handed over in pieces large enough to be worth hashing.
    const PIECE: usize = 1 << 16;
    let mut h = Domain::Graph.hasher();
    let mut said: Vec<u8> = Vec::with_capacity(2 * PIECE);
    for (id, node) in nodes {
        said.extend(id.0.to_le_bytes());
        match node {
            Node::Leaf(issuer) => {
                said.push(0);
                said.extend(issuer.0.to_le_bytes());
            }
            Node::Fund(parts) => {
                said.push(1);
                said.extend((parts.len() as u64).to_le_bytes());
                for (c, w) in parts {
                    said.extend(c.0.to_le_bytes());
                    said.extend(w.0.to_le_bytes());
                }
            }
        }
        if said.len() >= PIECE {
            h.update(&said);
            said.clear();
        }
    }
    h.update(&said);
    Digest(*h.finalize().as_bytes())
}

/// Does `aside` and `work`, on a thread each if `apart`.
fn beside<T: Send>(apart: bool, aside: impl FnOnce() -> T + Send, work: impl FnOnce()) -> T {
    if !apart {
        work();
        return aside();
    }
    thread::scope(|scope| {
        let aside = scope.spawn(aside);
        work();
        aside.join().expect("it does not panic")
    })
}

/// Constituents a level needs before a second thread is worth starting.
const SHARED: usize = 4096;

/// One, in parts per billion.
const ONE: u64 = Ppb::ONE.0.unsigned_abs();

/// The flattening of every fund.
struct Flatten<'a> {
    edges: &'a Edges,
    /// Each fund's leaves, once its level is done.
    flat: &'a [OnceLock<Leaves>],
    order: &'a Order,
    slots: usize,
    unmapped: u32,
}

/// A total for every slot, and which of them are not zero: a bit for each
/// slot, and a bit for each word of those. Reading them back is in order
/// without a sort, and passes over what was not touched.
pub(crate) struct Sums<T> {
    totals: Vec<T>,
    touched: Vec<u64>,
    words: Vec<u64>,
    count: usize,
}

impl<T: Copy + Default + PartialEq + std::ops::AddAssign> Sums<T> {
    pub(crate) fn new(slots: usize) -> Sums<T> {
        let words = slots.div_ceil(64);
        Sums {
            totals: vec![T::default(); slots],
            touched: vec![0; words],
            words: vec![0; words.div_ceil(64)],
            count: 0,
        }
    }

    #[inline]
    pub(crate) fn add(&mut self, slot: u32, by: T) {
        let slot = slot as usize;
        let total = &mut self.totals[slot];
        if *total == T::default() && by != T::default() {
            self.touched[slot / 64] |= 1 << (slot % 64);
            self.words[slot / 4096] |= 1 << (slot / 64 % 64);
            self.count += 1;
        }
        *total += by;
    }

    /// Hands over every total that is not zero, by slot, and forgets it.
    pub(crate) fn drain(&mut self, mut each: impl FnMut(u32, T)) {
        for (at, words) in self.words.iter_mut().enumerate() {
            for word in ones(std::mem::take(words)) {
                let word = at * 64 + word;
                for slot in ones(std::mem::take(&mut self.touched[word])) {
                    let slot = word * 64 + slot;
                    each(dense(slot), std::mem::take(&mut self.totals[slot]));
                }
            }
        }
        self.count = 0;
    }
}

/// Where `bits` has ones, from the lowest.
fn ones(mut bits: u64) -> impl Iterator<Item = usize> {
    std::iter::from_fn(move || {
        let at = bits.trailing_zeros() as usize;
        (bits != 0).then(|| {
            bits &= bits - 1;
            at
        })
    })
}

/// What one thread adds up in.
struct Scratch {
    sums: Sums<u64>,
    rest: Vec<(u64, usize)>,
}

impl Scratch {
    fn new(slots: usize) -> Scratch {
        Scratch {
            sums: Sums::new(slots),
            rest: Vec::new(),
        }
    }
}

impl Flatten<'_> {
    /// Works every level out with `workers` threads.
    fn run(&self, workers: usize) {
        let mut scratch = vec![Scratch::new(self.slots)];
        for level in &self.order.levels {
            // The first fund of a ring stands for all of it.
            let stands = |fund: &&u32| self.order.first(**fund) == **fund;
            let mut funds: Vec<u32> = level.iter().filter(stands).copied().collect();
            let size = |fund: &u32| self.edges.of(*fund).len();
            if workers == 1 || level.iter().map(size).sum::<usize>() < SHARED {
                for fund in funds {
                    self.one(fund, &mut scratch[0]);
                }
                continue;
            }
            // The largest first, so that nobody begins one as the others
            // finish.
            funds.sort_unstable_by_key(|fund| std::cmp::Reverse(size(fund)));
            scratch.resize_with(workers, || Scratch::new(self.slots));
            let next = AtomicUsize::new(0);
            thread::scope(|scope| {
                for scratch in &mut scratch {
                    let (next, funds) = (&next, &funds);
                    scope.spawn(move || {
                        while let Some(fund) = funds.get(next.fetch_add(1, Ordering::Relaxed)) {
                            self.one(*fund, scratch);
                        }
                    });
                }
            });
        }
    }

    /// Adds up what `fund` holds outside the ring it is in, if it is in
    /// one, at scale 10^18: a weight times a child's weight. A child's come
    /// to 10^9 and so do the fund's own, with what it leaves out, so all of
    /// it comes to 10^18 exactly. What it holds inside goes to `within`.
    fn add_up(&self, fund: u32, sums: &mut Sums<u64>, mut within: impl FnMut(u32, u64)) {
        let mut left_out = ONE;
        for (part, weight) in self.edges.of(fund) {
            left_out -= weight;
            match part.place() {
                Place::Issuer(slot) => sums.add(slot, weight * ONE),
                Place::Fund(child) if self.order.together(fund, child) => within(child, *weight),
                Place::Fund(child) => {
                    let leaves = self.flat[child as usize].get();
                    for (slot, share) in leaves.expect("a level below") {
                        sums.add(*slot, weight * u64::from(*share));
                    }
                }
            }
        }
        sums.add(self.unmapped, left_out * ONE);
    }

    /// The leaves of a fund that holds no other fund and lists each issuer
    /// once, in order: what it holds, and what it leaves out. Most do.
    fn as_it_stands(&self, fund: u32) -> Option<Leaves> {
        if self.edges.funds_in(fund).next().is_some() {
            return None;
        }
        let parts = self.edges.of(fund);
        let mut leaves: Leaves = Vec::with_capacity(parts.len() + 1);
        let mut left_out = ONE;
        let mut next = 0;
        for (part, weight) in parts {
            let Place::Issuer(slot) = part.place() else {
                return None;
            };
            if slot < next || slot == self.unmapped {
                return None;
            }
            next = slot + 1;
            left_out -= weight;
            leaves.push((slot, small(*weight)));
        }
        if left_out != 0 {
            leaves.push((self.unmapped, small(left_out)));
        }
        Some(leaves)
    }

    /// Flattens one fund whose constituents are flat, or the ring it is the
    /// first of.
    fn one(&self, fund: u32, scratch: &mut Scratch) {
        if let Some(ring) = self.order.ring(fund) {
            return self.together(ring, scratch);
        }
        if let Some(leaves) = self.as_it_stands(fund) {
            self.flat[fund as usize].set(leaves).expect("once each");
            return;
        }
        let Scratch { sums, rest } = scratch;
        self.add_up(fund, sums, |_, _| ());
        // Back to 10^9 by the largest remainder, as `money::allocate` does.
        let mut left = ONE;
        let mut leaves: Leaves = Vec::with_capacity(sums.count);
        sums.drain(|slot, exact| {
            let share = exact / ONE;
            left -= share;
            rest.push((exact % ONE, leaves.len()));
            leaves.push((slot, small(share)));
        });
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

    /// Flattens funds that hold each other.
    fn together(&self, funds: &[u32], scratch: &mut Scratch) {
        let mut inside = vec![0; funds.len() * funds.len()];
        let mut outside = Vec::with_capacity(funds.len());
        for (fund, row) in funds.iter().zip(inside.chunks_mut(funds.len())) {
            self.add_up(*fund, &mut scratch.sums, |child, weight| {
                row[funds.binary_search(&child).expect("of the ring")] += weight;
            });
            let mut held = Vec::new();
            scratch.sums.drain(|slot, exact| held.push((slot, exact)));
            outside.push(held);
        }
        let solved = Ring::new(inside, outside).solve(&mut Sums::new(self.slots));
        for (fund, leaves) in funds.iter().zip(solved) {
            self.flat[*fund as usize].set(leaves).expect("once each");
        }
    }
}
