#!/usr/bin/env bash
# Stage both pinned native backends before Tauri collects files for the package.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
bash scripts/build-filen-cli.sh

generated="$PWD/src-tauri/generated"
binary="$generated/filen-cli-rs"
stamp="$binary.stamp"
receipt="$binary.sha256"
licenses="$generated/licenses/filen-cli-rs"
inputs=(scripts/build-backends.sh scripts/setup-rust-cli.sh
    scripts/rust-cli-distribution.sh scripts/rust-cli-notices.mjs scripts/rust-cli-source-cache.py)
# Run this on both GNU and BSD userlands. Input names are relative to the repo.
if command -v sha256sum >/dev/null; then
    sha256=(sha256sum)
else
    sha256=(shasum -a 256)
fi
fingerprint() {
    {
        uname -sm
        "${sha256[@]}" "${inputs[@]}"
        while IFS= read -r input; do
            "${sha256[@]}" "$input"
        done < <(find third-party/filen-cli-rs -type f | LC_ALL=C sort)
    } | "${sha256[@]}" | awk '{print $1}'
}
expected="$(fingerprint)"
if [[ -x "$binary" && -s "$receipt" && -s "$stamp" && "$(<"$stamp")" == "$expected" &&
      -s "$licenses/AGPL-3.0.txt" && -s "$licenses/THIRD_PARTY_NOTICES.txt" &&
      -s "$licenses/RUST-STDLIB.html" && -s "$licenses/README.md" ]] &&
    [[ "$("${sha256[@]}" < "$binary" | awk '{print $1}')" == "$(<"$receipt")" ]]; then
    echo "Bundled Rust CLI is already prepared for $(uname -sm)"
    exit 0
fi

stage="$(mktemp -d "$generated/.filen-rust-stage.XXXXXXXX")"
trap 'rm -rf -- "$stage"' EXIT
FILEN_BUNDLE_RUST_CLI=1 bash scripts/setup-rust-cli.sh "$stage"
if [[ "$(fingerprint)" != "$expected" ]]; then
    echo "Rust CLI inputs changed during the build. Run the build again." >&2
    exit 1
fi
chmod 755 "$stage/filen-cli"
"${sha256[@]}" < "$stage/filen-cli" | awk '{print $1}' > "$stage/sha256"
printf '%s\n' "$expected" > "$stage/stamp"
mv -f "$stage/filen-cli" "$binary"
mv -f "$stage/sha256" "$receipt"
mv -f "$stage/stamp" "$stamp"
