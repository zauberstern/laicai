//! Some things may be done in one place only. A crate that must not know
//! another is told so by `scripts/arch.py`; inside a crate nothing stops an
//! edit that posts a booking from a tool that only reads. This does.
//!
//! Agents that write code keep to the rules they were told less and less as
//! the rules get more (Constraint Decay, 2026, <https://arxiv.org/abs/2605.06445>),
//! so each of these stops the build where it is broken and says why it is
//! there. To open a second door, add the file here and its reason to the pull
//! request.

use std::path::{Path, PathBuf};

struct Door {
    /// What is done there, as it is written in the code.
    does: &'static [&'static str],
    /// Where the rule holds: files whose path begins like this.
    within: &'static [&'static str],
    /// Files, or directories with a slash, that may do it.
    may: &'static [&'static str],
    why: &'static str,
}

const EVERYWHERE: &[&str] = &["laicai"];
const GATEWAY: &[&str] = &["laicai-wire/src/gateway"];

const DOORS: &[Door] = &[
    Door {
        does: &["gate::approve("],
        within: EVERYWHERE,
        may: &["laicai-wire/src/gateway/review.rs"],
        why: "value is posted where a person's decision is written down, and nowhere else",
    },
    Door {
        does: &["gate::check("],
        within: EVERYWHERE,
        may: &["laicai-wire/src/gateway/proposing.rs"],
        why: "a reservation begins as a proposal that is logged and shown to a person",
    },
    Door {
        does: &["Trial::of("],
        within: EVERYWHERE,
        may: &["laicai-wire/src/gateway/what_if.rs"],
        why: "a book that is only tried must not be taken for the real one",
    },
    Door {
        does: &["self.execute("],
        within: GATEWAY,
        may: &[
            "laicai-wire/src/gateway.rs",
            "laicai-wire/src/gateway/proposing.rs",
            "laicai-wire/src/gateway/review.rs",
        ],
        why: "a tool that reads sends the book no command",
    },
    Door {
        does: &["world.book.execute("],
        within: &["laicai-wire/src"],
        may: &["laicai-wire/src/gateway.rs"],
        why: "a command that goes round `Gateway::execute` is in no journal and is gone after a \
              restart",
    },
    Door {
        does: &[
            "archive::write_entry(",
            "archive::write_head(",
            "log.append(",
        ],
        within: EVERYWHERE,
        may: &[
            "laicai-wire/src/gateway/log.rs",
            "laicai-wire/src/proxy.rs",
            "laicai-wire/src/netting.rs",
        ],
        why: "each entry needs its salt and its head; `Gateway::record` sees to both",
    },
    Door {
        does: &[".reveal("],
        within: EVERYWHERE,
        may: &[
            "laicai-wire/src/gateway/reader.rs",
            "laicai-wire/src/gateway/evidence.rs",
            "laicai-wire/src/gateway/inbox.rs",
        ],
        why: "sealed text is opened where it is known never to reach an agent",
    },
    Door {
        does: &["guard::minimise(", "scrubber.clean("],
        within: &["laicai-wire/src"],
        may: &["laicai-wire/src/gateway.rs", "laicai-wire/src/proxy.rs"],
        why: "every answer leaves by one way, where it is stripped, scrubbed and logged",
    },
    Door {
        does: &["SystemTime::now(", "Instant::now(", "thread::sleep("],
        within: EVERYWHERE,
        may: &["laicai/", "laicai-wire/src/wait.rs"],
        why: "the time is an argument, or the simulator cannot replay a run",
    },
    Door {
        does: &["std::fs", "std::net", "std::process", "std::env"],
        within: EVERYWHERE,
        may: &[
            "laicai/",
            "laicai-book/src/journal/storage.rs",
            "laicai-book/src/journal/skim.rs",
            "laicai-book/src/store/disk.rs",
        ],
        why: "what reaches outside the process has to be something the simulator can break",
    },
    Door {
        does: &["HashMap", "HashSet"],
        within: EVERYWHERE,
        may: &[
            "laicai-book/src/store/cache.rs",
            "laicai-lens/src/pattern.rs",
            "laicai-lens/src/shapes/ledger.rs",
            "laicai-market/src/orders.rs",
            "laicai-wire/src/pairing.rs",
            "laicai-wire/src/payments.rs",
        ],
        why: "their order differs from run to run; these were read and never go through one in \
              order. Use a BTreeMap",
    },
    Door {
        does: &["SigningKey::from_bytes("],
        within: EVERYWHERE,
        may: &[
            "laicai-flow/src/capability.rs",
            "laicai-proof/src/document.rs",
            "laicai-seal/src/head.rs",
            "laicai-seal/src/witness.rs",
            "laicai-wire/src/paying/orders.rs",
        ],
        why: "each key signs in a domain of its own, so that no signature passes for another",
    },
];

