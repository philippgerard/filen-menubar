use crate::error::ConfigError;
use serde::{Deserialize, Serialize};
use std::ffi::OsStr;
use std::fmt;
use std::path::{Path, PathBuf};
use std::str::FromStr;

/// Synchronization mode for the Filen CLI
///
/// Determines how files are synced between local and cloud storage.
/// Serialized in the CLI's camelCase convention (e.g. "twoWay").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SyncMode {
    /// Two-way sync: changes in either direction are synced
    #[default]
    TwoWay,
    /// Local to cloud: only upload local changes
    LocalToCloud,
    /// Cloud to local: only download cloud changes
    CloudToLocal,
    /// Local backup: upload local files, never delete from cloud
    LocalBackup,
    /// Cloud backup: download cloud files, never delete locally
    CloudBackup,
}

impl SyncMode {
    /// Returns the CLI-compatible string representation
    pub fn as_str(&self) -> &'static str {
        match self {
            SyncMode::TwoWay => "twoWay",
            SyncMode::LocalToCloud => "localToCloud",
            SyncMode::CloudToLocal => "cloudToLocal",
            SyncMode::LocalBackup => "localBackup",
            SyncMode::CloudBackup => "cloudBackup",
        }
    }
}

impl fmt::Display for SyncMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

impl FromStr for SyncMode {
    type Err = ConfigError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "twoWay" => Ok(SyncMode::TwoWay),
            "localToCloud" => Ok(SyncMode::LocalToCloud),
            "cloudToLocal" => Ok(SyncMode::CloudToLocal),
            "localBackup" => Ok(SyncMode::LocalBackup),
            "cloudBackup" => Ok(SyncMode::CloudBackup),
            other => Err(ConfigError::InvalidSyncMode(other.to_string())),
        }
    }
}

/// Log level for the application
///
/// Controls the verbosity of log output when logging is enabled.
/// Serialized lowercase (e.g. "debug").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    /// Most verbose: all messages including trace-level debugging
    Trace,
    /// Detailed debugging information
    Debug,
    /// Normal operational messages
    #[default]
    Info,
    /// Warning messages for potentially problematic situations
    Warn,
    /// Error messages only
    Error,
}

impl LogLevel {
    /// Returns the string representation used in config files
    pub fn as_str(&self) -> &'static str {
        match self {
            LogLevel::Trace => "trace",
            LogLevel::Debug => "debug",
            LogLevel::Info => "info",
            LogLevel::Warn => "warn",
            LogLevel::Error => "error",
        }
    }

    /// Convert to log crate's LevelFilter
    pub fn to_level_filter(self) -> log::LevelFilter {
        match self {
            LogLevel::Trace => log::LevelFilter::Trace,
            LogLevel::Debug => log::LevelFilter::Debug,
            LogLevel::Info => log::LevelFilter::Info,
            LogLevel::Warn => log::LevelFilter::Warn,
            LogLevel::Error => log::LevelFilter::Error,
        }
    }
}

impl fmt::Display for LogLevel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

impl FromStr for LogLevel {
    type Err = ConfigError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_lowercase().as_str() {
            "trace" => Ok(LogLevel::Trace),
            "debug" => Ok(LogLevel::Debug),
            "info" => Ok(LogLevel::Info),
            "warn" => Ok(LogLevel::Warn),
            "error" => Ok(LogLevel::Error),
            other => Err(ConfigError::InvalidLogLevel(other.to_string())),
        }
    }
}

/// Backend selection is explicit. Existing configurations use the bundled classic CLI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CliBackend {
    #[default]
    Classic,
    Rust,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RustPair {
    pub local_path: PathBuf,
    pub remote_path: String,
}

/// Application configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    #[serde(default)]
    pub backend: CliBackend,
    /// Separate roots for the beta. Selecting a backend alone must never migrate a classic pair.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rust_pair: Option<RustPair>,
    /// With the Rust backend, watch the configured main pair in its own state directory.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub rust_use_main_pair: bool,
    /// Prepare the Classic main pair for Rust. This never starts a watcher.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub rust_migrate_classic_pair: bool,
    /// Local path to sync
    pub local_path: PathBuf,
    /// Remote path on Filen (usually "/")
    pub remote_path: String,
    /// Sync mode (twoWay, localToCloud, cloudToLocal, localBackup, cloudBackup)
    pub sync_mode: SyncMode,
    /// Auto-start sync on launch
    pub auto_start: bool,
    /// Locale override (e.g., "en", "de"). If None, uses system locale.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub locale: Option<String>,
    /// Enable file logging. Default: false (disabled)
    #[serde(default)]
    pub logging_enabled: bool,
    /// Log level (trace, debug, info, warn, error). Default: info. Only used when logging_enabled is true.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub log_level: Option<LogLevel>,
    /// Patterns to ignore during sync (e.g., ["Photos", "*.tmp", "node_modules"])
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ignore: Vec<String>,
    /// Exclude dot files (files/folders starting with .)
    #[serde(default)]
    pub exclude_dot_files: bool,
}

