//! Opt-in file logging across app launches, bounded to three 1 MiB files.

use crate::config::LogLevel;
use jiff::Zoned;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

const LOG_FILES: [&str; 3] = ["filen.log", "filen.log.1", "filen.log.2"];
const MAX_LOG_BYTES: usize = 1024 * 1024;

/// Get the platform-specific log directory
pub fn get_log_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        dirs::home_dir()
            .map(|h| h.join("Library/Logs/io.filen.menubar"))
            .unwrap_or_else(|| PathBuf::from("/tmp/filen-menubar/logs"))
    }

    #[cfg(target_os = "linux")]
    {
        dirs::data_local_dir()
            .map(|d| d.join("filen-menubar/logs"))
            .unwrap_or_else(|| {
                dirs::home_dir()
                    .map(|h| h.join(".local/share/filen-menubar/logs"))
                    .unwrap_or_else(|| PathBuf::from("/tmp/filen-menubar/logs"))
            })
    }

    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        dirs::data_local_dir()
            .map(|d| d.join("filen-menubar/logs"))
            .unwrap_or_else(|| PathBuf::from("./logs"))
    }
}

// Both launchers use the same directory. Lock it across the size check,
// rotation and append so neither process writes to a renamed log. Don't let
// a suspended launcher block app startup or sync updates indefinitely.
fn lock_log_dir(dir: &Path) -> io::Result<File> {
    let mut options = File::options();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW);
    }
    let lock = options.read(true).open(dir)?;
    for _ in 0..20 {
        match lock.try_lock() {
            Ok(()) => return Ok(lock),
            Err(std::fs::TryLockError::WouldBlock) => {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            Err(std::fs::TryLockError::Error(error)) => return Err(error),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::WouldBlock,
        "Log directory is busy",
    ))
}

