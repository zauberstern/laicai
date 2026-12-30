//! A file of payments between any accounts, as a bank that keeps them all
//! has it.
//!
//! ```text
//! time,from,to,currency,amount
//! 1662000000,DE89370400440532013000,GB82WEST12345698765432,EUR,12500
//! ```
//!
//! The time is a whole number of seconds from any beginning, and never less
//! than on the line before; the amount is a whole number of the currency's
//! smallest unit. Accounts and currencies are names, compared as they are
//! written. A line that cannot be read stops the reading, and the reason
//! names it: an answer about a later payment would be wrong without it.

use std::collections::HashMap;

pub use laicai_lens::{groups, pattern, trace};

pub use laicai_lens::shapes::{LONGEST, Late, Payment, Rules, Seen, Shape, Shapes, Traffic};

/// The first line of a file.
pub const COLUMNS: &str = "time,from,to,currency,amount";

/// The accounts and currencies met so far, numbered as they came.
#[derive(Clone, Debug, Default)]
pub struct Names {
    accounts: HashMap<String, u32>,
    listed: Vec<String>,
    currencies: HashMap<String, u32>,
    listed_currencies: Vec<String>,
}

impl Names {
    /// The account with this number.
    pub fn account(&self, number: u32) -> Option<&str> {
        self.listed.get(number as usize).map(String::as_str)
    }

    /// The number of the account with this name, if it was met.
    pub fn find(&self, account: &str) -> Option<u32> {
        self.accounts.get(account).copied()
    }

    /// The currency with this number.
    pub fn currency_name(&self, number: u32) -> Option<&str> {
        let name = self.listed_currencies.get(number as usize);
        name.map(String::as_str)
    }

    /// Reads a line after the first.
    ///
    /// # Errors
    ///
    /// What is wrong with it.
    pub fn read(&mut self, line: &str) -> Result<Payment, String> {
        let mut fields = line.trim_end().split(',').map(str::trim);
        let mut next = |what: &str| match fields.next() {
            Some(field) if !field.is_empty() => Ok(field),
            _ => Err(format!("no {what}")),
        };
        let time = next("time")?;
        let (from, to) = (next("payer")?, next("payee")?);
        let (currency, amount) = (next("currency")?, next("amount")?);
        if fields.next().is_some() {
            return Err(format!("more than `{COLUMNS}`"));
        }
        // A sign or a point is not a digit, and `parse` would take a sign.
        let digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
        let time = time
            .parse()
            .ok()
            .filter(|t| digits(time) && *t < u64::MAX)
            .ok_or("the time is not a whole number of seconds")?;
        let amount = amount
            .parse()
            .ok()
            .filter(|_| digits(amount))
            .ok_or("the amount is not a whole number of the smallest unit")?;
        Ok(Payment {
            time,
            from: self.number(from)?,
            to: self.number(to)?,
            currency: self.currency(currency)?,
            amount,
        })
    }

    /// The number of a currency, new or not.
    ///
    /// # Errors
    ///
    /// There are more than can be numbered.
    pub fn currency(&mut self, currency: &str) -> Result<u32, String> {
        if let Some(known) = self.currencies.get(currency) {
            return Ok(*known);
        }
        let new = u32::try_from(self.currencies.len()).map_err(|_| "more currencies than fit")?;
        self.currencies.insert(currency.to_owned(), new);
        self.listed_currencies.push(currency.to_owned());
        Ok(new)
    }

    /// The number of an account, new or not.
    ///
    /// # Errors
    ///
    /// There are more than can be numbered.
    pub fn number(&mut self, account: &str) -> Result<u32, String> {
        if let Some(known) = self.accounts.get(account) {
            return Ok(*known);
        }
        let new = u32::try_from(self.listed.len()).map_err(|_| "more accounts than fit")?;
        self.accounts.insert(account.to_owned(), new);
        self.listed.push(account.to_owned());
        Ok(new)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_read_or_refused_with_the_reason() {
        let mut names = Names::default();
        let read = names.read("60, A ,B,EUR,1250\n").expect("a payment");
        assert_eq!(
            (read.time, read.from, read.to, read.amount),
            (60, 0, 1, 1250)
        );
        let again = names.read("61,B,A,USD,1").expect("a payment");
        assert_eq!((again.from, again.to, again.currency), (1, 0, 1));
        assert_eq!((names.account(1), names.account(2)), (Some("B"), None));
        for (line, why) in [
            ("60,A,B,EUR", "no amount"),
            ("60,,B,EUR,1", "no payer"),
            ("60,A,B,EUR,1,2", "more than"),
            ("+60,A,B,EUR,1", "the time"),
            ("18446744073709551615,A,B,EUR,1", "the time"),
            ("60,A,B,EUR,-1", "the amount"),
            ("60,A,B,EUR,1.50", "the amount"),
        ] {
            let refused = names.read(line).expect_err(line);
            assert!(refused.contains(why), "{line}: {refused}");
        }
    }
}