/// Sync pair configuration for Filen CLI's syncPairs.json format
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncPair {
    /// Local absolute path to sync
    pub local: String,
    /// Remote path in Filen Drive (cloud path)
    pub remote: String,
    /// Synchronization mode
    pub sync_mode: SyncMode,
    /// Alias name for this sync pair
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alias: Option<String>,
    /// If true, bypass local trash when deleting files
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub disable_local_trash: bool,
    /// Patterns to ignore during sync
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ignore: Vec<String>,
    /// If true, exclude hidden files (starting with dot)
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub exclude_dot_files: bool,
}

impl Default for Config {
    fn default() -> Self {
        let local_path = dirs::home_dir()
            .map(|h| h.join("Filen"))
            .unwrap_or_else(|| PathBuf::from("~/Filen"));

        Self {
            backend: CliBackend::Classic,
            rust_pair: None,
            rust_use_main_pair: false,
            rust_migrate_classic_pair: false,
            local_path,
            remote_path: "/".to_string(),
            sync_mode: SyncMode::default(),
            auto_start: true,
            locale: None,
            logging_enabled: false,
            log_level: None,
            ignore: Vec::new(),
            exclude_dot_files: false,
        }
    }
}

const RUST_MAIN_CONFIG_FILE: &str = "config.rust-main.json";

fn config_file_name(name: Option<&OsStr>) -> Result<&'static str, ConfigError> {
    match name {
        None => Ok("config.json"),
        Some(name) if name == "rust-main" => Ok(RUST_MAIN_CONFIG_FILE),
        Some(_) => Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            rust_i18n::t!("config.name_invalid").to_string(),
        )
        .into()),
    }
}

impl Config {
    /// Get the config file path
    pub fn config_path() -> Result<PathBuf, ConfigError> {
        let config_dir = dirs::config_dir().ok_or(ConfigError::NoConfigDir)?;
        let app_config_dir = config_dir.join("filen-menubar");
        let name = std::env::var_os("FILEN_MENUBAR_CONFIG_NAME");
        Ok(app_config_dir.join(config_file_name(name.as_deref())?))
    }

    /// Load config from disk, or create default if not exists
    pub fn load() -> Result<Self, ConfigError> {
        let path = Self::config_path()?;

        let main_launch = path.file_name() == Some(OsStr::new(RUST_MAIN_CONFIG_FILE));
        if main_launch || path.exists() {
            let contents = std::fs::read_to_string(&path)?;
            let config: Config = serde_json::from_str(&contents)?;
            config.validate_migration_selection()?;
            if main_launch
                && (config.backend != CliBackend::Rust
                    || !config.rust_use_main_pair
                    || config.rust_pair.is_some())
            {
                return Err(ConfigError::InvalidRustPair(
                    rust_i18n::t!("config.main_launch").to_string(),
                ));
            }
            Ok(config)
        } else {
            let config = Config::default();
            config.save()?;
            Ok(config)
        }
    }

    /// Save config to disk
    pub fn save(&self) -> Result<(), ConfigError> {
        let path = Self::config_path()?;

        // Ensure parent directory exists
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }

