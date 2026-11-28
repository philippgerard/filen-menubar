#!/usr/bin/env bash
# Prepare the license resources or corresponding source for the pinned native CLI.
set -euo pipefail
umask 022
repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
inputs="$repo/third-party/filen-cli-rs"
source "$inputs/source.sh"
cache="$repo/src-tauri/target/filen-rust-build"
generated="$repo/src-tauri/generated"
work="$(mktemp -d "$cache/distribution.XXXXXXXX")"
trap 'rm -rf -- "$work"' EXIT

if [[ "${1:-}" == notices && $# == 3 ]]; then
    workspace="$2"
    target="$3"
    cd "$workspace"
    rustup run "$nightly" cargo metadata --locked --format-version 1 --filter-platform "$target" > "$work/metadata.json"
    rustup run "$nightly" cargo tree --color never --locked --offline --target "$target" -p filen-cli \
        --edges normal,build --prefix none --format '{p}' > "$work/packages"
    node "$repo/scripts/rust-cli-notices.mjs" "$workspace" "$work/metadata.json" "$work/packages" "$work/THIRD_PARTY_NOTICES.txt"
    notices="$generated/licenses/filen-cli-rs"
    install -d -m 0755 "$notices"
    install -m 0644 "$work/THIRD_PARTY_NOTICES.txt" "$notices/THIRD_PARTY_NOTICES.txt"
    # The standard library is statically linked outside the Cargo package graph.
    sysroot="$(rustup run "$nightly" rustc --print sysroot)"
    install -m 0644 "$sysroot/share/doc/rust/COPYRIGHT-library.html" "$notices/RUST-STDLIB.html"
    install -m 0644 "$workspace/LICENSE" "$notices/AGPL-3.0.txt"
    install -m 0644 "$inputs/README.md" "$notices/README.md"
    exit 0
fi

if [[ "${1:-}" != archive || $# != 1 ]]; then
    echo "Usage: bash scripts/rust-cli-distribution.sh {notices WORKSPACE TARGET|archive}" >&2
    exit 2
fi
case "$(uname -s):$(uname -m)" in
    Darwin:arm64) target=aarch64-apple-darwin ;;
    Linux:x86_64) target=x86_64-unknown-linux-gnu ;;
    *) echo "Unsupported native platform" >&2; exit 1 ;;
esac
version="$(cat "$inputs/VERSION")"
base="filen-rust-cli-$version-$target-source"
dir="$work/$base"
mkdir -p "$dir/filen-rs"
archive="$cache/$source_commit.tar.gz"
digest="$(shasum -a 256 < "$archive")"
if [[ "${digest%% *}" != "$source_sha" ]]; then
    echo "Upstream Filen source archive checksum mismatch" >&2
    exit 1
fi
tar -xzf "$archive" --strip-components=1 -C "$dir/filen-rs"
git -C "$dir/filen-rs" init --quiet
git -C "$dir/filen-rs" apply "$inputs/menubar.patch"
rm -rf -- "$dir/filen-rs/.git"
cp "$inputs/Cargo.lock" "$dir/filen-rs/Cargo.lock"
export RUSTUP_HOME="$cache/rustup" CARGO_HOME="$cache/cargo"
export PATH="$CARGO_HOME/bin:$PATH"
(cd "$dir/filen-rs" && rustup run "$nightly" cargo fetch --locked) >&2
python3 "$repo/scripts/rust-cli-source-cache.py" "$inputs/Cargo.lock" "$CARGO_HOME" "$dir/cargo-home"
cp "$inputs"/{VERSION,source.sh,menubar.patch,rebuild-source.sh,README.md} "$dir/"
echo "$target" > "$dir/TARGET"
cp -R "$generated/licenses/filen-cli-rs" "$dir/licenses"
mkdir -p "$generated/compliance"
COPYFILE_DISABLE=1 tar -czf "$work/archive.tar.gz" -C "$work" "$base"
mv -f "$work/archive.tar.gz" "$generated/compliance/$base.tar.gz"
echo "$generated/compliance/$base.tar.gz"
