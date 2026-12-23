//! Company logins: whose tokens are taken, and what they open.

use ed25519_dalek::{Signer, SigningKey};
use laicai_core::CellId;
use laicai_flow::{Door, Grant, KeySet, LoginError, Tool, Trust};
use serde_json::{Value, json};

const NOW: u64 = 1_000_000;

fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk.iter().fold(0u32, |n, b| n << 8 | u32::from(*b)) << (8 * (3 - chunk.len()));
        for i in 0..=chunk.len() {
            out.push(char::from(LETTERS[(n >> (18 - 6 * i) & 63) as usize]));
        }
    }
    out
}

fn jwt(key: &SigningKey, header: &Value, claims: &Value) -> String {
    let part = |v: &Value| base64(v.to_string().as_bytes());
    let signed = format!("{}.{}", part(header), part(claims));
    let signature = base64(&key.sign(signed.as_bytes()).to_bytes());
    format!("{signed}.{signature}")
}

fn provider() -> (SigningKey, KeySet) {
    let key = SigningKey::from_bytes(&[5; 32]);
    let x = base64(key.verifying_key().as_bytes());
    let set = json!({ "keys": [
        { "kty": "RSA", "use": "enc", "n": "AQAB", "e": "AQAB" },
        { "kty": "OKP", "crv": "Ed25519", "kid": "k1", "use": "sig", "x": x },
    ] });
    (key, KeySet::parse(&set.to_string()).unwrap())
}

fn rules() -> Value {
    json!({
        "issuer": "https://login.example/t1", "resource": "https://laicai.example/mcp",
        "audience": "laicai", "identity": "oid", "keys": "keys.json",
        "grants": [
            { "when": { "groups": "adler", "azp": "copilot" }, "cell": 1, "tools": ["nav"] },
            { "when": { "roles": "analyst", "azp": "copilot" }, "cell": 1, "tools": ["exposure", "servers"] },
            { "when": { "groups": "brandt", "azp": "copilot" }, "cell": 2, "tools": ["nav"] },
            { "when": { "groups": "adler", "scp": "review" }, "cell": 1, "review": true },
        ],
    })
}

fn claims() -> Value {
    json!({
        "iss": "https://login.example/t1", "aud": "laicai", "exp": NOW + 60, "nbf": NOW,
        "oid": "u-17", "email": "chosen@example", "azp": "copilot", "groups": ["x", "adler"],
    })
}

fn with(base: &Value, key: &str, value: Value) -> Value {
    let mut changed = base.clone();
    changed[key] = value;
    changed
}

fn admit(claims: &Value, door: Door, cell: Option<u32>) -> Result<Grant, LoginError> {
    let (key, keys) = provider();
    let (trust, _) = Trust::parse(&rules().to_string()).unwrap();
    let token = jwt(&key, &json!({ "alg": "EdDSA", "kid": "k1" }), claims);
    trust.admit(&keys, &token, door, cell.map(CellId), NOW)
}

#[test]
fn a_company_token_opens_what_the_rules_say_and_no_more() {
    let grant = admit(&claims(), Door::Tools, None).unwrap();
    assert_eq!((grant.agent.as_str(), grant.cell), ("u-17", CellId(1)));
    assert!(grant.allows(Tool::Nav) && !grant.allows(Tool::Exposure));
    assert_eq!(grant.not_after, NOW + 59);
    assert!(!grant.reaches_servers());

    // Two rules for one client add up; two clients have to be told apart.
    let analyst = with(&claims(), "roles", json!("analyst"));
    let both = admit(&analyst, Door::Tools, None).unwrap();
    assert!(both.allows(Tool::Nav) && both.allows(Tool::Exposure));
    assert!(both.reaches_servers());
    let two = with(&claims(), "groups", json!(["adler", "brandt"]));
    assert_eq!(admit(&two, Door::Tools, None), Err(LoginError::WhichClient));
    assert_eq!(admit(&two, Door::Tools, Some(2)).unwrap().cell, CellId(2));
    assert_eq!(
        admit(&two, Door::Tools, Some(3)),
        Err(LoginError::NotEntitled)
    );

    // Signed in is not entitled, and half a condition is none.
    let stranger = with(&claims(), "groups", json!(["adler-alumni"]));
    let elsewhere = with(&claims(), "azp", json!("chat"));
    for nobody in [&stranger, &elsewhere] {
        assert_eq!(
            admit(nobody, Door::Tools, None),
            Err(LoginError::NotEntitled)
        );
    }
}

