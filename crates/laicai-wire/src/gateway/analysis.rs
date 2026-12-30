//! The tools that answer "what is this portfolio, how has it done, and may
//! it do this": breakdowns, returns, guideline checks, and the arithmetic
//! an agent would otherwise do in its head.

use std::collections::{BTreeMap, BTreeSet};

use laicai_core::{CellId, InstrumentId, IssuerId, Money, Ppb, Rounding, money::div_round};
use laicai_lens::chain::Link;
use laicai_lens::mandate::{self, Breach};
use laicai_lens::returns::{self, Day, Growth, Timing, Unmeasured};
use laicai_lens::slice::{self, Hedge};
use laicai_lens::view::{Scaled, compute_cell, to_minor};
use laicai_seal::claims::{self, Decimal, Fact, Kind};
use serde_json::{Value, json};

use super::daily::way_name;
use super::{Gateway, Refusal, amount, arg_u64, date, parse_date, percent};
use crate::world::Valuation;

/// One unit of the reporting currency's minor unit, in scaled exposure.
const SCALED: i128 = Ppb::ONE.0 as i128;

impl Gateway {
    /// Look-through exposure of `cell`, valued in this session's currency.
    fn exposure_of(&self, cell: CellId) -> Result<BTreeMap<IssuerId, Scaled>, Refusal> {
        Ok(compute_cell(Some(&self.held_by(cell)?), &self.world.graph))
    }

    /// What `cell` holds, valued in this session's currency.
    fn held_by(&self, cell: CellId) -> Result<BTreeMap<InstrumentId, i128>, Refusal> {
        let held = self.holdings_of(cell)?.into_iter();
        Ok(held.map(|(id, _, value)| (id, value.minor())).collect())
    }

    pub(super) fn breakdown(&mut self, args: &Value) -> Result<Value, Refusal> {
        let by = args.get("by").and_then(Value::as_str).unwrap_or_default();
        let Some(labels) = self.world.labels.get(by) else {
            let known: Vec<&str> = self.world.labels.keys().map(String::as_str).collect();
            return Err(Refusal(format!(
                "`by` must be one of: {}",
                known.join(", ")
            )));
        };
        let hedged = flag(args, "hedged")?;
        let consolidated = flag(args, "consolidated")?;
        if hedged && by != "currency" {
            return Err(Refusal("only a currency breakdown can be hedged".into()));
        }
        let cell = self.session.grant.cell;
        // Whose holdings are behind the answer. Another client this one owns
        // nothing of is not among them, and is not to be told by its funds.
        let mut behind: BTreeSet<InstrumentId> = self.held_by(cell)?.into_keys().collect();
        let exposure = if consolidated {
            let mut own = BTreeMap::new();
            for entity in self.world.estate.entities().chain([cell]) {
                own.insert(entity, self.exposure_of(entity)?);
                if self.world.estate.effective(cell, entity) > Ppb::ZERO {
                    behind.extend(self.held_by(entity)?.into_keys());
                }
            }
            self.world
                .estate
                .consolidated(&own)
                .remove(&cell)
                .unwrap_or_default()
        } else {
            self.exposure_of(cell)?
        };
        let mut cut = slice::by(&exposure, labels);
        if hedged {
            let moves = self
                .world
                .hedges
                .get(&cell)
                .into_iter()
                .flatten()
                .map(|h| {
                    Some(Hedge {
                        from: h.sold.clone(),
                        to: h.bought.clone(),
                        amount: h.notional.minor().checked_mul(SCALED)?,
                    })
                })
                .collect::<Option<Vec<Hedge<String>>>>()
                .ok_or_else(|| Refusal("a hedge on file is too large to apply".into()))?;
            cut = cut.hedged(&moves);
        }
        let base = self.base();
        let total = cut.total();
        let mut parts = Vec::new();
        for (label, scaled) in &cut.parts {
            let (value, share) = (
                Money::from_minor(to_minor(*scaled), base),
                share(*scaled, total),
            );
            self.session
                .facts
                .extend([Fact::from(value), Fact::from(share)]);
            parts.push(
                json!({ "label": label, "value": amount(value), "share_percent": percent(share) }),
            );
        }
        let (total, unclassified) = (
            Money::from_minor(to_minor(total), base),
            Money::from_minor(to_minor(cut.unclassified), base),
        );
        self.session
            .facts
            .extend([Fact::from(total), Fact::from(unclassified)]);
        let mut out = json!({
            "by": by, "currency": base.code(), "total": amount(total), "parts": parts,
            "unclassified": amount(unclassified), "hedged": hedged, "consolidated": consolidated,
        });
        self.say_rings(&mut out, behind);
        Ok(out)
    }

