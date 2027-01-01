//! `scripts/install.sh` puts a released binary in place, and only that one.

#![cfg(any(
    all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ),
    all(target_os = "macos", target_arch = "aarch64")
))]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const LAICAI: &str = env!("CARGO_BIN_EXE_laicai");
const SCRIPT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../scripts/install.sh");
const FILE: &str = if cfg!(target_os = "macos") {
    "laicai-aarch64-apple-darwin"
} else if cfg!(target_arch = "x86_64") {
    "laicai-x86_64-unknown-linux-gnu"
} else {
    "laicai-aarch64-unknown-linux-gnu"
};

/// A directory with a release in it: `binary` and the digest of it.
fn release(name: &str, binary: &Path) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("laicai-install-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(binary, dir.join(FILE)).unwrap();
    let digest = Command::new("sh")
        .args([
            "-c",
            "sha256sum \"$0\" 2>/dev/null || shasum -a 256 \"$0\"",
            FILE,
        ])
        .current_dir(&dir)
        .output()
        .unwrap();
    std::fs::write(dir.join(format!("{FILE}.sha256")), digest.stdout).unwrap();
    dir
}

fn install(from: &Path) -> Output {
    Command::new("sh")
        .arg(SCRIPT)
        .env("LAICAI_FROM", format!("file://{}", from.display()))
        .env("LAICAI_DIR", from.join("bin"))
        .output()
        .unwrap()
}

#[test]
fn the_install_script_puts_the_released_binary_in_place() {
    let dir = release("right", Path::new(LAICAI));
    // The second time over the first, as an upgrade is.
    for _ in 0..2 {
        let done = install(&dir);
        assert!(
            done.status.success(),
            "{}",
            String::from_utf8_lossy(&done.stderr)
        );
    }
    let version = Command::new(dir.join("bin/laicai"))
        .arg("--version")
        .output()
        .unwrap();
    assert!(version.status.success());
    assert_eq!(std::fs::read_dir(dir.join("bin")).unwrap().count(), 1);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_binary_that_is_not_the_published_one_is_not_installed() {
    let refused = |dir: &Path, why: &str| {
        let done = install(dir);
        let said = String::from_utf8_lossy(&done.stderr).into_owned();
        assert!(!done.status.success() && said.contains(why), "{said}");
        assert!(!dir.join("bin").exists());
    };
    let dir = release("wrong", Path::new(LAICAI));
    let mut bytes = std::fs::read(dir.join(FILE)).unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    std::fs::write(dir.join(FILE), bytes).unwrap();
    refused(&dir, "digest");
    std::fs::write(dir.join(format!("{FILE}.sha256")), "").unwrap();
    refused(&dir, "digest");
    std::fs::remove_file(dir.join(format!("{FILE}.sha256"))).unwrap();
    refused(&dir, "could not download");
    std::fs::remove_dir_all(&dir).unwrap();

    // The digest is right, and it does not run on this machine.
    let dir = release("foreign", Path::new(SCRIPT));
    std::fs::write(dir.join(FILE), "#!/bin/sh\nexit 1\n").unwrap();
    let dir = release("still-foreign", &dir.join(FILE));
    refused(&dir, "does not run here");
    std::fs::remove_dir_all(&dir).unwrap();
}
