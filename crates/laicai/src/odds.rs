//! `laicai odds`: prices of bets that contradict what their venue says of
//! them, and the orders that prove it. This reads files and sends nothing.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{self, BufRead, BufReader, BufWriter, Read as _, Write};

use laicai_core::{Rate, Units};
use laicai_wire::fields::{Fields, Read, json as read_json};
use laicai_wire::odds::{Contradiction, Level, ONE, Quote, Says, Unfit, WON, contradicting};
use serde_json::{Value, json};

use crate::args::{Args, read_text};

pub(crate) fn run(args: &Args) -> Result<(), String> {
    let path = args
        .flag("--says")
        .ok_or("what is said? give --says <file>")?;
    let fee = args.number_or("--fee", 0)?;
    if fee > 1_000_000 {
        return Err("--fee: no more than 1000000 millionths, which is all of it".into());
    }
    let mut asked = Asked {
        fee,
        ..Asked::default()
    };
    let text = read_text(path)?;
    asked.says(&text).map_err(|e| format!("{path}: {e}"))?;
    let said = asked.names.len();

    let path = args
        .flag("--book")
        .ok_or("which prices? give --book <file>")?;
    let input: Box<dyn io::Read> = if path == "-" {
        Box::new(io::stdin().lock())
    } else {
        Box::new(File::open(path).map_err(|e| format!("{path}: {e}"))?)
    };
    let mut out = BufWriter::new(io::stdout().lock());
    let mut say =
        |line: Value| writeln!(out, "{line}").map_err(|e| format!("writing answers: {e}"));
    let mut now = Moment::default();
    let mut lines = BufReader::with_capacity(1 << 20, input);
    let mut line = String::new();
    for at in 1_usize.. {
        line.clear();
        let limit = (&mut lines).take(LONGEST).read_line(&mut line);
        if limit.map_err(|e| format!("{path}: line {at}: {e}"))? == 0 {
            break;
        }
        if line.trim().is_empty() {
            continue;
        }
        let read = asked.line(&line, at, &mut now);
        let ended = read.map_err(|e| format!("{path}: line {at}: {e}"))?;
        if let Some(ended) = ended {
            asked
                .answer(ended, &mut say)
                .map_err(|e| format!("{path}: {e}"))?;
        }
    }
    asked
        .answer(now, &mut say)
        .map_err(|e| format!("{path}: {e}"))?;
    say(json!({ "moments": asked.moments, "contradicted": asked.contradicted }))?;
    let unheard = &asked.names[..said];
    for name in unheard.iter().filter(|name| !asked.priced.contains(*name)) {
        eprintln!("laicai: `{name}` never had a price");
    }
    Ok(())
}

/// The longest a line may be.
const LONGEST: u64 = 1 << 24;

/// What is asked, and what has been answered so far.
#[derive(Default)]
struct Asked {
    fee: u32,
    names: Vec<String>,
    numbers: BTreeMap<String, u32>,
    says: Vec<Says>,
    /// Which line each is on.
    lines: Vec<usize>,
    priced: BTreeSet<String>,
    moments: usize,
    contradicted: usize,
}

/// What is said of a list of bets.
type Kind = fn(Vec<u32>) -> Says;

/// The books of one moment.
#[derive(Default)]
struct Moment {
    at: Option<String>,
    quotes: BTreeMap<u32, Quote>,
    /// Where each was read.
    lines: BTreeMap<u32, usize>,
}

impl Asked {
    fn number(&mut self, name: String) -> Read<u32> {
        if let Some(number) = self.numbers.get(&name) {
            return Ok(*number);
        }
        let new = u32::try_from(self.names.len()).map_err(|_| "too many bets")?;
        self.numbers.insert(name.clone(), new);
        self.names.push(name);
        Ok(new)
    }

    /// `{"exactly_one":["a","b"]}`, the same with `at_most_one` or
    /// `at_least_one`, or `{"if":"a","then":"b"}`, one to a line.
    fn says(&mut self, text: &str) -> Read<()> {
        for (at, line) in (1..).zip(text.lines()) {
            if line.trim().is_empty() {
                continue;
            }
            let says = read_json(line).and_then(|line| self.statement(line));
            self.says.push(says.map_err(|e| format!("line {at}: {e}"))?);
            self.lines.push(at);
        }
        if self.says.is_empty() {
            return Err("nothing is said".into());
        }
        // Held against the rules before the first price is read.
        let empty = vec![Quote::default(); self.names.len()];
        contradicting(&empty, &self.says, self.fee)
            .map_err(|e| self.in_words(e, &Moment::default()))?;
        Ok(())
    }

    fn statement(&mut self, line: Value) -> Read<Says> {
        let mut line = Fields::of("a statement", line)?;
        if line.has("if") {
            let (this, that) = (line.text("if")?, line.text("then")?);
            line.done()?;
            return Ok(Says::If(self.number(this)?, self.number(that)?));
        }
        let kinds: [(&str, Kind); 3] = [
            ("exactly_one", Says::ExactlyOne),
            ("at_most_one", Says::AtMostOne),
            ("at_least_one", Says::AtLeastOne),
        ];
        let Some((key, kind)) = kinds.into_iter().find(|(key, _)| line.has(key)) else {
            return Err(
                "a statement says `exactly_one`, `at_most_one`, `at_least_one` or `if` and `then`"
                    .into(),
            );
        };
        let Value::Array(listed) = line.take(key)? else {
            return Err(format!("`{key}` must be a list of bets"));
        };
        line.done()?;
        let mut bets = Vec::with_capacity(listed.len());
        for bet in listed {
            let Value::String(bet) = bet else {
                return Err(format!("`{key}` must be a list of the names of bets"));
            };
            bets.push(self.number(bet)?);
        }
        Ok(kind(bets))
    }

