//! `serve --sso`: tokens from the company's own login, beside capabilities.
//!
//! Two files. The rules say whom to trust and what follows from a claim;
//! they are read once, at the start. The provider's public keys are read
//! again whenever that file changes, because providers change keys on
//! their own schedule. laicai does not fetch them: it makes no connections
//! of its own, and what does the fetching can be a line of cron.

use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use ed25519_dalek::VerifyingKey;
use laicai_flow::{KeySet, Trust};
use laicai_wire::Logins;
use laicai_wire::door::{Admitted, Caller, Door as Side};
use laicai_wire::hub::Denied;
use serde_json::json;

use crate::watched::Watched;

/// The company's login, as the server holds it.
pub(crate) struct Company {
    known: Watched<Arc<(Trust, KeySet)>>,
}

/// Where callers show their tokens. Any connection may ask it at any time.
pub(crate) struct Door {
    issuer: VerifyingKey,
    company: Option<Mutex<Company>>,
    pub(crate) front: Front,
}

impl Door {
    pub(crate) fn new(issuer: VerifyingKey, company: Option<Company>, front: Front) -> Door {
        Door {
            issuer,
            company: company.map(Mutex::new),
            front,
        }
    }

    /// Who `caller` is, by the keys as they are now.
    pub(crate) fn admit(
        &self,
        caller: Caller<'_>,
        side: Side,
        now: u64,
    ) -> Result<Admitted, Denied> {
        let logins = match &self.company {
            // The file is looked at with the lock held; the token is not.
            Some(company) if caller.by_company() => company
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .logins(),
            _ => Logins::None,
        };
        Admitted::check(caller, side, &self.issuer, &logins, now)
    }
}

/// What clients without a good token are told, so that they can get one.
#[derive(Default)]
pub(crate) struct Front {
    /// Where the server describes itself, and the description.
    pub(crate) metadata: Option<String>,
    challenge: Option<String>,
}

const WELL_KNOWN: &str = "/.well-known/oauth-protected-resource";

impl Company {
    /// Reads the rules at `path` and the keys they name, whose own path is
    /// taken from where the rules are.
    pub(crate) fn open(path: &str) -> Result<(Company, Front), String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
        let (trust, keys) = Trust::parse(&text).map_err(|e| format!("{path}: {e}"))?;
        let keys = Path::new(path).with_file_name("").join(keys);
        let keys = keys.to_str().ok_or("the path of the keys is not text")?;
        let front = Front::of(&trust);
        let known = Watched::open(keys, "no company login is taken until it can be read", {
            move |text| KeySet::parse(text).map(|keys| Arc::new((trust.clone(), keys)))
        })?;
        Ok((Company { known }, front))
    }

    fn logins(&mut self) -> Logins {
        self.known
            .now()
            .map_or(Logins::Unreadable, |known| Logins::Known(Arc::clone(known)))
    }
}

impl Front {
    fn of(trust: &Trust) -> Front {
        // RFC 9728: the well-known part goes between the host and the path.
        let resource = trust.resource();
        let host = resource.find("://").map_or(0, |at| at + 3);
        let path = resource[host..]
            .find('/')
            .map_or(resource.len(), |at| host + at);
        let (origin, path) = resource.split_at(path);
        let mut metadata = json!({
            "resource": resource,
            "authorization_servers": [trust.issuer()],
            "bearer_methods_supported": ["header"],
            "resource_name": "laicai",
        });
        let mut challenge = format!(
            "Bearer resource_metadata=\"{origin}{WELL_KNOWN}{}\"",
            path.trim_end_matches('/')
        );
        if !trust.scopes().is_empty() {
            metadata["scopes_supported"] = json!(trust.scopes());
            challenge = format!("{challenge}, scope=\"{}\"", trust.scopes().join(" "));
        }
        Front {
            metadata: Some(metadata.to_string()),
            challenge: Some(challenge),
        }
    }

    /// The `WWW-Authenticate` to go with a refusal, where one belongs.
    pub(crate) fn challenge(&self, status: u16) -> Option<String> {
        match (status, &self.challenge) {
            (401, None) => Some("Bearer".into()),
            (401, Some(challenge)) => Some(challenge.clone()),
            (403, Some(challenge)) => Some(format!("{challenge}, error=\"insufficient_scope\"")),
            _ => None,
        }
    }

    /// Whether `path` asks what this server is. Some clients ask at the
    /// root and some with the server's own path after it.
    pub(crate) fn describes(path: &str) -> bool {
        path.strip_prefix(WELL_KNOWN)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    }
}
