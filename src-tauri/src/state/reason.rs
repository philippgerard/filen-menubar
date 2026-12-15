//! Diagnostics shown in the tray. CLI output can contain private paths, URLs
//! and account details. Only pass known causes and numeric codes to the UI.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncReason {
    PermissionDenied,
    StorageFull,
    QuotaExceeded,
    ReadOnly,
    MissingPath,
    UnsafeRoot,
    DatabaseLocked,
    TimedOut,
    RemoteUnavailable,
    Authentication,
    SessionCheck,
    WriterBusy,
    PairSetup,
    IgnoreRules,
    Baseline,
    StartFailed,
    Exited(i32),
    SystemError(u16),
    Stopped,
    InvalidRecord,
    PassFailed,
    ActionFailed,
    ResolveFailed,
    Refused,
    Interrupted,
    InputRequired,
    Conflict,
    DeletionsHeld,
    Unsyncable,
    MovedAside,
    Paused,
    LocalWatch,
    RemoteWatch,
    WatchFailed,
}

impl SyncReason {
    /// Prefer a specific diagnosis to the event's generic description.
    pub(crate) fn from_message(message: &str, fallback: Self) -> Self {
        let message = message.to_ascii_lowercase();
        let has = |parts: &[&str]| parts.iter().any(|part| message.contains(part));
        if has(&[
            "permission denied",
            "permissiondenied",
            "operation not permitted",
            "eacces",
            "eperm",
        ]) {
            Self::PermissionDenied
        } else if has(&[
            "quota exceeded",
            "over quota",
            "edquot",
            "account's storage is full",
            "maxstoragereached",
            "max_storage_reached",
        ]) {
            Self::QuotaExceeded
        } else if has(&[
            "no space left",
            "disk full",
            "disk is full",
            "enospc",
            "storagefull",
        ]) {
            Self::StorageFull
        } else if has(&["read-only file system", "erofs"]) {
            Self::ReadOnly
        } else if has(&[
            "no such file or directory",
            "file not found",
            "folder not found",
            "filenotfound",
            "foldernotfound",
            "enoent",
        ]) {
            Self::MissingPath
        } else if has(&["unsafe root", "unsafe_root"]) {
            Self::UnsafeRoot
        } else if has(&["database is locked", "database is busy", "sqlite_busy"]) {
            Self::DatabaseLocked
        } else if has(&[
            "not logged in",
            "unauthenticated",
            "authentication failed",
            "session expired",
            "no longer accepts this session",
        ]) {
            Self::Authentication
        } else if has(&["the remote could not be reached or is unavailable"]) {
            Self::RemoteUnavailable
        } else if has(&["required sync rules", "migration rules changed"]) {
            Self::IgnoreRules
        } else if has(&["completed sync pair", "sync baseline"]) {
            Self::Baseline
        } else if has(&["timed out", "timeout", "timedout"]) {
            Self::TimedOut
        } else if let Some(code) = message
            .split_once("os error ")
            .and_then(|(_, suffix)| suffix.split(|c: char| !c.is_ascii_digit()).next())
            .and_then(|code| code.parse().ok())
        {
            Self::SystemError(code)
        } else {
            fallback
        }
    }

    pub fn hint(self) -> String {
        match self {
            Self::PermissionDenied => rust_i18n::t!("sync_reason.permission"),
            Self::StorageFull => rust_i18n::t!("sync_reason.storage_full"),
            Self::QuotaExceeded => rust_i18n::t!("sync_reason.quota"),
            Self::ReadOnly => rust_i18n::t!("sync_reason.read_only"),
            Self::MissingPath => rust_i18n::t!("sync_reason.missing_path"),
            Self::UnsafeRoot => rust_i18n::t!("sync_reason.unsafe_root"),
            Self::DatabaseLocked => rust_i18n::t!("sync_reason.database_locked"),
            Self::TimedOut => rust_i18n::t!("sync_reason.timed_out"),
            Self::RemoteUnavailable => rust_i18n::t!("sync_reason.remote_unavailable"),
            Self::Authentication => rust_i18n::t!("sync_reason.authentication"),
            Self::SessionCheck => rust_i18n::t!("sync_reason.session_check"),
            Self::WriterBusy => rust_i18n::t!("sync_reason.writer_busy"),
            Self::PairSetup => rust_i18n::t!("sync_reason.pair_setup"),
            Self::IgnoreRules => rust_i18n::t!("sync_reason.ignore_rules"),
            Self::Baseline => rust_i18n::t!("sync_reason.baseline"),
            Self::StartFailed => rust_i18n::t!("sync_reason.start_failed"),
            Self::Exited(code) => rust_i18n::t!("sync_reason.exited", code = code),
            Self::SystemError(code) => rust_i18n::t!("sync_reason.system_error", code = code),
            Self::Stopped => rust_i18n::t!("sync_reason.stopped"),
            Self::InvalidRecord => rust_i18n::t!("sync_reason.invalid_record"),
            Self::PassFailed => rust_i18n::t!("sync_reason.pass_failed"),
            Self::ActionFailed => rust_i18n::t!("sync_reason.action_failed"),
            Self::ResolveFailed => rust_i18n::t!("sync_reason.resolve_failed"),
            Self::Refused => rust_i18n::t!("sync_reason.refused"),
            Self::Interrupted => rust_i18n::t!("sync_reason.interrupted"),
            Self::InputRequired => rust_i18n::t!("sync_reason.input_required"),
            Self::Conflict => rust_i18n::t!("sync_reason.conflict"),
            Self::DeletionsHeld => rust_i18n::t!("sync_reason.deletions_held"),
            Self::Unsyncable => rust_i18n::t!("sync_reason.unsyncable"),
            Self::MovedAside => rust_i18n::t!("sync_reason.moved_aside"),
            Self::Paused => rust_i18n::t!("sync_reason.paused"),
            Self::LocalWatch => rust_i18n::t!("sync_reason.local_watch"),
            Self::RemoteWatch => rust_i18n::t!("sync_reason.remote_watch"),
            Self::WatchFailed => rust_i18n::t!("sync_reason.watch_failed"),
        }
        .into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unexpected_diagnostics_never_display_private_context() {
        let message = "unexpected response for /Users/private\nuser@example.org";
        assert_eq!(
            SyncReason::from_message(message, SyncReason::ActionFailed),
            SyncReason::ActionFailed
        );
        let reason =
            SyncReason::from_message(&format!("{message} (os error 5)"), SyncReason::ActionFailed);
        assert_eq!(reason, SyncReason::SystemError(5));
        assert!(reason.hint().contains('5'));
        assert!(!reason.hint().contains("private"));
        assert!(SyncReason::Exited(23).hint().contains("23"));
    }
}
