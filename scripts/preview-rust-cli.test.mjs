import assert from "node:assert/strict"
import { spawn, spawnSync } from "node:child_process"
import { once } from "node:events"
import fs from "node:fs"
import os from "node:os"
import path from "node:path"
import test from "node:test"
import { fileURLToPath } from "node:url"
import { preview, previewMainConfig } from "./preview-rust-cli.mjs"

function fixture(t) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "filen-preview-test-"))
  t.after(() => fs.rmSync(root, { recursive: true, force: true }))
  const binary = path.join(root, "fixture-cli")
  const source = path.join(root, "local sample")
  const tempParent = path.join(root, "temp")
  fs.mkdirSync(source)
  fs.mkdirSync(tempParent)
  fs.writeFileSync(path.join(source, "sample.txt"), "original")
  fs.writeFileSync(path.join(source, ".filenignore"), "keep")
  return { root, binary, source, tempParent, version: "fixture" }
}

function helper(f, body) {
  fs.writeFileSync(f.binary, `#!${process.execPath}
const fs = require("node:fs");
const assert = require("node:assert/strict");
const path = require("node:path");
const args = process.argv.slice(2);
assert.deepEqual(args.slice(0, 4), ["--skip-update", "--no-log-file", "--config-dir", process.cwd()]);
if (args.includes("--version")) {
  assert.equal(args.length, 5);
  assert.equal(process.env.HOME, path.dirname(process.cwd()));
  console.log("Filen CLI fixture");
  process.exit(0);
}
${body}
`, { mode: 0o700 })
}

test("only a copy is passed to the one-pass planner", async t => {
  const f = fixture(t)
  helper(f, `
assert.deepEqual(args.slice(4), ["--json", "sync", "--dry-run", path.join(process.cwd(), "syncPairs.json")]);
assert.deepEqual(Object.keys(process.env).filter(k => k.startsWith("FILEN_")).sort(),
  ["FILEN_CLI_TESTING_DISABLE_AUTODETECTED_AUTH_CONFIG", "FILEN_CLI_TESTING_DISABLE_KEYRING"]);
const workspace = path.dirname(process.cwd());
assert.equal(process.env.HOME, workspace);
assert.equal(process.env.TMPDIR, workspace);
assert.equal(process.env.XDG_CONFIG_HOME, process.cwd());
for (const name of ["XDG_CACHE_HOME", "XDG_DATA_HOME", "XDG_STATE_HOME"]) {
  assert.equal(path.dirname(process.env[name]), workspace);
}
const [pair] = JSON.parse(fs.readFileSync(args.at(-1), "utf8"));
assert.equal(pair.remote, "/remote copy");
assert.equal(pair.local, path.join(path.dirname(process.cwd()), "sample"));
assert.equal(fs.readFileSync(path.join(pair.local, "sample.txt"), "utf8"), "original");
fs.writeFileSync(path.join(pair.local, "sample.txt"), "copy only");
fs.writeFileSync(path.join(pair.local, ".filenignore"), "scratch rules");
fs.writeFileSync(path.join(process.cwd(), "sync-engine.db"), "scratch baseline");
`)
  await preview(f.source, "/remote copy", f)
  assert.equal(fs.readFileSync(path.join(f.source, "sample.txt"), "utf8"), "original")
  assert.equal(fs.readFileSync(path.join(f.source, ".filenignore"), "utf8"), "keep")
  assert.deepEqual(fs.readdirSync(f.tempParent), [])
})

