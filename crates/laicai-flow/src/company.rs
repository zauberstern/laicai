//! Company logins: tokens a deployment's own identity provider issued.
//!
//! An office that runs Entra, Okta or Keycloak already knows who its people
//! and its agents are, and does not want a second list. Here laicai is what
//! OAuth 2.1 calls a resource server: it never sees a password and issues
//! nothing. It takes an access token, checks that this provider signed it,
//! for this server, and that it is in date, and then asks the deployment's
//! own rules what the bearer may do. The result is a [`Grant`], the same
//! thing a capability yields, and everything after this point is the same.
//!
//! What is checked is the short list of RFC 9068 and RFC 8725: the
//! algorithm is one of three and fits the key it names, so a token cannot
//! choose how it is verified; `iss` and `aud` match to the byte; `exp` is
//! there. Being signed in is not permission: a token no rule speaks of
//! opens nothing.

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::{Signature, VerifyingKey};
use laicai_core::{CellId, Domain};
use ring::signature::{
    ECDSA_P256_SHA256_FIXED, RSA_PKCS1_2048_8192_SHA256, RsaPublicKeyComponents, UnparsedPublicKey,
};
use serde_json::{Map, Value};

use crate::capability::{Grant, OTHER_SERVERS, Tool};

/// How far a provider's clock may run ahead of ours, in seconds.
const SKEW: u64 = 60;

/// Claims that look like a name and are not an identity: they can be
/// reassigned, and in some directories their owner can edit them.
const NOT_IDENTITIES: [&str; 5] = ["email", "name", "preferred_username", "unique_name", "upn"];

/// Which door a token is shown at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Door {
    /// Where agents call tools.
    Tools,
    /// Where people decide what agents proposed.
    Review,
}

/// Why a company token opened nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoginError {
    /// Not a token this provider signed for this server, or out of date.
    BadToken,
    /// A good token, and no rule gives its bearer anything here.
    NotEntitled,
    /// Entitled to several clients, and the request does not say which.
    WhichClient,
}

/// One rule: whoever carries these claims may do this for that client.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Rule {
    /// Every one of these has to hold.
    when: Vec<(String, String)>,
    cell: CellId,
    may: May,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum May {
    /// These tools, and other vendors' servers if it says so.
    Call(Vec<Tool>, bool),
    Review,
}

/// Whom a deployment trusts to say who somebody is, and what follows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trust {
    issuer: String,
    audience: String,
    resource: String,
    scopes: Vec<String>,
    identity: String,
    rules: Vec<Rule>,
}

type Object = Map<String, Value>;

fn object<'a>(value: &'a Value, at: &str, known: &[&str]) -> Result<&'a Object, String> {
    let object = value
        .as_object()
        .ok_or_else(|| format!("{at}: expected an object"))?;
    match object.keys().find(|k| !known.contains(&k.as_str())) {
        Some(stray) => Err(format!("{at}.{stray}: not a key this file has")),
        None => Ok(object),
    }
}

fn text<'a>(object: &'a Object, key: &str, at: &str) -> Result<&'a str, String> {
    object
        .get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("{at}.{key}: expected a string that is not empty"))
}

