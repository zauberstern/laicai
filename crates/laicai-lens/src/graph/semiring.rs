//! What can be added up along the paths of a graph.

use laicai_core::Ppb;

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