test("classic login is explicit, noninteractive and uses the scratch pair", t => {
  const f = fixture(t)
  const home = path.join(f.root, "fixture home")
  const configHome = path.join(f.root, "fixture config")
  fs.mkdirSync(home)
  fs.mkdirSync(configHome)
  helper(f, `
assert.deepEqual(args.slice(4), ["--use-classic-login", "--no-input", "--json", "sync", "--dry-run", path.join(process.cwd(), "syncPairs.json")]);
const workspace = path.dirname(process.cwd());
assert.equal(process.env.HOME, ${JSON.stringify(home)});
assert.equal(process.env.XDG_CONFIG_HOME, process.platform === "linux" ? ${JSON.stringify(configHome)} : process.cwd());
assert.deepEqual(Object.keys(process.env).filter(k => k.startsWith("FILEN_")), []);
assert.equal(process.env.TMPDIR, workspace);
for (const name of ["XDG_CACHE_HOME", "XDG_DATA_HOME", "XDG_STATE_HOME"]) {
  assert.equal(path.dirname(process.env[name]), workspace);
}
const [pair] = JSON.parse(fs.readFileSync(args.at(-1), "utf8"));
assert.deepEqual(pair, {local: path.join(workspace, "sample"), remote: "/test", syncMode: "twoWay"});
fs.writeFileSync(path.join(pair.local, "sample.txt"), "fixture update");
`)
  const script = `
import { preview } from ${JSON.stringify(new URL("./preview-rust-cli.mjs", import.meta.url).href)};
const f = JSON.parse(process.argv[1]);
await preview(f.source, "/test", {...f, useClassicLogin: true});
`
  const run = spawnSync(process.execPath, ["--input-type=module", "-e", script, JSON.stringify(f)], {
    encoding: "utf8", timeout: 15000,
    env: { HOME: home, XDG_CONFIG_HOME: configHome, FILEN_EMAIL: "fixture@example.invalid", FILEN_CLI_PASSWORD: "synthetic" },
  })
  assert.ifError(run.error)
  assert.equal(run.status, 0, run.stderr)
  assert.equal(fs.readFileSync(path.join(f.source, "sample.txt"), "utf8"), "original")
  for (const dir of [home, configHome, f.tempParent]) assert.deepEqual(fs.readdirSync(dir), [])
})

test("preview refuses a wrong version, linked content and unsafe roots", async t => {
  const f = fixture(t)
  helper(f, "process.exit(99)")
  await assert.rejects(() => preview(f.source, "/test", { ...f, version: "other" }), /pinned/)
  fs.symlinkSync(f.root, path.join(f.source, "link"))
  await assert.rejects(() => preview(f.source, "/test", f), /regular files/)
  for (const remote of ["/", "/test/../original", "--approve-mass-deletions"]) {
    await assert.rejects(() => preview(f.source, remote, f), /remote test directory/)
  }
  await assert.rejects(() => preview(f.root, "/test", f), /outside the source/)
  assert.deepEqual(fs.readdirSync(f.tempParent), [])
})

test("main preview accepts the drive root only from settings and uses all pair rules", async t => {
  const f = fixture(t)
  const settings = path.join(f.root, "settings.json")
  const ignore = ["*.tmp", "build/", "nested/*.log", "!nested/keep.log", "/secrets", "*.bundle"]
  fs.writeFileSync(settings, JSON.stringify({
    localPath: f.source, remotePath: "/", syncMode: "localToCloud", ignore, excludeDotFiles: true,
    rustPair: { localPath: path.join(f.root, "different"), remotePath: "/other" },
  }))
  helper(f, `
assert.deepEqual(args.slice(4), ["--use-classic-login", "--no-input", "--json", "sync", "--dry-run", path.join(process.cwd(), "syncPairs.json")]);
const [pair] = JSON.parse(fs.readFileSync(args.at(-1), "utf8"));
assert.deepEqual(pair, {local: path.join(path.dirname(process.cwd()), "sample"), remote: "/", syncMode: "localToCloud", ignore: ${JSON.stringify(ignore)}, excludeDotFiles: true});
assert.equal(fs.readFileSync(path.join(pair.local, ".filenignore"), "utf8"), "keep");
fs.writeFileSync(path.join(pair.local, ".filenignore"), "merged by CLI");
`)
  await previewMainConfig(settings, f)
  assert.equal(fs.readFileSync(path.join(f.source, ".filenignore"), "utf8"), "keep")
  assert.deepEqual(fs.readdirSync(f.tempParent), [])
})

test("main preview rejects malformed rules, traversal and linked content", async t => {
  const f = fixture(t)
  helper(f, "process.exit(99)")
  const settings = path.join(f.root, "settings.json")
  const pair = { localPath: f.source, remotePath: "/", syncMode: "twoWay" }
  for (const [change, error] of [
    [{ ignore: "*.tmp" }, /invalid/], [{ ignore: [null] }, /invalid/],
    [{ excludeDotFiles: "false" }, /invalid/], [{ syncMode: "unknown" }, /invalid/],
    [{ remotePath: "//" }, /remote test directory/], [{ remotePath: "/a/.." }, /remote test directory/],
  ]) {
    fs.writeFileSync(settings, JSON.stringify({ ...pair, ...change }))
    await assert.rejects(() => previewMainConfig(settings, f), error)
  }
  fs.writeFileSync(settings, JSON.stringify(pair))
  fs.symlinkSync(f.root, path.join(f.source, "external"))
  await assert.rejects(() => previewMainConfig(settings, f), /regular files/)
  assert.deepEqual(fs.readdirSync(f.tempParent), [])
})