        let contents = serde_json::to_string_pretty(self)?;
        std::fs::write(&path, contents)?;
        Ok(())
    }

    pub fn rust_data_dir() -> Result<PathBuf, ConfigError> {
        let dir = dirs::config_dir().ok_or(ConfigError::NoConfigDir)?;
        Ok(dir.join("filen-menubar").join("rust-cli"))
    }

    pub fn selected_rust_data_dir(&self) -> Result<PathBuf, ConfigError> {
        let dir = Self::rust_data_dir()?;
        if self.backend == CliBackend::Rust && self.rust_use_main_pair {
            Ok(dir.with_file_name("rust-cli-main"))
        } else {
            Ok(dir)
        }
    }

    fn validate_migration_selection(&self) -> Result<(), ConfigError> {
        if self.rust_migrate_classic_pair
            && (self.backend != CliBackend::Rust
                || !self.rust_use_main_pair
                || self.rust_pair.is_some())
        {
            return Err(ConfigError::InvalidRustPair(
                rust_i18n::t!("config.migration_selection").to_string(),
            ));
        }
        Ok(())
    }

    pub fn sync_paths(&self) -> Result<(&Path, &str), ConfigError> {
        self.validate_migration_selection()?;
        match self.backend {
            CliBackend::Classic => Ok((&self.local_path, &self.remote_path)),
            CliBackend::Rust if self.rust_use_main_pair => {
                if self.rust_pair.is_some() {
                    return Err(ConfigError::InvalidRustPair(
                        rust_i18n::t!("config.ambiguous").to_string(),
                    ));
                }
                Ok((&self.local_path, &self.remote_path))
            }
            CliBackend::Rust => {
                let pair = self.rust_pair.as_ref().ok_or_else(|| {
                    ConfigError::InvalidRustPair(rust_i18n::t!("config.missing").to_string())
                })?;
                Ok((&pair.local_path, &pair.remote_path))
            }
        }
    }

    fn validate_rust_pair(&self) -> Result<(), ConfigError> {
        let (local, remote) = self.sync_paths()?;
        if !local.is_absolute()
            || !local.is_dir()
            || local
                .components()
                .any(|part| part == std::path::Component::ParentDir)
        {
            return Err(ConfigError::InvalidRustPair(
                rust_i18n::t!("config.local").to_string(),
            ));
        }
        if !remote.starts_with('/')
            || remote.split('/').any(|part| part == "." || part == "..")
            || (remote.split('/').all(str::is_empty) && !(self.rust_use_main_pair && remote == "/"))
        {
            return Err(ConfigError::InvalidRustPair(
                rust_i18n::t!("config.remote").to_string(),
            ));
        }
        let local = local.canonicalize()?;
        if self.rust_use_main_pair {
            if unsafe_main_root(&local)
                || remote.split('/').find(|s| !s.is_empty()) == Some(".filen")
            {
                return Err(ConfigError::InvalidRustPair(
                    rust_i18n::t!("config.unsafe_main").to_string(),
                ));
            }
        } else {
            let classic = match self.local_path.strip_prefix("~") {
                Ok(suffix) => dirs::home_dir()
                    .ok_or(ConfigError::NoConfigDir)?
                    .join(suffix),
                Err(_) => std::path::absolute(&self.local_path)?,
            };
            if directories_overlap(&local, &classic)? {
                return Err(ConfigError::InvalidRustPair(
                    rust_i18n::t!("config.overlap").to_string(),
                ));
            }
        }
        let protected = [
            Some(self.selected_rust_data_dir()?),
            dirs::config_dir().map(|p| p.join("filen-menubar")),
            dirs::data_local_dir().map(|p| p.join("filen-menubar")),
            dirs::config_dir().map(|p| p.join("filen-cli")),
            dirs::home_dir().map(|p| p.join(".filen-cli")),
        ];
        for dir in protected.into_iter().flatten() {
            if directories_overlap(&local, &dir)? {
                return Err(ConfigError::InvalidRustPair(
                    rust_i18n::t!("config.internal").to_string(),
                ));
            }
        }
        Ok(())
    }

    /// The classic backend creates its folder. An experimental pair is always explicit.
    pub fn ensure_sync_folder(&self) -> Result<PathBuf, ConfigError> {
        let (local, _) = self.sync_paths()?;
        if self.backend == CliBackend::Rust {
            self.validate_rust_pair()?;
        } else {
            std::fs::create_dir_all(local)?;
        }
        Ok(local.to_owned())
    }

    pub fn sync_pairs_path() -> Result<PathBuf, ConfigError> {
        Ok(Self::config_path()?.with_file_name("syncPairs.json"))
    }

    pub fn write_sync_pairs(&self) -> Result<PathBuf, ConfigError> {
        let path = match self.backend {
            CliBackend::Classic => Self::sync_pairs_path()?,
            CliBackend::Rust => self.selected_rust_data_dir()?.join("syncPairs.json"),
        };
        self.write_sync_pairs_to(&path)?;
        Ok(path)
    }

    fn write_sync_pairs_to(&self, path: &Path) -> Result<(), ConfigError> {
        if self.backend == CliBackend::Rust {
            self.validate_rust_pair()?;
        }
        let (local, remote) = self.sync_paths()?;
        let sync_pair = SyncPair {
            local: local.to_string_lossy().into_owned(),
            remote: remote.to_owned(),
            sync_mode: self.sync_mode,
            alias: Some("filen-menubar".to_string()),
            disable_local_trash: false,
            ignore: self.ignore.clone(),
            exclude_dot_files: self.exclude_dot_files,
        };

        let pairs = vec![sync_pair];

        // Ensure parent directory exists
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }

        let contents = serde_json::to_string_pretty(&pairs)?;
        if self.backend == CliBackend::Rust {
            // Replace an old pair file atomically. Following an old symlink or
            // truncating a hard link could otherwise change a synchronized file.
            use std::io::Write;
            let mut temp =
                tempfile::NamedTempFile::new_in(path.parent().ok_or(ConfigError::NoConfigDir)?)?;
            temp.write_all(contents.as_bytes())?;
            temp.persist(path).map_err(|err| err.error)?;
        } else {
            std::fs::write(path, contents)?;
        }
        Ok(())
    }
}

