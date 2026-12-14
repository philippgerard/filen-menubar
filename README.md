<img src="src/assets/filen-menubar.png" width="80" height="80" alt="" />

# Filen Menubar

Sync a folder with [Filen](https://filen.io) from the macOS menu bar or Linux system tray. See what’s pending, pause syncing, or open Recent Activity to see which files changed.

**Choose your sync backend.** Filen Menubar bundles Classic (the default) and the Rust CLI on Apple silicon macOS and x86_64 Linux. Rust can sync your main folder with your entire Filen drive, respecting your sync mode and ignore rules. [Compare CPU and memory usage](#classic-vs-rust-benchmark), [use Rust for your main sync](#use-rust-for-your-main-sync), or [set up a separate folder pair](#set-up-a-separate-rust-pair).

## Screenshots

These macOS previews use synthetic sync activity and filenames.

| Tray menu | Recent Activity |
| --- | --- |
| <img src="docs/screenshots/tray.png" width="310" alt="Filen Menubar tray menu showing sync status and controls" /> | <img src="docs/screenshots/recent-activity.png" width="500" alt="Recent Activity showing example file operations" /> |

## Features

- **Tray-first interface** - Check sync status and pause or resume transfers from the tray
- **In-app login** - Sign in, complete two-factor authentication, and persist the Filen CLI session without opening a terminal
- **CLI-owned credentials** - Credentials are sent to the bundled CLI through a pseudo-terminal, never through process arguments, environment variables, or application logs
- **Real-time sync status** - Shows current sync state with live pending-operation counts
- **Live menu updates** - Menu items update in-place without closing the menu
- **Recent activity** - Review the latest uploads, downloads, removals, and other file operations
- **Native platform styling** - A macOS-style login window on macOS and a KDE/Plasma-style window on Linux
- **Cross-platform tray support** - Tauri's native tray on macOS and StatusNotifierItem (SNI) via `ksni` on Linux
- **Auto-sync** - Optionally start syncing on launch
- **Bundled sync engine** - Ships a pinned classic CLI patched with the newer Filen sync engine's memory fixes
- **Bundled Rust sync engine (opt-in)** - [Enable the Rust backend](#optional-rust-cli-beta) for your main sync or a separate folder pair
- **Logout confirmation** - Prevents accidental logout with a confirmation dialog
- **Update check** - Manually check GitHub for a newer release from the tray menu

## Classic vs. Rust benchmark

Classic runs its JavaScript sync engine in a private Node.js runtime. Selecting Rust starts a standalone native helper. The Classic runtime and its JavaScript dependencies stay on disk. On an Apple M4 Pro running macOS 27.2.1, the Rust helper used **36 MiB less memory while idle** and completed the measured two-way sync in **2.57 seconds**.

| Sync helper metric | Classic | Rust |
| --- | ---: | ---: |
| Time from launch to completed sync, mean | 10.02 s | 2.57 s |
| CPU time per sync, mean | 0.85 s | 0.49 s |
| Peak memory during sync | 66.2 MiB | 18.1 MiB |
| Memory while idle, mean | 46.8 MiB | 10.8 MiB |
| CPU while idle, percentage of one core | 0.36% | 0.01% |

Filen Menubar v0.1.38 was tested with Classic `v0.0.39-menubar.2` and Rust `0.3.1-menubar.4`. Each run uploaded 17 synthetic files and downloaded 17 others (4.25 MiB each way) using a fresh folder pair. Each engine ran twice, reversing the order for the second runs. SHA-256 checksums verified both copies of every file.

Memory figures use the macOS physical footprint of the sync helper alone. The idle figures cover one 315-second watch per engine after sync. Transfer times include helper startup and network latency, so results can vary with file sizes, folder counts, and connection speed.

## Requirements

### Bundled Filen CLI

The default backend requires no separate Filen CLI or Node.js installation. The
app bundles `v0.0.39-menubar.2`: a focused build of classic CLI v0.0.39 with
`@filen/sync` v0.3.7 and `@filen/sdk` v0.4.2. It runs on an app-owned copy of
the official Node.js v24.22.3 runtime. Neither the helper nor this Node.js
runtime is resolved from `PATH`: the runtime stays private to the application
bundle on macOS and under `/usr/lib/Filen Menubar/filen-cli/` in Linux packages.

The newer sync engine bounds large tree-building work, avoids deep-cloning
complete trees, and uses a more compact persisted state. The fork also stops
retaining an unused in-memory CLI log during continuous sync and omits ignored-
tree inventories that the menubar does not consume when no explicit CLI log
file is requested. A transient realtime-socket error now follows the SDK's
reconnect path instead of terminating the sync process. Unused drive, S3, and
WebDAV commands and their dependencies are excluded from the bundled build.
Its self-updater is disabled; app releases update the host, helper, and runtime
together.

The pinned inputs, patches, resolved dependency graph, license information, and
release-compliance tooling live under `third-party/filen-cli/`. Release assets
also include corresponding source, a software bill of materials (SBOM), and
third-party notices.

Existing classic-CLI sessions are reused, so upgrades do not require signing in
again. Do not run an older continuous-sync CLI against the same sync pair while
Filen Menubar is running. Its compact sync cache is isolated under `state/v3`,
leaving an older classic CLI's `state/v2` cache untouched for rollback. The
first patched run therefore performs a full tree scan.

### Rust CLI preview on a copy

For a first rehearsal with real file contents, leave Filen Menubar on classic.
The preview runs separately from the tray app. It copies the selected local
sample into a private temporary directory and asks the Rust CLI for a single
two-way plan using `--dry-run`. It uses a fresh sync database and
never passes the original local folder to the sync engine. Even in dry-run
mode Filen registers a pair and can update `.filenignore`. Both writes go
to the temporary workspace.

1. Use synthetic files or an independently backed-up sample. Prepare an
   **existing disposable remote folder** below the drive root. A separate test
   account limits the files the CLI can access. When using your regular account,
   the selected folder limits the sync plan and the login retains its usual
   account permissions.
2. From the source checkout, prepare the same helpers used in the application packages.

   ```sh
   npm run build:backends
   ```

3. When you are ready to test, run the following in a terminal, substituting
   the two sample paths. This is the first step that reads the sample and
   connects to Filen.

   ```sh
   npm run preview:rust-cli -- "/absolute/path/to/local sample" "/remote-test-copy"
   ```

   If Filen Menubar already has a saved classic login, you can explicitly use it
   for this single preview. The helper reads the saved session through the
   system keyring. macOS may ask you to allow access. If the session is
   unavailable, the command stops.

   ```sh
   npm run preview:rust-cli -- --use-classic-login "/absolute/path/to/local sample" "/remote-test-copy"
   ```

The terminal prints the JSON plan. Review the proposed uploads, downloads,
moves, deletions and conflicts. A fresh baseline models a first sync, so
the plan cannot predict how a migrated classic baseline would reconcile the
same files. The preview has no apply option and removes its temporary workspace
when it finishes, fails, or is cancelled with Ctrl-C. Choose a sample containing
only regular files and directories. Allow disk space for a full copy on
filesystems without copy-on-write cloning.

To preview an existing Classic pair, pass its Menubar settings file. On macOS, use the following command.

```sh
npm run preview:rust-cli -- --main-config "$HOME/Library/Application Support/filen-menubar/config.json"
```

This previews the configured local and remote paths, including the Filen drive
root, with the saved Classic login, sync mode, ignore rules and dotfile setting.
It uses a temporary local copy and a fresh sync database. A file present on
only one side can appear as a new transfer even if it was previously deleted
on the other side. `adopt_baseline` records agreement and transfers no bytes.
The JSON plan can contain private filenames. For a large pair, place the
temporary copy on a filesystem with sufficient free space.

### Optional Rust CLI beta

Packages built from this revision include both Filen CLIs on Apple silicon
macOS and x86_64 Linux. Classic is the default for new installations and
upgrades. The Rust helper comes with Menubar. You can choose either backend without
installing a compiler or downloading a separate CLI.

Install a Filen Menubar package that includes the Rust backend. Look for
the Rust CLI source archive alongside the installers on the
[release page](https://github.com/philippgerard/filen-menubar/releases).
To try it before release, use the unsigned build from a successful PR
workflow or [build this revision from source](#building-from-source).

#### Use Rust for your main sync

Menubar watches one local folder and one remote folder, including their subfolders.
With the Filen drive root (`/`) as your configured `remotePath`, Rust covers the
whole drive according to your sync mode and ignore rules.

**Switching an existing Classic pair for the first time.** Menubar can build Rust’s
sync history automatically when both sides agree. This works for the main folder,
including the whole drive. A file present on only one side might be new or might
have been deleted on the other side. Preparation stops in either case.

1. Let Classic finish syncing. Use the same migration-capable Menubar build
   throughout the switch. Quit other Filen clients that write to the pair and
   pause edits on other devices until the handoff is complete. Keep a recovery
   copy of important files.
2. Open **Settings...**. Keep your existing `localPath`, `remotePath`, `syncMode`,
   `ignore` and `excludeDotFiles`. Omit `rustPair`. Merge these fields into your
   settings, then quit and relaunch Menubar.

   ```json
   {
     "backend": "rust",
     "rustUseMainPair": true,
     "rustMigrateClassicPair": true
   }
   ```

3. The tray shows **Checking Classic migration**. If `autoStart` is false,
   choose **Start migration preparation**. Menubar reuses your Classic login,
   verifies the account and pair, and compares the files covered by your rules.
   For older uploads without a stored content hash, the helper streams the
   remote file and compares its contents. On a large drive this can take time
   and use substantial download bandwidth.
   Preparation leaves both folders intact. It can write the Rust session to
   your OS keyring and a new sync database in the private `rust-cli-main` profile.
4. **Migration prepared · Sync paused** means the baseline is ready. Set
   `rustMigrateClassicPair` to `false` in **Settings...** and relaunch to enable
   ordinary sync. At the first start Menubar checks that the local folder and
   the prepared ignore rules still match. If `autoStart` is false, choose
   **Resume Syncing** when ready. From this point, Rust can transfer and delete
   files according to your sync mode.

**Migration needs attention** means Menubar held the handoff. Keep sync paused
and review the reason in the tray. For example, the effective rules in the local
root’s `.filenignore` must match the configured rules in order, with `.*` and
`!/.filenignore` first when `excludeDotFiles` is enabled. Resolve differences
deliberately and retry preparation. Preserve existing Rust databases and recovery
files when investigating a hold.

**Already running your main pair on Rust?** Keep `"backend": "rust"` and
`"rustUseMainPair": true` with the migration flag omitted or false. The guarded
watcher checks the completed baseline for the canonical local path, account,
remote folder and sync mode. The profile is `rust-cli-main` beside your Menubar
settings. To inspect changes before starting the watcher, quit Menubar and use
the bundled helper. On macOS with the app in Applications, run

```sh
profile="$HOME/Library/Application Support/filen-menubar/rust-cli-main"
"/Applications/Filen Menubar.app/Contents/Helpers/filen-cli-rs" \
  --skip-update --config-dir "$profile" --no-input --json \
  sync --require-existing-pair --dry-run "$profile/syncPairs.json"
```

On Linux use `/usr/lib/Filen Menubar/filen-cli/filen-cli-rs` and set the profile
to `${XDG_CONFIG_HOME:-$HOME/.config}/filen-menubar/rust-cli-main`.
If you already prepared the baseline manually and still need to import your Classic
login, the same helper accepts `--skip-update --config-dir "$profile" --no-input
--yes --import-classic-login`. It verifies the session and saves it in the
profile’s OS keyring entry.

A dedicated launcher can set `FILEN_MENUBAR_CONFIG_NAME=rust-main` to use
`config.rust-main.json` for this pair. Set `autoStart` to true in that file
and false in the Classic launcher's `config.json`. Returning to Classic after
Rust has synced requires reconciling its older baseline with both current trees.

#### Set up a separate Rust pair

1. Choose an existing local folder outside your Classic sync folder and a
   remote folder below the Filen drive root. For an optional rehearsal, create
   disposable folders such as `filen-test` and `/filen-test`. A first two-way
   sync can change files on both sides. Filen recommends disposable
   data for its [public beta](https://filen.io/hub/the-new-filen-web-app-and-cli-are-now-in-public-beta/).
   To inspect proposed changes first, use the [preview on a copy](#rust-cli-preview-on-a-copy).
2. Open **Settings...** in the tray. Merge these two fields into the existing
   `config.json` object, preserving its top-level paths and other settings.
   Omit `rustUseMainPair` or set it to `false`. Replace both example paths
   with your chosen folders.

   ```json
   {
     "backend": "rust",
     "rustPair": {
       "localPath": "/absolute/path/to/filen-test",
       "remotePath": "/filen-test"
     }
   }
   ```

3. Save the file, choose **Quit** in the tray, and relaunch Filen Menubar.
   If prompted, choose **Login...** and sign in to the account containing the remote
   folder. Completing sign-in starts the selected pair. On later launches,
   `autoStart` controls whether to resume automatically. Choose **Resume Syncing**
   if the tray shows **Paused**.
4. **Open Local Folder** should open the selected folder. After a clean pass the tray
   shows **Synced**. If it shows **Sync Backend Missing**, reinstall a package
   that includes the pinned Rust helper, then relaunch.

The Rust backend uses its own keyring entry, sync database, generated pair file
and Recent Activity history. The app never imports the classic pair's baseline:
the 0.3.1 importer expects `state/v2`, while Menubar records its current classic
baseline in `state/v3`. The separate pair uses the configured `syncMode`, `ignore`
and `excludeDotFiles`. The Rust CLI adds ignore rules to the local folder's
`.filenignore`; removing a rule from settings also requires removing it there.

The tray reports completed uploads and downloads, transfer progress, and passes
that need attention. The app never auto-approves held deletions or conflicts.
To inspect a held pair, pause syncing to release the database lock. Use the
bundled Rust CLI with `--skip-update --config-dir "<directory>" list-sync-conflicts filen-menubar`
to inspect conflicts or `sync --dry-run` to inspect the proposed operations.
The directory is `rust-cli` beside Menubar's `config.json`. A dry run registers
the pair and may update `.filenignore`. Only use it with test data.

To return to classic, quit the app, change `backend` to `"classic"` (or remove
the field), and relaunch. The original top-level paths and classic session will
be used again.

### Build Dependencies

- [Rust](https://rustup.rs/) (latest stable)
- [Node.js](https://nodejs.org/) (v22+; Node 24 LTS recommended)
- [Bun](https://bun.sh/) v1.4.4 (exact version, build and test tool only)
- [Tauri CLI](https://tauri.app/)

**macOS:**
```bash
xcode-select --install
```

Release builds currently target Apple silicon and require macOS 13.5 or newer.

**Linux (Debian/Ubuntu):**
```bash
sudo apt update
sudo apt install libwebkit2gtk-4.1-dev build-essential curl wget file \
  libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev \
  cmake clang pkg-config libdbus-1-dev
```

**Linux (Fedora):**
```bash
sudo dnf install webkit2gtk4.1-devel openssl-devel curl wget file \
  libxdo-devel libappindicator-gtk3-devel librsvg2-devel \
  cmake clang gcc-c++ pkgconf-pkg-config dbus-devel
```

**Linux (Arch/CachyOS/Manjaro):**
```bash
sudo pacman -S webkit2gtk-4.1 libappindicator-gtk3 librsvg base-devel \
  curl wget file openssl libxdo cmake clang pkgconf dbus
```

> **Note:** The `webkit2gtk-4.1` package is essential - it provides `javascriptcoregtk-4.1` required by Tauri.

Linux release builds target x86_64, require glibc 2.34 or newer, and bundle the
Node.js runtime used by the sync backend.

## Installation

### macOS (Homebrew)

Install the signed and notarized Apple Silicon application from the
[Homebrew tap](https://github.com/philippgerard/homebrew-tap):

```bash
brew install --cask philippgerard/tap/filen-menubar
```

The cask includes the patched sync backend and its private Node runtime. It
requires macOS 13.5 or newer. Homebrew 6 and newer trust only this cask when
installed using the fully qualified name above.

Quit Filen Menubar before upgrading, then reopen it:

```bash
brew update
brew upgrade --cask filen-menubar
open -a 'Filen Menubar'
```

If another tool manages the app's launch agent, stop that agent before the
upgrade and restart it afterward. Before migrating a manually installed app,
quit it and move its existing `/Applications/Filen Menubar.app` bundle to a
backup location so Homebrew can install its own copy. Keep your configuration,
login state, and synced files. Nix/Home Manager installations also need their
launcher migrated to the Homebrew-owned bundle; see the tap's migration notes.

### Pre-built Binaries

Download the latest release from the [Releases](https://github.com/philippgerard/filen-menubar/releases) page:

- **macOS:** `.dmg` installer
- **Linux (Debian/Ubuntu):** `.deb` package
- **Linux (Fedora/RHEL):** `.rpm` package
- **Linux (Arch):** [`filen-menubar-bin`](https://aur.archlinux.org/packages/filen-menubar-bin) on the AUR, or the `.pkg.tar.zst` attached to each release

### Linux (Debian/Ubuntu)

```bash
# Install the deb package
sudo dpkg -i ./Filen.Menubar_*_amd64.deb

# Install any missing dependencies
sudo apt-get install -f
```

### Linux (Fedora/RHEL/openSUSE)

```bash
# Install the rpm package
sudo rpm -i ./Filen.Menubar-*.rpm

# Or with dnf
sudo dnf install ./Filen.Menubar-*.rpm
```

### Linux (Arch/CachyOS/Manjaro)

Install from the AUR with your usual helper:

```bash
paru -S filen-menubar-bin   # or: yay -S ...
```

The patched sync backend is included in `filen-menubar-bin`; there is no
separate CLI or system Node.js runtime dependency. The AUR package supports
x86_64 and carries the same app-owned runtime as the release `.deb`.

This is the recommended route: pacman owns the files, so `pacman -Qo` works and
updates arrive with your normal `paru -Sua`. The package repacks the release
binary rather than compiling, so it installs in seconds.

Without an AUR helper, grab the `.pkg.tar.zst` from the
[latest release](https://github.com/philippgerard/filen-menubar/releases/latest):

```bash
sudo pacman -U filen-menubar-bin-*-x86_64.pkg.tar.zst
```

Autostart is not configured by either route. To enable it:

```bash
cp /usr/share/applications/filen-menubar.desktop ~/.config/autostart/
```

#### Building on Linux from source

Use the install script for a complete from-source installation with autostart:

```bash
git clone https://github.com/philippgerard/filen-menubar.git
cd filen-menubar
./scripts/install-linux.sh install
```

This will:
- Install missing distro build dependencies (Bun must already be installed at
  the exact version listed above)
- Build the application
- Install the host executable to `/usr/local/bin` and its private sync backends
  under `/usr/local/lib/Filen Menubar/`
- Create desktop entry and icons
- Configure autostart on login

> **Note:** `/usr/local/bin` normally precedes `/usr/bin` on `PATH`, so a
> script-installed binary shadows the packaged one. Pick one route or the
> other — if you switch to the AUR package, remove the old copy first with
> `./scripts/install-linux.sh uninstall`.

Or build manually:

```bash
# Install build dependencies
sudo pacman -S webkit2gtk-4.1 base-devel curl wget file openssl libxdo \
  libappindicator-gtk3 librsvg nodejs npm rust cmake clang pkgconf dbus

# Install Bun v1.4.4, then clone and build
git clone https://github.com/philippgerard/filen-menubar.git
cd filen-menubar
npm ci
cargo install tauri-cli --version "^2" --locked
npm run tauri build

# Binary will be in src-tauri/target/release/filen-menubar
```

The build fails closed if Bun is missing or is not exactly v1.4.4.

> **Note:** AppImage is not supported because its sandboxing prevents reliable
> access to the bundled sync-backend resources.

#### Install Script Options

The install script supports several commands:

```bash
./scripts/install-linux.sh install    # Full install (build + setup + autostart)
./scripts/install-linux.sh build      # Build only
./scripts/install-linux.sh setup      # Install pre-built binary + autostart
./scripts/install-linux.sh autostart  # Setup autostart only
./scripts/install-linux.sh uninstall  # Remove everything
./scripts/install-linux.sh deps       # Install dependencies only
```

### Building from Source

```bash
# Clone the repository
git clone https://github.com/philippgerard/filen-menubar.git
cd filen-menubar

# Install dependencies
npm ci

# Install Tauri CLI
cargo install tauri-cli --version "^2" --locked

# Run in development mode
npm run tauri dev

# Build for production
npm run tauri build
```

## Configuration

Configuration is stored in a JSON file:

- **macOS:** `~/Library/Application Support/filen-menubar/config.json`
- **Linux:** `~/.config/filen-menubar/config.json`, or
  `$XDG_CONFIG_HOME/filen-menubar/config.json` when configured

### Options

```json
{
  "localPath": "~/Filen",
  "remotePath": "/",
  "syncMode": "twoWay",
  "autoStart": true,
  "locale": "de",
  "loggingEnabled": true,
  "logLevel": "info",
  "ignore": ["node_modules", "*.tmp"],
  "excludeDotFiles": false
}
```

| Option | Description | Default |
|--------|-------------|---------|
| `backend` | Selected CLI, `classic` or `rust`. See [Rust setup](#optional-rust-cli-beta). | `classic` |
| `rustPair` | Local and remote paths for a separate Rust pair | Unset |
| `rustUseMainPair` | Use the configured main paths for Rust | `false` |
| `rustMigrateClassicPair` | Prepare a verified baseline for the main pair and pause before syncing | `false` |
| `localPath` | Local folder to sync | `~/Filen` |
| `remotePath` | Remote Filen path | `/` |
| `syncMode` | Sync direction: `twoWay`, `localToCloud`, `cloudToLocal`, `localBackup`, or `cloudBackup` | `twoWay` |
| `autoStart` | Start syncing on app launch | `true` |
| `locale` | UI language (`en`, `de`). If omitted, uses system locale | System locale |
| `loggingEnabled` | Enable file logging for debugging | `false` |
| `logLevel` | Log verbosity: `trace`, `debug`, `info`, `warn`, `error` | `info` |
| `ignore` | File or directory patterns excluded from sync | `[]` |
| `excludeDotFiles` | Exclude files and directories whose names start with `.` | `false` |

### Logging

When the tray shows **Sync Error** or **Sync needs attention**, the line below
the status and the tray tooltip explain the cause. The app uses localized
descriptions, such as **Permission denied**, without displaying raw CLI output.
If the backend gives no recognizable cause, the tray identifies the failed
operation or shows its exit code. This works even with file logging turned off.

File logging is disabled by default. To enable it, open **Settings...**, set
`"loggingEnabled": true` and relaunch Menubar. Set `"logLevel": "debug"` for
more detail. The current log continues across restarts at these locations.

- **macOS:** `~/Library/Logs/io.filen.menubar/filen.log`
- **Linux:** `~/.local/share/filen-menubar/logs/filen.log`

Menubar keeps **at most 3 MiB** of logs, including the current file. Before a
new entry would take `filen.log` over 1 MiB, Menubar rotates it to `filen.log.1`
and keeps one older backup, `filen.log.2`. This also happens during long
sessions. On upgrade, Menubar keeps the newest 1 MiB of an oversized log.
Logs may include file paths, ignore rules and CLI diagnostics. Review them
before sharing.

Access logs via the **"Show Logs..."** menu item, or use the helper script:

```bash
./scripts/logs.sh
```

### Recent Activity

The **"Recent Activity..."** window retains the newest 500 file operations
observed by this client, including uploads, downloads, directory changes,
removals, renames, and failed operations. Only paths relative to the configured
sync root are stored. Use **Clear** in the activity window to remove the history.

- **macOS:** `~/Library/Application Support/filen-menubar/activity-history.json`
- **Linux:** `~/.local/share/filen-menubar/activity-history.json`

## Usage

1. **Launch:** Start the menubar app
2. **Click "Login..."** in the tray menu
3. **Sign in:** Enter your Filen credentials and, when required, your two-factor code
4. **Sync:** The login window closes and syncing starts automatically

The app uses the selected backend for authentication and syncing, so the
tray login is the supported sign-in path.

### Login Security

The sign-in screen is a local page bundled with Filen Menubar, not a hosted
Filen website. The app starts the selected Filen CLI in a pseudo-terminal and
responds to its normal interactive prompts:

- The CLI receives email, password, and two-factor codes through its standard
  input rather than command-line arguments or environment variables.
- Rust-side secret buffers are zeroed after use, and credentials are never
  written to application logs.
- Filen Menubar answers `y` to the CLI's **Keep me logged in?** prompt. The CLI
  protects the persisted login using macOS Keychain or the Linux Secret Service.
- If secure system storage is unavailable, the app refuses the CLI's plaintext-storage fallback.

For two-factor-enabled accounts, Filen may send one failed-login alert followed
by the successful-login alert. The classic CLI first submits the password to
learn that a two-factor code is required, then submits the complete login. The
bundled login uses that same upstream authentication flow.

### Menu Options

```
Status: Synced
Up to date              ← Shows "X operations remaining..." when syncing
─────────────
Open Local Folder       → Opens your local sync folder in Finder/file manager
Open Web UI             → Opens Filen web interface in browser
Recent Activity...      → Shows the latest file operations performed by this client
─────────────
Pause Syncing           → Pause/resume syncing (label toggles with state)
Logout                  → Stop sync and clear session (with confirmation)
─────────────
Settings...             → Opens config file in editor
Show Logs...            → Opens log folder (for debugging)
About Filen Menubar     → Shows version and app info
Check for Updates...    → Checks GitHub for a newer release, opens download page
─────────────
Quit                    → Stop syncing and exit
```

### Sync States

| State | Description |
|-------|-------------|
| **Not Logged In** | No CLI session found. Choose **Login...** from the tray menu. |
| **Synced** | All files are up to date |
| **Syncing...** | Files are being transferred (shows count) |
| **Paused** | Sync is paused |
| **Sync Error** | An error occurred during sync |

### Tooltip

Hover over the tray icon to see real-time status:
- `Filen - Synced` when idle
- `Filen - Syncing 5 files` when transferring

The tooltip updates in real-time, even while the menu is open.

## Architecture

```
┌─────────────────────────────────────────────────┐
│                  Filen Menubar                  │
├─────────────────────────────────────────────────┤
│  ┌─────────────────┐  ┌─────────────────────┐   │
│  │   macOS Tray    │  │    Linux Tray       │   │
│  │  (Tauri Icon)   │  │      (ksni)         │   │
│  └────────┬────────┘  └──────────┬──────────┘   │
│           │                      │              │
│           └──────────┬───────────┘              │
│                      │                          │
│  ┌───────────────────▼──────────────────────┐   │
│  │       Optional Login Window              │   │
│  │  local UI → PTY → interactive CLI auth  │   │
│  └───────────────────┬──────────────────────┘   │
│                      │                          │
│  ┌───────────────────▼──────────────────────┐   │
│  │              App State                    │   │
│  │  (sync status, login state, pending cnt) │   │
│  └───────────────────┬──────────────────────┘   │
│                      │                          │
│  ┌───────────────────▼──────────────────────┐   │
│  │            CLI Manager                    │   │
│  │  (subprocess, JSON event parsing)        │   │
│  └───────────────────┬──────────────────────┘   │
│                      │                          │
└──────────────────────┼──────────────────────────┘
                       │
              ┌────────▼────────┐
              │ Bundled CLI fork│
              │ @filen/sync .3.7│
              │  --verbose mode │
              └─────────────────┘
```

### CLI Event Parsing

The app runs the Filen CLI with `--verbose` flag to get JSON event output. Key events:

| Event | Description |
|-------|-------------|
| `cycleProcessingTasksStarted` | Sync cycle starting, set state to Syncing |
| `deltasCount` | Number of files to sync |
| task-level `transfer` + `success`/`error` | A file operation completed; update pending count and recent activity |
| `cycleSuccess` | Sync cycle completed, set state to Synced |
| `cycleError` | Sync cycle failed, set state to Error |

## Tech Stack

- **[Tauri v2](https://tauri.app/)** - Cross-platform app framework
- **[Rust](https://www.rust-lang.org/)** - Backend logic
- **[ksni](https://crates.io/crates/ksni)** - Linux StatusNotifierItem (KDE support)
- **[tokio](https://tokio.rs/)** - Async runtime for subprocess management
- **[portable-pty](https://crates.io/crates/portable-pty)** - Interactive CLI login without exposing secrets as arguments
- **[zeroize](https://crates.io/crates/zeroize)** - Clears credentials from memory after use
- **[tauri-plugin-dialog](https://crates.io/crates/tauri-plugin-dialog)** - Native dialogs

## Platform Notes

### macOS

- The app hides from the Dock (menubar-only)
- Uses Tauri's native TrayIcon with in-place menu updates
- Template icon support for automatic dark/light mode
- The login and Recent Activity windows follow macOS typography, spacing, controls, and window sizing
- Settings open in TextEdit for easy editing

### Linux (KDE)

- Uses **ksni** for native StatusNotifierItem support
- First-class KDE Plasma integration
- No libappindicator fallback issues
- The login and Recent Activity windows follow KDE/Plasma control and color conventions

### Linux (GNOME)

- Requires [AppIndicator extension](https://extensions.gnome.org/extension/615/appindicator-support/)
- Works via ksni's SNI protocol

## Known Limitations

- **Rust beta:** Migrating an existing Classic pair requires a separately
  verified Rust baseline. The app cannot import the Classic v3 state.
- **Backend scope:** The focused helper includes the sync and interactive-login
  surfaces used by Filen Menubar. It does not bundle the classic CLI's
  filesystem utilities, drive, S3, or WebDAV servers.
- **Storage Display:** The current CLI integration does not expose account storage quota.

## Development

### Quick Start

```bash
# Install the pinned JavaScript dependencies, then start with debug logging
npm ci
RUST_LOG=debug npm run tauri dev
```

### Development Scripts

The `scripts/` directory contains helper scripts for common tasks:

| Script | Description |
|--------|-------------|
| `./scripts/build-backends.sh` | Build and stage the pinned Classic and Rust helpers |
| `./scripts/check-filen-cli-version.sh` | Verify the generated backend version and runtime |
| `./scripts/check-filen-cli-state-patch.sh` | Verify the isolated state-v3 patch |
| `./scripts/package-filen-cli-source.sh` | Create the Classic CLI corresponding-source archive |
| `./scripts/rust-cli-distribution.sh archive` | Create the Rust CLI corresponding-source archive |
| `./scripts/install-linux.sh` | Build and install from source on Linux |
| `./scripts/logs.sh` | Open log folder for current platform |

### Manual Commands

```bash
# Install the pinned JavaScript dependencies
npm ci

# Build both pinned backends (also runs automatically before checks/builds)
npm run build:backends

# Run with info logging
RUST_LOG=info npm run tauri dev

# Formatting, Clippy, and all Rust tests
npm run check

# Build an unsigned local production bundle
npm run tauri build
```

### Release Pipeline

Application versions must match in `package.json`, `package-lock.json`,
`src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, and
`src-tauri/tauri.conf.json`.

Create a reviewed `v*` tag and dispatch the **Release** workflow from `main`
with its numeric version. The workflow rejects a tag whose commit is not already
on `main` or whose five app version manifests disagree. It then:

1. Rebuilds and verifies both pinned CLI backends and runs the test suite on macOS
   and Linux.
2. Builds a signed and notarized Apple Silicon DMG.
3. Builds Debian, RPM, and Arch Linux packages.
4. Produces corresponding source, an SBOM, third-party notices, and checksums,
   then creates a draft GitHub release containing all artifacts.
5. Publishes `filen-menubar-bin` to the AUR after the draft release is reviewed and published.

### Troubleshooting

**Locale changes not reflected?**

The `rust_i18n` crate compiles translations at build time. If you modify locale files (`src-tauri/locales/*.yml`), you need a clean rebuild:

```bash
cargo clean --manifest-path src-tauri/Cargo.toml
RUST_LOG=debug npm run tauri dev
```

### Project Structure

```text
src/
├── login.html         # Optional local sign-in window
├── login.css          # macOS and KDE/Plasma presentation
└── login.js           # Login UI state and Tauri commands

src-tauri/
├── src/
│   ├── lib.rs          # Main app setup, action dispatch, status loop
│   ├── actions.rs      # Tray action handlers (command pattern)
│   ├── cli/            # CLI subprocess management, JSON event parsing
│   ├── config.rs       # Configuration loading/saving
│   ├── credentials.rs  # CLI session detection
│   ├── login.rs        # PTY-driven interactive login and lifecycle handling
│   ├── state.rs        # Shared app state (sync status, pending count)
│   ├── update.rs       # GitHub release update check
│   └── tray/
│       ├── mod.rs      # TrayInterface trait
│       ├── macos.rs    # macOS tray implementation (Tauri TrayIcon)
│       └── linux.rs    # Linux tray implementation (ksni)
├── Cargo.toml
└── tauri.conf.json
```

## License

The Filen Menubar host application uses the MIT license. The bundled Classic
and Rust Filen CLIs run as separate processes and include their AGPL licenses
and third-party notices. The Classic CLI also ships an MIT-licensed Node.js
runtime and its notices. Release assets include corresponding source for both
CLIs. The build uses Bun as a development tool.

## Acknowledgments

- [Filen.io](https://filen.io) for their cloud storage service
- [Tauri](https://tauri.app) for the excellent cross-platform framework
- [ksni](https://github.com/ptsochantaris/ksni) for Linux tray support