test("a failed plan cleans up and never retries as a sync", async t => {
  const f = fixture(t)
  helper(f, "process.exit(7)")
  await assert.rejects(() => preview(f.source, "/test", f), /did not finish \(7\)/)
  assert.deepEqual(fs.readdirSync(f.tempParent), [])
})

const builtHelper = new URL("../src-tauri/generated/filen-cli-rs", import.meta.url)
const preparedHelperOnly = {
  skip: fs.existsSync(builtHelper) ? false : "bundled helper has not been built in this checkout",
}
test("the prepared helper accepts the dry-run command and stops at sign-in", preparedHelperOnly, t => {
  const f = fixture(t)
  const home = path.join(f.root, "empty home")
  fs.mkdirSync(home)
  const script = fileURLToPath(new URL("./preview-rust-cli.mjs", import.meta.url))
  const result = spawnSync(process.execPath, [script, f.source, "/synthetic-sample"], {
    cwd: home, detached: true, encoding: "utf8", timeout: 15000, input: "",
    env: { HOME: home, XDG_CONFIG_HOME: home, XDG_DATA_HOME: home, TMPDIR: f.tempParent },
  })
  assert.ifError(result.error)
  assert.equal(result.status, 1)
  assert.match(result.stdout + result.stderr, /Not logged in:/)
  assert.equal(fs.readFileSync(path.join(f.source, "sample.txt"), "utf8"), "original")
  assert.deepEqual(fs.readdirSync(f.tempParent), [])
})

test("the prepared helper requires a stored classic login and rejects write-capable commands", preparedHelperOnly, t => {
  const f = fixture(t)
  const home = path.join(f.root, "empty home")
  fs.mkdirSync(home)
  const settings = {
    cwd: home, detached: true, encoding: "utf8", timeout: 15000, input: "",
    env: { HOME: home, XDG_CONFIG_HOME: home, XDG_DATA_HOME: home, TMPDIR: f.tempParent },
  }
  const script = fileURLToPath(new URL("./preview-rust-cli.mjs", import.meta.url))
  const previewResult = spawnSync(process.execPath, [script, "--use-classic-login", f.source, "/synthetic-sample"], settings)
  assert.ifError(previewResult.error)
  assert.equal(previewResult.status, 1)
  assert.match(previewResult.stderr, /No saved classic Filen login/)
  assert.deepEqual(fs.readdirSync(f.tempParent), [])

  const result = spawnSync(fileURLToPath(builtHelper), [
    "--skip-update", "--no-log-file", "--config-dir", path.join(f.root, "config"),
    "--use-classic-login", "--no-input", "sync", "--once", path.join(f.root, "missing.json"),
  ], settings)
  assert.ifError(result.error)
  assert.ok(result.status > 0)
  assert.match(result.stderr, /--use-classic-login requires/)
})

test("a guarded main-pair watch and preview both refuse an uninitialized profile", preparedHelperOnly, t => {
  const f = fixture(t)
  const config = path.join(f.root, "profile")
  fs.mkdirSync(config)
  const pairs = path.join(config, "syncPairs.json")
  fs.writeFileSync(pairs, JSON.stringify([{ local: f.source, remote: "/", syncMode: "twoWay", ignore: ["*.tmp"] }]))
  for (const mode of [[], ["--dry-run"]]) {
    const result = spawnSync(fileURLToPath(builtHelper), [
      "--skip-update", "--no-log-file", "--config-dir", config, "--no-input", "--json",
      "sync", "--require-existing-pair", ...mode, pairs,
    ], {
      cwd: config, encoding: "utf8", timeout: 15000, input: "",
      env: {
        HOME: f.root, XDG_CONFIG_HOME: config, XDG_DATA_HOME: config, TMPDIR: f.tempParent,
        FILEN_CLI_TESTING_DISABLE_KEYRING: "1", FILEN_CLI_TESTING_DISABLE_AUTODETECTED_AUTH_CONFIG: "1",
      },
    })
    assert.ifError(result.error)
    assert.notEqual(result.status, 0)
    assert.match(result.stderr, /previously completed sync database is required/)
    assert.equal(fs.existsSync(path.join(config, "sync-engine.db")), false)
    assert.equal(fs.readFileSync(path.join(f.source, ".filenignore"), "utf8"), "keep")
    assert.equal(fs.readFileSync(path.join(f.source, "sample.txt"), "utf8"), "original")
  }
})

