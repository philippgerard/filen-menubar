//! Runtime selection for the bundled classic CLI and the optional Rust CLI.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

const BUNDLED_CLI_VERSION_MANIFEST: &str = include_str!("../../../third-party/filen-cli/VERSION");
const RUST_CLI_VERSION: &str = include_str!("../../../third-party/filen-cli-rs/VERSION");

// 0.3.1 supports this switch even in release builds. It disables the fallback
// to credentials from the old CLI and from implicitly discovered config files.
const DISABLE_AUTH_FALLBACK: &str = "FILEN_CLI_TESTING_DISABLE_AUTODETECTED_AUTH_CONFIG";

fn inherited_filen_keys() -> impl Iterator<Item = OsString> {
    std::env::vars_os()
        .map(|(key, _)| key)
        .filter(|key| key.as_encoded_bytes().starts_with(b"FILEN_"))
}

pub fn bundled_cli_version() -> &'static str {
    BUNDLED_CLI_VERSION_MANIFEST.trim()
}

pub fn bundled_cli_version_output() -> String {
    format!("Filen CLI {}", bundled_cli_version())
}

/// An absolute executable and its writable data directory. Classic additionally
/// needs its JavaScript entrypoint, while the Rust CLI is a standalone binary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilenCliRuntime {
    command: PathBuf,
    entrypoint: Option<PathBuf>,
    data_dir: PathBuf,
}

impl FilenCliRuntime {
    pub fn new(command: PathBuf, entrypoint: PathBuf, data_dir: PathBuf) -> Self {
        Self {
            command,
            entrypoint: Some(entrypoint),
            data_dir,
        }
    }

    pub fn rust_beta(command: PathBuf, data_dir: PathBuf) -> Self {
        Self {
            command,
            entrypoint: None,
            data_dir,
        }
    }

    pub fn rust_beta_command() -> Option<PathBuf> {
        Some(
            dirs::data_local_dir()?
                .join("filen-menubar/backends")
                .join(RUST_CLI_VERSION.trim())
                .join("filen-cli"),
        )
    }

    pub fn is_rust_beta(&self) -> bool {
        self.entrypoint.is_none()
    }

    pub fn expected_version_output(&self) -> String {
        if self.is_rust_beta() {
            format!("Filen CLI {}", RUST_CLI_VERSION.trim())
        } else {
            bundled_cli_version_output()
        }
    }

    pub fn command(&self) -> &Path {
        &self.command
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn common_args(&self) -> Vec<OsString> {
        match &self.entrypoint {
            Some(entrypoint) => vec![
                "--disable-warning=DEP0169".into(),
                entrypoint.as_os_str().to_owned(),
                "--skip-update".into(),
                "--data-dir".into(),
                self.data_dir.as_os_str().to_owned(),
            ],
            None => vec![
                "--skip-update".into(),
                "--no-log-file".into(),
                "--config-dir".into(),
                self.data_dir.as_os_str().to_owned(),
            ],
        }
    }

    pub fn configure_command(&self, command: &mut tokio::process::Command) {
        if self.is_rust_beta() {
            for key in inherited_filen_keys() {
                command.env_remove(key);
            }
            command
                .current_dir(&self.data_dir)
                .env(DISABLE_AUTH_FALLBACK, "1");
        }
    }

    pub fn configure_pty(&self, command: &mut portable_pty::CommandBuilder) {
        if self.is_rust_beta() {
            for key in inherited_filen_keys() {
                command.env_remove(key);
            }
            command.cwd(&self.data_dir);
            command.env(DISABLE_AUTH_FALLBACK, "1");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn common_arguments_keep_paths_with_spaces_as_one_argument() {
        let runtime = FilenCliRuntime::new(
            PathBuf::from("/Applications/Filen Menubar.app/node"),
            PathBuf::from("/Applications/Filen Menubar.app/filen-cli.cjs"),
            PathBuf::from("/tmp/Filen CLI Data"),
        );

        assert_eq!(
            runtime.common_args(),
            [
                OsString::from("--disable-warning=DEP0169"),
                OsString::from("/Applications/Filen Menubar.app/filen-cli.cjs"),
                OsString::from("--skip-update"),
                OsString::from("--data-dir"),
                OsString::from("/tmp/Filen CLI Data"),
            ]
        );
    }

    #[test]
    fn bundled_version_comes_from_the_checked_in_manifest() {
        assert_eq!(bundled_cli_version(), "v0.0.39-menubar.2");
        assert_eq!(bundled_cli_version_output(), "Filen CLI v0.0.39-menubar.2");
    }

    #[test]
    fn rust_beta_runs_the_pinned_binary_with_an_isolated_configuration() {
        let data = PathBuf::from("/tmp/Beta Data");
        let runtime = FilenCliRuntime::rust_beta(PathBuf::from("/tmp/filen-cli"), data.clone());
        assert_eq!(
            runtime.expected_version_output(),
            "Filen CLI 0.3.1-menubar.3"
        );
        assert_eq!(
            runtime.common_args(),
            [
                "--skip-update",
                "--no-log-file",
                "--config-dir",
                "/tmp/Beta Data"
            ]
        );

        let mut command = tokio::process::Command::new(runtime.command());
        runtime.configure_command(&mut command);
        assert_eq!(command.as_std().get_current_dir(), Some(data.as_path()));
        assert!(command
            .as_std()
            .get_envs()
            .any(|(key, value)| key == DISABLE_AUTH_FALLBACK && value == Some("1".as_ref())));

        let mut pty = portable_pty::CommandBuilder::new(runtime.command());
        runtime.configure_pty(&mut pty);
        assert_eq!(pty.get_env(DISABLE_AUTH_FALLBACK), Some("1".as_ref()));
    }
}
