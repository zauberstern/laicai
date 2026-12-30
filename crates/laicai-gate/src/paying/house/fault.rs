//! Why a house refuses, fails, or is not sound.

use core::fmt;

use laicai_book::{JournalError, Ledger};
use laicai_core::{AccountId, TransferId};

use super::{LAST, Standing};

/// Why nothing was done. The house is as it was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// There is no such party.
    Stranger(u32),
    /// The house does not deal in this.
    Asset(Ledger),
    /// Paying oneself.
    Self_,
    /// An amount of nothing.
    Nothing,
    /// There is no such priority.
    Priority(u8),
    /// The number is taken by something that says otherwise.
    KeyTaken,
    /// This party is suspended.
    Suspended(u32),
    /// The day is closed.
    Closed,
    /// Its time was up before it was given, or before it begins.
    TooLate,
    /// As many payments wait as the house can settle together.
    Full(usize),
    /// The party does not have that much.
    Short,
    /// There is no such payment.
    Unknown,
    /// It does not wait any more.
    Over(Standing),
    /// It is half of a trade both sides have agreed to.
    Agreed,
    /// The time does not go back.
    Past,
    /// More than the book can count.
    TooMuch,
}

/// What went wrong with the house itself. It must not go on.
#[derive(Debug)]
pub enum Failed {
    /// The journal could not be written.
    Journal(JournalError),
    /// The book refused what it should not have, or the checker does not
    /// believe what was worked out. A defect.
    Defect(String),
}

/// What is wrong with a book that should hold a house.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Broken {
    /// This reservation is no payment the house could have made.
    Reservation(TransferId),
    /// Something was settled on this account and not paid.
    Uneven(AccountId),
    /// The parties do not have, between them, what was brought in.
    Total(Ledger),
    /// More payments wait than could settle in one chain, among so many
    /// parties.
    Crowded(usize),
    /// Some of what waits could settle.
    Idle,
    /// What the house remembers is not what the book says.
    Memory,
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refusal::Stranger(party) => write!(f, "there is no party {party} in this house"),
            Refusal::Asset(_) => f.write_str("the house does not deal in this, or not like this"),
            Refusal::Self_ => f.write_str("nobody pays themselves"),
            Refusal::Nothing => f.write_str("an amount has to be more than nothing"),
            Refusal::Priority(p) => write!(f, "priorities run from 0, urgent, to {LAST}, not {p}"),
            Refusal::KeyTaken => f.write_str("this key is taken by something that says otherwise"),
            Refusal::Suspended(party) => write!(f, "party {party} is suspended"),
            Refusal::Closed => f.write_str("the day is closed"),
            Refusal::TooLate => f.write_str("its time is up before it could settle"),
            Refusal::Full(n) => write!(f, "{n} payments wait already, and no more may"),
            Refusal::Short => f.write_str("the party does not have that much"),
            Refusal::Unknown => f.write_str("there is no such payment"),
            Refusal::Over(Standing::Settled) => f.write_str("it has settled, and that is final"),
            Refusal::Over(_) => f.write_str("it does not wait any more"),
            Refusal::Agreed => f.write_str(
                "both sides have given their half of this trade, and one alone cannot take it back",
            ),
            Refusal::Past => f.write_str("the time does not go back"),
            Refusal::TooMuch => f.write_str("that is more than the house can count"),
        }
    }
}

impl fmt::Display for Failed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Failed::Journal(e) => e.fmt(f),
            Failed::Defect(what) => write!(f, "this is a defect in laicai: {what}"),
        }
    }
}

impl core::error::Error for Failed {}

impl fmt::Display for Broken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Broken::Reservation(id) => write!(f, "reservation {id:?} is no payment"),
            Broken::Uneven(id) => write!(f, "account {id:?} was settled and not paid"),
            Broken::Total(_) => {
                f.write_str("the parties do not have, between them, what was brought in")
            }
            Broken::Crowded(n) => {
                write!(
                    f,
                    "{n} payments wait, too many for a house of so many parties"
                )
            }
            Broken::Idle => f.write_str("payments wait that could settle"),
            Broken::Memory => f.write_str("what is remembered is not what the book says"),
        }
    }
}
