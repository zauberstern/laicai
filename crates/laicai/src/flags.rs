//! What each command takes, checked before it starts.
//!
//! A flag nobody reads is worse than one that is refused. `--polcy` would
//! serve by the shipped rules, `--revokd` would let in a capability that
//! was taken back, and neither would say so.

/// A command's arguments.
pub(crate) struct Takes {
    /// How many words come first, before any flag: files, mostly.
    words: usize,
    /// Flags with a value after them.
    valued: &'static [&'static str],
    /// Flags without.
    bare: &'static [&'static str],
    /// Those of `valued` that may be given more than once.
    repeated: &'static [&'static str],
}

const fn takes(
    words: usize,
    valued: &'static [&'static str],
    bare: &'static [&'static str],
) -> Takes {
    Takes {
        words,
        valued,
        bare,
        repeated: &[],
    }
}

/// What `command` takes. Nothing for those that look for themselves:
/// `gym`, whose every part differs, and the three that take any number of
/// documents.
#[expect(clippy::too_many_lines, reason = "it is a table")]
pub(crate) fn of(command: &str) -> Option<Takes> {
    const DEMO: &[&str] = &["--demo-keys"];
    Some(match command {
        "demo" | "policy" | "attacks" => takes(0, &[], &[]),
        "token" => takes(
            0,
            &["--cell", "--tools", "--ttl", "--agent", "--reviewer"],
            DEMO,
        ),
        "issuer-key" => takes(0, &[], DEMO),
        "revoke" => takes(0, &["--revoked", "--token", "--holder"], &[]),
        "check-policy" | "check-office" => takes(1, &[], &[]),
        "serve" => takes(
            0,
            &[
                "--token",
                "--listen",
                "--office",
                "--archive",
                "--journal",
                "--history",
                "--policy",
                "--revoked",
                "--inbox",
                "--sso",
                "--servers",
                "--replicas",
                "--group",
                "--agree",
                "--agree-within",
            ],
            &["--adopt-journal", "--behind-proxy", "--demo-keys"],
        ),
        "sim" => takes(0, &["--seeds", "--seed", "--ticks"], &[]),
        "load" => takes(
            0,
            &[
                "--target",
                "--token",
                "--connections",
                "--seconds",
                "--tool",
            ],
            &[],
        ),
        "verify-log" => takes(1, &["--notary"], &[]),
        "read-log" => takes(1, &["--notary", "--agent", "--cell", "--tool"], &[]),
        "witness" => takes(1, &["--notary", "--state"], DEMO),
        "check-journal" => takes(1, &["--archive", "--notary"], &[]),
        "balance" => takes(1, &["--account", "--history"], &[]),
        "report" => takes(
            0,
            &["--journal", "--cell", "--office", "--on", "--known-at"],
            &[],
        ),
        "reproduce" => takes(
            1,
            &[
                "--entry",
                "--notary",
                "--journal",
                "--office",
                "--cell",
                "--tool",
                "--arguments",
            ],
            DEMO,
        ),
        "follow" => takes(
            0,
            &["--to", "--journal", "--archive", "--notary", "--every"],
            &[],
        ),
        "replica" => takes(0, &["--to", "--listen"], &[]),
        "proxy" => takes(
            0,
            &["--pins", "--archive", "--sensitive", "--agent"],
            &["--pin", "--demo-keys"],
        ),
        "market" => Takes {
            repeated: &["--venue", "--journal"],
            ..takes(
                0,
                &["--venue", "--journal", "--orders", "--date", "--writers"],
                &["--book"],
            )
        },
        "shapes" => takes(
            0,
            &[
                "--payments",
                "--within",
                "--spread-within",
                "--longest-loop",
                "--steps",
                "--timed",
            ],
            &["--figures"],
        ),
        "net" => takes(
            0,
            &[
                "--circle",
                "--journal",
                "--archive",
                "--debts",
                "--token",
                "--cash",
                "--look",
                "--party",
                "--approve",
                "--decline",
                "--date",
                "--revoked",
                "--policy",
            ],
            &["--propose", "--show", "--demo-keys"],
        ),
        _ => return None,
    })
}

