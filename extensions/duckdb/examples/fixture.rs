//! Writes the made-up book of the checks into a directory:
//! `fixture <directory> <payments>`.

use std::path::Path;

use laicai_duckdb::fixture::{commands, written};

fn main() {
    let mut args = std::env::args().skip(1);
    let (Some(dir), Some(many)) = (args.next(), args.next().and_then(|n| n.parse().ok())) else {
        eprintln!("fixture <directory> <payments>");
        std::process::exit(2);
    };
    let (journal, history) = written(Path::new(&dir), &commands(many));
    println!("{journal}\n{history}");
}
