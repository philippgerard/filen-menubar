#!/usr/bin/env bash
set -euo pipefail

repo=philippgerard/filen-menubar
issue="repos/$repo/issues/15/comments"
marker='<!-- filen-menubar-bundled-rust-cli-released -->'

# Fetch the current release so a rerun cannot announce a withdrawn release.
release="$(gh api "repos/$repo/releases/${RELEASE_ID:?}")"
if ! jq -e '.draft == false and .prerelease == false and .published_at != null' <<<"$release" >/dev/null; then
    exit 0
fi
tag="$(jq -r .tag_name <<<"$release")"
[[ "$tag" =~ ^v([0-9]+\.[0-9]+\.[0-9]+)$ ]] || exit 0
version="${BASH_REMATCH[1]}"

comments="$(gh api --paginate --slurp "$issue?per_page=100")"
announced="$(jq --arg marker "$marker" 'any(.[][]; .user.login == "github-actions[bot]" and (.body | contains($marker)))' <<<"$comments")"
if [[ "$announced" == true ]]; then
    exit 0
fi

# Only announce a tagged build from main that packages Rust on both platforms.
commit="$(git rev-parse --verify "refs/tags/$tag^{commit}")"
[[ "$commit" == "${GITHUB_SHA:?}" ]] && git merge-base --is-ancestor "$commit" HEAD || exit 0
config="$(git show "$commit:src-tauri/tauri.conf.json")"
if ! jq -e --arg v "$version" '
    .version == $v and
    .bundle.macOS.files["Helpers/filen-cli-rs"] == "generated/filen-cli-rs" and
    .bundle.linux.deb.files["/usr/lib/Filen Menubar/filen-cli/filen-cli-rs"] == "generated/filen-cli-rs" and
    .bundle.linux.rpm.files["/usr/lib/Filen Menubar/filen-cli/filen-cli-rs"] == "generated/filen-cli-rs"
' <<<"$config" >/dev/null; then
    exit 0
fi
rust="$(git show "$commit:third-party/filen-cli-rs/VERSION")"
if ! jq -e --arg v "$version" --arg rust "$rust" '
    [.assets[] | select(.state == "uploaded" and .size > 0) | .name] as $assets |
    (["Filen.Menubar_\($v)_aarch64.dmg", "Filen.Menubar_\($v)_amd64.deb",
      "Filen.Menubar-\($v)-1.x86_64.rpm",
      "filen-rust-cli-\($rust)-aarch64-apple-darwin-source.tar.gz",
      "filen-rust-cli-\($rust)-x86_64-unknown-linux-gnu-source.tar.gz"] - $assets) == []
' <<<"$release" >/dev/null; then
    exit 0
fi

url="https://github.com/$repo"
gh issue comment 15 --repo "$repo" --body-file - <<EOF_COMMENT
[$tag]($url/releases/tag/$tag) ships the Rust CLI as an opt-in sync backend on Apple silicon macOS and x86_64 Linux. Classic remains the default. Both helpers are included in the app.

Rust can watch your main folder, including the entire Filen drive if you sync its root. Switching an existing Classic pair requires a completed Rust baseline for that pair. The [main sync guide]($url/blob/$tag/README.md#use-rust-for-your-main-sync) explains the settings and migration requirement. You can also [set up a separate folder pair]($url/blob/$tag/README.md#set-up-a-separate-rust-pair).

$marker
EOF_COMMENT
