#!/bin/sh
# Downloads the latest release of laicai, checks its digest and puts it in
# ~/.local/bin, or wherever LAICAI_DIR says. It touches nothing else.
#
#   curl -fsSL https://raw.githubusercontent.com/zauberstern/laicai/main/scripts/install.sh | sh
#
# LAICAI_FROM is another place to download from, such as a release of its own:
# https://github.com/zauberstern/laicai/releases/download/v0.4.0
set -eu

# In a function, so that a download of this script that breaks off does nothing.
main() {
    from=${LAICAI_FROM:-https://github.com/zauberstern/laicai/releases/latest/download}
    into=${LAICAI_DIR:-$HOME/.local/bin}
    source="git clone https://github.com/zauberstern/laicai && cd laicai && cargo install --path crates/laicai"

    case "$(uname -s) $(uname -m)" in
        "Darwin arm64") target=aarch64-apple-darwin ;;
        "Linux x86_64") target=x86_64-unknown-linux-gnu ;;
        "Linux aarch64" | "Linux arm64") target=aarch64-unknown-linux-gnu ;;
        *) refuse "there is no binary for $(uname -s) $(uname -m)" ;;
    esac
    file=laicai-$target

    room=$(mktemp -d)
    trap 'rm -rf "$room" "$into/.laicai.$$"' EXIT
    trap 'exit 1' HUP INT TERM
    curl -fsSL "$from/$file" -o "$room/$file" || refuse "could not download $from/$file"
    curl -fsSL "$from/$file.sha256" -o "$room/$file.sha256" || refuse "could not download $from/$file.sha256"

    said=$(cut -d ' ' -f 1 "$room/$file.sha256")
    if command -v sha256sum >/dev/null; then
        is=$(sha256sum "$room/$file")
    else
        is=$(shasum -a 256 "$room/$file")
    fi
    [ -n "$said" ] && [ "${is%% *}" = "$said" ] || refuse "the digest of $file is not the one that was published"

    chmod +x "$room/$file"
    version=$("$room/$file" --version 2>/dev/null) ||
        refuse "$file does not run here; on Linux it needs glibc 2.39, as in Ubuntu 24.04 or Debian 13"

    mkdir -p "$into"
    [ ! -d "$into/laicai" ] || refuse "$into/laicai is a directory"
    # Beside its place first, so that a running laicai is replaced whole.
    cp "$room/$file" "$into/.laicai.$$"
    mv -f "$into/.laicai.$$" "$into/laicai"

    echo "$version is in $into/laicai, and its digest is right."
    case ":$PATH:" in
        *":$into:"*) echo "Try: laicai demo" ;;
        *) echo "$into is not on your PATH. Try: $into/laicai demo" ;;
    esac
}

refuse() {
    echo "laicai was not installed: $1." >&2
    echo "To build it with Rust: $source" >&2
    exit 1
}

main
