//! Information-flow labels: who may read a value, and whether it may steer a
//! decision.
//!
//! Labels only get more restrictive as values combine ([`Label::join`]), and
//! nothing here lowers one: that is a person's act. After Denning (1976),
//! FIDES (Costa et al., 2025) and CaMeL (Debenedetti et al., 2025).

use laicai_core::CellId;

/// Who may read a value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Confidentiality {
    /// Reference data: prices, instrument names, calendars.
    Public,
    /// Belongs to one cell, a family or a foundation, and only its advisers.
    Cell(CellId),
    /// Mixes cells, or was marked sensitive. Readable by nobody automated.
    Restricted,
}

/// Whether a value may influence what the system does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Integrity {
    /// Computed by laicai from ledger state, or entered by an authorised human.
    Trusted,
    /// Came from outside: memos, counterparty names, document text, and
    /// anything an agent derived from them.
    Untrusted,
}

/// A confidentiality and an integrity judgement, together.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Label {
    /// Who may read.
    pub confidentiality: Confidentiality,
    /// Whether it may steer.
    pub integrity: Integrity,
}

impl Confidentiality {
    /// The least restrictive level that is at least as restrictive as both.
    #[must_use]
    pub fn join(self, other: Self) -> Self {
        use Confidentiality::{Cell, Public, Restricted};
        match (self, other) {
            (Public, x) | (x, Public) => x,
            (Cell(a), Cell(b)) if a == b => Cell(a),
            _ => Restricted,
        }
    }

    /// Whether a value at this level may be shown to a reader cleared for
    /// `reader`.
    pub fn readable_by(self, reader: CellId) -> bool {
        match self {
            Confidentiality::Public => true,
            Confidentiality::Cell(c) => c == reader,
            Confidentiality::Restricted => false,
        }
    }
}

impl Label {
    /// Public, trusted reference data.
    pub const PUBLIC: Label = Label {
        confidentiality: Confidentiality::Public,
        integrity: Integrity::Trusted,
    };

    /// Trusted data belonging to one cell.
    pub const fn cell(cell: CellId) -> Label {
        Label {
            confidentiality: Confidentiality::Cell(cell),
            integrity: Integrity::Trusted,
        }
    }

    /// Untrusted text belonging to one cell.
    pub const fn untrusted(cell: CellId) -> Label {
        Label {
            confidentiality: Confidentiality::Cell(cell),
            integrity: Integrity::Untrusted,
        }
    }

    /// The label of anything computed from both inputs.
    #[must_use]
    pub fn join(self, other: Label) -> Label {
        Label {
            confidentiality: self.confidentiality.join(other.confidentiality),
            integrity: self.integrity.max(other.integrity),
        }
    }

    /// Whether a value with this label may decide anything on its own.
    pub fn may_steer(self) -> bool {
        self.integrity == Integrity::Trusted
    }
}

/// A value and its label, inseparable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Labeled<T> {
    value: T,
    label: Label,
}

impl<T> Labeled<T> {
    /// Attaches a label.
    pub const fn new(value: T, label: Label) -> Self {
        Self { value, label }
    }

    /// The label.
    pub const fn label(&self) -> Label {
        self.label
    }

    /// The value, for code that has already checked the label.
    pub const fn value(&self) -> &T {
        &self.value
    }

    /// Combines two labelled values; the result carries both labels.
    pub fn zip<U, V>(self, other: Labeled<U>, f: impl FnOnce(T, U) -> V) -> Labeled<V> {
        Labeled {
            value: f(self.value, other.value),
            label: self.label.join(other.label),
        }
    }

    /// Transforms the value; the label is unchanged, because a function of
    /// one input knows nothing its input did not.
    pub fn map<U>(self, f: impl FnOnce(T) -> U) -> Labeled<U> {
        Labeled {
            value: f(self.value),
            label: self.label,
        }
    }
}
