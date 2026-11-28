#!/usr/bin/env bash
# Build the native helper from the reviewed Filen release and locked security updates.
set -euo pipefail
umask 077

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
inputs="$repo_root/third-party/filen-cli-rs"
version="$(cat "$inputs/VERSION")"
source "$inputs/source.sh"
rustup_version=1.29.3
case "$(uname -s):$(uname -m)" in
    Darwin:arm64)
        target=aarch64-apple-darwin
        rustup_sha=63752a1919a3a4793173ec70f8f212621a7ce38ba6a246095984482f4de20f9f
        app_data="$HOME/Library/Application Support"
        ;;
    Linux:x86_64)
        target=x86_64-unknown-linux-gnu
        rustup_sha=b1c8cb14e30889e7e2999e6b69e62d9e9b9ffc0f4df8180564d306d9680e6c55
        case "${XDG_DATA_HOME:-}" in
            /*) app_data="$XDG_DATA_HOME" ;;
            *) app_data="$HOME/.local/share" ;;
        esac
        ;;
    *)
        echo "Unsupported Filen Menubar platform: $(uname -s) $(uname -m)" >&2
        exit 1
        ;;
esac
if [[ $# -gt 1 || ("${1:-/}" != /*) ]]; then
    echo "Usage: bash scripts/setup-rust-cli.sh [absolute-install-directory]" >&2
    exit 2
fi
install_dir="${1:-$app_data/filen-menubar/backends/$version}"
if [[ -d "$install_dir/filen-cli" ]]; then
    echo "Expected a file at $install_dir/filen-cli, found a directory" >&2
    exit 1
fi

cache="$repo_root/src-tauri/target/filen-rust-build"
mkdir -p "$cache"
work="$(mktemp -d "$cache/source.XXXXXXXX")"
staged=''
trap 'rm -rf "$work"; if [[ -n "$staged" ]]; then rm -f "$staged"; fi' EXIT

matches_digest() {
    local actual
    if command -v sha256sum >/dev/null; then
        actual="$(sha256sum < "$1")"
    else
        actual="$(shasum -a 256 < "$1")"
    fi
    [[ "${actual%% *}" == "$2" ]]
}

fetch_verified() {
    local url="$1" destination="$2" digest="$3"
    if [[ -f "$destination" ]] && matches_digest "$destination" "$digest"; then
        return
    fi
    curl --proto '=https' --proto-redir '=https' --fail --silent --show-error --location --retry 2 \
        --output "$work/download" "$url"
    if ! matches_digest "$work/download" "$digest"; then
        echo "SHA-256 mismatch for $url" >&2
        return 1
    fi
    mv "$work/download" "$destination"
}

archive="$cache/$source_commit.tar.gz"
fetch_verified "https://codeload.github.com/FilenCloudDienste/filen-rs/tar.gz/$source_commit" "$archive" "$source_sha"
tar -xzf "$archive" -C "$work"
source_dir="$work/filen-rs-$source_commit"
# This extracted tree lives inside the application checkout. Give git apply
# its own work tree so it applies every path at the upstream source root.
git -C "$source_dir" init --quiet
git -C "$source_dir" apply "$inputs/menubar.patch"
cp "$inputs/Cargo.lock" "$source_dir/Cargo.lock"
# Files in the archive keep their upstream timestamps. Rebuild workspace code
# from this verified copy even when the target cache previously built a different patch.
find "$source_dir" -type f -name '*.rs' -exec touch {} +

# Filen requires this specific nightly. Keep rustup, Cargo and their downloads
# inside the ignored build directory, including on machines without rustup.
export RUSTUP_HOME="$cache/rustup" CARGO_HOME="$cache/cargo"
rustup="$CARGO_HOME/bin/rustup"
if [[ ! -x "$rustup" ]] || ! matches_digest "$rustup" "$rustup_sha"; then
    init="$cache/rustup-init-$rustup_version-$target"
    fetch_verified "https://static.rust-lang.org/rustup/archive/$rustup_version/$target/rustup-init" "$init" "$rustup_sha"
    # rustup-init checks its executable name.
    cp "$init" "$work/rustup-init"
    chmod 700 "$work/rustup-init"
    RUSTUP_INIT_SKIP_PATH_CHECK=yes "$work/rustup-init" -y --no-modify-path --default-toolchain none --profile minimal
fi
"$rustup" toolchain install "$nightly" --profile minimal --no-self-update
export PATH="$CARGO_HOME/bin:$PATH"
export CARGO_TARGET_DIR="$cache/target"
# Match Filen's Linux release configuration without its optional Wild linker.
export RUSTFLAGS=-Zhigher-ranked-assumptions
export CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER=cc
(cd "$source_dir" && "$rustup" run "$nightly" cargo build --locked --release --target "$target" -p filen-cli)

if [[ "${FILEN_BUNDLE_RUST_CLI:-}" == 1 ]]; then
    bash "$repo_root/scripts/rust-cli-distribution.sh" notices "$source_dir" "$target"
fi

mkdir -p "$install_dir" "$work/config"
staged="$(mktemp "$install_dir/.filen-cli.XXXXXXXX")"
cp "$CARGO_TARGET_DIR/$target/release/filen-cli" "$staged"
chmod 700 "$staged"
reported="$("$staged" --skip-update --no-log-file --config-dir "$work/config" --version)"
if [[ "$reported" != "Filen CLI $version" ]]; then
    echo "Unexpected version from source-built Filen CLI" >&2
    exit 1
fi
mv -f "$staged" "$install_dir/filen-cli"
echo "Installed Filen CLI $version at $install_dir/filen-cli"