impl Trust {
    /// Reads the rules file. `keys` in it is the caller's to follow.
    ///
    /// # Errors
    ///
    /// Names the first thing wrong and where it is. A key the format does
    /// not have is an error: a misspelt condition would let everyone in.
    pub fn parse(file: &str) -> Result<(Trust, String), String> {
        let file: Value = serde_json::from_str(file).map_err(|e| e.to_string())?;
        let known = [
            "issuer", "audience", "resource", "scopes", "identity", "keys", "grants",
        ];
        let root = object(&file, "sso", &known)?;
        let resource = text(root, "resource", "sso")?;
        let local = ["http://127.0.0.1", "http://localhost"]
            .iter()
            .any(|own| resource.starts_with(own));
        if !(local || resource.starts_with("https://")) || resource.contains(['#', '?', '"', ' ']) {
            return Err("sso.resource: the https address agents reach this server at".into());
        }
        let identity = if root.contains_key("identity") {
            text(root, "identity", "sso")?
        } else {
            "sub"
        };
        if NOT_IDENTITIES.contains(&identity) {
            return Err(format!(
                "sso.identity: `{identity}` can change hands; use `sub`, or `oid` with Entra"
            ));
        }
        let mut scopes = Vec::new();
        if let Some(listed) = root.get("scopes") {
            for scope in listed.as_array().ok_or("sso.scopes: expected a list")? {
                match scope.as_str() {
                    Some(s) if !s.is_empty() && !s.contains(['"', ' ', '\\']) && s.is_ascii() => {
                        scopes.push(s.to_owned());
                    }
                    _ => return Err("sso.scopes: expected scope names".into()),
                }
            }
        }
        let grants = root
            .get("grants")
            .and_then(Value::as_array)
            .filter(|g| !g.is_empty())
            .ok_or("sso.grants: expected a list with at least one rule")?;
        let rules = (0..)
            .zip(grants)
            .map(|(n, grant)| rule(grant, &format!("sso.grants[{n}]")))
            .collect::<Result<_, _>>()?;
        let trust = Trust {
            issuer: text(root, "issuer", "sso")?.to_owned(),
            audience: if root.contains_key("audience") {
                text(root, "audience", "sso")?.to_owned()
            } else {
                resource.to_owned()
            },
            resource: resource.to_owned(),
            scopes,
            identity: identity.to_owned(),
            rules,
        };
        Ok((trust, text(root, "keys", "sso")?.to_owned()))
    }

    /// The provider, as its tokens name it.
    pub fn issuer(&self) -> &str {
        &self.issuer
    }

    /// The address agents reach this server at.
    pub fn resource(&self) -> &str {
        &self.resource
    }

    /// The scopes a client should ask the provider for.
    pub fn scopes(&self) -> &[String] {
        &self.scopes
    }

    /// Checks `token` against `keys` and says what its bearer may do at
    /// `door`, for `cell` if the request names one.
    ///
    /// # Errors
    ///
    /// See [`LoginError`].
    pub fn admit(
        &self,
        keys: &KeySet,
        token: &str,
        door: Door,
        cell: Option<CellId>,
        now: u64,
    ) -> Result<Grant, LoginError> {
        let (signed, claims) = keys.open(token).ok_or(LoginError::BadToken)?;
        let until = self.in_order(&claims, now).ok_or(LoginError::BadToken)?;
        let name = claims
            .get(&self.identity)
            .and_then(Value::as_str)
            .filter(|name| !name.trim().is_empty())
            .ok_or(LoginError::BadToken)?;

        let mut tools: BTreeMap<CellId, (BTreeSet<Tool>, bool)> = BTreeMap::new();
        let mut reviews = BTreeSet::new();
        for rule in &self.rules {
            if rule
                .when
                .iter()
                .all(|(claim, value)| says(&claims, claim, value))
            {
                match &rule.may {
                    May::Call(listed, servers) => {
                        let mine = tools.entry(rule.cell).or_default();
                        mine.0.extend(listed);
                        mine.1 |= servers;
                    }
                    May::Review => {
                        reviews.insert(rule.cell);
                    }
                }
            }
        }
        // One token, one side of the desk. The program that calls tools
        // holds the token it calls them with, and if that same token could
        // decide, the program could approve what it proposed.
        let open: Vec<CellId> = match door {
            Door::Tools => tools.keys().copied().collect(),
            Door::Review if !tools.is_empty() => Vec::new(),
            Door::Review => reviews.into_iter().collect(),
        };
        let cell = match (cell, &open[..]) {
            (Some(asked), open) if open.contains(&asked) => asked,
            (None, [only]) => *only,
            (None, [_, _, ..]) => return Err(LoginError::WhichClient),
            _ => return Err(LoginError::NotEntitled),
        };
        // The signature is left out of the number: some schemes let anyone
        // make a second good signature from a first.
        let digest = Domain::Capability.hash(signed.as_bytes());
        let nonce = digest
            .0
            .iter()
            .take(8)
            .fold(0, |n, b| n << 8 | u64::from(*b));
        Ok(match door {
            Door::Review => Grant::reviewer(name, cell, until, nonce),
            Door::Tools => {
                let (tools, servers) = tools.remove(&cell).unwrap_or_default();
                let tools: Vec<Tool> = tools.into_iter().collect();
                let grant = Grant::new(name, cell, &tools, until, nonce);
                if servers { grant.with_servers() } else { grant }
            }
        })
    }

