//! How much of a portfolio leans on one fund. A fund of funds, a feeder and a
//! pension product may all hold the same master fund, and look-through to the
//! issuers does not say so.
//!
//! Money that would pass a fund twice, in a ring, counts once: [`through`]
//! takes the fund out, so what stops there got there for the first time.

use std::collections::{BTreeMap, BTreeSet};

use laicai_core::{InstrumentId, IssuerId};

use crate::graph::{Graph, Node, Sparse};

/// For every fund that `held` reaches, how much of it goes through that fund,
/// in billionths of the unit the values are in, the most first. A fund held
/// directly has all of that holding go through it.
///
/// # Panics
///
/// Never: an end in the middle of a ring still leaves a sound graph.
pub fn through(graph: &Graph, held: &[(InstrumentId, i128)]) -> Vec<(InstrumentId, i128)> {
    let reached = reached(graph, held);
    // No issuer of an office has this number: it stands for the fund.
    let behind = IssuerId(u32::MAX - 1);
    let mut all = Vec::new();
    for fund in &reached {
        // Only what is reached matters, and it is little beside a market.
        let mut nodes: BTreeMap<InstrumentId, Node> = reached
            .iter()
            .flat_map(|id| {
                let Some(Node::Fund(parts)) = graph.node(*id) else {
                    return Vec::new();
                };
                let leaves = parts.iter().filter_map(|(child, _)| {
                    let leaf = matches!(graph.node(*child), Some(Node::Leaf(_)));
                    leaf.then_some((*child, Node::Leaf(IssuerId(0))))
                });
                leaves.chain([(*id, Node::Fund(parts.clone()))]).collect()
            })
            .collect();
        nodes.insert(*fund, Node::Leaf(behind));
        let cut = Graph::build(nodes).expect("a graph with one end more is a graph");
        let known: Vec<_> = held
            .iter()
            .filter(|(id, _)| cut.node(*id).is_some())
            .copied()
            .collect();
        let mut room = Sparse::new(&cut);
        let there = cut
            .exposure(&known, &mut room)
            .find(|(issuer, _)| *issuer == behind);
        all.push((*fund, there.map_or(0, |(_, scaled)| scaled)));
    }
    all.retain(|(_, scaled)| *scaled != 0);
    all.sort_by_key(|(id, scaled)| (std::cmp::Reverse(*scaled), *id));
    all
}

/// The funds among `held` and in them, at any remove, in the sequence of
/// their numbers.
fn reached(graph: &Graph, held: &[(InstrumentId, i128)]) -> Vec<InstrumentId> {
    let mut seen = BTreeSet::new();
    let mut open: Vec<InstrumentId> = held.iter().map(|(id, _)| *id).collect();
    while let Some(id) = open.pop() {
        if let Some(Node::Fund(parts)) = graph.node(id)
            && seen.insert(id)
        {
            open.extend(parts.iter().map(|(child, _)| *child));
        }
    }
    seen.into_iter().collect()
}
