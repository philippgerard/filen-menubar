# Pinned security auditor

`scripts/install-cargo-audit.mjs` builds cargo-audit 0.23.0 from its official
crates.io archive, verified against the checksum in `source.json`. The checked-in
`Cargo.lock` replaces the archive's lock before `cargo install --path --locked`.
It pins rustix 1.1.6, quinn-proto 0.11.19, quinn-udp 0.5.16, url 2.5.9
and [serde_json 1.0.157](https://rustsec.org/packages/serde_json.html)
for their security fixes.

Published rustsec 0.34.1 still requires gix 0.90, which pulls in heapless 0.8
through faster-hex. The installer adds Cargo source overrides for rustsec
and cargo-lock from the same upstream revision. This keeps their shared Rust
types compatible and picks up the upstream gix 0.91 migration. The resulting
auditor uses faster-hex 2.1 without heapless. [Upstream gix change](https://github.com/rustsec/rustsec/commit/ba5298789182e2f57f96ce0be48d9fa9c8e5d472)

The tool cache is bound to the archive, lock, installer, host platform and
architecture. A receipt beside the binary records its hash, so incomplete cached
tools and binaries whose bytes changed are rebuilt even when they still report
the expected version. The receipt detects accidental changes only; anyone who
can rewrite both files bypasses it. Failed downloads, checksum mismatches,
failed builds and incorrect executable versions cannot publish a cached
installation.
The bundled-backend build fingerprint includes the installer, source pin and
reviewed lock so updates invalidate that build's cached audit as well.

Every `scripts/audit-keyring.sh` invocation first audits this tool lock with
`--deny warnings`. A second pass checks crates.io advisories against the
versions of the Git-sourced packages, using the same advisory database.
The script then audits the keyring dependencies.
The auditor is a build tool and is not distributed in Filen Menubar.

To update, verify the crates.io archive checksum, take its upstream lock,
apply the source overrides from the installer and the required precise
security updates, and review the lock diff. Once a compatible rustsec release
uses gix 0.91 or newer, remove both overrides and regenerate the lock. Run
`npm run check:rust-audit`; it runs the installer tests, installs the new tool
and audits the tool, keyring, optional Rust CLI and application.
Keep `--locked`; do not replace the reviewed graph with install-time resolution.
