//! What was written after the command, and what most commands do with it.

use std::str::FromStr;
use std::time::{SystemTime, UNIX_EPOCH};

use ed25519_dalek::VerifyingKey;
use laicai_wire::fields::day;

pub(crate) const DEMO_ISSUER: [u8; 32] = [0x11; 32];
pub(crate) const DEMO_NOTARY: [u8; 32] = [0x22; 32];
pub(crate) const DEMO_PSEUDONYMS: [u8; 32] = [0x33; 32];
pub(crate) const DEMO_SIGNER: [u8; 32] = [0x44; 32];
pub(crate) const DEMO_ORDERS: [u8; 32] = [0x55; 32];
pub(crate) const DEMO_WITNESS: [u8; 32] = [0x77; 32];

/// The arguments of one command, already held against its usage.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Args {
    /// What stands without a flag: files, mostly.
    pub(crate) words: Vec<String>,
    /// Flags as given. One that takes no value has an empty one.
    pub(crate) flags: Vec<(String, String)>,
    /// What came after `--`: another program's command line.
    pub(crate) beyond: Vec<String>,
}

impl Args {
    pub(crate) fn given(&self, name: &str) -> bool {
        self.flags.iter().any(|(flag, _)| flag == name)
    }

    /// The value after `name`, if it was given.
    pub(crate) fn flag(&self, name: &str) -> Option<&str> {
        self.every(name).next()
    }

    /// The value after each `name`, in order.
    pub(crate) fn every(&self, name: &str) -> impl Iterator<Item = &str> {
        let named = self.flags.iter().filter(move |(flag, _)| flag == name);
        named.map(|(_, value)| value.as_str())
    }

    /// The first word, or `missing` as the error.
    pub(crate) fn word(&self, missing: &str) -> Result<&str, String> {
        self.words
            .first()
            .map(String::as_str)
            .ok_or_else(|| missing.into())
    }

    pub(crate) fn number<N: FromStr>(&self, name: &str) -> Result<Option<N>, String> {
        let read = |text: &str| {
            text.parse().map_err(|_| match text.parse::<u64>() {
                Ok(_) => format!("{name} is too large"),
                Err(_) => format!("{name} wants a number, got `{text}`"),
            })
        };
        self.flag(name).map(read).transpose()
    }

    pub(crate) fn number_or<N: FromStr>(&self, name: &str, default: N) -> Result<N, String> {
        Ok(self.number(name)?.unwrap_or(default))
    }

    /// The day after `name`, as yyyymmdd.
    pub(crate) fn day(&self, name: &str) -> Result<Option<u32>, String> {
        let read = |text: &str| {
            day(text).ok_or_else(|| format!("{name} wants a yyyy-mm-dd date, got `{text}`"))
        };
        self.flag(name).map(read).transpose()
    }

    /// The secret in the environment variable `var`, or `demo` with
    /// `--demo-keys`.
    pub(crate) fn seed(&self, var: &str, demo: [u8; 32]) -> Result<[u8; 32], String> {
        if self.given("--demo-keys") {
            static WARNED: std::sync::Once = std::sync::Once::new();
            WARNED.call_once(|| {
                eprintln!("laicai: using public demo keys; anything signed now proves nothing");
            });
            return Ok(demo);
        }
        let hex = std::env::var(var)
            .map_err(|_| format!("{var} is not set (or pass --demo-keys to experiment)"))?;
        laicai_core::hex::decode(hex.trim())
            .and_then(|b| b.try_into().ok())
            .ok_or_else(|| format!("{var} must be 64 hex digits"))
    }

    /// The notary's public key, from `--notary`.
    pub(crate) fn notary(&self) -> Result<VerifyingKey, String> {
        let key = self.flag("--notary").ok_or("--notary is required")?;
        public_key(key).map_err(|e| format!("--notary: {e}"))
    }
}

pub(crate) fn public_key(hex: &str) -> Result<VerifyingKey, String> {
    let bytes: [u8; 32] = laicai_core::hex::decode(hex.trim())
        .and_then(|b| b.try_into().ok())
        .ok_or("must be 64 hex digits")?;
    VerifyingKey::from_bytes(&bytes).map_err(|_| "not an ed25519 public key".into())
}

pub(crate) fn read_text(path: &str) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))
}

pub(crate) fn read_bytes(path: &str) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|e| format!("{path}: {e}"))
}

/// Seconds since 1970.
pub(crate) fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}
