//! A bank's statement held against a book, line by line.
//!
//! Two lines can be the same when they are of one currency and one amount,
//! the sign with it, and not more than so many days apart. Of all ways to
//! pair them [`reconcile`] takes one that pairs as many as can be, and of
//! those the one whose days and words are nearest together
//! ([`laicai_lens::pair`]). Then it looks at what is left for a line that
//! is several on the other side.
//!
//! The words decide only between lines whose money agrees. A pair of which
//! every word differs is still a pair, and says how many days and words it
//! was off, because a bank that writes `SEPA 0099` for a payment to a baker
//! has not made a mistake.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use laicai_core::Currency;
use laicai_lens::flow::Fault;
use laicai_lens::pair::{Maybe, Split, pair, split};

/// What a day between two lines costs.
const A_DAY: u64 = 10;

/// What it costs when none of the words are the same: six days, since a bank
/// is late more often than it has the wrong name.
const NO_WORD: u64 = 60;

/// The most lines one is looked for as.
const PARTS: usize = 12;

/// The most sums tried for one line.
const SUMS: usize = 200_000;

/// A line of a statement or of a book.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// The day, as a number: only differences count.
    pub day: u32,
    /// In which currency.
    pub currency: Currency,
    /// How much, in its smallest unit. What goes out is negative.
    pub amount: i128,
    /// What it says, whoever wrote it.
    pub text: String,
}

/// One of the statement's lines, or several, that are one of the book's,
/// or several. Never several on both sides.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Match {
    /// Lines of the statement, by their places.
    pub statement: Vec<usize>,
    /// Lines of the book.
    pub book: Vec<usize>,
    /// Whether it does not rest on a guess: it is there in every pairing
    /// of as many lines, whatever their words and however many days apart,
    /// or the two have words in common that no other line either could be
    /// has as many of.
    pub sure: bool,
    /// The most days between two lines of it.
    pub days: u32,
}

/// What came of it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reconciled {
    /// What was found, in the sequence of the statement.
    pub matches: Vec<Match>,
    /// Lines of the statement that are in no match.
    pub statement_alone: Vec<usize>,
    /// Lines of the book that are in no match.
    pub book_alone: Vec<usize>,
}

