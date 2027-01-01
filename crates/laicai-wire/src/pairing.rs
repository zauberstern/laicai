//! A bank's statement held against a book, line by line.
//!
//! Two lines can be the same when currency, amount and sign agree and they
//! are not more than so many days apart. [`reconcile`] pairs as many as can
//! be, and of those ways takes the one whose days and words are nearest
//! ([`laicai_lens::pair`]). Then it looks at what is left for a line that is
//! several on the other side.
//!
//! Words decide only between lines whose money agrees. A pair of which every
//! word differs is still a pair, and says how far it was off.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use laicai_core::Currency;
use laicai_lens::flow::Fault;
use laicai_lens::pair::{Maybe, Split, pair, split};

/// What a day between two lines costs.
const A_DAY: u64 = 10;

/// What it costs when none of the words are the same: six days, since a bank
/// is late more often than it has the wrong name.
const NO_WORD: u64 = 60;

/// The most lines one is looked for as. That there is no other answer is
/// asked of any number of them.
const PARTS: usize = 12;

/// The most sums tried for one line.
const SUMS: usize = 200_000;

/// The most pairs that are weighed. Two thousand lines of one amount on
/// either side are as many as this.
const PAIRS: usize = 4_000_000;

/// Why a statement could not be paired.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unpaired {
    /// Too many lines could be too many others, this one of the statement
    /// among them.
    TooAlike(usize),
    /// The pairing did not pass its own proof, or there are more lines than
    /// can be numbered.
    Unproven(Fault),
}

impl From<Fault> for Unpaired {
    fn from(why: Fault) -> Unpaired {
        Unpaired::Unproven(why)
    }
}

impl core::fmt::Display for Unpaired {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Unpaired::TooAlike(_) => write!(
                f,
                "there are more than {PAIRS} pairs of lines with the same amount near each \
                 other; allow fewer days, or take a shorter time at once"
            ),
            Unpaired::Unproven(why) => write!(f, "a pairing without its proof: {why:?}"),
        }
    }
}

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
    /// Whether it does not rest on a guess: it is in every pairing of as many
    /// lines, or the two share more words than either does with any other
    /// line it could be. For several lines that are one: no others add up to
    /// it.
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
/// See [`Unpaired`].
pub fn reconcile(statement: &[Line], book: &[Line], days: u32) -> Result<Reconciled, Unpaired> {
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
                if maybes.len() == PAIRS {
                    return Err(Unpaired::TooAlike(a));
                }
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
    // The same, but for lines that are paired by a guess: they are free too.
    let (mut theirs_maybe, mut ours_maybe) = (theirs.clone(), ours.clone());
    for pair in pair(ones, others, &maybes, alone)? {
        let maybe = maybes[pair.maybe];
        let (one, other) = (maybe.one as usize, maybe.other as usize);
        let sure = forced.contains(&pair.maybe) || told[pair.maybe];
        (theirs[one], ours[other]) = (false, false);
        (theirs_maybe[one], ours_maybe[other]) = (!sure, !sure);
        found.matches.push(Match {
            statement: vec![one],
            book: vec![other],
            sure,
            days: statement[one].day.abs_diff(book[other].day),
        });
    }

    let theirs_too = Side {
        lines: statement,
        free: &theirs,
        guessed: &theirs_maybe,
    };
    let ours_too = Side {
        lines: book,
        free: &ours,
        guessed: &ours_maybe,
    };
    let several = several(&theirs_too, &ours_too, days);
    for (a, b, days, sure) in several {
        for l in &a {
            theirs[*l] = false;
        }
        for l in &b {
            ours[*l] = false;
        }
        found.matches.push(Match {
            statement: a,
            book: b,
            sure,
            days,
        });
    }
    found.matches.sort_by(|a, b| a.statement.cmp(&b.statement));
    let left = |free: &[bool]| (0..free.len()).filter(|i| free[*i]).collect();
    (found.statement_alone, found.book_alone) = (left(&theirs), left(&ours));
    Ok(found)
}

/// The lines of one side, those that are in no pair, and those that are in
/// none or in one by a guess.
struct Side<'a> {
    lines: &'a [Line],
    free: &'a [bool],
    guessed: &'a [bool],
}