fn covers(prefix: &str, file: &str) -> bool {
    file == prefix || (prefix.ends_with('/') && file.starts_with(prefix))
}

/// What `file` does that it may not. Comments and the tests at the end of a
/// file are not looked at.
fn broken(file: &str, text: &str) -> Vec<String> {
    let code = text.split("#[cfg(test)]\nmod ").next().unwrap_or_default();
    let mut found = Vec::new();
    for door in DOORS {
        let holds = door.within.iter().any(|start| file.starts_with(start));
        if !holds || door.may.iter().any(|may| covers(may, file)) {
            continue;
        }
        for (number, line) in (1..).zip(code.lines()) {
            let line = line.split("//").next().unwrap_or_default();
            if let Some(does) = door.does.iter().find(|does| line.contains(**does)) {
                found.push(format!("crates/{file}:{number}: `{does}`: {}", door.why));
            }
        }
    }
    found
}

fn sources(dir: &Path, into: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("the crates are here") {
        let path = entry.expect("it can be listed").path();
        if path.is_dir() {
            sources(&path, into);
        } else if path.extension().is_some_and(|e| e == "rs") {
            into.push(path);
        }
    }
}

/// Every source file of the product by its path under `crates/`. The
/// simulator breaks things on purpose, and proofs are not in the product.
fn product() -> Vec<(String, String)> {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = Vec::new();
    for entry in std::fs::read_dir(&crates).expect("the crates are here") {
        let source = entry.expect("it can be listed").path().join("src");
        if source.is_dir() && !source.ends_with("laicai-sim/src") {
            sources(&source, &mut files);
        }
    }
    let named = files.into_iter().map(|path| {
        let name = path.strip_prefix(&crates).expect("it is under crates");
        let name = name.to_string_lossy().replace('\\', "/");
        let text = std::fs::read_to_string(&path).expect("a source file is text");
        (name, text)
    });
    named
        .filter(|(name, _)| !name.ends_with("proofs.rs"))
        .collect()
}

#[test]
fn what_may_be_done_in_one_place_is_done_nowhere_else() {
    let files = product();
    assert!(files.len() > 100, "the crates were not found");
    let broken: Vec<String> = files.iter().flat_map(|(f, t)| broken(f, t)).collect();
    assert!(broken.is_empty(), "\n{}\n", broken.join("\n"));
}

/// A door that nobody uses any more guards nothing, or the code is spelled
/// another way by now and goes round it.
#[test]
fn every_door_is_used_and_none_can_be_gone_round() {
    let files = product();
    for door in DOORS {
        for may in door.may {
            let used = files.iter().any(|(file, text)| {
                covers(may, file) && door.does.iter().any(|does| text.contains(does))
            });
            assert!(used, "{may} does nothing of {:?}", door.does);
        }
        for does in door.does {
            let planted = format!("fn tool() {{\n    {does}x);\n}}\n");
            let file = "laicai-wire/src/gateway/overview.rs";
            assert_eq!(broken(file, &planted).len(), 1, "{does} was let through");
            let after = format!("#[cfg(test)]\nfn one() {{}}\n{planted}");
            assert_eq!(broken(file, &after).len(), 1, "{does} was let through");
            let said = format!("// {does}\n#[cfg(test)]\nmod tests {{ {does} }}\n");
            assert_eq!(broken(file, &said), Vec::<String>::new());
        }
    }
}
