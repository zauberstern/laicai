//! `laicai deleverage`: an account cannot pay, nobody takes its position, and
//! it is taken out of the positions on the other side. Who gives up how much,
//! and whether what a venue did is that. This only reads files.

use std::collections::BTreeMap;
use std::io::{self, BufWriter, Write};

use laicai_core::{Currency, Money, Rate, Units};
use laicai_wire::cuts::{Fault, Held, Move, Rule, Unfit, check, cut, least_unpaid, unpaid};
use laicai_wire::fields::{Fields, Read, json as read_json};
use serde_json::{Map, Value, json};

use crate::args::{Args, read_text};

pub(crate) fn run(args: &Args) -> Result<(), String> {
    let path = args.word("which positions? give the file")?;
    let code = args.flag("--currency").unwrap_or("USD");
    let currency = Currency::from_code(code)
        .ok_or_else(|| format!("--currency: `{code}` is not a currency laicai knows"))?;
    let side = Side::read(&read_text(path)?, currency).map_err(|e| format!("{path}: {e}"))?;
    let off = args.flag("--cut").ok_or("how much? give --cut <units>")?;
    let off = units(off).map_err(|e| format!("--cut: {e}"))?;
    let far = |name: &str| {
        let wrong = |e| format!("{name} wants a price above nothing: {e}");
        let rate = args.flag(name).map(Rate::parse);
        rate.transpose()
            .map_err(wrong)?
            .map(|r| go(r, currency))
            .transpose()
    };
    let price = far("--price")?.ok_or("at what price? give --price <price>")?;
    let against = far("--against")?;
    let rule = match against {
        Some(go) if args.given("--even") => Rule::Even(go),
        _ => Rule::Leverage,
    };
    let words = |e| in_words(e, &side);
    let kept = cut(&side.held, off, rule).map_err(words)?;
    // What found the answer is not what vouches for it.
    let sound = check(&side.held, off, rule, &kept);
    sound.map_err(|e| format!("the answer did not pass its check: {e:?}"))?;

    let asked = Asked {
        side: &side,
        off,
        price,
        against,
        currency,
    };
    let mut rows = Vec::new();
    if let Some(plan) = args.flag("--check") {
        let theirs = side.plan(&read_text(plan)?);
        let theirs = theirs.map_err(|e| format!("{plan}: {e}"))?;
        let said = check(&side.held, off, rule, &theirs);
        if said == Err(Fault::Sum) {
            return Err(format!(
                "{plan}: it does not cut {} in all",
                Units(off.into())
            ));
        }
        let mut row = asked.comes_to("theirs", &theirs)?;
        row.insert("is_the_rule".into(), said.is_ok().into());
        if said.is_err() {
            // The same sum is cut, so if one keeps more than by the rule,
            // another keeps less.
            let mut name = |what: &str, wrong: fn(&u64, &u64) -> bool| {
                if let Some(at) = theirs.iter().zip(&kept).position(|(t, k)| wrong(t, k)) {
                    row.insert(what.into(), side.names[at].as_str().into());
                }
            };
            name("keeps_too_much", |theirs, rule| theirs > rule);
            name("before", |theirs, rule| theirs < rule);
        }
        rows.push(Value::Object(row));
    } else {
        for ((name, held), kept) in side.names.iter().zip(&side.held).zip(&kept) {
            let [off, left] = [held.units - kept, *kept].map(|u| Units(u.into()).to_string());
            rows.push(json!({ "account": name, "cut": off, "left": left }));
        }
    }
    let name = if args.given("--even") {
        "even"
    } else {
        "leverage"
    };
    rows.push(Value::Object(asked.comes_to(name, &kept)?));
    let mut out = BufWriter::new(io::stdout().lock());
    for row in rows {
        writeln!(out, "{row}").map_err(|e| format!("writing answers: {e}"))?;
    }
    out.flush().map_err(|e| format!("writing answers: {e}"))
}

/// The accounts on the side that is cut.
struct Side {
    names: Vec<String>,
    held: Vec<Held>,
}

impl Side {
    /// One JSON object to a line: `{"account":"a","units":"1.5","worth":"200.00"}`.
    fn read(text: &str, currency: Currency) -> Read<Side> {
        let (mut names, mut held) = (Vec::new(), Vec::new());
        let mut seen = BTreeMap::new();
        each(text, |line, at| {
            let mut line = Fields::of("a position", line)?;
            let name = line.text("account")?;
            let units = units(&line.text("units")?).map_err(|e| format!("`units`: {e}"))?;
            let worth = line.money("worth", currency)?;
            let worth = u64::try_from(worth).map_err(|_| "`worth` is too much")?;
            line.done()?;
            if units == 0 || worth == 0 {
                return Err(format!(
                    "`{name}` holds nothing or is worth nothing, and cannot be cut"
                ));
            }
            if let Some(before) = seen.insert(name.clone(), at) {
                return Err(format!("`{name}` is on line {before} already"));
            }
            names.push(name);
            held.push(Held { units, worth });
            Ok(())
        })?;
        if names.is_empty() {
            return Err("nobody holds anything".into());
        }
        Ok(Side { names, held })
    }