    /// Whether the token is this provider's, for this server and in date;
    /// if so, the last second it is good for.
    fn in_order(&self, claims: &Object, now: u64) -> Option<u64> {
        let audience = match claims.get("aud")? {
            Value::String(one) => *one == self.audience,
            Value::Array(several) => several.iter().any(|a| a.as_str() == Some(&self.audience)),
            _ => false,
        };
        let begun = match claims.get("nbf") {
            None => true,
            Some(from) => from.as_u64()? <= now.saturating_add(SKEW),
        };
        let ours = claims.get("iss")?.as_str()? == self.issuer;
        // A token is not good on the second it expires.
        let until = claims.get("exp")?.as_u64()?.checked_sub(1)?;
        (audience && begun && ours && now <= until).then_some(until)
    }
}

fn rule(value: &Value, at: &str) -> Result<Rule, String> {
    let grant = object(value, at, &["when", "cell", "tools", "review"])?;
    let when = grant
        .get("when")
        .and_then(Value::as_object)
        .filter(|when| !when.is_empty())
        .ok_or_else(|| format!("{at}.when: name at least one claim, or everyone is let in"))?;
    let when = when
        .iter()
        .map(|(claim, _)| {
            Ok((
                claim.clone(),
                text(when, claim, &format!("{at}.when"))?.to_owned(),
            ))
        })
        .collect::<Result<_, String>>()?;
    let cell = grant
        .get("cell")
        .and_then(Value::as_u64)
        .and_then(|c| u32::try_from(c).ok())
        .filter(|c| *c != 0)
        .ok_or_else(|| format!("{at}.cell: expected a client's number"))?;
    let may = match (grant.get("tools"), grant.get("review")) {
        (Some(Value::Array(names)), None) if !names.is_empty() => May::Call(
            names
                .iter()
                .filter(|name| *name != OTHER_SERVERS)
                .map(|name| {
                    name.as_str()
                        .and_then(Tool::from_name)
                        .ok_or_else(|| format!("{at}.tools: no tool named {name}"))
                })
                .collect::<Result<_, _>>()?,
            names.iter().any(|name| name == OTHER_SERVERS),
        ),
        (None, Some(Value::Bool(true))) => May::Review,
        _ => return Err(format!("{at}: either a list of `tools`, or `review`: true")),
    };
    Ok(Rule {
        when,
        cell: CellId(cell),
        may,
    })
}

/// Whether `claims` give `claim` as `value`: alone, in a list, or for the
/// two claims that are lists in one string, among its words.
fn says(claims: &Object, claim: &str, value: &str) -> bool {
    match claims.get(claim) {
        Some(Value::String(words)) if matches!(claim, "scope" | "scp") => {
            words.split(' ').any(|word| word == value)
        }
        Some(Value::String(one)) => one == value,
        Some(Value::Array(several)) => several.iter().any(|v| v.as_str() == Some(value)),
        _ => false,
    }
}

/// The provider's public keys, as it publishes them (RFC 7517).
#[derive(Clone, Debug)]
pub struct KeySet {
    keys: Vec<(Option<String>, Key)>,
}

#[derive(Clone, Debug)]
enum Key {
    Rsa { n: Vec<u8>, e: Vec<u8> },
    P256(Vec<u8>),
    Ed25519(VerifyingKey),
}

impl KeySet {
    /// Reads a JWK set. Keys for encryption and of kinds unknown here are
    /// passed over, as the standard asks.
    ///
    /// # Errors
    ///
    /// The text is not a key set, or holds no key this can check with.
    pub fn parse(text: &str) -> Result<KeySet, String> {
        let set: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let listed = set["keys"].as_array().ok_or("expected a set of `keys`")?;
        let keys: Vec<_> = listed
            .iter()
            .filter(|jwk| jwk.get("use").is_none_or(|u| u == "sig"))
            .filter_map(|jwk| Some((jwk["kid"].as_str().map(str::to_owned), key(jwk)?)))
            .collect();
        if keys.is_empty() {
            return Err("holds no signing key for RS256, ES256 or EdDSA".into());
        }
        Ok(KeySet { keys })
    }