    /// Reads a line of the book. `{"at":"noon"}` begins another moment, and
    /// the one before it is given back.
    fn line(&mut self, line: &str, at: usize, now: &mut Moment) -> Read<Option<Moment>> {
        let mut line = Fields::of("a line of prices", read_json(line)?)?;
        if line.has("at") {
            let next = Moment {
                at: Some(line.text("at")?),
                ..Moment::default()
            };
            line.done()?;
            return Ok(Some(std::mem::replace(now, next)));
        }
        let name = line.text("bet")?;
        let mut side = |key: &str| levels(key, line.take(key)?);
        let (bids, asks) = (side("bids")?, side("asks")?);
        line.done()?;
        let bet = self.number(name.clone())?;
        if now.quotes.insert(bet, Quote { bids, asks }).is_some() {
            return Err(format!("`{name}` has a price already"));
        }
        now.lines.insert(bet, at);
        self.priced.insert(name);
        Ok(None)
    }

    fn answer(&mut self, mut now: Moment, say: &mut impl FnMut(Value) -> Read<()>) -> Read<()> {
        if now.quotes.is_empty() {
            return Ok(());
        }
        let quotes: Vec<Quote> = (0..self.numbers.len())
            .map(|bet| {
                u32::try_from(bet)
                    .ok()
                    .and_then(|bet| now.quotes.remove(&bet))
            })
            .map(Option::unwrap_or_default)
            .collect();
        let found = contradicting(&quotes, &self.says, self.fee);
        let mut found = found.map_err(|e| self.in_words(e, &now))?;
        // What is less than can be written down is no gain to show.
        found.retain(|one| one.gain >= WON);
        self.moments += 1;
        self.contradicted += usize::from(!found.is_empty());
        for one in found {
            say(self.row(&one, now.at.as_deref()))?;
        }
        Ok(())
    }

    fn row(&self, one: &Contradiction, at: Option<&str>) -> Value {
        let says: Vec<usize> = one.says.iter().map(|at| self.lines[*at]).collect();
        let orders = one.orders.iter().map(|o| {
            // In millionths, against us.
            let money = if o.buy { o.money.div_ceil(WON) } else { o.money / WON };
            json!({
                "bet": self.names[o.bet as usize], "do": if o.buy { "buy" } else { "sell" },
                "units": millionths(o.units.into()), "limit": billionths(o.limit), "money": millionths(money),
            })
        });
        let orders: Vec<Value> = orders.collect();
        let mut row = json!({ "says": says, "orders": orders, "gain": millionths(one.gain / WON) });
        if let (Some(at), Some(row)) = (at, row.as_object_mut()) {
            row.insert("at".into(), at.into());
        }
        row
    }

    fn in_words(&self, e: Unfit, now: &Moment) -> String {
        let name = |bet: usize| self.names.get(bet).map_or("", String::as_str);
        match e {
            Unfit::Quote(bet) => {
                let line = u32::try_from(bet).ok().and_then(|bet| now.lines.get(&bet));
                format!(
                    "line {}: the prices of `{}` have to go from the best to the worst, each once and with units",
                    line.copied().unwrap_or(0),
                    name(bet)
                )
            }
            Unfit::Says(at) => format!(
                "line {}: a statement names a bet or more, and none of them twice",
                self.lines.get(at).copied().unwrap_or(0)
            ),
            Unfit::TooMuch => "more waits there than can be counted".into(),
        }
    }
}

/// `[["0.45","100"],["0.44","20.5"]]`: a price and how much waits there, the
/// best first.
fn levels(key: &str, value: Value) -> Read<Vec<Level>> {
    let wrong = || {
        format!(
            "`{key}` must be a list of prices above 0 and up to 1, with at most nine decimals, and units, \
             with at most six, such as [[\"0.45\",\"100\"]]"
        )
    };
    let Value::Array(listed) = value else {
        return Err(wrong());
    };
    let level = |of: &Value| {
        let [Value::String(price), Value::String(units)] = of.as_array()?.as_slice() else {
            return None;
        };
        // A rate has a decimal more than a price here may have.
        let price = Rate::parse(price).ok()?.scaled();
        let price = (price % 10 == 0).then_some(price / 10)?;
        Some(Level {
            price: u32::try_from(price).ok().filter(|p| *p <= ONE)?,
            units: u64::try_from(Units::parse(units).ok()?.0)
                .ok()
                .filter(|u| *u > 0)?,
        })
    };
    listed
        .iter()
        .map(|of| level(of).ok_or_else(wrong))
        .collect()
}

fn millionths(n: u128) -> String {
    format!("{}.{:06}", n / 1_000_000, n % 1_000_000)
}

fn billionths(n: u32) -> String {
    format!("{}.{:09}", n / ONE, n % ONE)
}