    /// What everybody keeps by a plan, `{"account":"a","cut":"0.5"}` to a
    /// line. Whom it does not name it does not cut, and a line that is no
    /// account's, such as the last one this command writes, says nothing.
    fn plan(&self, text: &str) -> Read<Vec<u64>> {
        let place: BTreeMap<&str, usize> = self.names.iter().map(String::as_str).zip(0..).collect();
        let mut kept: Vec<u64> = self.held.iter().map(|h| h.units).collect();
        let mut seen = vec![false; kept.len()];
        each(text, |line, _| {
            let mut line = Fields::of("a cut", line)?;
            if !line.has("account") {
                return Ok(());
            }
            let name = line.text("account")?;
            let off = units(&line.text("cut")?).map_err(|e| format!("`cut`: {e}"))?;
            line.maybe("left");
            line.done()?;
            let at = *place
                .get(name.as_str())
                .ok_or_else(|| format!("nobody is called `{name}`"))?;
            if std::mem::replace(&mut seen[at], true) {
                return Err(format!("`{name}` is cut twice"));
            }
            kept[at] = (kept[at].checked_sub(off))
                .ok_or_else(|| format!("`{name}` does not hold as much as is cut"))?;
            Ok(())
        })?;
        Ok(kept)
    }
}

struct Asked<'a> {
    side: &'a Side,
    off: u64,
    price: Move,
    against: Option<Move>,
    currency: Currency,
}

impl Asked<'_> {
    /// What it comes to if everybody keeps so much.
    fn comes_to(&self, by: &str, kept: &[u64]) -> Read<Map<String, Value>> {
        let held = &self.side.held;
        let before: Vec<u64> = held.iter().map(|h| h.units).collect();
        let cuts = || held.iter().zip(kept).map(|(h, k)| (h.units - k, h.units));
        let most = cuts().map(|(off, had)| u128::from(off) * 10_000 / u128::from(had));
        let mut row = Map::new();
        let mut say = |name: &str, what: Value| row.insert(name.into(), what);
        say("by", by.into());
        say("cut", Units(self.off.into()).to_string().into());
        say("accounts", held.len().into());
        say("touched", cuts().filter(|(off, _)| *off > 0).count().into());
        say("largest_cut", percent(most.max().unwrap_or(0)).into());
        say("highest_leverage_before", self.leverage(&before).into());
        say("highest_leverage_after", self.leverage(kept).into());
        if let Some(go) = self.against {
            let words = |e| in_words(e, self.side);
            // Rounded up, so that nothing is said to be paid that is not.
            let money = |parts: u128| {
                let minor = parts.div_ceil(u128::from(go.parts));
                let minor = i128::try_from(minor).unwrap_or(i128::MAX);
                Value::from(Money::from_minor(minor, self.currency).to_string())
            };
            say(
                "unpaid_if_it_goes_against",
                money(unpaid(held, kept, go).map_err(words)?),
            );
            say(
                "least_there_could_be",
                money(least_unpaid(held, self.off, go).map_err(words)?),
            );
        }
        Ok(row)
    }

    /// The highest leverage of any account, to the hundredth, rounded up.
    fn leverage(&self, kept: &[u64]) -> String {
        let (lost, parts) = (u128::from(self.price.lost), u128::from(self.price.parts));
        let each = self.side.held.iter().zip(kept).map(|(h, kept)| {
            // In two steps, because a hundred times the value may not fit.
            let (value, worth) = (u128::from(*kept) * lost, u128::from(h.worth) * parts);
            value / worth * 100 + (value % worth * 100).div_ceil(worth)
        });
        let highest = each.max().unwrap_or(0);
        format!("{}.{:02}", highest / 100, highest % 100)
    }
}

/// Hundredths of a percent, as a percentage.
fn percent(n: u128) -> String {
    format!("{}.{:02}%", n / 100, n % 100)
}

/// Gives every line that is not empty to `add`, with its number.
fn each(text: &str, mut add: impl FnMut(Value, usize) -> Read<()>) -> Read<()> {
    for (at, line) in (1..).zip(text.lines()) {
        if !line.trim().is_empty() {
            let read = read_json(line).and_then(|line| add(line, at));
            read.map_err(|e| format!("line {at}: {e}"))?;
        }
    }
    Ok(())
}

/// Units in millionths.
fn units(text: &str) -> Read<u64> {
    let wrong =
        || format!("wants a number of units with at most six decimals, as \"12.5\", got `{text}`");
    let units = Units::parse(text).map_err(|_| wrong())?;
    u64::try_from(units.0).map_err(|_| wrong())
}

/// A price in minor units of money for so many millionths of a unit.
fn go(price: Rate, currency: Currency) -> Read<Move> {
    let lost = u64::try_from(price.scaled()).map_err(|_| "that price is too high")?;
    // Ten decimals of the price and six of the units, less those of the money.
    let parts = 10_u64.pow(16_u32.saturating_sub(currency.exponent().into()));
    Ok(Move { lost, parts })
}

fn in_words(e: Unfit, side: &Side) -> String {
    match e {
        Unfit::Account(at) => format!("`{}` holds nothing or is worth nothing", side.names[at]),
        Unfit::TooMuch => "--cut is more than all of them hold".into(),
        Unfit::TooLarge => "all of it together is more than can be counted".into(),
        Unfit::Move => "that price is more than can be counted".into(),
    }
}