    /// The signed text and the claims of `token`, if one of these keys
    /// signed it.
    fn open<'t>(&self, token: &'t str) -> Option<(&'t str, Object)> {
        let (signed, signature) = token.rsplit_once('.')?;
        let (header, claims) = signed.split_once('.')?;
        let header: Value = serde_json::from_slice(&unbase64(header)?).ok()?;
        // Whatever `crit` lists must be understood, and nothing is.
        if header.get("crit").is_some() {
            return None;
        }
        let algorithm = header["alg"].as_str()?;
        let named = header.get("kid").map(Value::as_str);
        let mut fitting = self.keys.iter().filter(|(id, key)| {
            key.algorithm() == algorithm && named.is_none_or(|kid| kid == id.as_deref())
        });
        let (_, key) = fitting.next()?;
        // Two keys it could be, and nothing says which.
        if fitting.next().is_some() || !key.signed(signed.as_bytes(), &unbase64(signature)?) {
            return None;
        }
        match serde_json::from_slice(&unbase64(claims)?).ok()? {
            Value::Object(claims) => Some((signed, claims)),
            _ => None,
        }
    }
}

fn key(jwk: &Value) -> Option<Key> {
    let part = |name: &str| unbase64(jwk[name].as_str()?);
    let key = match (jwk["kty"].as_str()?, jwk["crv"].as_str()) {
        ("RSA", None) => Key::Rsa {
            n: part("n")?,
            e: part("e")?,
        },
        ("EC", Some("P-256")) => {
            let (x, y) = (part("x")?, part("y")?);
            if x.len() != 32 || y.len() != 32 {
                return None;
            }
            Key::P256([&[4], &x[..], &y[..]].concat())
        }
        ("OKP", Some("Ed25519")) => {
            Key::Ed25519(VerifyingKey::from_bytes(&part("x")?.try_into().ok()?).ok()?)
        }
        _ => return None,
    };
    jwk.get("alg")
        .is_none_or(|alg| alg == key.algorithm())
        .then_some(key)
}

impl Key {
    /// The one algorithm this key is used with here.
    const fn algorithm(&self) -> &'static str {
        match self {
            Key::Rsa { .. } => "RS256",
            Key::P256(_) => "ES256",
            Key::Ed25519(_) => "EdDSA",
        }
    }

    fn signed(&self, message: &[u8], signature: &[u8]) -> bool {
        match self {
            Key::Rsa { n, e } => RsaPublicKeyComponents { n, e }
                .verify(&RSA_PKCS1_2048_8192_SHA256, message, signature)
                .is_ok(),
            Key::P256(point) => UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, point)
                .verify(message, signature)
                .is_ok(),
            Key::Ed25519(key) => Signature::from_slice(signature)
                .is_ok_and(|signature| key.verify_strict(message, &signature).is_ok()),
        }
    }
}

