use crate::cli::FilenCliRuntime;
use crate::error::CredentialError;
use std::io;
use std::path::PathBuf;
use std::process::{Output, Stdio};
use std::time::Duration;

/// Credential manager that detects Filen CLI's stored session
#[derive(Debug, Clone)]
pub struct CredentialManager {
    runtime: FilenCliRuntime,
}

impl CredentialManager {
    pub fn for_runtime(runtime: &FilenCliRuntime) -> Self {
        Self {
            runtime: runtime.clone(),
        }
    }

    /// Resolve the classic CLI's normal data directory. Existing users keep
    /// their login and sync state when moving to the bundled patched backend.
    pub fn default_data_dir() -> Option<PathBuf> {
        // Check for .filen-cli in home directory first (install script location)
        if let Some(home) = dirs::home_dir() {
            let dotdir = home.join(".filen-cli");
            if dotdir.exists() {
                return Some(dotdir);
            }
        }

        // Then check platform-specific locations
        #[cfg(target_os = "macos")]
        {
            if let Some(app_support) = dirs::data_dir() {
                return Some(app_support.join("filen-cli"));
            }
        }

        #[cfg(target_os = "linux")]
        {
            // Check XDG_CONFIG_HOME or ~/.config
            if let Some(config) = dirs::config_dir() {
                return Some(config.join("filen-cli"));
            }
        }

        None
    }

    /// Ensure the explicit `--data-dir` exists before the CLI tries to persist
    /// login or sync state. The classic CLI only creates its implicit default;
    /// an explicitly supplied path is expected to exist already.
    pub fn ensure_data_dir(&self) -> Result<(), CredentialError> {
        std::fs::create_dir_all(self.runtime.data_dir())?;
        Ok(())
    }

    /// Check if the Filen CLI has a stored session
    fn classic_session_exists(&self) -> bool {
        let session_file = self.runtime.data_dir().join(".filen-cli-keep-me-logged-in");
        if session_file.exists() {
            log::info!("Found Filen CLI session at: {:?}", session_file);
            return true;
        }
        log::debug!("No Filen CLI session found");
        false
    }

    /// The Rust CLI keeps its profile in the system keyring. Let the same CLI
    /// that will start sync restore it; whoami also works offline.
    pub async fn exists(&self) -> Result<bool, CredentialError> {
        if self.runtime.is_rust_beta() {
            let output = self
                .run_auth_command(&["--no-input", "--json", "whoami"])
                .await?;
            return rust_session_exists(output);
        }
        Ok(self.classic_session_exists()
            || (std::env::var("FILEN_EMAIL").is_ok() && std::env::var("FILEN_PASSWORD").is_ok()))
    }

    async fn run_auth_command(&self, args: &[&str]) -> Result<Output, CredentialError> {
        let mut command = tokio::process::Command::new(self.runtime.command());
        self.runtime.configure_command(&mut command);
        command
            .args(self.runtime.common_args())
            .args(args)
            .stdin(Stdio::null())
            .kill_on_drop(true);
        // whoami may spend up to ten seconds verifying the keyring login
        // while offline. Leave time for keyring access and CLI startup too.
        Ok(
            tokio::time::timeout(Duration::from_secs(30), command.output())
                .await
                .map_err(|_| {
                    io::Error::new(
                        io::ErrorKind::TimedOut,
                        "Filen CLI credential check timed out",
                    )
                })??,
        )
    }

    /// Logout from only the selected backend, after sync has stopped.
    pub async fn delete(&self) -> Result<(), CredentialError> {
        if self.runtime.is_rust_beta() {
            // --yes confirms the deletion of every default auth config it
            // finds. The command's cwd is the private config directory, and
            // the app only uses the keyring. Preserve any file placed here.
            if self
                .runtime
                .data_dir()
                .join("filen-cli-auth-config.txt")
                .try_exists()?
            {
                return Err(io::Error::other(
                    "An unexpected auth config exists in the Rust CLI directory",
                )
                .into());
            }
            let output = self
                .run_auth_command(&["--no-input", "--yes", "logout"])
                .await?;
            let stdout = String::from_utf8_lossy(&output.stdout);
            if output.status.success()
                && (stdout.contains("Credentials deleted from keyring")
                    || stdout.contains(
                        "No credentials found in system keyring or auth config default locations",
                    )
                    || stdout.contains("No credentials found in keyring"))
            {
                return Ok(());
            }
            // The CLI can return success when a locked keyring could not be
            // opened and nothing was deleted. Never publish a false logout.
            return Err(
                io::Error::other("Filen CLI could not confirm logout from its keyring").into(),
            );
        }
        let session_file = self.runtime.data_dir().join(".filen-cli-keep-me-logged-in");
        if session_file.exists() {
            std::fs::remove_file(&session_file)?;
            log::info!("Deleted Filen CLI session file");
        }
        Ok(())
    }
}

