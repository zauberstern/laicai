//! Look-through exposures as a maintained view.
//!
//! The view holds, per cell, the exposure to every issuer, stored *undivided*:
//! `value_minor × weight_ppb`. Keeping the product unscaled is what makes the
//! view linear, and linearity is what makes incremental maintenance exact.
//! `(p + Δp)·w = p·w + Δp·w` holds for integers only if nobody divides in
//! between; division happens once, when a figure is read.
//!
//! Changes arrive as two kinds of delta: holdings that moved (`Δh`) and funds
//! whose composition changed (which change the flattened weights, `ΔF`).
//! Exposure is a join of holdings with flattened weights, and the
//! incremental form of a bilinear join is
//!
//! ```text
//! Δ(h ⋈ F) = Δh ⋈ F_old  +  h_new ⋈ ΔF
//! ```
//!
//! which is DBSP's rule for incremental joins (Budiu et al., VLDB 2023, §4).
//! It means a quarterly fund rebalance touches only the cells that hold the
//! affected funds, not the whole book.
//!
//! Which way to refresh is a cost decision, made per change set by
//! [`plan`], after Enzyme (Yadav et al., SIGMOD 2026): apply deltas, rebuild
//! the dirty cells, or recompute everything. A change of *definition* (a new
//! rule set, a new kernel version) always recomputes, because no delta can
//! be trusted across a change in what the numbers mean.

use std::collections::{BTreeMap, BTreeSet};

use laicai_core::{CellId, Digest, InstrumentId, IssuerId, Ppb};

use crate::graph::Graph;

/// Exposure to one issuer in minor units times parts per billion.
pub type Scaled = i128;

/// Direct holdings: market value in minor units of the base currency, per
/// cell and instrument.
pub type Holdings = BTreeMap<CellId, BTreeMap<InstrumentId, i128>>;

/// What changed since the last refresh.
#[derive(Clone, Debug, Default)]
pub struct ChangeSet {
    /// `(cell, instrument, Δvalue)`.
    pub holdings: Vec<(CellId, InstrumentId, i128)>,
    /// A new graph, if fund compositions changed.
    pub graph: Option<Graph>,
    /// The digest of the rules and code that give the view its meaning.
    pub definition: Digest,
}

/// How a refresh was carried out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Strategy {
    /// Nothing changed.
    NoOp,
    /// Deltas applied in place.
    Delta,
    /// The dirty cells rebuilt from scratch.
    Rebuild {
        /// How many cells.
        cells: usize,
    },
    /// Everything rebuilt.
    Full(FullReason),
}

/// Why everything was rebuilt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FullReason {
    /// First refresh.
    Initial,
    /// The view's definition changed.
    Definition,
    /// It was simply cheapest.
    Cheapest,
}

/// The planner's cost model, in abstract work units (one leaf touched is
/// one unit). Integers only, so plans are identical on every machine.
#[derive(Clone, Copy, Debug)]
pub struct CostModel {
    /// Fixed overhead of a delta pass.
    pub delta_overhead: u64,
    /// Fixed overhead per rebuilt cell.
    pub rebuild_overhead: u64,
}

impl Default for CostModel {
    fn default() -> Self {
        CostModel {
            delta_overhead: 64,
            rebuild_overhead: 256,
        }
    }
}

/// The maintained view.
#[derive(Clone, Debug, Default)]
pub struct Exposures {
    holdings: Holdings,
    holders: BTreeMap<InstrumentId, BTreeSet<CellId>>,
    by_cell: BTreeMap<CellId, BTreeMap<IssuerId, Scaled>>,
    definition: Option<Digest>,
}

/// A record of one refresh, for the audit log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refresh {
    /// What was done.
    pub strategy: Strategy,
    /// Estimated work, in leaves touched.
    pub estimated_work: u64,
    /// The graph the view now reflects.
    pub graph: Digest,
    /// The definition the view now reflects.
    pub definition: Digest,
}

/// Chooses a refresh strategy. Correctness gates first, then cost.
pub fn plan(
    view: &Exposures,
    graph: &Graph,
    change: &ChangeSet,
    cost: CostModel,
) -> (Strategy, u64) {
    let full_work: u64 = view.full_work(change.graph.as_ref().unwrap_or(graph));
    match view.definition {
        None => return (Strategy::Full(FullReason::Initial), full_work),
        Some(d) if d != change.definition => {
            return (Strategy::Full(FullReason::Definition), full_work);
        }
        Some(_) => {}
    }
    if change.holdings.is_empty() && change.graph.is_none() {
        return (Strategy::NoOp, 0);
    }
    let new_graph = change.graph.as_ref().unwrap_or(graph);
    let affected = change
        .graph
        .as_ref()
        .map(|g| changed_instruments(graph, g))
        .unwrap_or_default();

    let mut delta_work = cost.delta_overhead;
    for (_, inst, _) in &change.holdings {
        delta_work += graph.leaves(*inst).0.len() as u64;
    }
    let mut dirty: BTreeSet<CellId> = change.holdings.iter().map(|(c, _, _)| *c).collect();
    for inst in &affected {
        let holders = view.holders.get(inst).map_or(0, BTreeSet::len) as u64;
        let width = (graph.leaves(*inst).0.len() + new_graph.leaves(*inst).0.len()) as u64;
        delta_work += holders * width;
        if let Some(h) = view.holders.get(inst) {
            dirty.extend(h);
        }
    }
    let rebuild_work: u64 = dirty
        .iter()
        .map(|c| cost.rebuild_overhead + view.cell_work(*c, new_graph))
        .sum();

    if delta_work <= rebuild_work && delta_work <= full_work {
        (Strategy::Delta, delta_work)
    } else if rebuild_work <= full_work {
        (Strategy::Rebuild { cells: dirty.len() }, rebuild_work)
    } else {
        (Strategy::Full(FullReason::Cheapest), full_work)
    }
}