#[test]
fn the_token_that_calls_tools_never_reviews() {
    let person = with(&claims(), "azp", json!("review-app"));
    let person = with(&person, "scp", json!("openid review"));
    let grant = admit(&person, Door::Review, None).unwrap();
    assert!(grant.reviews());
    assert_eq!(
        admit(&person, Door::Tools, None),
        Err(LoginError::NotEntitled)
    );
    // Its bearer may review, and this token is in an agent's hands.
    let agents = with(&claims(), "scp", json!("review"));
    assert!(admit(&agents, Door::Tools, None).is_ok());
    assert_eq!(
        admit(&agents, Door::Review, None),
        Err(LoginError::NotEntitled)
    );
}

#[test]
fn a_token_for_somebody_else_or_another_time_is_no_token() {
    let good = claims();
    let cases = [
        with(&good, "iss", json!("https://login.example/t1/")),
        with(&good, "iss", json!("https://login.example/t2")),
        with(&good, "aud", json!("payroll")),
        with(&good, "aud", json!(["payroll", "crm"])),
        with(&good, "exp", json!(NOW)),
        with(&good, "exp", json!("1000060")),
        with(&good, "nbf", json!(NOW + 61)),
        with(&good, "oid", json!(" ")),
    ];
    for case in &cases {
        assert_eq!(
            admit(case, Door::Tools, None),
            Err(LoginError::BadToken),
            "{case}"
        );
    }
    for missing in ["iss", "aud", "exp", "oid"] {
        let mut case = good.clone();
        case.as_object_mut().unwrap().remove(missing);
        assert_eq!(
            admit(&case, Door::Tools, None),
            Err(LoginError::BadToken),
            "{missing}"
        );
    }
    assert!(
        admit(
            &with(&good, "aud", json!(["crm", "laicai"])),
            Door::Tools,
            None
        )
        .is_ok()
    );

    let (key, keys) = provider();
    let (trust, _) = Trust::parse(&rules().to_string()).unwrap();
    let try_with = |key: &SigningKey, header: Value| {
        trust.admit(&keys, &jwt(key, &header, &good), Door::Tools, None, NOW)
    };
    assert!(try_with(&key, json!({ "alg": "EdDSA" })).is_ok());
    let other = SigningKey::from_bytes(&[6; 32]);
    for (key, header) in [
        (&other, json!({ "alg": "EdDSA", "kid": "k1" })),
        (&key, json!({ "alg": "EdDSA", "kid": "k2" })),
        (&key, json!({ "alg": "EdDSA", "kid": 1 })),
        (&key, json!({ "alg": "none", "kid": "k1" })),
        (&key, json!({ "alg": "HS256", "kid": "k1" })),
        (
            &key,
            json!({ "alg": "EdDSA", "kid": "k1", "crit": ["b64"] }),
        ),
    ] {
        assert_eq!(
            try_with(key, header.clone()),
            Err(LoginError::BadToken),
            "{header}"
        );
    }
}

#[test]
fn a_rules_file_that_could_mean_more_than_it_says_is_refused() {
    let first = |key: &str, value: Value| {
        let mut file = rules();
        file["grants"][0][key] = value;
        file
    };
    for (file, place) in [
        (with(&rules(), "identity", json!("email")), "sso.identity"),
        (with(&rules(), "audiance", json!("x")), "sso.audiance"),
        (
            with(&rules(), "resource", json!("http://laicai.example")),
            "sso.resource",
        ),
        (with(&rules(), "grants", json!([])), "sso.grants"),
        (first("when", json!({})), "sso.grants[0].when"),
        (
            first("when", json!({ "groups": 7 })),
            "sso.grants[0].when.groups",
        ),
        (first("tools", json!(["navv"])), "sso.grants[0].tools"),
        (first("review", json!(true)), "sso.grants[0]"),
        (first("cell", json!(0)), "sso.grants[0].cell"),
    ] {
        let error = Trust::parse(&file.to_string()).unwrap_err();
        assert!(error.starts_with(place), "{error} is not about {place}");
    }
}

#[test]
fn the_example_file_is_one_that_works() {
    let (trust, keys) = Trust::parse(include_str!("../../../examples/sso.json")).unwrap();
    assert_eq!(keys, "company-keys.json");
    assert_eq!(trust.resource(), "https://laicai.example.com/mcp");
}