fn open_log(dir: &Path, name: &str) -> io::Result<File> {
    let path = dir.join(name);
    let mut options = File::options();
    options.read(true).append(true).create(name == LOG_FILES[0]);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let mut file = options.open(&path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        return Err(io::Error::other("Expected a regular log file"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        if metadata.nlink() != 1 {
            return Err(io::Error::other("Refusing to write a hard-linked log file"));
        }
        if metadata.mode() & 0o077 != 0 {
            file.set_permissions(fs::Permissions::from_mode(0o600))?;
        }
    }

    // Older versions could leave an arbitrarily large file. Keep its newest
    // bytes, replacing the original only after the bounded copy is ready.
    if metadata.len() > MAX_LOG_BYTES as u64 {
        file.seek(SeekFrom::End(-(MAX_LOG_BYTES as i64)))?;
        let mut tail = vec![0; MAX_LOG_BYTES];
        file.read_exact(&mut tail)?;
        let tail = String::from_utf8_lossy(&tail);
        let start = tail.ceil_char_boundary(tail.len().saturating_sub(MAX_LOG_BYTES));
        let mut copy = tempfile::NamedTempFile::new_in(dir)?;
        copy.write_all(&tail.as_bytes()[start..])?;
        return copy.persist(path).map_err(|error| error.error);
    }
    Ok(file)
}

fn prepare_logs(dir: &Path) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let _lock = lock_log_dir(dir)?;
    for name in LOG_FILES {
        match open_log(dir, name) {
            Ok(_) => {}
            Err(error) if name != LOG_FILES[0] && error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

fn append_record(dir: &Path, mut line: String) -> io::Result<()> {
    const TRUNCATED: &str = "… [truncated]";
    if line.len() >= MAX_LOG_BYTES {
        line.truncate(line.floor_char_boundary(MAX_LOG_BYTES - TRUNCATED.len() - 1));
        line.push_str(TRUNCATED);
    }
    line.push('\n');

    let _lock = lock_log_dir(dir)?;
    let [active, previous, oldest] = LOG_FILES;
    let mut file = open_log(dir, active)?;
    if file.metadata()?.len() > (MAX_LOG_BYTES - line.len()) as u64 {
        match fs::rename(dir.join(previous), dir.join(oldest)) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        fs::rename(dir.join(active), dir.join(previous))?;
        file = open_log(dir, active)?;
    }
    file.write_all(line.as_bytes())
}

// Rotate between complete records, never between formatter writes.
fn file_output(dir: PathBuf) -> fern::Output {
    fern::Output::call(move |record| {
        if let Err(error) = append_record(&dir, record.args().to_string()) {
            let _ = writeln!(io::stderr(), "Failed to write Filen Menubar log: {error}");
        }
    })
}

/// Resolve the effective log level: the RUST_LOG environment variable takes
/// precedence over the configured level
fn resolve_level(log_level: Option<LogLevel>) -> log::LevelFilter {
    use std::str::FromStr;
    std::env::var("RUST_LOG")
        .ok()
        .and_then(|s| LogLevel::from_str(&s).ok())
        .map(LogLevel::to_level_filter)
        .unwrap_or_else(|| log_level.unwrap_or_default().to_level_filter())
}

/// Shared dispatcher setup: log format and noisy-dependency filters
fn base_dispatch(level: log::LevelFilter) -> fern::Dispatch {
    fern::Dispatch::new()
        .format(|out, message, record| {
            out.finish(format_args!(
                "[{} {} {}] {}",
                Zoned::now().strftime("%Y-%m-%d %H:%M:%S"),
                record.level(),
                record.target(),
                message
            ))
        })
        .level(level)
        // Filter out noisy dependencies
        .level_for("tao", log::LevelFilter::Warn)
        .level_for("mio", log::LevelFilter::Warn)
        .level_for("tokio", log::LevelFilter::Warn)
}

/// Initialize logging
///
/// When `logging_enabled` is true, logs to both file and console.
/// When false, logs only to console (no file created).
/// `RUST_LOG` overrides the configured level in both modes.
///
/// Returns the path to the log file on success (or placeholder if disabled).
pub fn init_logging(
    logging_enabled: bool,
    log_level: Option<LogLevel>,
) -> Result<PathBuf, fern::InitError> {
    let level = resolve_level(log_level);

    // If logging is disabled, only log to console
    if !logging_enabled {
        return init_console_only(level);
    }

    let log_dir = get_log_dir();

    if let Err(e) = prepare_logs(&log_dir) {
        let _ = writeln!(
            io::stderr(),
            "Failed to prepare log files in {log_dir:?}: {e}"
        );
        return init_console_only(level);
    }

    let log_file = log_dir.join(LOG_FILES[0]);

    base_dispatch(level)
        .chain(file_output(log_dir))
        .chain(std::io::stdout())
        .apply()?;

    Ok(log_file)
}

/// Fallback: console-only logging if file logging is disabled or fails
fn init_console_only(level: log::LevelFilter) -> Result<PathBuf, fern::InitError> {
    base_dispatch(level).chain(std::io::stdout()).apply()?;

    // Return a placeholder path
    Ok(PathBuf::from("(console only)"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_get_log_dir_not_empty() {
        let log_dir = get_log_dir();
        assert!(!log_dir.as_os_str().is_empty());
    }

    #[test]
    fn restart_preserves_prior_errors() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        for (level, message) in [
            (log::Level::Error, "sync failed"),
            (log::Level::Info, "restarted"),
        ] {
            prepare_logs(dir).unwrap();
            let (_, logger) = base_dispatch(log::LevelFilter::Info)
                .chain(file_output(dir.to_owned()))
                .into_log();
            logger.log(
                &log::Record::builder()
                    .level(level)
                    .target("test")
                    .args(format_args!("{message}"))
                    .build(),
            );
        }
        let contents = fs::read_to_string(dir.join("filen.log")).unwrap();
        let mut lines = contents.lines();
        assert!(lines.next().unwrap().ends_with("ERROR test] sync failed"));
        assert!(lines.next().unwrap().ends_with("INFO test] restarted"));
    }

    #[test]
    fn rotates_during_a_session_and_discards_only_the_oldest_log() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        prepare_logs(dir).unwrap();
        fs::write(dir.join("other.log"), "keep").unwrap();
        for marker in ["a", "b", "c", "d"] {
            append_record(dir, marker.repeat(MAX_LOG_BYTES - 1)).unwrap();
        }
        for (name, marker) in LOG_FILES.into_iter().zip(["d", "c", "b"]) {
            let contents = fs::read_to_string(dir.join(name)).unwrap();
            assert_eq!(contents.len(), MAX_LOG_BYTES);
            assert!(contents.starts_with(marker));
            assert!(contents.ends_with('\n'));
        }
        assert_eq!(fs::read_to_string(dir.join("other.log")).unwrap(), "keep");
        assert_eq!(fs::read_dir(dir).unwrap().count(), 4);
    }

    #[test]
    fn a_stalled_writer_does_not_block_logging_forever() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let guard = lock_log_dir(dir).unwrap();
        let error = append_record(dir, "busy".into()).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::WouldBlock);
        drop(guard);
        append_record(dir, "available".into()).unwrap();
    }

    #[test]
    fn concurrent_launchers_share_the_size_limit_without_splitting_records() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        std::thread::scope(|scope| {
            for marker in ["a", "b"] {
                scope.spawn(move || {
                    prepare_logs(dir).unwrap();
                    for _ in 0..8 {
                        append_record(dir, marker.repeat(MAX_LOG_BYTES / 8 - 1)).unwrap();
                    }
                });
            }
        });
        for name in &LOG_FILES[..2] {
            let contents = fs::read_to_string(dir.join(name)).unwrap();
            assert_eq!(contents.len(), MAX_LOG_BYTES);
            assert_eq!(contents.lines().count(), 8);
            assert!(contents
                .lines()
                .all(|line| line.len() == MAX_LOG_BYTES / 8 - 1));
        }
    }

    #[test]
    fn bounds_legacy_files_and_oversized_records_on_utf8_boundaries() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let oversized = "界".repeat(MAX_LOG_BYTES / 3 + 50);
        fs::write(dir.join("filen.log"), format!("{oversized}last error\n")).unwrap();
        prepare_logs(dir).unwrap();
        append_record(dir, oversized).unwrap();
        let old = fs::read_to_string(dir.join("filen.log.1")).unwrap();
        assert!(old.len() <= MAX_LOG_BYTES);
        assert!(old.ends_with("last error\n"));
        let new = fs::read_to_string(dir.join("filen.log")).unwrap();
        assert!(new.len() <= MAX_LOG_BYTES);
        assert!(new.ends_with("… [truncated]\n"));
    }

    #[cfg(unix)]
    #[test]
    fn refuses_linked_logs_without_modifying_the_target() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let other = dir.join("other");
        fs::write(&other, "keep").unwrap();
        let active = dir.join("filen.log");
        std::os::unix::fs::symlink(&other, &active).unwrap();
        assert!(prepare_logs(dir).is_err());
        fs::remove_file(&active).unwrap();
        fs::hard_link(&other, &active).unwrap();
        assert!(prepare_logs(dir).is_err());
        assert_eq!(fs::read_to_string(other).unwrap(), "keep");
    }
}
