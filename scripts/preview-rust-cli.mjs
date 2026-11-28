import fs from "node:fs"
import os from "node:os"
import path from "node:path"
import { spawn, spawnSync } from "node:child_process"
import { fileURLToPath } from "node:url"

const repo = fileURLToPath(new URL("../", import.meta.url))
const helper = path.join(repo, "src-tauri/target/rust-cli-preview/bin/filen-cli")
const pinnedVersion = () => fs.readFileSync(path.join(repo, "third-party/filen-cli-rs/VERSION"), "utf8").trim()

// Retain timestamps for the planner. Never reproduce links (including hard
// links) to live files in the directory passed to the CLI.
async function copySample(source, destination, signal) {
  signal.throwIfAborted()
  const entry = await fs.promises.lstat(source)
  if (entry.isDirectory()) {
    await fs.promises.mkdir(destination, { mode: 0o700 })
    for (const child of await fs.promises.readdir(source)) {
      await copySample(path.join(source, child), path.join(destination, child), signal)
    }
  } else if (entry.isFile()) {
    await fs.promises.copyFile(source, destination, fs.constants.COPYFILE_FICLONE | fs.constants.COPYFILE_EXCL)
    await fs.promises.chmod(destination, 0o600)
  } else {
    throw new Error(`Select a sample with regular files and directories only. Unsupported entry: ${source}`)
  }
  const current = await fs.promises.lstat(source)
  if (current.dev !== entry.dev || current.ino !== entry.ino || current.ctimeMs !== entry.ctimeMs) {
    throw new Error(`The source changed during the copy. Run the preview again: ${source}`)
  }
  await fs.promises.utimes(destination, entry.atime, entry.mtimeMs / 1000)
}

// Read the top-level Classic pair, even when a separate Rust test pair is present.
// Pass the rules to the CLI in their original order. It merges them with the
// copied .filenignore using the same parser and precedence as a real pair.
export async function previewMainConfig(settingsPath, options = {}) {
  const { localPath, remotePath, syncMode, ignore = [], excludeDotFiles = false } =
    JSON.parse(await fs.promises.readFile(settingsPath, "utf8"))
  if (typeof localPath !== "string" || typeof remotePath !== "string" ||
      !["twoWay", "localToCloud", "cloudToLocal", "localBackup", "cloudBackup"].includes(syncMode) ||
      !Array.isArray(ignore) || !ignore.every(rule => typeof rule === "string") ||
      typeof excludeDotFiles !== "boolean") {
    throw new Error("The main pair in the settings file contains invalid paths, sync mode or ignore settings.")
  }
  console.error(`Previewing the main pair in ${syncMode} mode with ${ignore.length} configured ignore rules.`)
  await runPreview(localPath, remotePath, { ...options, useClassicLogin: true }, { syncMode, ignore, excludeDotFiles })
}

export function preview(local, remote, options = {}) {
  return runPreview(local, remote, options)
}

