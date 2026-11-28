#!/usr/bin/env bash
# Publish a rebuildable source archive alongside each native CI artifact.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
cache="$PWD/src-tauri/target/filen-rust-build"
scratch="$(mktemp -d "${RUNNER_TEMP:?CI runner directory required}/rust-source.XXXXXXXX")"
trap 'rm -rf -- "$scratch"' EXIT

# The staged executable is complete. Release the space used by its first
# build before vendoring, then free registry downloads before rebuilding.
rm -rf -- "$cache/target"
archive="$(bash scripts/rust-cli-distribution.sh archive)"
mv "$archive" "$RUNNER_TEMP/"
rm -rf -- "$cache/cargo/registry" "$cache/cargo/git"
mkdir "$scratch/source" "$scratch/cargo"
tar -xzf "$RUNNER_TEMP/${archive##*/}" --strip-components=1 -C "$scratch/source"
export RUSTUP_HOME="$cache/rustup" CARGO_HOME="$scratch/cargo"
export PATH="$cache/cargo/bin:$PATH"
(cd "$scratch/source" && bash rebuild-source.sh --test-migration)
# The native test binary and the optimized distribution build have separate Cargo profiles.
rm -rf -- "$scratch/source/filen-rs/target/debug"
(cd "$scratch/source" && bash rebuild-source.sh)
rm -rf -- "$cache"
