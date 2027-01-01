//! What each command takes, read off the text that `laicai help` prints.
//!
//! `usage.txt` is the only place a flag is declared. `--flag <value>` takes a
//! value, `<value>...` may be given again, a flag alone takes none. What is
//! not in the text is refused: a misspelt `--revokd` that nobody reads would
//! let in a capability that was taken back.

use crate::args::Args;

pub(crate) const USAGE: &str = include_str!("usage.txt");

/// Command, flag, and the flag beside which it would be passed over.
const APART: &[(&str, &str, &str)] = &[
    ("gym serve", "--step-ms", "--step-acts"),
    ("net", "--cash", "--oldest-first"),
    ("net", "--cash", "--lend"),
    ("net", "--close-out", "--propose"),
    ("pay", "--plan", "--figures"),
    ("pay", "--plan", "--journal"),
    ("pay", "--plan", "--orders"),
    ("pay", "--plan", "--show"),
    ("pay", "--plan", "--statements"),
    ("proxy", "--agent", "--pin"),
    ("proxy", "--archive", "--pin"),
    ("proxy", "--pins", "--pin"),
    ("proxy", "--sensitive", "--pin"),
    ("serve", "--token", "--listen"),
    ("shapes", "--longest-loop", "--pattern"),
    ("shapes", "--pattern", "--figures"),
    ("shapes", "--pattern", "--timed"),
    ("shapes", "--spread-within", "--pattern"),
    ("shapes", "--within", "--pattern"),
    ("sim", "--seed", "--tape"),
    ("sim", "--seeds", "--seed"),
    ("sim", "--seeds", "--tape"),
    ("sim", "--ticks", "--tape"),
    ("token", "--agent", "--reviewer"),
    ("token", "--tools", "--reviewer"),
];

/// Command, flag, and those of which it needs one beside it.
const NEEDS: &[(&str, &str, &[&str])] = &[
    ("check-journal", "--notary", &["--archive"]),
    ("deleverage", "--even", &["--against"]),
    ("follow", "--notary", &["--archive"]),
    ("gym build", "--seed", &["--cancels"]),
    ("gym serve", "--impact-fades", &["--impact"]),
    ("leans", "--archive", &["--notary"]),
    ("leans", "--notary", &["--archive"]),
    (
        "net",
        "--cash",
        &["--propose", "--if-fails", "--cash-helps"],
    ),
    ("net", "--date", &["--approve"]),
    ("net", "--lend", &["--cash-helps"]),
    ("net", "--oldest-first", &["--propose"]),
    ("net", "--party", &["--look"]),
    (
        "net",
        "--token",
        &["--propose", "--close-out", "--approve", "--decline"],
    ),
    ("pay", "--from", &["--orders"]),
    ("pay", "--on", &["--figures"]),
    ("serve", "--adopt-journal", &["--journal"]),
    ("serve", "--agree", &["--replicas"]),
    ("serve", "--agree-within", &["--replicas"]),
    ("serve", "--behind-proxy", &["--listen"]),
    ("serve", "--group", &["--replicas"]),
    ("serve", "--history", &["--journal"]),
    ("serve", "--replicas", &["--archive"]),
    ("serve", "--replicas", &["--journal"]),
    ("serve", "--servers", &["--listen"]),
    ("serve", "--sso", &["--listen"]),
];

/// The lines of the usage about `command`; `gym` has those of `gym serve`.
fn about(command: &str) -> impl Iterator<Item = &'static str> {
    let mut ours = false;
    USAGE.lines().filter(move |line| {
        if let Some(said) = line.strip_prefix("  laicai ") {
            let rest = said.strip_prefix(command);
            ours = rest.is_some_and(|rest| rest.is_empty() || rest.starts_with(' '));
        } else if !line.starts_with("   ") {
            ours = false;
        }
        ours
    })
}

/// What `laicai <command> --help` prints, if there is such a command.
pub(crate) fn help(command: &str) -> Option<String> {
    about(command).next()?;
    let mut help = String::from("usage:\n");
    for line in about(command) {
        help.push_str(line);
        help.push('\n');
    }
    if help.contains("--demo-keys") {
        help.push_str(
            "  --demo-keys   fixed, public test keys instead of your own; never in production\n",
        );
    }
    Some(help)
}

/// What a command takes.
#[derive(Debug, Default, PartialEq, Eq)]
struct Takes {
    /// The most words without a flag.
    words: usize,
    valued: Vec<&'static str>,
    bare: Vec<&'static str>,
    /// Those of `valued` that may be given again.
    repeated: Vec<&'static str>,
    /// Whether another program's command line follows after `--`.
    beyond: bool,
}

impl Takes {
    fn of(command: &str) -> Takes {
        let mut takes = Takes::default();
        for line in about(command) {
            let said = line.strip_prefix("  laicai ");
            let line = said.map_or(line.trim_start(), |said| &said[command.len()..]);
            // A line that begins otherwise explains, and so does what
            // stands off to the right.
            if said.is_some() || line.starts_with(['[', '(']) {
                takes.read(line.split("   ").next().unwrap_or_default());
            }
        }
        takes
    }

    fn read(&mut self, line: &'static str) {
        // `<signed document>` is one token.
        let mut within = false;
        let mut tokens = line
            .split(|c| {
                within = c == '<' || within && c != '>';
                c == ' ' && !within
            })
            .peekable();
        while let Some(token) = tokens.next() {
            let token = token.trim_start_matches(['[', '(']);
            let name = token.trim_end_matches([']', ')']);
            if name == "--" {
                self.beyond = true;
                return;
            }
            if name.starts_with('<') {
                let most = if name.ends_with("...") { usize::MAX } else { 1 };
                self.words = self.words.max(most);
            }
            if !name.starts_with("--") {
                continue;
            }
            let ends = name != token;
            let value = tokens.next_if(|next| !ends && !next.starts_with(['[', '(', '|', '-']));
            let known = match value {
                Some(_) => &mut self.valued,
                None => &mut self.bare,
            };
            known.push(name);
            if value.is_some_and(|v| v.trim_end_matches(']').ends_with(">...")) {
                self.repeated.push(name);
            }
        }
    }
}

