//! Whose words may be behind a proposal.
//!
//! One bit, "untrusted", tells a reviewer that there is something to look at
//! and not where. The names cost a few bytes more (after Conflux,
//! <https://arxiv.org/abs/2611.08768>). They say who was heard, and not that
//! it changed anything: nobody can tell which of an agent's thoughts a
//! sentence is behind.

use std::fmt;

/// A stranger whose words reached the agent, or the gateway for it, before
/// it proposed. Servers come first in a list of them: an agent can cite as
/// many texts as it is let, and a server only by asking it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Influence {
    /// Another vendor's server, by the name the office gave it.
    Server(String),
    /// A memo or a document, by a name a reviewer can find it by. A handle
    /// would not do: after a restart it may be another text's.
    Text(String),
    /// Somebody. Logs from before influences had names say no more.
    Unnamed,
}

const SERVER: &str = "server ";
const UNNAMED: &str = "somebody the log does not name";

impl fmt::Display for Influence {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Influence::Text(name) => f.write_str(name),
            Influence::Server(name) => write!(f, "{SERVER}{name}"),
            Influence::Unnamed => f.write_str(UNNAMED),
        }
    }
}

impl Influence {
    /// Reads what `Display` writes.
    pub fn read(said: &str) -> Influence {
        match said.strip_prefix(SERVER) {
            Some(name) => Influence::Server(name.to_owned()),
            None if said == UNNAMED => Influence::Unnamed,
            None => Influence::Text(said.to_owned()),
        }
    }

    /// The server's name, if it is one.
    pub fn server(&self) -> Option<&str> {
        match self {
            Influence::Server(name) => Some(name),
            Influence::Text(_) | Influence::Unnamed => None,
        }
    }
}