/// Pairs the lines of a statement with those of a book that are no more
/// than `days` apart.
///
/// # Errors
///
/// The pairing did not pass its own proof, or there are more lines than can
/// be numbered.
pub fn reconcile(statement: &[Line], book: &[Line], days: u32) -> Result<Reconciled, Fault> {
    let count = |lines: &[Line]| u32::try_from(lines.len()).map_err(|_| Fault::Shape);
    let (ones, others) = (count(statement)?, count(book)?);
    let said = |lines: &[Line]| -> Vec<BTreeSet<String>> {
        let words = lines.iter().map(|l| laicai_lens::names::words(&l.text));
        words.map(|w| w.into_iter().collect()).collect()
    };
    let (their_words, our_words) = (said(statement), said(book));

    let mut by_money: HashMap<(Currency, i128), Vec<u32>> = HashMap::new();
    for (at, line) in (0u32..).zip(book) {
        let same = by_money.entry((line.currency, line.amount));
        same.or_default().push(at);
    }
    let mut maybes = Vec::new();
    for (one, line) in (0u32..).zip(statement) {
        let same = by_money.get(&(line.currency, line.amount));
        for other in same.into_iter().flatten() {
            let (a, b) = (one as usize, *other as usize);
            let apart = line.day.abs_diff(book[b].day);
            if apart <= days {
                let cost = u64::from(apart) * A_DAY + unlike(&their_words[a], &our_words[b]);
                let other = *other;
                maybes.push(Maybe { one, other, cost });
            }
        }
    }
    // Two lines alone always cost more than the pair, so nothing is left
    // alone that could have been paired without leaving others alone.
    let alone = (u64::from(days) * A_DAY + NO_WORD) * (u64::from(ones.min(others)) + 1);
    let alone = alone.min(laicai_lens::flow::DEAREST);

    // The same without what days and words cost. A pair that is in all of
    // those follows from the money alone.
    let plain: Vec<Maybe> = maybes.iter().map(|m| Maybe { cost: 0, ..*m }).collect();
    let forced = pair(ones, others, &plain, 1)?.into_iter();
    let forced: BTreeSet<usize> = forced.filter(|p| p.sure).map(|p| p.maybe).collect();
    let told = told_by_words(&maybes, &their_words, &our_words);

    let mut found = Reconciled::default();
    let (mut theirs, mut ours) = (vec![true; statement.len()], vec![true; book.len()]);
    for pair in pair(ones, others, &maybes, alone)? {
        let maybe = maybes[pair.maybe];
        let (one, other) = (maybe.one as usize, maybe.other as usize);
        (theirs[one], ours[other]) = (false, false);
        found.matches.push(Match {
            statement: vec![one],
            book: vec![other],
            sure: forced.contains(&pair.maybe) || told[pair.maybe],
            days: statement[one].day.abs_diff(book[other].day),
        });
    }

    // One of theirs that is several of ours, and the other way round.
    let mut several = Vec::new();
    for (one, parts, spread) in sums(statement, &theirs, book, &ours, days) {
        several.push((vec![one], parts, spread));
    }
    for (one, parts, spread) in sums(book, &ours, statement, &theirs, days) {
        several.push((parts, vec![one], spread));
    }
    // A line that two answers claim belongs to neither.
    let (mut in_theirs, mut in_ours) = (BTreeMap::new(), BTreeMap::new());
    for (a, b, _) in &several {
        for l in a {
            *in_theirs.entry(*l).or_insert(0) += 1;
        }
        for l in b {
            *in_ours.entry(*l).or_insert(0) += 1;
        }
    }
    several.retain(|(a, b, _)| {
        a.iter().all(|l| in_theirs[l] == 1) && b.iter().all(|l| in_ours[l] == 1)
    });
    for (a, b, days) in several {
        for l in &a {
            theirs[*l] = false;
        }
        for l in &b {
            ours[*l] = false;
        }
        found.matches.push(Match {
            statement: a,
            book: b,
            sure: true,
            days,
        });
    }
    found.matches.sort_by(|a, b| a.statement.cmp(&b.statement));
    let left = |free: &[bool]| (0..free.len()).filter(|i| free[*i]).collect();
    (found.statement_alone, found.book_alone) = (left(&theirs), left(&ours));
    Ok(found)
}

/// Whether the words of each possible pair pick the one line out for the
/// other, both ways round.
fn told_by_words(
    maybes: &[Maybe],
    theirs: &[BTreeSet<String>],
    ours: &[BTreeSet<String>],
) -> Vec<bool> {
    let shared = maybes.iter().map(|m| {
        let (one, other) = (&theirs[m.one as usize], &ours[m.other as usize]);
        one.intersection(other).count()
    });
    let shared: Vec<usize> = shared.collect();
    // By line, the most words it shares with any, and with how many so many.
    let mut best = [BTreeMap::new(), BTreeMap::new()];
    for (maybe, shared) in maybes.iter().zip(&shared) {
        for (best, line) in best.iter_mut().zip([maybe.one, maybe.other]) {
            let (most, times) = best.entry(line).or_insert((0, 0));
            match shared.cmp(most) {
                std::cmp::Ordering::Greater => (*most, *times) = (*shared, 1),
                std::cmp::Ordering::Equal => *times += 1,
                std::cmp::Ordering::Less => {}
            }
        }
    }
    let only = |line: &u32, best: &BTreeMap<u32, (usize, usize)>, shared: usize| {
        shared > 0 && best[line] == (shared, 1)
    };
    let both = maybes.iter().zip(&shared);
    both.map(|(m, shared)| only(&m.one, &best[0], *shared) && only(&m.other, &best[1], *shared))
        .collect()
}