impl Side<'_> {
    /// Each free line that is several of the other side's, those, the most
    /// days between, and whether it is sure: it is the only answer also when
    /// every guess is undone, and no line like it was paired by one.
    fn made_of(&self, parts: &Side<'_>, days: u32) -> Vec<(usize, Vec<usize>, u32, bool)> {
        let all = sums(
            self.lines,
            self.free,
            parts.lines,
            parts.free,
            (days, PARTS),
        );
        let undone = (days, usize::MAX);
        let undone = sums(self.lines, self.free, parts.lines, parts.guessed, undone);
        let guessed = like_a_guess(self.lines, self.free, self.guessed);
        let sure = |found: &(usize, Vec<usize>, u32)| {
            !guessed.contains(&money(&self.lines[found.0])) && undone.contains(found)
        };
        all.into_iter()
            .map(|found| {
                let sure = sure(&found);
                (found.0, found.1, found.2, sure)
            })
            .collect()
    }
}

/// One line of theirs that is several of ours, and the other way round:
/// their lines, ours, the days between and whether it is sure. A line that
/// two answers claim belongs to neither.
fn several(
    theirs: &Side<'_>,
    ours: &Side<'_>,
    days: u32,
) -> Vec<(Vec<usize>, Vec<usize>, u32, bool)> {
    let one = theirs.made_of(ours, days).into_iter();
    let one = one.map(|(one, parts, spread, sure)| (vec![one], parts, spread, sure));
    let other = ours.made_of(theirs, days).into_iter();
    let other = other.map(|(one, parts, spread, sure)| (parts, vec![one], spread, sure));
    let mut several: Vec<_> = one.chain(other).collect();
    let (mut in_theirs, mut in_ours) = (BTreeMap::new(), BTreeMap::new());
    for (a, b, ..) in &several {
        for l in a {
            *in_theirs.entry(*l).or_insert(0) += 1;
        }
        for l in b {
            *in_ours.entry(*l).or_insert(0) += 1;
        }
    }
    several.retain(|(a, b, ..)| {
        a.iter().all(|l| in_theirs[l] == 1) && b.iter().all(|l| in_ours[l] == 1)
    });
    several
}

/// What two lines have to have in common to be the same.
fn money(line: &Line) -> (Currency, i128) {
    (line.currency, line.amount)
}

/// The amounts of the lines that a guess has paired: those that are not
/// `free` and `maybe` would be.
fn like_a_guess(lines: &[Line], free: &[bool], maybe: &[bool]) -> BTreeSet<(Currency, i128)> {
    let guessed = lines.iter().zip(free.iter().zip(maybe));
    let guessed = guessed.filter(|(_, (free, maybe))| !**free && **maybe);
    guessed.map(|(line, _)| money(line)).collect()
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
/// the sum of, if exactly one set of no more than `most` is, and the most
/// days between.
fn sums(
    wholes: &[Line],
    free: &[bool],
    parts: &[Line],
    free_parts: &[bool],
    (days, most): (u32, usize),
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
        if let Split::Only(places) = split(size(whole), &sizes, most, SUMS) {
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
        assert!(found.matches.iter().all(|m| m.sure));
        // Two lines of 600 and one set that makes it up: neither gets it.
        let bank = [line(5, -600, "one"), line(5, -600, "two")];
        let found = reconcile(&bank, &book[..2], 3).unwrap();
        assert_eq!(found.matches, []);
        assert_eq!(found.statement_alone, [0, 1]);
    }

    #[test]
    fn a_sum_that_rests_on_a_guess_is_not_sure() {
        // Whichever of the two of 100 the card paid, the other is in the
        // batch.
        let bank = [line(1, -100, "card"), line(1, -300, "batch")];
        let book = [
            line(1, -100, "Baker"),
            line(1, -100, "Florist"),
            line(1, -200, "Gardener"),
        ];
        for (bank, book) in [(&bank[..], &book[..]), (&book[..], &bank[..])] {
            let found = reconcile(bank, book, 3).unwrap();
            assert_eq!(found.matches.len(), 2);
            assert!(found.matches.iter().all(|m| !m.sure), "{found:?}");
        }
    }

    #[test]
    fn a_sum_is_not_sure_if_very_many_lines_add_up_to_it_too() {
        let many = [28, 165, 138, 96, 43, 141, 71, 52, 167, 139, 24, 165, 71];
        let mut book = vec![line(1, -600, "a"), line(1, -700, "b")];
        book.extend(many.map(|cents| line(1, -cents, "c")));
        let bank = [line(1, -1_300, "batch")];
        let found = reconcile(&bank, &book, 3).unwrap();
        assert_eq!(found.matches[0].book, [0, 1]);
        assert!(!found.matches[0].sure);
    }

    #[test]
    fn too_many_that_are_alike_are_refused() {
        let same = vec![line(1, -100, ""); 2_001];
        let refused = reconcile(&same, &same, 3);
        assert_eq!(refused, Err(Unpaired::TooAlike(1_999)));
    }
}