/// Distinguish absence from an unreadable keyring, a missing executable, or
/// an incompatible reply. The CLI's stderr may contain account information;
/// only fixed local diagnostics escape this boundary.
fn rust_session_exists(output: Output) -> Result<bool, CredentialError> {
    if output.status.success() {
        #[derive(serde::Deserialize)]
        struct Identity {
            email: String,
        }
        if serde_json::from_slice::<Identity>(&output.stdout)
            .is_ok_and(|identity| !identity.email.is_empty())
        {
            return Ok(true);
        }
    } else if output.status.code() == Some(2) {
        let stderr = String::from_utf8_lossy(&output.stderr);
        if !stderr.contains("login saved in the system keyring could not be read")
            && stderr
                .lines()
                .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
                .any(|reply| {
                    reply["error"]["kind"] == "usage"
                        && reply["error"]["message"].as_str().is_some_and(|message| {
                            message.starts_with("Not logged in:")
                                && message.contains("Cannot ask \"Email:\"")
                        })
                })
        {
            return Ok(false);
        }
    }
    Err(io::Error::other("Filen CLI could not check its keyring login").into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn classic_credentials(data_dir: PathBuf) -> CredentialManager {
        CredentialManager::for_runtime(&FilenCliRuntime::new(
            "node".into(),
            "filen.cjs".into(),
            data_dir,
        ))
    }

    #[tokio::test]
    async fn session_detection_and_logout_are_scoped_to_the_injected_data_dir() {
        let temp = tempfile::tempdir().expect("create temp directory");
        let managed_dir = temp.path().join("managed");
        let other_dir = temp.path().join("other");
        std::fs::create_dir_all(&managed_dir).expect("create managed directory");
        std::fs::create_dir_all(&other_dir).expect("create other directory");
        let managed_session = managed_dir.join(".filen-cli-keep-me-logged-in");
        let other_session = other_dir.join(".filen-cli-keep-me-logged-in");
        std::fs::write(&managed_session, b"managed").expect("write managed session");
        std::fs::write(&other_session, b"other").expect("write other session");

        let credentials = classic_credentials(managed_dir);
        assert!(credentials.classic_session_exists());

        credentials.delete().await.expect("delete managed session");
        assert!(!managed_session.exists());
        assert!(other_session.exists());
    }

    #[cfg(unix)]
    fn fake_rust(command_body: &str) -> (tempfile::TempDir, CredentialManager) {
        use std::os::unix::fs::PermissionsExt;
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path().join("private config");
        let executable = temp.path().join("filen");
        std::fs::write(&executable, format!("#!/bin/sh\n[ \"$4\" -ef . ] && [ \"$FILEN_CLI_TESTING_DISABLE_AUTODETECTED_AUTH_CONFIG\" = 1 ] || exit 90\nshift 4\n{command_body}")).unwrap();
        std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o700)).unwrap();
        let credentials =
            CredentialManager::for_runtime(&FilenCliRuntime::rust_beta(executable, data));
        credentials.ensure_data_dir().unwrap();
        (temp, credentials)
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn rust_session_requires_an_identity_from_the_active_helper() {
        let _guard = crate::cli::PROCESS_TEST_LOCK.lock().await;
        let (_dir, credentials) = fake_rust(
            r#"
[ "$*" = "--no-input --json whoami" ] || exit 1
echo '{"email":"user@example.invalid"}'
"#,
        );
        assert!(credentials.exists().await.unwrap());

        let message = "Not logged in: log in with --email and --password, or with --auth-config-path: Cannot ask \"Email:\": --no-input was given.";
        let failure =
            serde_json::json!({"error": {"kind":"usage", "exitCode":2, "message":message}});
        let refused = format!("echo '{failure}' >&2\nexit 2");
        let (_dir, credentials) = fake_rust(&refused);
        std::fs::write(
            credentials
                .runtime
                .data_dir()
                .join(".filen-cli-keep-me-logged-in"),
            b"unused",
        )
        .unwrap();
        assert!(!credentials.exists().await.unwrap());

        let locked = format!(
            "echo 'The login saved in the system keyring could not be read' >&2\n{refused}"
        );
        let (_dir, credentials) = fake_rust(&locked);
        assert!(credentials.exists().await.is_err());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn rust_logout_requires_confirmation_from_the_scoped_keyring() {
        let _guard = crate::cli::PROCESS_TEST_LOCK.lock().await;
        let (_dir, credentials) = fake_rust(
            r#"
[ "$*" = "--no-input --yes logout" ] || exit 1
echo 'Credentials deleted from keyring'
"#,
        );
        let classic = credentials
            .runtime
            .data_dir()
            .join(".filen-cli-keep-me-logged-in");
        std::fs::write(&classic, b"unused").unwrap();
        credentials.delete().await.unwrap();
        assert!(classic.exists());
        let plaintext = credentials
            .runtime
            .data_dir()
            .join("filen-cli-auth-config.txt");
        std::fs::write(&plaintext, b"unused").unwrap();
        assert!(credentials.delete().await.is_err());
        assert!(plaintext.exists());

        let (_dir, credentials) = fake_rust("echo 'Nothing deleted'");
        assert!(credentials.delete().await.is_err());
    }

    #[test]
    fn ensure_data_dir_creates_a_missing_nested_directory() {
        let temp = tempfile::tempdir().expect("create temp directory");
        let data_dir = temp.path().join("missing").join("nested");
        let credentials = classic_credentials(data_dir.clone());

        assert!(!data_dir.exists());
        credentials
            .ensure_data_dir()
            .expect("create explicit CLI data directory");
        assert!(data_dir.is_dir());
    }
}
