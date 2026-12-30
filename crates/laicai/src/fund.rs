//! `laicai fund`: which account pays which bill, and what has to be moved
//! first.
//!
//! The file says what is in every account, what comes in when, which
//! account may pay which bill and what that costs, and how money gets from
//! one account to another. The answer is a plan that pays every bill on
//! its day for less than any other, or the bills that nobody could pay
//! together, with what they need and the most that can be there in time.

use std::collections::BTreeMap;
use std::io::{self, BufWriter, Write};

use laicai_core::{Currency, Money};
use laicai_wire::fields::{Fields, Read, day, json as read_json};
use laicai_wire::fund::{Bill, Comes, DAYS, Move, No, Question, Way, plan};
use serde_json::{Value, json};

pub(crate) fn run(args: &[String]) -> Result<(), String> {
    let path = args.first().ok_or("which file?")?;
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let asked = Asked::read(&text).map_err(|e| format!("{path}: {e}"))?;
    let rows = asked.answer().map_err(|e| format!("{path}: {e}"))?;
    let mut out = BufWriter::new(io::stdout().lock());
    for row in rows {
        writeln!(out, "{row}").map_err(|e| format!("writing answers: {e}"))?;
    }
    out.flush().map_err(|e| format!("writing answers: {e}"))
}

/// Names, numbered as they come, none of them twice.
#[derive(Default)]
struct Listed {
    names: Vec<String>,
    numbers: BTreeMap<String, u32>,
}

impl Listed {
    fn add(&mut self, name: String) -> Read<u32> {
        let new = u32::try_from(self.names.len()).map_err(|_| "too many names")?;
        if self.numbers.insert(name.clone(), new).is_some() {
            return Err(format!("`{name}` is there twice"));
        }
        self.names.push(name);
        Ok(new)
    }

    fn find(&self, name: &str) -> Read<u32> {
        let found = self.numbers.get(name).copied();
        found.ok_or_else(|| format!("nothing here is called `{name}`"))
    }
}

struct Asked {
    currency: Currency,
    /// Every day from today on, as `yyyymmdd`.
    calendar: Vec<u32>,
    accounts: Listed,
    bills: Listed,
    question: Question,
}

impl Asked {
    fn read(text: &str) -> Read<Asked> {
        let mut file = Fields::of("the file", read_json(text)?)?;
        if file.number("laicai_fund")? != 1 {
            return Err("`laicai_fund` must be 1, the only version there is".into());
        }
        let code = file.text("currency")?;
        let currency = Currency::from_code(&code)
            .ok_or_else(|| format!("`{code}` is not a currency laicai knows"))?;
        let today = date(&mut file, "today")?;
        let mut asked = Asked {
            currency,
            calendar: calendar(today),
            accounts: Listed::default(),
            bills: Listed::default(),
            question: Question::default(),
        };
        let bills = list(&mut file, "bills")?;
        let accounts = list(&mut file, "accounts")?;
        let comes = list(&mut file, "comes")?;
        let moves = list(&mut file, "moves")?;
        file.done()?;
        for bill in bills {
            let mut bill = Fields::of("a bill", bill)?;
            asked.bills.add(bill.text("name")?)?;
            let amount = asked.money(&mut bill, "amount")?;
            let due = asked.day(&mut bill, "due")?;
            bill.done()?;
            asked.question.bills.push(Bill { amount, due });
        }
        for account in accounts {
            asked.account(account)?;
        }
        for one in comes {
            let mut one = Fields::of("what comes in", one)?;
            let pot = asked.accounts.find(&one.text("to")?)?;
            let day = asked.day(&mut one, "on")?;
            let amount = asked.money(&mut one, "amount")?;
            one.done()?;
            asked.question.comes.push(Comes { pot, day, amount });
        }
        for one in moves {
            let mut one = Fields::of("a move", one)?;
            let from = asked.accounts.find(&one.text("from")?)?;
            let to = asked.accounts.find(&one.text("to")?)?;
            let days = one.number("days")?;
            let days = u32::try_from(days).map_err(|_| "a move that takes too long")?;
            let cost = one.number("cost_millionths")?;
            one.done()?;
            let moves = &mut asked.question.moves;
            moves.push(Move {
                from,
                to,
                days,
                cost,
            });
        }
        Ok(asked)
    }

    /// An account, with what is in it and which bills it may pay.
    fn account(&mut self, account: Value) -> Read<()> {
        let mut account = Fields::of("an account", account)?;
        let name = account.text("name")?;
        let pot = self.accounts.add(name.clone())?;
        let amount = self.money(&mut account, "balance")?;
        let cost = account.number("cost_millionths")?;
        let pays = account.take("pays")?;
        account.done()?;
        self.question.pots = pot + 1;
        self.question.comes.push(Comes {
            pot,
            day: 0,
            amount,
        });
        let bills: Vec<u32> = match pays {
            Value::String(all) if all == "all" => (0..).take(self.bills.names.len()).collect(),
            Value::Array(bills) => {
                let named = bills.iter().map(|b| b.as_str().unwrap_or_default());
                named.map(|b| self.bills.find(b)).collect::<Read<_>>()?
            }
            _ => return Err(format!("`pays` of `{name}` is \"all\" or a list of bills")),
        };
        let ways = bills.into_iter().map(|bill| Way { pot, bill, cost });
        self.question.ways.extend(ways);
        Ok(())
    }