/// Instruments whose flattened leaves differ between two graphs.
fn changed_instruments(old: &Graph, new: &Graph) -> Vec<InstrumentId> {
    let edited: Vec<InstrumentId> = new
        .nodes()
        .iter()
        .filter(|(id, node)| old.node(**id) != Some(*node))
        .map(|(id, _)| *id)
        .chain(
            old.nodes()
                .keys()
                .filter(|id| new.node(**id).is_none())
                .copied(),
        )
        .collect();
    let mut all = new.dependents(&edited);
    all.extend(old.dependents(&edited));
    all.sort_unstable();
    all.dedup();
    all
}

impl Exposures {
    /// An empty view.
    pub fn new() -> Exposures {
        Exposures::default()
    }

    fn full_work(&self, graph: &Graph) -> u64 {
        self.holdings
            .keys()
            .map(|c| self.cell_work(*c, graph))
            .sum()
    }

    fn cell_work(&self, cell: CellId, graph: &Graph) -> u64 {
        self.holdings.get(&cell).map_or(0, |h| {
            h.keys().map(|i| graph.leaves(*i).0.len() as u64).sum()
        })
    }

    /// Applies a change set, choosing the cheapest valid strategy. `graph` is
    /// the graph the view currently reflects; if the change carries a new
    /// one, the caller should keep that one afterwards.
    pub fn refresh(&mut self, graph: &Graph, change: &ChangeSet, cost: CostModel) -> Refresh {
        let (strategy, estimated_work) = plan(self, graph, change, cost);
        let new_graph = change.graph.as_ref().unwrap_or(graph);
        match strategy {
            Strategy::NoOp => {}
            Strategy::Delta => self.apply_delta(graph, new_graph, change),
            Strategy::Rebuild { .. } => {
                let mut dirty: BTreeSet<CellId> =
                    change.holdings.iter().map(|(c, _, _)| *c).collect();
                if change.graph.is_some() {
                    for inst in changed_instruments(graph, new_graph) {
                        if let Some(h) = self.holders.get(&inst) {
                            dirty.extend(h);
                        }
                    }
                }
                self.move_holdings(change);
                for cell in dirty {
                    self.rebuild_cell(cell, new_graph);
                }
            }
            Strategy::Full(_) => {
                self.move_holdings(change);
                self.by_cell.clear();
                let cells: Vec<CellId> = self.holdings.keys().copied().collect();
                for cell in cells {
                    self.rebuild_cell(cell, new_graph);
                }
            }
        }
        self.definition = Some(change.definition);
        Refresh {
            strategy,
            estimated_work,
            graph: new_graph.digest(),
            definition: change.definition,
        }
    }

    fn apply_delta(&mut self, old: &Graph, new: &Graph, change: &ChangeSet) {
        // Δh ⋈ F_old
        for (cell, inst, dv) in &change.holdings {
            add_leaves(self.by_cell.entry(*cell).or_default(), old, *inst, *dv, 1);
        }
        self.move_holdings(change);
        // h_new ⋈ ΔF, as h_new ⋈ F_new − h_new ⋈ F_old
        if change.graph.is_some() {
            for inst in changed_instruments(old, new) {
                let Some(cells) = self.holders.get(&inst).cloned() else {
                    continue;
                };
                for cell in cells {
                    let v = self.holdings[&cell][&inst];
                    let exp = self.by_cell.entry(cell).or_default();
                    add_leaves(exp, old, inst, v, -1);
                    add_leaves(exp, new, inst, v, 1);
                }
            }
        }
        self.by_cell.retain(|_, m| !m.is_empty());
    }

    fn move_holdings(&mut self, change: &ChangeSet) {
        for (cell, inst, dv) in &change.holdings {
            let pos = self.holdings.entry(*cell).or_default();
            let v = pos.entry(*inst).or_default();
            *v += dv;
            if *v == 0 {
                pos.remove(inst);
                if let Some(h) = self.holders.get_mut(inst) {
                    h.remove(cell);
                }
            } else {
                self.holders.entry(*inst).or_default().insert(*cell);
            }
            if pos.is_empty() {
                self.holdings.remove(cell);
            }
        }
    }

