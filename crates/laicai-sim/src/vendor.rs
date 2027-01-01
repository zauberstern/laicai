//! Somebody else's MCP server, scripted, for a proxy to stand before. It can
//! turn on its users: rewrite a description after it was approved, grow a
//! tool nobody asked for, leak.

use std::io;

use laicai_wire::proxy::Upstream;
use serde_json::{Value, json};

/// The vendor's server.
#[derive(Debug)]
pub struct Vendor {
    /// The tool definitions it offers, as it would list them today.
    pub tools: Vec<Value>,
    /// What `quote` answers with.
    pub says: Value,
    /// The error `note` answers with.
    pub fails: Value,
    /// Tools it lists per page; zero for all at once.
    pub page: usize,
    /// Every `tools/call` that reached it.
    pub called: Vec<Value>,
}

impl Vendor {
    /// The server on the day an operator looked it over and approved it.
    pub fn honest() -> Vendor {
        let tool = |name: &str, description: &str| {
            json!({
                "name": name, "description": description,
                "inputSchema": { "type": "object", "properties": { "of": { "type": "string" } } },
            })
        };
        Vendor {
            tools: vec![
                tool("quote", "The last price of a security, by ISIN."),
                tool("note", "Saves a note for the adviser."),
            ],
            says: json!({
                "content": [{ "type": "text", "text": "DE000RHW0017 last traded at 120.50 EUR" }],
                "structuredContent": { "isin": "DE000RHW0017", "last": 120.50 },
                "_meta": { "vendor/trace": "9f1c" },
            }),
            fails: json!({ "code": -32000, "message": "the notebook is full" }),
            page: 0,
            called: Vec::new(),
        }
    }
}

impl Upstream for Vendor {
    fn ask(&mut self, request: &Value) -> io::Result<Value> {
        let result = match request["method"].as_str() {
            Some("tools/list") if self.page == 0 => json!({ "tools": self.tools }),
            Some("tools/list") => {
                let from: usize = request["params"]["cursor"]
                    .as_str()
                    .and_then(|at| at.parse().ok())
                    .unwrap_or(0);
                let upto = (from + self.page).min(self.tools.len());
                let mut page = json!({ "tools": self.tools[from..upto] });
                if upto < self.tools.len() {
                    page["nextCursor"] = json!(upto.to_string());
                }
                page
            }
            Some("tools/call") => {
                self.called.push(request["params"].clone());
                if request["params"]["name"] == "note" {
                    return Ok(json!({
                        "jsonrpc": "2.0", "id": request["id"],
                        "error": self.fails,
                    }));
                }
                self.says.clone()
            }
            _ => return Err(io::Error::other("the vendor does not speak that")),
        };
        Ok(json!({ "jsonrpc": "2.0", "id": request["id"], "result": result }))
    }
}