    fn money(&self, fields: &mut Fields, key: &str) -> Read<u64> {
        let amount = fields.money(key, self.currency)?;
        u64::try_from(amount).map_err(|_| format!("`{key}` is too much"))
    }

    fn day(&self, fields: &mut Fields, key: &str) -> Read<u32> {
        let wanted = date(fields, key)?;
        let found = self.calendar.binary_search(&wanted).ok();
        let found = found.and_then(|at| u32::try_from(at).ok());
        found.ok_or_else(|| {
            format!(
                "`{key}` is before today or more than {DAYS} days off: {}",
                written(wanted)
            )
        })
    }

    /// The plan, a line for each thing to do in the sequence of days, and
    /// its cost. Or why there is none, which is an answer too.
    fn answer(&self) -> Read<Vec<Value>> {
        let q = &self.question;
        let money = |n: u64| Money::from_minor(i128::from(n), self.currency).to_string();
        let on = |day: u32| written(self.calendar[day as usize]);
        let account = |pot: u32| &self.accounts.names[pot as usize];
        let plan = match plan(q) {
            Ok(plan) => plan,
            Err(No::Short(short)) => {
                let bills = short.bills.iter().map(|b| &self.bills.names[*b]);
                return Ok(vec![json!({
                    "possible": false,
                    "bills_that_cannot_all_be_paid": bills.collect::<Vec<_>>(),
                    "need": money(short.need),
                    "can_be_there_in_time": money(short.have),
                    "short_by": money(short.need - short.have),
                })]);
            }
            Err(No::Bill(at)) => {
                return Err(format!("`{}` is a bill of nothing", self.bills.names[at]));
            }
            Err(No::Way(_) | No::Move(_)) => {
                return Err("a cost, or the days a move takes, is more than can be".into());
            }
            Err(No::TooMuch | No::Comes(_)) => return Err("more than can be counted".into()),
            Err(No::Unproven(why)) => return Err(format!("a plan without its proof: {why:?}")),
        };
        let mut rows: Vec<(u32, u8, Value)> = Vec::new();
        for (at, day, amount) in &plan.moved {
            let m = q.moves[*at];
            let row = json!({
                "on": on(*day), "move": money(*amount), "from": account(m.from),
                "to": account(m.to), "there_on": on(*day + m.days),
            });
            rows.push((*day, 0, row));
        }
        for (at, amount) in &plan.pays {
            let way = q.ways[*at];
            let due = q.bills[way.bill as usize].due;
            let row = json!({
                "on": on(due), "pay": money(*amount), "from": account(way.pot),
                "bill": self.bills.names[way.bill as usize],
            });
            rows.push((due, 1, row));
        }
        rows.sort_by_key(|(day, kind, _)| (*day, *kind));
        let mut rows: Vec<Value> = rows.into_iter().map(|(_, _, row)| row).collect();
        // Costs are in millionths of the smallest unit, and whoever charges
        // one may round it up.
        let moved = plan.moved.iter().map(|(at, _, n)| (*n, q.moves[*at].cost));
        let paid = plan.pays.iter().map(|(at, n)| (*n, q.ways[*at].cost));
        let charge = |(n, cost)| (u128::from(n) * u128::from(cost)).div_ceil(1_000_000);
        let cost = moved.chain(paid).map(charge).sum::<u128>();
        let cost = u64::try_from(cost).map_err(|_| "too much")?;
        rows.push(json!({ "possible": true, "costs_no_more_than": money(cost) }));
        Ok(rows)
    }
}

fn list(file: &mut Fields, key: &str) -> Read<Vec<Value>> {
    match file.take(key)? {
        Value::Array(listed) => Ok(listed),
        _ => Err(format!("`{key}` must be a list")),
    }
}

fn date(fields: &mut Fields, key: &str) -> Read<u32> {
    let text = fields.text(key)?;
    day(&text).ok_or_else(|| format!("`{key}` must be a yyyy-mm-dd date, got `{text}`"))
}

fn written(date: u32) -> String {
    let (year, month, day) = (date / 10_000, date / 100 % 100, date % 100);
    format!("{year:04}-{month:02}-{day:02}")
}

/// `today` and the [`DAYS`] after it.
fn calendar(today: u32) -> Vec<u32> {
    let next = |date: &u32| {
        let (year, month) = (date / 10_000, date / 100 % 100);
        let first_of_next = if month == 12 {
            (year + 1) * 10_000 + 101
        } else {
            (date / 100 + 1) * 100 + 1
        };
        let tomorrow = day(&written(date + 1));
        Some(tomorrow.unwrap_or(first_of_next))
    };
    let days = std::iter::successors(Some(today), next);
    days.take(DAYS as usize + 1).collect()
}

#[cfg(test)]
mod tests {
    use laicai_core::day_number;

    use super::*;

    #[test]
    fn the_calendar_has_every_day_once() {
        let days = calendar(20_271_230);
        assert_eq!(days[..3], [20_271_230, 20_271_231, 20_280_101]);
        assert!(days.contains(&20_280_229) && !days.contains(&20_290_229));
        let next = |two: &[u32]| day_number(two[1]) == day_number(two[0]) + 1;
        assert!(days.windows(2).all(next));
    }
}