    /// What `known` grew by. A period from the first day kept has its
    /// return kept too, up to `kept`, its last day.
    fn growth(
        &self,
        cell: CellId,
        kept: Option<u32>,
        known: &[Valuation],
        flows_at: Timing,
    ) -> Result<Growth, Refusal> {
        let days: Vec<Day> = known.iter().map(day).collect();
        match kept.and_then(|to| self.values.link(cell, to, flows_at)) {
            Some(Link::Grown(growth)) => Ok(growth),
            Some(Link::Unmeasured(why)) => Err(numbered(why)),
            _ => returns::time_weighted(&days, flows_at),
        }
        .map_err(|e| unmeasured(e, known))
    }

    pub(super) fn performance(&mut self, args: &Value) -> Result<Value, Refusal> {
        let cell = self.session.grant.cell;
        let history = self.world.history.get(&cell).cloned();
        let flows_at = timing(history.as_ref().map(|h| h.flows_at), args)?;
        let bound = |key: &str, default: u32| match args.get(key).and_then(Value::as_str) {
            None => Ok(default),
            Some(text) => parse_date(text)
                .ok_or_else(|| Refusal(format!("`{key}` must be a date, yyyy-mm-dd"))),
        };
        let (from, to) = (bound("from", 0)?, bound("to", u32::MAX)?);
        let method = args
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or("time_weighted");
        if !["time_weighted", "modified_dietz"].contains(&method) {
            return Err(Refusal(
                "`method` must be time_weighted or modified_dietz".into(),
            ));
        }
        let reported: Vec<Valuation> = history
            .map(|h| h.reported)
            .unwrap_or_default()
            .into_iter()
            .filter(|v| (from..=to).contains(&v.date) && v.date >= self.world.opened)
            .collect();
        let daily = self.daily(from, to, flows_at)?;
        let (known, carried) = (daily.days, daily.carried);
        let days = |all: &[Valuation]| -> Vec<Day> { all.iter().map(day).collect() };
        let (Some(first), Some(last)) = (known.first(), known.last()) else {
            return Err(Refusal("no valuations fall in that period".into()));
        };

        self.session
            .dates
            .extend(known.iter().chain(&reported).map(|v| v.date));
        let mut out = json!({
            "method": method, "from": date(first.date), "to": date(last.date),
            "valuations": known.len(), "carried_forward": carried,
            "refresh": {
                "way": way_name(daily.refreshed.way),
                "days_valued": daily.refreshed.valued,
                "days_linked": daily.refreshed.relinked,
            },
        });
        self.session.facts.extend(
            [
                known.len(),
                carried,
                daily.refreshed.valued,
                daily.refreshed.relinked,
            ]
            .map(i64::try_from)
            .into_iter()
            .flatten()
            .map(Fact::from),
        );
        let rate = if method == "time_weighted" {
            let kept = daily.from_the_first.then_some(last.date);
            let growth = self.growth(cell, kept, &known, flows_at)?;
            let (rate, exact) = growth.rate();
            out["exact_to_the_last_digit"] = json!(exact);
            rate
        } else {
            let series = days(&known);
            let flows: Vec<(u32, i128)> = series[1..]
                .iter()
                .filter(|d| d.flow != 0)
                .map(|d| (d.day, d.flow))
                .collect();
            let (open, close) = (series[0], series[series.len() - 1]);
            returns::modified_dietz(open.value, close.value, &flows, open.day, close.day)
                .map_err(|e| unmeasured(e, &known))?
        };
        self.session.facts.insert(Fact::from(rate));
        out["return_percent"] = json!(percent(rate));
        if args.get("values").and_then(Value::as_bool) == Some(true) {
            if known.len() > MOST_VALUES {
                return Err(Refusal(format!(
                    "the period has {} valuations and at most {MOST_VALUES} are listed; ask for a shorter one",
                    known.len()
                )));
            }
            let mut rows = Vec::new();
            for v in &known {
                self.session
                    .facts
                    .extend([Fact::from(v.value), Fact::from(v.flow)]);
                rows.push(json!({
                    "date": date(v.date), "value": amount(v.value), "flow": amount(v.flow),
                }));
            }
            out["values"] = json!(rows);
        }

        self.restated(
            &mut out,
            &reported,
            &known,
            flows_at,
            method == "time_weighted",
        );
        Ok(out)
    }