/// Reads what was written after `command`. Refuses what it would pass over:
/// a flag it does not know, one without its value, one given twice, one that
/// says nothing beside the others, and a word too many.
pub(crate) fn read(command: &str, written: &[String]) -> Result<Args, String> {
    let takes = Takes::of(command);
    let mut args = Args::default();
    let mut rest = written.iter();
    while let Some(arg) = rest.next() {
        if takes.beyond && arg == "--" {
            args.beyond = rest.cloned().collect();
            break;
        }
        if !arg.starts_with("--") {
            args.words.push(arg.clone());
            if args.words.len() > takes.words {
                return Err(format!("`{arg}` is one word too many here"));
            }
            continue;
        }
        let name = arg.as_str();
        if args.given(name) && !takes.repeated.contains(&name) {
            return Err(format!("{name} is given twice"));
        }
        let value = if takes.valued.contains(&name) {
            rest.next()
                .filter(|value| !value.starts_with("--"))
                .cloned()
                .ok_or_else(|| format!("{name} wants a value"))?
        } else if takes.bare.contains(&name) {
            String::new()
        } else {
            let mut known = [takes.valued, takes.bare].concat();
            known.sort_unstable();
            known.dedup();
            return Err(if known.is_empty() {
                format!("`{name}` means nothing here: there are no flags")
            } else {
                format!("`{name}` means nothing here; there is {}", known.join(", "))
            });
        };
        args.flags.push((arg.clone(), value));
    }
    for (_, flag, other) in APART.iter().filter(|rule| rule.0 == command) {
        if args.given(flag) && args.given(other) {
            return Err(format!(
                "{flag} says nothing beside {other}: give one of them"
            ));
        }
    }
    for (_, flag, with) in NEEDS.iter().filter(|rule| rule.0 == command) {
        if args.given(flag) && !with.iter().any(|with| args.given(with)) {
            let with = with.join(" or ");
            return Err(format!("{flag} says nothing without {with}"));
        }
    }
    Ok(args)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(command: &str, args: &str) -> Result<Args, String> {
        let args: Vec<String> = args.split_whitespace().map(str::to_owned).collect();
        read(command, &args)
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
            ("attacks", "--seed 3"),
            ("market", "--venue a --venue b --book --book"),
            ("proxy", "--pins a --archve b -- server"),
            ("serve", "--token lcap1 -- --policy rules"),
            ("serve", "--token lcap1 --listen 127.0.0.1:0"),
            ("token", "--cell 1 --reviewer ben --tools nav"),
            ("check-journal", "a.journal --notary 00"),
            ("sim", "--seed 1 --seeds 3"),
            ("net", "--circle a --party 3"),
            ("net", "--circle a --show --token lcap1"),
            ("proxy", "--pin --archive a.log -- server"),
            ("serve", "--token lcap1 --servers a.json"),
            ("serve", "--listen 127.0.0.1:0 --history past"),
            ("serve", "--listen 127.0.0.1:0 --archive a.log --agree all"),
            ("serve", "--listen 127.0.0.1:0 --journal a --replicas b:1"),
        ] {
            assert!(check(command, args).is_err(), "{command} {args}");
        }
        for (command, args) in [
            ("serve", "--listen 127.0.0.1:0 --demo-keys --policy rules"),
            ("check-journal", "a.journal --archive a.log --notary 00"),
            ("market", "--venue a --journal b --venue c --journal d"),
            ("proxy", "--pin -- server --pins --any twice twice"),
            ("net", "--circle a --decline 1 --token lcap1"),
            ("leans", "--office o --archive a.log --notary 00"),
            ("sign", "--demo-keys a.json"),
            ("pack", "a.json --claim c.json b.json"),
        ] {
            let read = check(command, args);
            assert!(read.is_ok(), "{command} {args}: {read:?}");
        }
    }

    #[test]
    fn the_usage_says_what_is_taken() {
        let sorted = |mut flags: Vec<&'static str>| {
            flags.sort_unstable();
            flags.dedup();
            flags
        };
        let pay = Takes::of("pay");
        assert_eq!(sorted(pay.bare), ["--demo-keys", "--figures", "--show"]);
        assert_eq!(Takes::of("market").repeated, ["--venue", "--journal"]);
        assert_eq!(Takes::of("pack").words, usize::MAX);
        assert_eq!(Takes::of("issuer-key").bare, ["--demo-keys"]);
        for (command, flag) in APART
            .iter()
            .map(|r| (r.0, r.1))
            .chain(NEEDS.iter().map(|r| (r.0, r.1)))
        {
            let takes = Takes::of(command);
            assert!(
                takes.valued.contains(&flag) || takes.bare.contains(&flag),
                "{command} {flag}"
            );
        }
    }

    /// A flag is one or the other, wherever the usage names it.
    #[test]
    fn no_flag_takes_a_value_only_now_and_then() {
        for (command, _) in crate::COMMANDS {
            let takes = Takes::of(command);
            for flag in &takes.bare {
                assert!(!takes.valued.contains(flag), "{command} {flag}");
            }
            assert!(help(command).is_some(), "{command} has no usage");
        }
    }
}
