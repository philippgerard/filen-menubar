import { test } from "node:test";
import assert from "node:assert/strict";
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { execFileSync } from "node:child_process";
import { fileURLToPath } from "node:url";

test("only a published stable Rust build is announced, once across retries", t => {
  const script = fileURLToPath(new URL("./announce-rust-release.sh", import.meta.url));
  const cwd = mkdtempSync(path.join(tmpdir(), "filen-announcement-"));
  t.after(() => rmSync(cwd, { recursive: true, force: true }));
  const file = name => path.join(cwd, name);
  const json = (name, value) => writeFileSync(file(name), JSON.stringify(value));
  const git = (...args) => execFileSync("git", args, { cwd, encoding: "utf8" }).trim();

  git("init", "--quiet");
  mkdirSync(file("src-tauri"));
  mkdirSync(file("third-party/filen-cli-rs"), { recursive: true });
  const config = JSON.parse(readFileSync(new URL("../src-tauri/tauri.conf.json", import.meta.url)));
  config.version = "1.2.3";
  json("src-tauri/tauri.conf.json", config);
  writeFileSync(file("third-party/filen-cli-rs/VERSION"), "test-rust");
  git("add", ".");
  git("-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid",
      "-c", "commit.gpgSign=false", "commit", "--quiet", "-m", "release");
  git("-c", "tag.gpgSign=false", "tag", "v1.2.3");

  writeFileSync(file("gh"), `#!/usr/bin/env bash
set -eu
case "$*" in
    "api repos/philippgerard/filen-menubar/releases/42") cat release.json ;;
    "api --paginate --slurp repos/philippgerard/filen-menubar/issues/15/comments?per_page=100") cat comments.json ;;
    "issue comment 15 --repo philippgerard/filen-menubar --body-file -") cat >> posted.md ;;
    *) exit 99 ;;
esac
`);
  chmodSync(file("gh"), 0o755);
  const env = { ...process.env, RELEASE_ID: "42", GITHUB_SHA: git("rev-parse", "HEAD"),
    PATH: cwd + path.delimiter + process.env.PATH };
  const names = ["Filen.Menubar_1.2.3_aarch64.dmg", "Filen.Menubar_1.2.3_amd64.deb",
    "Filen.Menubar-1.2.3-1.x86_64.rpm", "filen-rust-cli-test-rust-aarch64-apple-darwin-source.tar.gz",
    "filen-rust-cli-test-rust-x86_64-unknown-linux-gnu-source.tar.gz"];
  const release = { tag_name: "v1.2.3", published_at: "2026-01-01T00:00:00Z", draft: false,
    prerelease: false, assets: names.map(name => ({ name, state: "uploaded", size: 1 })) };
  function run(overrides = {}, options = {}) {
    json("release.json", { ...release, ...overrides });
    execFileSync("bash", [script], { cwd, env: { ...env, ...options } });
  }
  json("comments.json", [[]]);
  for (const bits of [{ draft: true }, { prerelease: true }, { published_at: null },
    { assets: release.assets.slice(0, 3) }, { assets: release.assets.slice(1) }]) {
    run(bits);
    assert.equal(existsSync(file("posted.md")), false);
  }
  run({}, { GITHUB_SHA: "other-commit" });
  assert.equal(existsSync(file("posted.md")), false);
  const marker = "<!-- filen-menubar-bundled-rust-cli-released -->";
  json("comments.json", [[{ user: { login: "user" }, body: marker }]]);
  run();
  const body = readFileSync(file("posted.md"), "utf8");
  assert.match(body, /releases\/tag\/v1\.2\.3/);
  assert.match(body, /\/blob\/v1\.2\.3\/README\.md#enable-rust-for-a-test-pair/);
  assert.ok(body.includes(marker));
  json("comments.json", [[], [{ user: { login: "github-actions[bot]" }, body }]]);
  run();
  assert.equal(readFileSync(file("posted.md"), "utf8"), body);
});