    /// Adds to `out` what changed since the client was last told, if
    /// anything did: the days they were told of, as they were told and as
    /// they are, and for a linked return what it was told to be.
    fn restated(
        &mut self,
        out: &mut Value,
        reported: &[Valuation],
        known: &[Valuation],
        flows_at: Timing,
        linked: bool,
    ) {
        let same_days: Vec<Valuation> = known
            .iter()
            .filter(|v| reported.iter().any(|told| told.date == v.date))
            .copied()
            .collect();
        let days = |all: &[Valuation]| -> Vec<Day> { all.iter().map(day).collect() };
        // The first day of a period is where it starts: what came that
        // day is part of what was valued, and is not held against what
        // the client was told came.
        let mut same_days = same_days;
        if let (Some(told), Some(first)) = (reported.first(), same_days.first_mut())
            && told.date == first.date
            && known
                .first()
                .is_some_and(|opening| opening.date == first.date)
        {
            first.flow = told.flow;
        }
        let restated = returns::restate(&days(reported), &days(&same_days), flows_at);
        if !restated.revised.is_empty() {
            let side = |all: &[Valuation], day: Option<Day>| {
                day.and_then(|d| all.iter().find(|v| self::day(v).day == d.day))
                    .map_or(
                        Value::Null,
                        |v| json!({ "value": amount(v.value), "flow": amount(v.flow) }),
                    )
            };
            let mut rows = Vec::new();
            for r in &restated.revised {
                let at = same_days
                    .iter()
                    .chain(reported)
                    .find(|v| day(v).day == r.day);
                rows.push(json!({
                    "date": at.map(|v| date(v.date)),
                    "was": side(reported, r.was), "now": side(&same_days, r.now),
                }));
            }
            for v in same_days.iter().chain(reported) {
                self.session
                    .facts
                    .extend([Fact::from(v.value), Fact::from(v.flow)]);
            }
            out["restated"] = json!(rows);
            if linked && let Ok(was) = restated.reported.as_ref().map(Growth::rate) {
                self.session.facts.insert(Fact::from(was.0));
                out["reported_return_percent"] = json!(percent(was.0));
            }
        }
    }

    pub(super) fn check_trade(&mut self, args: &Value) -> Result<Value, Refusal> {
        let cell = self.session.grant.cell;
        let Some(guidelines) = self.world.mandates.get(&cell).cloned() else {
            return Err(Refusal(
                "there are no investment guidelines on file for this client".into(),
            ));
        };
        let isin = args.get("isin").and_then(Value::as_str).unwrap_or_default();
        let Some((instrument, _)) = self.world.by_isin(isin) else {
            return Err(Refusal(format!("unknown instrument {isin}")));
        };
        let base = self.base();
        let change = args
            .get("amount")
            .and_then(Value::as_str)
            .and_then(|text| Money::parse(text, base).ok())
            .ok_or_else(|| {
                Refusal(format!(
                    "`amount` must be a sum in {base}: positive to buy, negative to sell"
                ))
            })?;

        let before = self.held_by(cell)?;
        let mut after = before.clone();
        let position = after.entry(instrument).or_default();
        *position = position
            .checked_add(change.minor())
            .filter(|held| *held >= 0)
            .ok_or_else(|| Refusal("that would sell more of it than the client holds".into()))?;

        let rules: Vec<_> = guidelines.iter().map(|g| g.rule.clone()).collect();
        let graph = &self.world.graph;
        let verdict = mandate::pre_trade(
            &rules,
            &compute_cell(Some(&before), graph),
            &compute_cell(Some(&after), graph),
        );
        let mut rows = |breaches: &[Breach]| -> Vec<Value> {
            breaches
                .iter()
                .map(|b| {
                    self.session
                        .facts
                        .extend([Fact::from(b.measured), Fact::from(b.limit)]);
                    let mut row = json!({
                        "guideline": guidelines[b.rule].name,
                        "measured_percent": percent(b.measured), "limit_percent": percent(b.limit),
                    });
                    if let Some(issuer) = b.issuer {
                        row["issuer"] = json!(
                            self.world
                                .issuers
                                .get(&issuer)
                                .cloned()
                                .unwrap_or_else(|| issuer.to_string())
                        );
                    }
                    row
                })
                .collect()
        };
        let mut out = json!({
            "clear": verdict.clear(),
            "caused": rows(&verdict.caused), "worsened": rows(&verdict.worsened),
            "standing": rows(&verdict.standing), "cured": rows(&verdict.cured),
        });
        self.say_rings(&mut out, after.into_keys().collect());
        Ok(out)
    }