/// For every line of `wholes` that is `free`, the lines of `parts` it is
/// the sum of, if exactly one set of them is, and the most days between.
fn sums(
    wholes: &[Line],
    free: &[bool],
    parts: &[Line],
    free_parts: &[bool],
    days: u32,
) -> Vec<(usize, Vec<usize>, u32)> {
    let mut of: HashMap<(Currency, bool), Vec<usize>> = HashMap::new();
    for (at, part) in parts.iter().enumerate().filter(|(i, _)| free_parts[*i]) {
        let sign = part.amount < 0;
        of.entry((part.currency, sign)).or_default().push(at);
    }
    for of in of.values_mut() {
        of.sort_by_key(|i| parts[*i].day);
    }
    let size = |line: &Line| u64::try_from(line.amount.unsigned_abs()).unwrap_or(0);
    let mut found = Vec::new();
    for (one, whole) in wholes.iter().enumerate().filter(|(i, _)| free[*i]) {
        let Some(of) = of.get(&(whole.currency, whole.amount < 0)) else {
            continue;
        };
        let begin = of.partition_point(|i| parts[*i].day < whole.day.saturating_sub(days));
        let end = of.partition_point(|i| parts[*i].day <= whole.day.saturating_add(days));
        let of = &of[begin..end.max(begin)];
        let sizes: Vec<u64> = of.iter().map(|i| size(&parts[*i])).collect();
        if size(whole) == 0 {
            continue;
        }
        if let Split::Only(places) = split(size(whole), &sizes, PARTS, SUMS) {
            let mut lines: Vec<usize> = places.into_iter().map(|p| of[p]).collect();
            lines.sort_unstable();
            let spread = lines.iter().map(|i| parts[*i].day.abs_diff(whole.day));
            let spread = spread.max().unwrap_or(0);
            found.push((one, lines, spread));
        }
    }
    found
}

/// The share of the shorter text's words that the other does not have.
fn unlike(one: &BTreeSet<String>, other: &BTreeSet<String>) -> u64 {
    let least = one.len().min(other.len()) as u64;
    if least == 0 {
        return NO_WORD;
    }
    let shared = one.intersection(other).count() as u64;
    NO_WORD * (least - shared) / least
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(day: u32, amount: i128, text: &str) -> Line {
        Line {
            day,
            currency: Currency::EUR,
            amount,
            text: text.into(),
        }
    }

    #[test]
    fn the_nearest_first_is_not_the_best_together() {
        // The first line is nearest to the second of the book, and taking
        // that leaves the other two four days apart, more than allowed.
        let bank = [line(12, -900, "a"), line(14, -900, "b")];
        let book = [line(10, -900, "x"), line(13, -900, "y")];
        let found = reconcile(&bank, &book, 2).unwrap();
        let pairs = found
            .matches
            .iter()
            .map(|m| (m.statement[0], m.book[0], m.sure));
        assert_eq!(pairs.collect::<Vec<_>>(), [(0, 0, true), (1, 1, true)]);
    }

    #[test]
    fn words_decide_between_two_of_one_amount_and_nothing_else_does() {
        let bank = [
            line(5, -100, "SEPA Bakery Lindt"),
            line(5, -100, "Florist Rose"),
        ];
        let book = [
            line(5, -100, "Rose, florist"),
            line(5, -100, "Lindt bakery"),
        ];
        let found = reconcile(&bank, &book, 3).unwrap();
        assert!(found.matches.iter().all(|m| m.sure));
        assert_eq!(found.matches[0].book, [1]);
        // With the same words either way is as good.
        let bank = [line(5, -100, "rent"), line(5, -100, "rent")];
        let found = reconcile(&bank, &bank, 3).unwrap();
        assert_eq!(found.matches.len(), 2);
        assert!(found.matches.iter().all(|m| !m.sure));
    }

    #[test]
    fn one_line_is_found_as_several_on_either_side_unless_two_want_it() {
        let bank = [line(5, -600, "batch"), line(6, 100, "x"), line(7, 200, "y")];
        let book = [
            line(5, -100, "a"),
            line(4, -500, "b"),
            line(5, 300, "both"),
            line(5, 7, "?"),
        ];
        let found = reconcile(&bank, &book, 3).unwrap();
        let of = |m: &Match| (m.statement.clone(), m.book.clone(), m.days);
        let all: Vec<_> = found.matches.iter().map(of).collect();
        assert_eq!(all, [(vec![0], vec![0, 1], 1), (vec![1, 2], vec![2], 2)]);
        assert_eq!((found.statement_alone, found.book_alone), (vec![], vec![3]));
        // Two lines of 600 and one set that makes it up: neither gets it.
        let bank = [line(5, -600, "one"), line(5, -600, "two")];
        let found = reconcile(&bank, &book[..2], 3).unwrap();
        assert_eq!(found.matches, []);
        assert_eq!(found.statement_alone, [0, 1]);
    }
}
