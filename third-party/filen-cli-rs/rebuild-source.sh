#!/usr/bin/env bash
# Run from an extracted corresponding-source archive on its native platform.
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
source "$root/source.sh"
target="$(cat "$root/TARGET")"
cli_version="$(cat "$root/VERSION")"
case "${1:-}" in
    ''|--check) ;;
    *) echo 'Usage: bash rebuild-source.sh [--check]' >&2; exit 2 ;;
esac
if [[ "$(rustup run "$nightly" rustc -vV | sed -n 's/^host: //p')" != "$target" ]]; then
    echo "Install $nightly for the native $target platform using rustup." >&2
    exit 1
fi
export CARGO_HOME="$root/cargo-home" CARGO_TARGET_DIR="$root/filen-rs/target"
export CARGO_NET_OFFLINE=true RUSTFLAGS=-Zhigher-ranked-assumptions
export CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER=cc
cd "$root/filen-rs"
if [[ "${1:-}" == --check ]]; then
    rustup run "$nightly" cargo tree --locked --offline -p filen-cli --target "$target" >/dev/null
    exit 0
fi
rustup run "$nightly" cargo build --locked --offline --release -p filen-cli --target "$target"
binary="$CARGO_TARGET_DIR/$target/release/filen-cli"
scratch="$(mktemp -d)"
trap 'rm -rf -- "$scratch"' EXIT
reported="$("$binary" --skip-update --no-log-file --config-dir "$scratch" --version)"
if [[ "$reported" != "Filen CLI $cli_version" ]]; then
    echo "Unexpected version from rebuilt CLI: $reported" >&2
    exit 1
fi
echo "$reported at $binary"
