#!/usr/bin/env bash
# Exercise the copy in the installable package, with an isolated CLI profile.
set -euo pipefail

repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
root="${1:?pass the macOS app bundle or extracted Debian package root}"
scratch="$(mktemp -d "${TMPDIR:-/tmp}/filen-packaged-rust.XXXXXXXX")"
trap 'rm -rf "$scratch"' EXIT
case "$(uname -s)" in
    Darwin)
        cli="$root/Contents/Helpers/filen-cli-rs"
        licenses="$root/Contents/Resources/licenses/filen-cli-rs"
        [[ "$(file -b "$cli")" == *arm64* ]]
        codesign --verify --strict --verbose=2 "$cli"
        ;;
    Linux)
        cli="$root/usr/lib/Filen Menubar/filen-cli/filen-cli-rs"
        licenses="$root/usr/lib/Filen Menubar/licenses/filen-cli-rs"
        rpm="$(realpath "${2:?pass the RPM package}")"
        mkdir "$scratch/rpm"
        # Ubuntu 22.04's rpm2cpio requires an archive-size tag that Tauri omits.
        # Verify the payload digest, then let libarchive extract it.
        rpm --checksig --nosignature "$rpm"
        bsdtar -xf "$rpm" -C "$scratch/rpm"
        rpm_cli="$scratch/rpm/usr/lib/Filen Menubar/filen-cli/filen-cli-rs"
        rpm_mode="$(stat -c %a "$rpm_cli")"
        if [[ "$rpm_mode" != 755 ]]; then
            echo "Unexpected RPM Rust helper mode: $rpm_mode (expected 755)" >&2
            exit 1
        fi
        cmp "$cli" "$rpm_cli"
        diff -r "$licenses" "$scratch/rpm/usr/lib/Filen Menubar/licenses/filen-cli-rs"
        ;;
    *) echo 'Unsupported package platform' >&2; exit 1 ;;
esac
# Packages are installed by an administrator and executed by a desktop user.
python3 - "$cli" "$licenses" <<'PY'
from pathlib import Path
from stat import S_IMODE
import sys

binary = Path(sys.argv[1])
if not binary.is_file() or binary.is_symlink() or S_IMODE(binary.stat().st_mode) != 0o755:
    sys.exit(f"Unexpected executable or permissions: {binary}")
licenses = Path(sys.argv[2])
if not licenses.is_dir() or licenses.stat().st_mode & 0o005 != 0o005:
    sys.exit(f"License directory is inaccessible to desktop users: {licenses}")
for name in ("AGPL-3.0.txt", "THIRD_PARTY_NOTICES.txt", "RUST-STDLIB.html", "README.md"):
    notice = licenses / name
    if not notice.is_file() or not notice.stat().st_size or not notice.stat().st_mode & 0o004:
        sys.exit(f"Missing or unreadable license file: {notice}")
PY
version="$(cat "$repo/third-party/filen-cli-rs/VERSION")"
actual="$("$cli" --skip-update --no-log-file --config-dir "$scratch/profile" --version)"
[[ "$actual" == "Filen CLI $version" ]] || { echo "Unexpected bundled Rust helper version: $actual" >&2; exit 1; }
