//! Works a net asset value out again from documents signed by the parties who
//! know, for an auditor who trusts neither the office nor laicai.
//!
//! A *pack* holds the claim, a **register** of every account signed by the
//! client, a **statement** of each account signed by its bank, and signed
//! **prices** and **rates**. The auditor brings a [`Trust`] file: whose key
//! is whose and what each may sign. Nothing here reads laicai's book. What a
//! pack cannot show is in `docs/concepts/recheck.md`.

mod document;
mod recheck;
mod text;

pub use document::{Signed, Trust};
pub use recheck::{Difference, Line, Pack, Rechecked, Refused, recheck};
pub use text::{plain, read};
