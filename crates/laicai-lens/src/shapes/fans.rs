//! Money that spreads out and meets again, and money that is gathered in.

use super::ledger::Entry;
use super::{GATHERED_FROM, Payment, Seen, Shape, Shapes};

/// The fewest accounts a spread goes through.
const SPREAD_THROUGH: usize = 2;

impl Shapes {
    pub(super) fn spreads(&mut self, payment: Payment, seen: &mut Seen) {
        let oldest = payment.time.saturating_sub(self.rules.spread_within);
        let (through, target) = (payment.from, payment.to);
        let mut desk = std::mem::take(&mut self.desk);
        let mut steps = self.rules.steps;
        // Who else paid the target, and when last; read when first needed.
        let mut others: Option<Vec<Payer>> = None;
        let mut widest: Option<(usize, u32)> = None;
        let payers = self.account(target).received.entries.len();
        for paid in self.account(through).received.back(oldest, payment.time) {
            if steps == 0 {
                seen.spreads_whole = false;
                break;
            }
            steps -= 1;
            // Each source once: at the first payment it made in the window.
            if paid.before > oldest || paid.peer == target {
                continue;
            }
            let source = paid.peer;
            let made = self.account(source).paid.entries.len();
            let cost = made.min(payers);
            if cost > steps {
                seen.spreads_whole = false;
                continue;
            }
            steps -= cost;
            let count = if made <= payers {
                self.account(source)
                    .paid
                    .since(oldest)
                    .take_while(|e| e.time < payment.time)
                    .filter(|e| e.before <= oldest && e.peer != through)
                    .filter(|e| self.pair(e.peer, target).is_some_and(|l| l.time > e.time))
                    .count()
            } else {
                let others = others.get_or_insert_with(|| {
                    desk.clear();
                    self.account(target)
                        .received
                        .back(oldest, u64::MAX)
                        .filter(|e| e.peer != through && desk.first_met(e.peer))
                        .map(|e| Payer {
                            account: e.peer,
                            time: e.time,
                        })
                        .collect()
                });
                others
                    .iter()
                    .filter(|o| {
                        self.first_between(source, o.account, oldest, &mut steps)
                            .is_some_and(|first| first.time < o.time)
                    })
                    .count()
            };
            seen.spreads_whole &= steps > 0;
            let count = count + 1;
            if count >= SPREAD_THROUGH {
                seen.spreads.push(count);
                if widest.is_none_or(|(most, _)| count > most) {
                    widest = Some((count, source));
                }
            }
        }
        self.desk = desk;
        seen.spreads.sort_unstable();
        if let Some((_, source)) = widest {
            // The same payments are read once more as for the count.
            seen.shapes.push(self.legs(source, payment, oldest, payers));
        }
    }

    /// The first payment from one account to another since `oldest`, or as
    /// far back towards it as the steps go.
    pub(super) fn first_between(
        &self,
        from: u32,
        to: u32,
        oldest: u64,
        steps: &mut usize,
    ) -> Option<&Entry> {
        let paid = &self.account(from).paid;
        let latest = self.pair(from, to)?;
        let mut entry = paid.at(latest.paid_at).filter(|e| e.time >= oldest)?;
        while entry.before > oldest && *steps > 0 {
            *steps -= 1;
            entry = paid.at(entry.before_at)?;
        }
        Some(entry)
    }

    /// The legs of the spread from `source` that `payment` completes, the
    /// earliest first, the payer's own at the end. `payers` is how many
    /// payments the target received.
    pub(super) fn legs(&self, source: u32, payment: Payment, oldest: u64, payers: usize) -> Shape {
        let (through, target) = (payment.from, payment.to);
        let mut steps = self.rules.steps;
        let paid = &self.account(source).paid;
        let mut legs: Vec<(u64, Option<u64>)> = if paid.entries.len() <= payers {
            paid.since(oldest)
                .take_while(|e| e.time < payment.time)
                .filter(|e| e.before <= oldest && e.peer != through)
                .filter_map(|first| {
                    let on = self.pair(first.peer, target)?;
                    (on.time > first.time).then_some((first.number, Some(on.number)))
                })
                .collect()
        } else {
            // An account's latest payment to the target has none after it.
            let latest = |e: &&Entry| {
                let on = self.pair(e.peer, target);
                e.peer != through && on.is_some_and(|on| on.number == e.number)
            };
            let received = &self.account(target).received;
            let others = received.back(oldest, u64::MAX).filter(latest);
            others
                .filter_map(|on| {
                    let first = self.first_between(source, on.peer, oldest, &mut steps)?;
                    (first.time < on.time).then_some((first.number, Some(on.number)))
                })
                .collect()
        };
        legs.sort_unstable();
        let mut steps = self.rules.steps;
        let own = self.first_between(source, through, oldest, &mut steps);
        legs.extend(own.map(|first| (first.number, None)));
        Shape::Spread { source, legs }
    }

    pub(super) fn gathering(&mut self, payment: Payment, seen: &mut Seen) {
        let oldest = payment.time.saturating_sub(self.rules.within);
        let mut desk = std::mem::take(&mut self.desk);
        desk.clear();
        let (mut covered, mut payers, mut steps) = (0u128, 0, self.rules.steps);
        let mut numbers = Vec::new();
        for entry in self
            .account(payment.from)
            .received
            .back(oldest, payment.time)
        {
            if steps == 0 {
                seen.gathered_whole = false;
                break;
            }
            steps -= 1;
            if entry.currency != payment.currency || entry.amount > payment.amount / 2 {
                continue;
            }
            covered = covered.saturating_add(entry.amount);
            payers += usize::from(desk.first_met(entry.peer));
            numbers.push(entry.number);
            if covered >= payment.amount {
                break;
            }
        }
        self.desk = desk;
        if covered >= payment.amount && payers >= GATHERED_FROM {
            seen.gathered = payers;
            seen.shapes.push(Shape::Gathering(numbers));
        }
    }
}

/// An account that paid the target, and when it last did.
struct Payer {
    pub(super) account: u32,
    pub(super) time: u64,
}