    pub(super) fn calculate(&mut self, args: &Value) -> Result<Value, Refusal> {
        let op = args.get("op").and_then(Value::as_str).unwrap_or_default();
        let places = u32::try_from(arg_u64(args, "places")?.unwrap_or(2).min(6)).unwrap_or(2);
        let texts: Vec<&str> = args
            .get("of")
            .and_then(Value::as_array)
            .map(|of| of.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        if !(2..=MAX_OPERANDS).contains(&texts.len()) {
            return Err(Refusal(format!(
                "`of` takes between 2 and {MAX_OPERANDS} figures"
            )));
        }
        // An operand is a figure this session served, written as it was
        // served. The arithmetic runs on the exact value behind it, not on
        // the rounded text.
        let facts: Vec<Fact> = self.session.facts.iter().copied().collect();
        let mut operands = Vec::with_capacity(texts.len());
        for text in &texts {
            match claims::check(text, &facts).as_slice() {
                // `EUR 18000 000` holds a figure and something more.
                [one] if one.backed_by.is_some() && !more_digits(text, &one.span) => {
                    operands.extend(one.backed_by);
                }
                _ => {
                    return Err(Refusal(format!(
                        "`{text}` is not a figure this session has served; read it first"
                    )));
                }
            }
        }
        let too_large = || Refusal("those figures are too large to combine".into());
        let pair = || match operands.as_slice() {
            [a, b] => Ok((a.value, b.value)),
            _ => Err(Refusal(format!("`{op}` takes exactly two figures"))),
        };
        let fraction = |part: Decimal, whole: Decimal| {
            part.ratio(whole, places + 2)
                .ok_or_else(|| Refusal("the base of a ratio must be positive".into()))
        };
        // Euros added to euros are euros. Anything else added together is
        // a number, and the claim checker will hold it to that.
        let kind = match operands.as_slice() {
            [first, rest @ ..] if rest.iter().all(|f| f.kind == first.kind) => first.kind,
            _ => Kind::Plain,
        };
        let (value, kind, shown) = match op {
            "sum" => {
                let total = operands
                    .iter()
                    .try_fold(Decimal::new(0, 0), |sum, x| sum.checked_add(x.value))
                    .ok_or_else(too_large)?;
                (total, kind, total)
            }
            "difference" => {
                let (a, b) = pair()?;
                let d = a.checked_sub(b).ok_or_else(too_large)?;
                (d, kind, d)
            }
            "share" => {
                let (part, whole) = pair()?;
                let f = fraction(part, whole)?;
                (f, Kind::Ratio, f.shifted(2).ok_or_else(too_large)?)
            }
            "change" => {
                let (was, now) = pair()?;
                let f = fraction(now.checked_sub(was).ok_or_else(too_large)?, was)?;
                (f, Kind::Ratio, f.shifted(2).ok_or_else(too_large)?)
            }
            _ => {
                return Err(Refusal(
                    "`op` must be sum, difference, share or change".into(),
                ));
            }
        };
        let unit = match kind {
            Kind::Money(currency) => currency.code().to_owned(),
            Kind::Ratio if op == "share" || op == "change" => "percent".to_owned(),
            Kind::Ratio => "ratio".to_owned(),
            Kind::Plain => "number".to_owned(),
        };
        self.session.facts.insert(Fact { value, kind });
        Ok(json!({ "op": op, "of": texts, "result": shown.to_string(), "unit": unit }))
    }
}

/// The most figures one calculation combines.
const MAX_OPERANDS: usize = 16;

fn flag(args: &Value, key: &str) -> Result<bool, Refusal> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(false),
        Some(Value::Bool(b)) => Ok(*b),
        Some(_) => Err(Refusal(format!("`{key}` must be true or false"))),
    }
}

/// `part` as a share of `total`; zero where there is no positive total.
/// A share too large to write down is the largest that can be written,
/// with its sign: more than everything is not nothing.
pub(super) fn share(part: Scaled, total: Scaled) -> Ppb {
    if total <= 0 {
        return Ppb::ZERO;
    }
    // `part × 10⁹` must fit. Where it would not, both are far above 10⁹,
    // and dropping nine digits from each moves the quotient by less than
    // one part in 10²⁰.
    let (part, total) = if part.checked_mul(SCALED).is_some() {
        (part, total)
    } else {
        (part / SCALED, total / SCALED)
    };
    let beyond = if part < 0 { i64::MIN } else { i64::MAX };
    if total == 0 {
        return Ppb(beyond);
    }
    let s = div_round(part * SCALED, total, Rounding::HalfEven);
    Ppb(i64::try_from(s).unwrap_or(beyond))
}