/// Base64url without padding, in its one canonical spelling.
fn unbase64(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3 + 2);
    let (mut held, mut bits) = (0u32, 0u32);
    for c in text.bytes() {
        let six = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'-' => 62,
            b'_' => 63,
            _ => return None,
        };
        held = held << 6 | u32::from(six);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(u8::try_from(held >> bits).ok()?);
            held &= (1 << bits) - 1;
        }
    }
    (bits < 6 && held == 0).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    // RFC 7515, appendices A.2 and A.3: the same claims under an RSA key
    // and under a P-256 key, as the standard prints them.
    const CLAIMS: &str = "eyJpc3MiOiJqb2UiLA0KICJleHAiOjEzMDA4MTkzODAsDQogImh0dHA6Ly9leGFtcGxlLmNvbS9pc19yb290Ijp0cnVlfQ";
    const N: &str = "ofgWCuLjybRlzo0tZWJjNiuSfb4p4fAkd_wWJcyQoTbji9k0l8W26mPddxHmfHQp-Vaw-4qPCJrcS2mJPMEzP1Pt0Bm4d4QlL-yRT-SFd2lZS-pCgNMsD1W_YpRPEwOWvG6b32690r2jZ47soMZo9wGzjb_7OMg0LOL-bSf63kpaSHSXndS5z5rexMdbBYUsLA9e-KXBdQOS-UTo7WTBEMa2R2CapHg665xsmtdVMTBQY4uDZlxvb3qCo5ZwKh9kG4LT6_I5IhlJH7aGhyxXFvUK-DWNmoudF8NAco9_h9iaGNj8q2ethFkMLs91kzk2PAcDTW9gb54h4FRWyuXpoQ";
    const RS256: &str = "cC4hiUPoj9Eetdgtv3hF80EGrhuB__dzERat0XF9g2VtQgr9PJbu3XOiZj5RZmh7AAuHIm4Bh-0Qc_lF5YKt_O8W2Fp5jujGbds9uJdbF9CUAr7t1dnZcAcQjbKBYNX4BAynRFdiuB--f_nZLgrnbyTyWzO75vRK5h6xBArLIARNPvkSjtQBMHlb1L07Qe7K0GarZRmB_eSN9383LcOLn6_dO--xi12jzDwusC-eOkHWEsqtFZESc6BfI7noOPqvhJ1phCnvWh6IeYI2w9QOYEUipUTI8np6LbgGY9Fs98rqVt5AXLIhWkWywlVmtVrBp0igcN_IoypGlUPQGe77Rw";
    const X: &str = "f83OJ3D2xF1Bg8vub9tLe1gHMzV76e8Tus9uPHvRVEU";
    const Y: &str = "x_FEzRu9m36HLN_tue659LNpXW6pCyStikYjKIWI5a0";
    const ES256: &str =
        "DtEhU3ljbEg8L38VWAfUAqOyKAM6-Xx-F4GawxaepmXFCgfTjDxw5djxLa8ISlSApmWQxfKTUJqPP3-Kg6NU1Q";

    #[test]
    fn the_standards_own_examples_are_read_and_nothing_near_them_is() {
        let rsa = format!(r#"{{"keys":[{{"kty":"RSA","n":"{N}","e":"AQAB"}}]}}"#);
        let p256 = format!(r#"{{"keys":[{{"kty":"EC","crv":"P-256","x":"{X}","y":"{Y}"}}]}}"#);
        let cases = [
            (&rsa, "eyJhbGciOiJSUzI1NiJ9", RS256),
            (&p256, "eyJhbGciOiJFUzI1NiJ9", ES256),
        ];
        for (keys, header, signature) in cases {
            let keys = KeySet::parse(keys).unwrap();
            let token = format!("{header}.{CLAIMS}.{signature}");
            let (signed, claims) = keys.open(&token).expect("the standard's example");
            assert_eq!(claims["iss"], "joe");
            assert_eq!(signed.len() + 1 + signature.len(), token.len());
            // No single character can be another one.
            for at in 0..token.len() {
                let mut bytes = token.clone().into_bytes();
                bytes[at] = if bytes[at] == b'A' { b'B' } else { b'A' };
                let changed = String::from_utf8(bytes).unwrap();
                assert!(keys.open(&changed).is_none(), "{at}");
            }
        }
        // A key is used for its own algorithm, whatever the token asks.
        let keys = KeySet::parse(&rsa).unwrap();
        for header in [
            "eyJhbGciOiJFUzI1NiJ9",
            "eyJhbGciOiJub25lIn0",
            "eyJhbGciOiJIUzI1NiJ9",
        ] {
            assert!(keys.open(&format!("{header}.{CLAIMS}.{RS256}")).is_none());
            assert!(keys.open(&format!("{header}.{CLAIMS}.")).is_none());
        }
    }

    #[test]
    fn base64_has_one_spelling() {
        assert_eq!(unbase64("Zm9vYg").unwrap(), b"foob");
        assert_eq!(unbase64("").unwrap(), b"");
        for bad in ["Zm9vYh", "Zm9vY", "Zm9v=", "Zm9v+A", "Zm 9"] {
            assert_eq!(unbase64(bad), None, "{bad}");
        }
    }
}
