# Bundled Filen Rust CLI

Apple silicon and Linux x86_64 packages include Filen CLI `0.3.1-menubar.4` alongside the classic helper. Filen publishes the [upstream Rust CLI](https://github.com/FilenCloudDienste/filen-rs/tree/b38214667fe5b998e7267e050c5ed21b367bc5ff) under the GNU Affero General Public License, version 3. Filen Menubar modified Filen’s upstream 0.3.1 source on 2026-11-28 to add the migration safeguards and dependency updates described below. The source archive includes the upstream revision in `source.sh`, the menubar changes in `menubar.patch` and the exact dependency versions in `filen-rs/Cargo.lock`. The application package includes the AGPL text, native dependency notices and Rust standard library copyright notices in `licenses/filen-cli-rs/`.

The [application release downloads](https://github.com/philippgerard/filen-menubar/releases) include a corresponding source archive beside each installer. Choose `filen-rust-cli-0.3.1-menubar.4-<target>-source.tar.gz` for your platform. Extract it and run the following commands from its top-level directory.

```bash
source source.sh
rustup toolchain install "$nightly" --profile minimal
bash rebuild-source.sh
```

The archive includes the patched Filen workspace, original dependency sources and build instructions for an offline Cargo build. The output is `filen-rs/target/<target>/release/filen-cli`.

On 2026-12-14, Filen Menubar updated the helper lockfile to `serde_json` 1.0.157 to address [three RustSec advisories](https://rustsec.org/packages/serde_json.html). The same update replaced yanked releases of `serde`, `serde_core` and `serde_derive` with 1.0.230 and `pin-project-lite` with 0.2.19.

The SDK uses SQLite for its persistent cache. The patch updates the three workspace manifests that must agree on SQLite to use rusqlite 0.41 and a patched bundled SQLite. The lock updates rkyv, url, crossbeam-epoch, anyhow, rustix, event-listener, memmap2, cookie, quinn-proto and quinn-udp. The lock uses spin 0.9.9 because 0.9.8 was yanked. The two Quinn crates and cookie also appear in the upstream workspace lock outside the macOS CLI's active dependency tree. The local and CI `npm run check` gate audits the workspace lock against RustSec. A second pass checks crates.io advisories for the same names and versions as the pinned Git dependencies. Both passes fail on vulnerabilities and unsoundness advisories. The full lock scan also rejects yanked registry releases. Maintenance notices remain visible. See the [SQLite advisory](https://rustsec.org/advisories/RUSTSEC-2026-0459.html) and [rkyv advisory](https://rustsec.org/advisories/RUSTSEC-2026-0233.html).

For an isolated preview, the patch makes Filen's existing `FILEN_CLI_TESTING_DISABLE_KEYRING=1` switch also skip the interactive save offer. This returns before serialization, keyring writes or any unencrypted-file fallback. The menubar's regular sign-in uses its dedicated system-keyring entry. The helper can be built to an explicit temporary destination with `bash scripts/setup-rust-cli.sh /absolute/path`.

The optional `--use-classic-login` flag uses Filen's native classic CLI importer for one `--no-input sync --dry-run`. It requires a separate, existing `--config-dir` for the temporary cache and sync database. The helper reads the classic login through the SDK and system keyring, uses it in memory, and fails if it cannot restore that login. The preview does not export credentials, register a new login or consult another Rust CLI profile.

For a main-pair migration, `--config-dir DIR --no-input --yes --import-classic-login` validates the classic session with Filen, writes it to the system keyring entry for the separate Rust config directory, and reads it back for verification. An existing entry stops the import. Ordinary launches use that Rust profile. With `sync --require-existing-pair`, the helper checks the completed baseline against the canonical local path, the signed-in account’s remote folder UUID and the sync mode. It requires the configured rules to exist in the local `.filenignore`. The same checks apply to `--dry-run`.

Menubar can prepare a new baseline with `--config-dir DIR --no-input --json sync --require-existing-pair --migrate-classic-pair PAIRS`. The helper verifies the Classic account, existing roots and ignore rules. It compares the files in scope, reading content when a remote hash is unavailable. It publishes a newly verified database in the Rust profile and exits. A previous database, an incomplete comparison or a difference requires review. Ordinary synchronization is a separate invocation. The Classic history and the contents of both folders are left intact.

Build on Apple silicon with the Xcode command-line tools, or on Linux x86_64 with a C/C++ compiler, CMake, Clang, pkg-config and D-Bus development headers. The bootstrap and Cargo caches live in `src-tauri/target/filen-rust-build`. Building from the source checkout does not require a Filen account.