// A fresh config and the fixed dry-run command are shared by every preview.
// The caller cannot forward arbitrary CLI options or promote a plan to a sync.
async function runPreview(local, remote, {
  binary = helper, version = pinnedVersion(), tempParent = os.tmpdir(), useClassicLogin = false,
}, mainPair) {
  if (!path.isAbsolute(local) || !fs.lstatSync(local).isDirectory()) {
    throw new Error("Select an existing local sample directory by its absolute path.")
  }
  if (!remote.startsWith("/") || (!remote.split("/").some(Boolean) && !(mainPair && remote === "/")) ||
      remote.split("/").some(part => part === "." || part === "..")) {
    throw new Error("Select an existing remote test directory below the drive root.")
  }
  const source = fs.realpathSync.native(local)
  const scratch = fs.realpathSync.native(tempParent)
  const relative = path.relative(source, scratch)
  if (relative === "" || (relative !== ".." && !relative.startsWith(".." + path.sep))) {
    throw new Error("The temporary workspace must be outside the source directory.")
  }
  if (!fs.existsSync(binary)) {
    throw new Error("Prepare the preview helper first. See the Rust CLI preview section in README.md.")
  }

  const cancellation = new AbortController()
  let child
  let killTimer
  const handlers = new Map()
  const workspace = fs.mkdtempSync(path.join(scratch, "filen-menubar-preview-"))
  try {
    for (const signal of ["SIGHUP", "SIGINT", "SIGTERM"]) {
      const cancel = () => {
        if (cancellation.signal.aborted) return
        cancellation.abort(new Error(`Preview cancelled (${signal}).`))
        if (child) {
          child.kill(signal)
          killTimer = setTimeout(() => child.kill("SIGKILL"), 3000)
        }
      }
      handlers.set(signal, cancel)
      process.on(signal, cancel)
    }
    const config = path.join(workspace, "config")
    fs.mkdirSync(config, { mode: 0o700 })
    const env = {
      ...process.env,
      HOME: workspace,
      TMPDIR: workspace,
      XDG_CONFIG_HOME: config,
      XDG_CACHE_HOME: path.join(workspace, "cache"),
      XDG_DATA_HOME: path.join(workspace, "data"),
      XDG_STATE_HOME: path.join(workspace, "state"),
    }
    for (const name of Object.keys(env)) {
      if (name.startsWith("FILEN_")) delete env[name]
    }
    env.FILEN_CLI_TESTING_DISABLE_AUTODETECTED_AUTH_CONFIG = "1"
    env.FILEN_CLI_TESTING_DISABLE_KEYRING = "1"
    const options = { cwd: config, env }
    const flags = ["--skip-update", "--no-log-file", "--config-dir", config]
    const probe = spawnSync(binary, [...flags, "--version"], { ...options, encoding: "utf8", timeout: 5000 })
    if (probe.status !== 0 || probe.stdout.trim() !== `Filen CLI ${version}`) {
      throw new Error("The preview helper does not match the pinned security build.")
    }

    const copy = path.join(workspace, "sample")
    await copySample(source, copy, cancellation.signal)
    cancellation.signal.throwIfAborted()
    const pairs = path.join(config, "syncPairs.json")
    fs.writeFileSync(pairs, JSON.stringify([{ local: copy, remote, ...(mainPair ?? { syncMode: "twoWay" }) }]), { mode: 0o600 })
    if (useClassicLogin) {
      // The native importer needs the classic data directory and the user's
      // keychain. The explicit --config-dir still owns the pair and sync DB.
      env.HOME = os.homedir()
      if (process.platform === "linux") {
        if (path.isAbsolute(process.env.XDG_CONFIG_HOME || "")) env.XDG_CONFIG_HOME = process.env.XDG_CONFIG_HOME
        else delete env.XDG_CONFIG_HOME
      }
      delete env.FILEN_CLI_TESTING_DISABLE_AUTODETECTED_AUTH_CONFIG
      delete env.FILEN_CLI_TESTING_DISABLE_KEYRING
      flags.push("--use-classic-login", "--no-input")
      console.error("Previewing a temporary copy with the saved classic Filen login.")
    } else {
      console.error("Previewing a temporary copy. Sign in to the test account when prompted.")
    }
    child = spawn(binary, [...flags, "--json", "sync", "--dry-run", pairs],
      { ...options, stdio: [useClassicLogin ? "ignore" : "inherit", "inherit", "inherit"] })
    const result = await new Promise((resolve, reject) => {
      child.once("error", reject)
      child.once("close", (status, signal) => resolve({ status, signal }))
    })
    cancellation.signal.throwIfAborted()
    if (result.status !== 0) throw new Error(`The preview did not finish (${result.signal || result.status}).`)
  } finally {
    clearTimeout(killTimer)
    fs.rmSync(workspace, { recursive: true, force: true })
    for (const [signal, handler] of handlers) process.off(signal, handler)
  }
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const args = process.argv.slice(2)
  const useClassicLogin = args[0] === "--use-classic-login"
  if (useClassicLogin) args.shift()
  if (args.length === 1 && args[0] === "--help") {
    console.log("Usage: npm run preview:rust-cli -- [--use-classic-login] /absolute/local/sample /existing/remote/test-copy")
    console.log("       npm run preview:rust-cli -- --main-config /path/to/filen-menubar/config.json")
  } else {
    try {
      if (args.length === 2 && args[0] === "--main-config" && !useClassicLogin) {
        await previewMainConfig(args[1])
      } else if (args.length === 2) {
        await preview(args[0], args[1], { useClassicLogin })
      } else {
        throw new Error("Expected a local and a remote directory, or --main-config with a settings file. See --help.")
      }
    } catch (error) {
      console.error(error.message)
      process.exitCode = 1
    }
  }
}