/// How money that came or went is timed for this client: as on file for
/// them, if it is anywhere, and otherwise as the question says. How a
/// client's returns are measured is not chosen anew with each question.
fn timing(on_file: Option<Timing>, args: &Value) -> Result<Timing, Refusal> {
    let asked = match args.get("flows_at").and_then(Value::as_str) {
        None => None,
        Some("open") => Some(Timing::Open),
        Some("close") => Some(Timing::Close),
        Some(_) => return Err(Refusal("`flows_at` must be open or close".into())),
    };
    match (on_file, asked) {
        (Some(on_file), Some(asked)) if on_file != asked => Err(Refusal(format!(
            "this client's returns are measured with money counted from the {} of its day",
            if on_file == Timing::Open { "open" } else { "close" }
        ))),
        (Some(timing), _) | (None, Some(timing)) => Ok(timing),
        (None, None) => Err(Refusal(
            "say whether money that came or went counts from the open or the close of its day: `flows_at`".into(),
        )),
    }
}

/// The most days `performance` lists the values of in one answer.
const MOST_VALUES: usize = 400;

fn day(v: &Valuation) -> Day {
    Day {
        day: day_number(v.date),
        value: v.value.minor(),
        flow: v.flow.minor(),
    }
}

/// Days from 1 March of year 0 to the date `yyyymmdd`, in the proleptic
/// Gregorian calendar. Only differences are used.
pub(super) fn day_number(yyyymmdd: u32) -> u32 {
    let (y, m, d) = (yyyymmdd / 10_000, yyyymmdd / 100 % 100, yyyymmdd % 100);
    // Count years from March, so the leap day is the last day of the year.
    let (y, m) = if m < 3 {
        (y.saturating_sub(1), m + 9)
    } else {
        (y, m.saturating_sub(3))
    };
    y * 365 + y / 4 - y / 100 + y / 400 + (m * 153 + 2) / 5 + d
}

/// A reason kept with its day as a date, with the day as a number, as
/// [`unmeasured`] reads it.
fn numbered(why: Unmeasured) -> Unmeasured {
    match why {
        Unmeasured::NoCapital { day } => Unmeasured::NoCapital {
            day: day_number(day),
        },
        Unmeasured::Underwater { day } => Unmeasured::Underwater {
            day: day_number(day),
        },
        other => other,
    }
}

fn unmeasured(why: Unmeasured, known: &[Valuation]) -> Refusal {
    let on = |n: u32| {
        known
            .iter()
            .find(|v| day_number(v.date) == n)
            .map_or_else(String::new, |v| format!(" on {}", date(v.date)))
    };
    Refusal(match why {
        Unmeasured::NoPeriod => "a return needs two valuations on different days".into(),
        Unmeasured::NoCapital { day } => format!(
            "nothing was invested{}, so there is no return to measure",
            on(day)
        ),
        Unmeasured::Underwater { day } => {
            format!("the portfolio was worth less than nothing{}", on(day))
        }
        Unmeasured::OutOfRange => "the figures are too large to measure a return on".into(),
    })
}

/// Whether `text` has digits outside `span`.
fn more_digits(text: &str, span: &std::ops::Range<usize>) -> bool {
    [&text[..span.start], &text[span.end..]]
        .iter()
        .any(|rest| rest.contains(|c: char| c.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use super::super::parse_date;
    use super::day_number;

    fn between(from: &str, to: &str) -> u32 {
        let day = |text| day_number(parse_date(text).expect("a date"));
        day(to) - day(from)
    }

    #[test]
    fn day_numbers_follow_the_calendar() {
        assert_eq!(between("2025-01-01", "2025-01-31"), 30);
        assert_eq!(between("2025-02-28", "2025-03-01"), 1);
        assert_eq!(between("2024-02-28", "2024-03-01"), 2);
        assert_eq!(between("2000-02-28", "2000-03-01"), 2);
        assert_eq!(between("1900-02-28", "1900-03-01"), 1);
        assert_eq!(between("2025-01-01", "2026-01-01"), 365);
        assert_eq!(between("2024-01-01", "2025-01-01"), 366);
        assert_eq!(between("2025-01-01", "2025-12-31"), 364);
    }
}
