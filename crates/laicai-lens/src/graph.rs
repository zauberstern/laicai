//! The holdings graph and its flattening. "How much Apple do we *really*
//! own?" is a walk from each holding down to the issuers, and total exposure
//! is `x = p + Wᵀx`, solved in one pass in topological order.
//!
//! That pass is made once per graph: every instrument is flattened to its
//! `(issuer, weight)` leaves, integers in parts per billion apportioned to
//! sum to exactly one billion. What a fund does not account for goes to
//! [`IssuerId::UNMAPPED`]. Leaves lie in two flat arrays, which is all the
//! hot loop reads.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;
use std::thread;

use laicai_core::{Digest, Domain, InstrumentId, IssuerId, Ppb};

mod flatten;
mod order;
mod semiring;

use flatten::{Flatten, SHARED, beside};
pub(crate) use flatten::{Leaves, Sums, small};
use order::{Edges, Order, Part, Place};
pub use semiring::{Reaches, Semiring};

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

    /// Replaces what some funds hold and works out again those and the funds
    /// above them. The graph is then the one [`Graph::build`] would give.
    /// Returns the funds that were worked out again.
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
    /// into an accumulator indexed by issuer slot. Returns the total value of
    /// instruments the graph does not know, for the caller to book as
    /// unmapped.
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

    /// One portfolio's exposure by issuer, in the order first reached,
    /// touching only those issuers. In a graph of a whole market, reading an
    /// accumulator as wide as [`Graph::accumulate`]'s costs more than the
    /// arithmetic. Unknown instruments come back under
    /// [`IssuerId::UNMAPPED`].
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

    /// Propagates a value up the graph through any semiring: a leaf gets
    /// `leaf(issuer)`, a fund the sum over its constituents of `edge(weight)
    /// ⊗ child`. For questions such as "does this fund contain an excluded
    /// issuer at any depth?". A ring is an equation, solved by
    /// [`Semiring::star`].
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

fn dense(i: usize) -> u32 {
    u32::try_from(i).expect("fewer than 4 billion instruments and leaves")
}

fn slot_of(slots: &[IssuerId], issuer: IssuerId) -> u32 {
    dense(slots.binary_search(&issuer).expect("every issuer has one"))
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

/// One, in parts per billion.
const ONE: u64 = Ppb::ONE.0.unsigned_abs();
