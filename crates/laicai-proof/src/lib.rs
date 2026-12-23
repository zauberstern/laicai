//! # laicai-proof
//!
//! A receipt proves that a figure was given. It does not prove that the
//! figure was right. This crate is for the auditor who wants the second
//! thing: it works a client's net asset value out again, from documents
//! signed by the parties who know, and says whether a claimed figure is
//! what comes out.
//!
//! A *pack* holds the claim and four kinds of signed document:
//!
//! - a **register**, signed by the client: every account they have, and at
//!   which bank. It is what makes a missing bank visible;
//! - a **statement** for each account, signed by the bank that keeps it;
//! - **prices** and **rates**, signed by whoever the auditor accepts them
//!   from.
//!
//! The auditor brings one thing of their own, a [`Trust`] file: whose key
//! is whose, and what each may sign. A key found only in the pack counts
//! for nothing. The claim can come from any system; nothing here asks
//! which, and nothing here reads laicai's book, log or configuration.
//!
//! What a pack cannot show is in `docs/concepts/recheck.md`.

mod document;
mod recheck;
mod text;

pub use document::{Signed, Trust};
pub use recheck::{Difference, Line, Pack, Rechecked, Refused, recheck};
pub use text::{plain, read};
