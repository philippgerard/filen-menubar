#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
audit_bin="$(node "${repo_root}/scripts/install-cargo-audit.mjs")"
# RustSec matches advisory sources as well as names and versions. For locks
# containing Git dependencies, check both their actual sources and their
# crates.io equivalents. Only the original sources have meaningful yank status.
audit_git_dependencies() {
    local lock="$1"
    shift
    GIT_CONFIG_GLOBAL=/dev/null "$audit_bin" audit --file "$lock" "$@"
    # Build a supplemental inventory containing just the Git packages.
    # Rewriting the full graph would collide when both a fork and a
    # registry release of the same name/version occur in the real lock.
    awk '
        BEGIN { print "version = 4" }
        /^\[\[package\]\]$/ { name = ""; version = "" }
        /^name = "/ { name = $0 }
        /^version = "/ { version = $0 }
        /^source = "git\+/ && !seen[name, version]++ {
            print "\n[[package]]"
            print name
            print version
            print "source = \"registry+https://github.com/rust-lang/crates.io-index\""
        }
    ' "$lock" | \
        GIT_CONFIG_GLOBAL=/dev/null "$audit_bin" audit --no-fetch --no-yanked --file - "$@"
}

audit_git_dependencies "${repo_root}/third-party/cargo-audit/Cargo.lock" --deny warnings
# Memory-unsoundness advisories must fail the build even when RustSec marks
# them informational. Keep upstream maintenance notices visible separately.
GIT_CONFIG_GLOBAL=/dev/null "$audit_bin" audit \
    --file "${repo_root}/third-party/filen-cli/node-keyring-Cargo.lock" \
    --deny unsound
