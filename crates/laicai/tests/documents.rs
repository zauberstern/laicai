//! The documents against the repository: every link leads somewhere, and
//! every test a promise names exists.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path, PathBuf};

/// Where the pages on the web point when they mean a file of the repository.
const MAIN: &str = "https://github.com/zauberstern/laicai/blob/main/";

fn root() -> PathBuf {
    normal(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
}

/// `path` without its `..`, whether or not it exists.
fn normal(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => drop(out.pop()),
            Component::CurDir => {}
            other => out.push(other),
        }
    }
    out
}

/// Every file under `dir` that ends in one of `endings`, builds, what was
/// fetched for them and hidden directories left out.
fn files(dir: &Path, endings: &[&str], out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if path.is_dir() {
            if !name.starts_with('.')
                && !["target", "build", "node_modules"].contains(&name.as_str())
            {
                files(&path, endings, out);
            }
        } else if endings.iter().any(|e| name.ends_with(e)) {
            out.push(path);
        }
    }
}

/// What stands between `open` and `close`, each time.
fn between<'a>(text: &'a str, open: &str, close: char) -> impl Iterator<Item = &'a str> {
    text.split(open)
        .skip(1)
        .filter_map(move |rest| rest.split_once(close).map(|(inside, _)| inside))
}

/// The anchor GitHub gives a heading.
fn anchor(heading: &str) -> String {
    let mut plain = String::new();
    let mut rest = heading;
    // Of a link only its words count.
    while let Some((before, after)) = rest.split_once("](") {
        plain.push_str(before);
        rest = after.split_once(')').map_or("", |(_, r)| r);
    }
    plain.push_str(rest);
    plain
        .trim()
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | ' '))
        .map(|c| if c == ' ' { '-' } else { c })
        .collect()
}

/// `text` without its fenced examples.
fn prose(text: &str) -> String {
    let mut fenced = false;
    let lines = text.lines().filter(|line| {
        let fence = line.trim_start().starts_with("```");
        fenced ^= fence;
        !fenced && !fence
    });
    lines.collect::<Vec<_>>().join("\n")
}

fn anchors(text: &str) -> BTreeSet<String> {
    let headings = text
        .lines()
        .filter(|l| l.starts_with('#'))
        .map(|l| anchor(l.trim_start_matches('#')));
    let named = between(text, "name=\"", '"').chain(between(text, "id=\"", '"'));
    headings.chain(named.map(str::to_owned)).collect()
}

#[test]
fn every_link_in_the_documents_leads_somewhere() {
    let root = root();
    let mut paths = Vec::new();
    files(&root, &[".md", ".html"], &mut paths);
    let pages: BTreeMap<PathBuf, String> = paths
        .into_iter()
        .map(|p| {
            let text = fs::read_to_string(&p).unwrap();
            (p, prose(&text))
        })
        .collect();
    let mut astray = Vec::new();
    for (page, text) in &pages {
        let links = between(text, "](", ')')
            .chain(between(text, "href=\"", '"'))
            .chain(between(text, "src=\"", '"'));
        for link in links {
            let (to, at) = link.split_once('#').unwrap_or((link, ""));
            let to = if let Some(file) = to.strip_prefix(MAIN) {
                root.join(file)
            } else if to.contains(':') || to.contains(' ') {
                continue;
            } else if to.is_empty() {
                page.clone()
            } else {
                normal(&page.parent().unwrap().join(to))
            };
            // The site is put together from its pages, the pictures of the
            // README and the charts.
            let beside = page.starts_with(root.join("site"))
                && [&root, &root.join("docs")]
                    .iter()
                    .any(|d| d.join(link).exists());
            let there = beside
                || to.exists()
                    && (at.is_empty() || pages.get(&to).is_none_or(|t| anchors(t).contains(at)));
            if !there {
                astray.push(format!("{}: {link}", page.display()));
            }
        }
    }
    assert!(astray.is_empty(), "{astray:#?}");
}

#[test]
fn every_test_a_promise_names_exists() {
    let root = root();
    let mut sources = Vec::new();
    for dir in ["crates", "extensions"] {
        files(&root.join(dir), &[".rs", ".py"], &mut sources);
    }
    let mut known = BTreeSet::new();
    for source in &sources {
        let text = fs::read_to_string(source).unwrap();
        for start in ["fn ", "def "] {
            known.extend(between(&text, start, '(').map(str::to_owned));
        }
        // A macro writes some of the proofs and is given their names.
        if source.ends_with("proofs.rs") {
            known.extend(text.split([' ', ',', ';']).map(str::to_owned));
        }
    }
    let mut pages = Vec::new();
    files(&root.join("docs/invariants"), &[".md"], &mut pages);
    assert_ne!(pages.len(), 0, "no page of promises");
    let mut unknown = Vec::new();
    for page in &pages {
        let text = fs::read_to_string(page).unwrap();
        let folded = text.split("<details>").skip(1);
        for held in folded.filter_map(|t| t.split_once("</details>").map(|(inside, _)| inside)) {
            // The names of tests are sentences: they have two gaps at least.
            let names = held.split('`').skip(1).step_by(2);
            let names = names.filter(|n| {
                n.matches('_').count() > 1 && n.chars().all(|c| c.is_alphanumeric() || c == '_')
            });
            unknown.extend(names.filter(|n| !known.contains(*n)).map(str::to_owned));
        }
    }
    assert!(unknown.is_empty(), "{unknown:#?}");
}