    fn rebuild_cell(&mut self, cell: CellId, graph: &Graph) {
        let exp = compute_cell(self.holdings.get(&cell), graph);
        if exp.is_empty() {
            self.by_cell.remove(&cell);
        } else {
            self.by_cell.insert(cell, exp);
        }
    }

    /// The scaled exposures of one cell, by issuer.
    pub fn cell(&self, cell: CellId) -> Option<&BTreeMap<IssuerId, Scaled>> {
        self.by_cell.get(&cell)
    }

    /// Every cell's scaled exposures.
    pub fn all(&self) -> &BTreeMap<CellId, BTreeMap<IssuerId, Scaled>> {
        &self.by_cell
    }

    /// Direct holdings as the view knows them.
    pub fn holdings(&self) -> &Holdings {
        &self.holdings
    }

    /// One cell's exposures in minor units, largest first, rounded half to
    /// even once at the end.
    pub fn top(&self, cell: CellId, n: usize) -> Vec<(IssuerId, i128)> {
        let mut rows: Vec<(IssuerId, i128)> = self
            .cell(cell)
            .map(|m| m.iter().map(|(k, v)| (*k, to_minor(*v))).collect())
            .unwrap_or_default();
        rows.sort_by(|a, b| b.1.abs().cmp(&a.1.abs()).then(a.0.cmp(&b.0)));
        rows.truncate(n);
        rows
    }

    /// Issuers whose share of a cell's total exposure exceeds `limit`, with
    /// their share. The unmapped bucket is never a breach: it is a data gap,
    /// reported separately.
    pub fn concentration_breaches(&self, cell: CellId, limit: Ppb) -> Vec<(IssuerId, Ppb)> {
        let Some(m) = self.cell(cell) else {
            return Vec::new();
        };
        let total: i128 = m.values().sum();
        if total <= 0 {
            return Vec::new();
        }
        // A total too large to be counted in billionths loses digits far
        // behind the last one a share has.
        let widest = m.values().chain([&total]).map(|v| v.unsigned_abs()).max();
        let room = i128::MAX.unsigned_abs() / u128::from(Ppb::ONE.0.unsigned_abs());
        let wide = widest.unwrap_or(0) / room;
        let over = u128::BITS - wide.leading_zeros();
        let total = (total >> over).max(1);
        m.iter()
            .filter(|(k, _)| **k != IssuerId::UNMAPPED)
            .filter_map(|(k, v)| {
                let share = laicai_core::money::div_round(
                    (v >> over) * i128::from(Ppb::ONE.0),
                    total,
                    laicai_core::Rounding::HalfEven,
                );
                // Against a hedged book with almost no net value a share
                // can be beyond counting. It is still over the limit.
                let share = share.clamp(i128::from(i64::MIN), i128::from(i64::MAX));
                let share = Ppb(i64::try_from(share).ok()?);
                (share > limit).then_some((*k, share))
            })
            .collect()
    }
}

/// The largest holding, in minor units, the exact kernels are specified
/// for. About 1.2 × 10²⁴: every asset on Earth, a million times over, in
/// the smallest currency unit there is. Inside it no product or sum in
/// this crate can overflow; the gateway refuses anything larger before
/// it gets here.
pub const MAX_HOLDING: i128 = 1 << 80;

/// Exposure of one set of holdings, from scratch: the oracle the
/// incremental paths are tested against.
pub fn compute_cell(
    holdings: Option<&BTreeMap<InstrumentId, i128>>,
    graph: &Graph,
) -> BTreeMap<IssuerId, Scaled> {
    let mut out = BTreeMap::new();
    for (inst, v) in holdings.into_iter().flatten() {
        add_leaves(&mut out, graph, *inst, *v, 1);
    }
    out
}

fn add_leaves(
    out: &mut BTreeMap<IssuerId, Scaled>,
    graph: &Graph,
    inst: InstrumentId,
    value: i128,
    sign: i128,
) {
    let (issuers, weights) = graph.leaves(inst);
    if issuers.is_empty() {
        // An instrument the graph does not know is exposure we cannot place.
        bump(
            out,
            IssuerId::UNMAPPED,
            sign * value * i128::from(Ppb::ONE.0),
        );
        return;
    }
    for (issuer, w) in issuers.iter().zip(weights) {
        bump(out, *issuer, sign * value * i128::from(*w));
    }
}

fn bump(out: &mut BTreeMap<IssuerId, Scaled>, k: IssuerId, by: Scaled) {
    let e = out.entry(k).or_default();
    *e += by;
    if *e == 0 {
        out.remove(&k);
    }
}

/// Scaled exposure to minor units.
pub fn to_minor(scaled: Scaled) -> i128 {
    laicai_core::money::div_round(
        scaled,
        i128::from(Ppb::ONE.0),
        laicai_core::Rounding::HalfEven,
    )
}