impl Takes {
    /// Refuses what the command would pass over: a flag it does not know,
    /// one without its value, one given twice, and a word too many. What
    /// comes after `--` is somebody else's.
    pub(crate) fn check(&self, args: &[String]) -> Result<(), String> {
        let mut rest = args.iter().map(String::as_str).take_while(|a| *a != "--");
        let mut words = 0;
        let mut seen = Vec::new();
        while let Some(arg) = rest.next() {
            if !arg.starts_with("--") {
                words += 1;
                if words > self.words {
                    return Err(format!("`{arg}` is one word too many here"));
                }
                if !seen.is_empty() {
                    return Err(format!("`{arg}` has to come before every flag"));
                }
                continue;
            }
            if self.valued.contains(&arg) {
                rest.next()
                    .filter(|value| !value.starts_with("--"))
                    .ok_or_else(|| format!("{arg} wants a value"))?;
            } else if !self.bare.contains(&arg) {
                let known = [self.valued, self.bare].concat();
                return Err(if known.is_empty() {
                    format!("`{arg}` means nothing here: there are no flags")
                } else {
                    format!("`{arg}` means nothing here; there is {}", known.join(", "))
                });
            }
            if seen.contains(&arg) && !self.repeated.contains(&arg) {
                return Err(format!("{arg} is given twice"));
            }
            seen.push(arg);
        }
        Ok(())
    }
}

/// The lines of `usage` about `command`.
pub(crate) fn usage_of(usage: &str, command: &str) -> String {
    let mut about = false;
    let mut lines = String::new();
    for line in usage.lines() {
        if let Some(said) = line.strip_prefix("  laicai ") {
            about = said.split(' ').next() == Some(command);
        } else if !line.starts_with("   ") {
            about = false;
        }
        if about {
            lines.push_str(line);
            lines.push('\n');
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(command: &str, args: &str) -> Result<(), String> {
        let args: Vec<String> = args.split_whitespace().map(str::to_owned).collect();
        of(command).unwrap().check(&args)
    }

    #[test]
    fn what_a_command_would_pass_over_is_refused() {
        for (command, args) in [
            ("serve", "--listen 127.0.0.1:0 --polcy rules.cedar"),
            ("serve", "--listen=127.0.0.1:0"),
            ("serve", "--token lcap1 --archive --journal books"),
            ("serve", "--token lcap1 --archive"),
            ("serve", "--office a.json --office b.json"),
            ("serve", "--office a.json b.json"),
            ("token", "--cell 1 --tll 60"),
            ("check-journal", "a.journal b.journal"),
            ("check-journal", "--archive a.log a.journal"),
            ("attacks", "--seed 3"),
            ("market", "--venue a --venue b --book --book"),
            ("proxy", "--pins a --archve b -- server"),
        ] {
            assert!(check(command, args).is_err(), "{command} {args}");
        }
        for (command, args) in [
            ("serve", "--listen 127.0.0.1:0 --demo-keys --policy rules"),
            ("check-journal", "a.journal --archive a.log --notary 00"),
            ("market", "--venue a --journal b --venue c --journal d"),
            ("proxy", "--pin -- server --pins --any twice twice"),
        ] {
            assert_eq!(check(command, args), Ok(()), "{command} {args}");
        }
    }

    /// Every flag the usage names is taken, by the command it is named
    /// under, and every one that is taken is named somewhere.
    #[test]
    fn the_usage_and_what_is_taken_are_the_same() {
        let named = |text: &str| -> std::collections::BTreeSet<String> {
            text.split(|c: char| !(c.is_ascii_lowercase() || c == '-'))
                .filter(|w| w.starts_with("--") && w.len() > 2)
                .map(str::to_owned)
                .collect()
        };
        let mut commands = 0;
        for line in crate::USAGE.lines() {
            let Some(said) = line.strip_prefix("  laicai ") else {
                continue;
            };
            let command = said.split(' ').next().unwrap();
            let Some(known) = of(command) else { continue };
            commands += 1;
            let said = named(&usage_of(crate::USAGE, command));
            let mut taken: std::collections::BTreeSet<String> = [known.valued, known.bare]
                .concat()
                .into_iter()
                .map(str::to_owned)
                .collect();
            // Said once, for all.
            taken.remove("--demo-keys");
            assert_eq!(said, taken, "{command}");
        }
        assert!(commands > 20, "{commands}");
    }
}