test("Classic migration refuses unsafe options, different rules and an existing database", preparedHelperOnly, t => {
  const f = fixture(t)
  const profile = path.join(f.root, "rust-cli-main")
  const home = path.join(f.root, "empty-home")
  fs.mkdirSync(profile)
  fs.mkdirSync(home)
  const pairs = path.join(profile, "syncPairs.json")
  const writePair = ignore => fs.writeFileSync(pairs, JSON.stringify([
    { local: f.source, remote: "/", syncMode: "twoWay", ignore },
  ]))
  const run = args => {
    const result = spawnSync(fileURLToPath(builtHelper), [
      "--skip-update", "--no-log-file", "--config-dir", profile, "--json", ...args,
    ], {
      cwd: profile, detached: true, encoding: "utf8", timeout: 15000, input: "",
      env: {
        HOME: home, XDG_CONFIG_HOME: home, XDG_DATA_HOME: home, TMPDIR: f.tempParent,
        FILEN_CLI_TESTING_DISABLE_KEYRING: "1", FILEN_CLI_TESTING_DISABLE_AUTODETECTED_AUTH_CONFIG: "1",
      },
    })
    assert.ifError(result.error)
    assert.ok(result.status > 0)
    assert.doesNotMatch(result.stdout, /classicMigrationPrepared/)
    return result.stdout + result.stderr
  }
  const migrate = ["sync", "--require-existing-pair", "--migrate-classic-pair", pairs]
  writePair(["*.tmp"])
  assert.match(run(migrate), /requires --no-input/)
  assert.match(run(["--no-input", ...migrate, "--approve-mass-deletions"]), /cannot be used with/)
  assert.match(run(["--no-input", ...migrate]), /"reason":"rules"/)
  const db = path.join(profile, "sync-engine.db")
  assert.equal(fs.existsSync(db), false)
  writePair(["keep"])
  fs.writeFileSync(db, "existing sync history")
  assert.match(run(["--no-input", ...migrate]), /"reason":"existingBaseline"/)
  assert.equal(fs.readFileSync(db, "utf8"), "existing sync history")
  assert.deepEqual(fs.readdirSync(f.source).sort(), [".filenignore", "sample.txt"])
  assert.equal(fs.readFileSync(path.join(f.source, ".filenignore"), "utf8"), "keep")
  assert.equal(fs.readFileSync(path.join(f.source, "sample.txt"), "utf8"), "original")
})

for (const signal of ["SIGINT", "SIGTERM", "SIGHUP"]) {
  test(`cancelling with ${signal} reaps the helper and removes its copy`, { timeout: 15000 }, async t => {
    const f = fixture(t)
    helper(f, `
process.on("${signal}", () => {
  fs.writeFileSync(path.join(process.cwd(), "stopped"), "done");
  process.exit(0);
});
console.log("ready");
setInterval(() => {}, 1000);
`)
    const script = `
import { preview } from ${JSON.stringify(new URL("./preview-rust-cli.mjs", import.meta.url).href)};
const f = JSON.parse(process.argv[1]);
try { await preview(f.source, "/test", f); } catch (e) { console.error(e.message); process.exitCode = 1; }
`
    const proc = spawn(process.execPath, ["--input-type=module", "-e", script, JSON.stringify(f)],
      { stdio: ["ignore", "pipe", "pipe"] })
    t.after(() => proc.kill())
    let errors = ""
    proc.stderr.on("data", chunk => { errors += chunk })
    const closed = once(proc, "close")
    proc.stdout.setEncoding("utf8")
    for await (const output of proc.stdout) {
      assert.match(output, /ready/)
      proc.kill(signal)
    }
    assert.deepEqual(await closed, [1, null])
    assert.match(errors, new RegExp(`cancelled \\(${signal}\\)`))
    assert.equal(fs.readFileSync(path.join(f.source, "sample.txt"), "utf8"), "original")
    assert.deepEqual(fs.readdirSync(f.tempParent), [])
  })
}