/// Production roots may live on external volumes. Exclude OS trees and the
/// whole home directory regardless of where Menubar stores its configuration.
fn unsafe_main_root(local: &Path) -> bool {
    let system_dirs = [
        "/System",
        "/Library",
        "/Applications",
        "/usr",
        "/bin",
        "/sbin",
        "/lib",
        "/lib64",
        "/etc",
        "/private/etc",
        "/dev",
        "/proc",
        "/sys",
        "/boot",
        "/run",
        "/var/db",
        "/private/var/db",
    ];
    local.parent().is_none()
        || local
            .iter()
            .any(|part| part == ".filen.trash.local" || part == ".filen-sync-trash")
        || dirs::home_dir()
            .and_then(|dir| dir.canonicalize().ok())
            .is_some_and(|home| home.starts_with(local))
        || system_dirs.iter().any(|root| local.starts_with(root))
}

/// Compare an existing, canonical test folder with a possibly new application
/// or classic folder. Resolve the existing prefix so symlink aliases compare equal.
fn directories_overlap(local: &Path, other: &Path) -> Result<bool, ConfigError> {
    let ancestor = other
        .ancestors()
        .find(|path| path.exists())
        .ok_or_else(|| {
            ConfigError::InvalidRustPair(rust_i18n::t!("config.unresolved").to_string())
        })?;
    let other = ancestor
        .canonicalize()?
        .join(other.strip_prefix(ancestor).expect("path ancestor"));
    Ok(local.starts_with(&other) || other.starts_with(local))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classic_is_the_default_for_new_and_existing_configs() {
        assert_eq!(Config::default().backend, CliBackend::Classic);
        let json =
            r#"{"localPath":"/classic","remotePath":"/","syncMode":"twoWay","autoStart":true}"#;
        let classic = serde_json::from_str::<Config>(json).unwrap();
        assert_eq!(classic.backend, CliBackend::Classic);
        assert!(!classic.rust_migrate_classic_pair);
        assert_eq!(classic.sync_paths().unwrap(), (Path::new("/classic"), "/"));
        assert!(serde_json::from_value::<CliBackend>("typo".into()).is_err());
    }

    #[test]
    fn migration_requires_explicit_rust_main_configuration_even_for_classic() {
        let home = tempfile::tempdir().unwrap();
        let root = home.path().join("must-remain-missing");
        let mut config = Config {
            rust_migrate_classic_pair: true,
            local_path: root.clone(),
            ..Config::default()
        };
        assert!(config.ensure_sync_folder().is_err());
        assert!(!root.exists());
        config.backend = CliBackend::Rust;
        assert!(config.sync_paths().is_err());
        config.rust_use_main_pair = true;
        assert!(config.sync_paths().is_ok());
        config.rust_pair = Some(RustPair {
            local_path: root,
            remote_path: "/extra".into(),
        });
        assert!(config.sync_paths().is_err());
    }

    #[test]
    fn selecting_rust_writes_only_the_explicit_test_pair() {
        let tmp = tempfile::tempdir().unwrap();
        let local = tmp.path().join("classic");
        let beta = tmp.path().join("beta");
        std::fs::create_dir(&local).unwrap();
        std::fs::create_dir(&beta).unwrap();
        let mut config = Config {
            backend: CliBackend::Rust,
            local_path: local.clone(),
            ignore: vec!["*.log".into()],
            ..Config::default()
        };
        let pairs = tmp.path().join("syncPairs.json");
        assert!(config.write_sync_pairs_to(&pairs).is_err());
        assert!(!pairs.exists());
        config.rust_pair = Some(RustPair {
            local_path: beta.clone(),
            remote_path: "/trial".into(),
        });
        config.write_sync_pairs_to(&pairs).unwrap();
        let output: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&pairs).unwrap()).unwrap();
        assert_eq!(output[0]["local"], beta.to_str().unwrap());
        assert_eq!(output[0]["remote"], "/trial");
        assert_eq!(output[0]["ignore"][0], "*.log");
        config.backend = CliBackend::Classic;
        assert_eq!(config.sync_paths().unwrap(), (local.as_path(), "/"));
    }

    #[cfg(unix)]
    #[test]
    fn experimental_pair_rejects_overlaps_and_drive_root() {
        let tmp = tempfile::tempdir().unwrap();
        let classic = tmp.path().join("classic");
        let nested = classic.join("nested");
        std::fs::create_dir_all(&nested).unwrap();
        let alias = tmp.path().join("alias");
        std::os::unix::fs::symlink(&classic, &alias).unwrap();
        let beta = tmp.path().join("beta");
        std::fs::create_dir(&beta).unwrap();
        for (path, remote) in [
            (&classic, "/test"),
            (&nested, "/test"),
            (&alias, "/test"),
            (&tmp.path().to_path_buf(), "/test"),
            (&beta, "/"),
            (&beta, "/test/.."),
        ] {
            let config = Config {
                backend: CliBackend::Rust,
                local_path: classic.clone(),
                rust_pair: Some(RustPair {
                    local_path: path.clone(),
                    remote_path: remote.into(),
                }),
                ..Config::default()
            };
            assert!(config.ensure_sync_folder().is_err(), "{path:?} {remote}");
        }
    }

    #[test]
    fn config_name_is_a_fixed_selector() {
        assert_eq!(config_file_name(None).unwrap(), "config.json");
        assert_eq!(
            config_file_name(Some(OsStr::new("rust-main"))).unwrap(),
            "config.rust-main.json"
        );
        for invalid in ["", "main", "../config", "/tmp/config.json"] {
            assert!(config_file_name(Some(OsStr::new(invalid))).is_err());
        }
    }

    #[test]
    fn main_pair_requires_an_existing_dedicated_root_and_unambiguous_scope() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("main");
        std::fs::create_dir(&folder).unwrap();
        let mut config = Config {
            backend: CliBackend::Rust,
            rust_use_main_pair: true,
            local_path: folder.clone(),
            remote_path: "/".into(),
            ..Config::default()
        };
        assert_eq!(config.ensure_sync_folder().unwrap(), folder);
        for remote in ["", "relative", "///", "/../main", "/.filen/private"] {
            config.remote_path = remote.into();
            assert!(config.ensure_sync_folder().is_err(), "accepted {remote}");
        }
        config.remote_path = "/Projects".into();
        assert!(config.ensure_sync_folder().is_ok());
        for local in [
            temp.path().join("missing"),
            folder.join(".."),
            PathBuf::from("/"),
            PathBuf::from("/usr"),
            dirs::home_dir().unwrap(),
        ] {
            config.local_path = local.clone();
            assert!(config.ensure_sync_folder().is_err(), "accepted {local:?}");
        }
        let trash = folder.join(".filen-sync-trash");
        std::fs::create_dir(&trash).unwrap();
        config.local_path = trash;
        assert!(config.ensure_sync_folder().is_err());
        config.local_path = folder.clone();
        config.rust_pair = Some(RustPair {
            local_path: folder,
            remote_path: "/test".into(),
        });
        assert!(config.sync_paths().is_err());
    }

    // ==================== SyncMode tests ====================

    #[test]
    fn test_sync_mode_default() {
        assert_eq!(SyncMode::default(), SyncMode::TwoWay);
    }

    #[test]
    fn test_sync_mode_as_str() {
        assert_eq!(SyncMode::TwoWay.as_str(), "twoWay");
        assert_eq!(SyncMode::LocalToCloud.as_str(), "localToCloud");
        assert_eq!(SyncMode::CloudToLocal.as_str(), "cloudToLocal");
        assert_eq!(SyncMode::LocalBackup.as_str(), "localBackup");
        assert_eq!(SyncMode::CloudBackup.as_str(), "cloudBackup");
    }

    #[test]
    fn test_sync_mode_from_str() {
        assert_eq!(SyncMode::from_str("twoWay").unwrap(), SyncMode::TwoWay);
        assert_eq!(
            SyncMode::from_str("localToCloud").unwrap(),
            SyncMode::LocalToCloud
        );
        assert_eq!(
            SyncMode::from_str("cloudToLocal").unwrap(),
            SyncMode::CloudToLocal
        );
        assert_eq!(
            SyncMode::from_str("localBackup").unwrap(),
            SyncMode::LocalBackup
        );
        assert_eq!(
            SyncMode::from_str("cloudBackup").unwrap(),
            SyncMode::CloudBackup
        );
    }

    #[test]
    fn test_sync_mode_from_str_invalid() {
        let result = SyncMode::from_str("invalid");
        assert!(result.is_err());
        assert!(matches!(
            result.unwrap_err(),
            ConfigError::InvalidSyncMode(_)
        ));
    }

    #[test]
    fn test_sync_mode_display() {
        assert_eq!(format!("{}", SyncMode::TwoWay), "twoWay");
        assert_eq!(format!("{}", SyncMode::LocalToCloud), "localToCloud");
    }

    #[test]
    fn test_sync_mode_serde_roundtrip() {
        let mode = SyncMode::LocalBackup;
        let json = serde_json::to_string(&mode).unwrap();
        assert_eq!(json, "\"localBackup\"");
        let deserialized: SyncMode = serde_json::from_str(&json).unwrap();
        assert_eq!(deserialized, mode);
    }

    // ==================== LogLevel tests ====================

    #[test]
    fn test_log_level_default() {
        assert_eq!(LogLevel::default(), LogLevel::Info);
    }

    #[test]
    fn test_log_level_as_str() {
        assert_eq!(LogLevel::Trace.as_str(), "trace");
        assert_eq!(LogLevel::Debug.as_str(), "debug");
        assert_eq!(LogLevel::Info.as_str(), "info");
        assert_eq!(LogLevel::Warn.as_str(), "warn");
        assert_eq!(LogLevel::Error.as_str(), "error");
    }

    #[test]
    fn test_log_level_from_str() {
        assert_eq!(LogLevel::from_str("trace").unwrap(), LogLevel::Trace);
        assert_eq!(LogLevel::from_str("debug").unwrap(), LogLevel::Debug);
        assert_eq!(LogLevel::from_str("info").unwrap(), LogLevel::Info);
        assert_eq!(LogLevel::from_str("warn").unwrap(), LogLevel::Warn);
        assert_eq!(LogLevel::from_str("error").unwrap(), LogLevel::Error);
    }

    #[test]
    fn test_log_level_from_str_case_insensitive() {
        assert_eq!(LogLevel::from_str("DEBUG").unwrap(), LogLevel::Debug);
        assert_eq!(LogLevel::from_str("Info").unwrap(), LogLevel::Info);
        assert_eq!(LogLevel::from_str("WARN").unwrap(), LogLevel::Warn);
    }

    #[test]
    fn test_log_level_from_str_invalid() {
        let result = LogLevel::from_str("invalid");
        assert!(result.is_err());
        assert!(matches!(
            result.unwrap_err(),
            ConfigError::InvalidLogLevel(_)
        ));
    }

    #[test]
    fn test_log_level_to_level_filter() {
        assert_eq!(LogLevel::Trace.to_level_filter(), log::LevelFilter::Trace);
        assert_eq!(LogLevel::Debug.to_level_filter(), log::LevelFilter::Debug);
        assert_eq!(LogLevel::Info.to_level_filter(), log::LevelFilter::Info);
        assert_eq!(LogLevel::Warn.to_level_filter(), log::LevelFilter::Warn);
        assert_eq!(LogLevel::Error.to_level_filter(), log::LevelFilter::Error);
    }

    #[test]
    fn test_log_level_serde_roundtrip() {
        let level = LogLevel::Debug;
        let json = serde_json::to_string(&level).unwrap();
        assert_eq!(json, "\"debug\"");
        let deserialized: LogLevel = serde_json::from_str(&json).unwrap();
        assert_eq!(deserialized, level);
    }

    // ==================== Default values tests ====================

    #[test]
    fn test_config_default_sync_mode() {
        let config = Config::default();
        assert_eq!(config.sync_mode, SyncMode::TwoWay);
    }

    #[test]
    fn test_config_default_remote_path() {
        let config = Config::default();
        assert_eq!(config.remote_path, "/");
    }

    #[test]
    fn test_config_default_auto_start() {
        let config = Config::default();
        assert!(config.auto_start);
    }

    #[test]
    fn test_config_default_locale_is_none() {
        let config = Config::default();
        assert!(config.locale.is_none());
    }

    #[test]
    fn test_config_default_logging_enabled_is_false() {
        let config = Config::default();
        assert!(!config.logging_enabled);
    }

    #[test]
    fn test_config_default_log_level_is_none() {
        let config = Config::default();
        assert!(config.log_level.is_none());
    }

    #[test]
    fn test_config_default_local_path_ends_with_filen() {
        let config = Config::default();
        assert!(config.local_path.ends_with("Filen"));
    }

    // ==================== Serialization tests ====================

    #[test]
    fn test_config_serde_roundtrip() {
        let config = Config {
            backend: CliBackend::Classic,
            rust_pair: None,
            rust_use_main_pair: false,
            rust_migrate_classic_pair: false,
            local_path: PathBuf::from("/home/user/MySyncFolder"),
            remote_path: "/Documents".to_string(),
            sync_mode: SyncMode::LocalToCloud,
            auto_start: false,
            locale: Some("de".to_string()),
            logging_enabled: true,
            log_level: Some(LogLevel::Debug),
            ignore: vec!["*.tmp".to_string(), "node_modules".to_string()],
            exclude_dot_files: true,
        };

        let json = serde_json::to_string(&config).unwrap();
        let deserialized: Config = serde_json::from_str(&json).unwrap();

        assert_eq!(deserialized.local_path, config.local_path);
        assert_eq!(deserialized.remote_path, config.remote_path);
        assert_eq!(deserialized.sync_mode, config.sync_mode);
        assert_eq!(deserialized.auto_start, config.auto_start);
        assert_eq!(deserialized.locale, config.locale);
        assert_eq!(deserialized.logging_enabled, config.logging_enabled);
        assert_eq!(deserialized.log_level, config.log_level);
        assert_eq!(deserialized.ignore, config.ignore);
        assert_eq!(deserialized.exclude_dot_files, config.exclude_dot_files);
    }

    #[test]
    fn test_config_camel_case_serialization() {
        let config = Config {
            backend: CliBackend::Classic,
            rust_pair: None,
            rust_use_main_pair: false,
            rust_migrate_classic_pair: false,
            local_path: PathBuf::from("/test"),
            remote_path: "/".to_string(),
            sync_mode: SyncMode::TwoWay,
            auto_start: true,
            locale: None,
            logging_enabled: false,
            log_level: None,
            ignore: vec!["Photos".to_string()],
            exclude_dot_files: true,
        };

        let json = serde_json::to_string(&config).unwrap();

        // Should use camelCase in JSON
        assert!(json.contains("localPath"));
        assert!(json.contains("remotePath"));
        assert!(json.contains("syncMode"));
        assert!(json.contains("autoStart"));
        assert!(json.contains("loggingEnabled"));
        assert!(json.contains("excludeDotFiles"));

        // Should NOT contain snake_case
        assert!(!json.contains("local_path"));
        assert!(!json.contains("remote_path"));
        assert!(!json.contains("sync_mode"));
        assert!(!json.contains("auto_start"));
        assert!(!json.contains("logging_enabled"));
        assert!(!json.contains("exclude_dot_files"));
    }

    #[test]
    fn test_config_locale_skipped_when_none() {
        let config = Config {
            backend: CliBackend::Classic,
            rust_pair: None,
            rust_use_main_pair: false,
            rust_migrate_classic_pair: false,
            local_path: PathBuf::from("/test"),
            remote_path: "/".to_string(),
            sync_mode: SyncMode::TwoWay,
            auto_start: true,
            locale: None,
            logging_enabled: false,
            log_level: None,
            ignore: Vec::new(),
            exclude_dot_files: false,
        };

        let json = serde_json::to_string(&config).unwrap();
        assert!(!json.contains("locale"));
    }

    #[test]
    fn test_config_locale_included_when_some() {
        let config = Config {
            backend: CliBackend::Classic,
            rust_pair: None,
            rust_use_main_pair: false,
            rust_migrate_classic_pair: false,
            local_path: PathBuf::from("/test"),
            remote_path: "/".to_string(),
            sync_mode: SyncMode::TwoWay,
            auto_start: true,
            locale: Some("en".to_string()),
            logging_enabled: false,
            log_level: None,
            ignore: Vec::new(),
            exclude_dot_files: false,
        };

        let json = serde_json::to_string(&config).unwrap();
        assert!(json.contains("\"locale\":\"en\""));
    }

    #[test]
    fn test_config_deserialize_from_camel_case() {
        let json = r#"{
            "localPath": "/Users/test/Filen",
            "remotePath": "/Backup",
            "syncMode": "cloudToLocal",
            "autoStart": false
        }"#;

        let config: Config = serde_json::from_str(json).unwrap();
        assert_eq!(config.local_path, PathBuf::from("/Users/test/Filen"));
        assert_eq!(config.remote_path, "/Backup");
        assert_eq!(config.sync_mode, SyncMode::CloudToLocal);
        assert!(!config.auto_start);
        assert!(config.locale.is_none());
    }

    #[test]
    fn test_config_deserialize_invalid_sync_mode_fails() {
        let json = r#"{
            "localPath": "/Users/test/Filen",
            "remotePath": "/",
            "syncMode": "invalidMode",
            "autoStart": true
        }"#;

        let result: Result<Config, _> = serde_json::from_str(json);
        assert!(result.is_err());
    }

    #[test]
    fn test_config_deserialize_invalid_log_level_fails() {
        let json = r#"{
            "localPath": "/Users/test/Filen",
            "remotePath": "/",
            "syncMode": "twoWay",
            "autoStart": true,
            "loggingEnabled": true,
            "logLevel": "invalid"
        }"#;

        let result: Result<Config, _> = serde_json::from_str(json);
        assert!(result.is_err());
    }

    // ==================== File I/O tests with tempfile ====================

    #[test]
    fn test_config_save_and_load_with_tempdir() {
        // Create a temporary directory
        let temp_dir = tempfile::tempdir().unwrap();
        let config_dir = temp_dir.path().join("filen-menubar");
        std::fs::create_dir_all(&config_dir).unwrap();
        let config_path = config_dir.join("config.json");

        // Create a config with custom values
        let original_config = Config {
            backend: CliBackend::Classic,
            rust_pair: None,
            rust_use_main_pair: false,
            rust_migrate_classic_pair: false,
            local_path: PathBuf::from("/custom/sync/path"),
            remote_path: "/MyFolder".to_string(),
            sync_mode: SyncMode::LocalBackup,
            auto_start: false,
            locale: Some("fr".to_string()),
            logging_enabled: true,
            log_level: Some(LogLevel::Debug),
            ignore: vec!["*.log".to_string()],
            exclude_dot_files: true,
        };

        // Save directly to temp path
        let contents = serde_json::to_string_pretty(&original_config).unwrap();
        std::fs::write(&config_path, contents).unwrap();

        // Load from temp path
        let loaded_contents = std::fs::read_to_string(&config_path).unwrap();
        let loaded_config: Config = serde_json::from_str(&loaded_contents).unwrap();

        assert_eq!(loaded_config.local_path, original_config.local_path);
        assert_eq!(loaded_config.remote_path, original_config.remote_path);
        assert_eq!(loaded_config.sync_mode, original_config.sync_mode);
        assert_eq!(loaded_config.auto_start, original_config.auto_start);
        assert_eq!(loaded_config.locale, original_config.locale);

        // Cleanup is automatic when temp_dir goes out of scope
    }

    #[test]
    fn test_ensure_sync_folder_creates_directory() {
        let temp_dir = tempfile::tempdir().unwrap();
        let sync_path = temp_dir.path().join("new_sync_folder");

        let config = Config {
            backend: CliBackend::Classic,
            rust_pair: None,
            rust_use_main_pair: false,
            rust_migrate_classic_pair: false,
            local_path: sync_path.clone(),
            remote_path: "/".to_string(),
            sync_mode: SyncMode::TwoWay,
            auto_start: true,
            locale: None,
            logging_enabled: false,
            log_level: None,
            ignore: Vec::new(),
            exclude_dot_files: false,
        };

        // Directory should not exist yet
        assert!(!sync_path.exists());

        // ensure_sync_folder should create it
        let result = config.ensure_sync_folder();
        assert!(result.is_ok());
        assert!(sync_path.exists());
        assert!(sync_path.is_dir());
    }

    #[test]
    fn test_ensure_sync_folder_idempotent() {
        let temp_dir = tempfile::tempdir().unwrap();
        let sync_path = temp_dir.path().join("existing_folder");
        std::fs::create_dir_all(&sync_path).unwrap();

        let config = Config {
            backend: CliBackend::Classic,
            rust_pair: None,
            rust_use_main_pair: false,
            rust_migrate_classic_pair: false,
            local_path: sync_path.clone(),
            remote_path: "/".to_string(),
            sync_mode: SyncMode::TwoWay,
            auto_start: true,
            locale: None,
            logging_enabled: false,
            log_level: None,
            ignore: Vec::new(),
            exclude_dot_files: false,
        };

        // Should succeed even if directory already exists
        let result = config.ensure_sync_folder();
        assert!(result.is_ok());
        assert!(sync_path.exists());
    }

    // ==================== Ignore pattern tests ====================

    #[test]
    fn test_config_default_ignore_is_empty() {
        let config = Config::default();
        assert!(config.ignore.is_empty());
    }

    #[test]
    fn test_config_default_exclude_dot_files_is_false() {
        let config = Config::default();
        assert!(!config.exclude_dot_files);
    }

    #[test]
    fn test_config_ignore_skipped_when_empty() {
        let config = Config::default();
        let json = serde_json::to_string(&config).unwrap();
        assert!(!json.contains("ignore"));
    }

    #[test]
    fn test_config_backward_compatibility_without_ignore() {
        // Old config without ignore fields should deserialize with defaults
        let json = r#"{
            "localPath": "/Users/test/Filen",
            "remotePath": "/",
            "syncMode": "twoWay",
            "autoStart": true
        }"#;

        let config: Config = serde_json::from_str(json).unwrap();
        assert!(config.ignore.is_empty());
        assert!(!config.exclude_dot_files);
    }

    #[test]
    fn test_config_with_ignore_patterns() {
        let json = r#"{
            "localPath": "/Users/test/Filen",
            "remotePath": "/",
            "syncMode": "twoWay",
            "autoStart": true,
            "ignore": ["Photos", "*.tmp", "node_modules"],
            "excludeDotFiles": true
        }"#;

        let config: Config = serde_json::from_str(json).unwrap();
        assert_eq!(config.ignore.len(), 3);
        assert!(config.ignore.contains(&"Photos".to_string()));
        assert!(config.ignore.contains(&"*.tmp".to_string()));
        assert!(config.ignore.contains(&"node_modules".to_string()));
        assert!(config.exclude_dot_files);
    }

    #[test]
    fn test_sync_pair_serialization() {
        let pair = SyncPair {
            local: "/home/user/Filen".to_string(),
            remote: "/".to_string(),
            sync_mode: SyncMode::TwoWay,
            alias: Some("main".to_string()),
            disable_local_trash: false,
            ignore: vec!["*.log".to_string(), "Photos".to_string()],
            exclude_dot_files: true,
        };

        let json = serde_json::to_string_pretty(&[pair]).unwrap();
        assert!(json.contains("\"local\""));
        assert!(json.contains("\"remote\""));
        assert!(json.contains("\"syncMode\""));
        assert!(json.contains("\"alias\""));
        assert!(json.contains("\"ignore\""));
        assert!(json.contains("\"excludeDotFiles\""));
        // disableLocalTrash should be skipped when false
        assert!(!json.contains("disableLocalTrash"));
    }

    #[test]
    fn test_sync_pair_skips_empty_ignore() {
        let pair = SyncPair {
            local: "/home/user/Filen".to_string(),
            remote: "/".to_string(),
            sync_mode: SyncMode::TwoWay,
            alias: None,
            disable_local_trash: false,
            ignore: Vec::new(),
            exclude_dot_files: false,
        };

        let json = serde_json::to_string(&pair).unwrap();
        // Empty vectors and false booleans should be skipped
        assert!(!json.contains("ignore"));
        assert!(!json.contains("excludeDotFiles"));
        assert!(!json.contains("disableLocalTrash"));
        assert!(!json.contains("alias"));
    }
}
