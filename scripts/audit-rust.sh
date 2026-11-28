#!/usr/bin/env bash
set -euo pipefail
repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# Reuse the pinned auditor and also audit the independently built native addon.
# shellcheck source=scripts/audit-keyring.sh
source "${repo_root}/scripts/audit-keyring.sh"
audit_git_dependencies "${repo_root}/third-party/filen-cli-rs/Cargo.lock" --deny unsound --deny yanked
node "${repo_root}/scripts/audit-rust-backports.mjs" "$audit_bin"
