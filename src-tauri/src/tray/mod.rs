//! Platform-specific tray implementations
//!
//! - macOS: Uses Tauri's built-in TrayIcon
//! - Linux: Uses ksni for native KDE/freedesktop StatusNotifierItem support
//!
//! This module also provides shared helper functions used by both platform implementations
//! to ensure consistent behavior across platforms.

#[cfg(target_os = "macos")]
mod macos;

#[cfg(target_os = "linux")]
mod linux;

use crate::state::{CurrentTransfer, SyncReason, SyncState};

// ==================== Shared Helper Functions ====================

/// Get the animated dots for loading states.
///
/// Returns ".", "..", or "..." based on the animation frame,
/// creating a simple loading animation effect.
pub fn get_animated_dots(animation_frame: u8) -> &'static str {
    match animation_frame % 3 {
        0 => ".",
        1 => "..",
        _ => "...",
    }
}

/// Get the pending count text based on sync state and count.
///
/// This is the text displayed below the status line in the tray menu,
/// showing either:
/// - The reason for a sync failure or a pass requiring attention
/// - "No internet connection" when offline
/// - "Syncing is paused" when paused
/// - Animated dots during scanning/starting
/// - Pending operations while syncing
/// - "Up to date" when synced (with the last sync time when known)
pub fn get_pending_text(
    sync_state: SyncState,
    reason: Option<SyncReason>,
    pending_count: u32,
    animation_frame: u8,
    last_synced: Option<&str>,
) -> String {
    match sync_state {
        SyncState::MigrationPaused => return rust_i18n::t!("menu.paused_hint").to_string(),
        SyncState::PreparingMigration => return get_animated_dots(animation_frame).to_string(),
        SyncState::MigrationPrepared => {
            return rust_i18n::t!("menu.migration_prepared_hint").to_string()
        }
        SyncState::MigrationHeld(reason) => return reason.hint(),
        SyncState::Error => {
            return reason
                .map(SyncReason::hint)
                .unwrap_or_else(|| rust_i18n::t!("sync_reason.unknown").to_string())
        }
        SyncState::AttentionRequired => {
            return reason
                .map(SyncReason::hint)
                .unwrap_or_else(|| rust_i18n::t!("menu.review_sync").to_string())
        }
        _ => {}
    }
    // For Offline state, show "No internet connection"
    if sync_state == SyncState::Offline {
        return rust_i18n::t!("menu.no_internet").to_string();
    }

    if sync_state == SyncState::CliNotFound {
        return rust_i18n::t!("menu.reinstall_backend").to_string();
    }

    // Paused: make it clear that nothing is being synced right now
    if sync_state == SyncState::Paused {
        return rust_i18n::t!("menu.paused_hint").to_string();
    }

    // During Scanning/Starting, we don't know the pending count yet - show animated dots
    if sync_state == SyncState::Scanning || sync_state == SyncState::Starting {
        return get_animated_dots(animation_frame).to_string();
    }

    if pending_count > 0 {
        if pending_count == 1 {
            rust_i18n::t!("menu.operation_remaining").to_string()
        } else {
            rust_i18n::t!("menu.operations_remaining", count = pending_count).to_string()
        }
    } else if sync_state == SyncState::Syncing {
        get_animated_dots(animation_frame).to_string()
    } else if sync_state == SyncState::Synced {
        match last_synced {
            Some(time) => rust_i18n::t!("menu.up_to_date_at", time = time).to_string(),
            None => rust_i18n::t!("menu.up_to_date").to_string(),
        }
    } else {
        rust_i18n::t!("menu.up_to_date").to_string()
    }
}

/// A failed pass can still have pending operations. Show the failure first.
fn tooltip_title(sync_state: SyncState, pending_count: u32) -> String {
    if pending_count == 0 || sync_state.is_error() {
        rust_i18n::t!("tooltip.status", status = sync_state.status_text()).to_string()
    } else if pending_count == 1 {
        rust_i18n::t!("tooltip.syncing_file").to_string()
    } else {
        rust_i18n::t!("tooltip.syncing_files", count = pending_count).to_string()
    }
}

/// Whether the pause/resume menu item should be enabled for this state.
///
/// Pausing makes sense while a sync process is (or should be) running;
/// resuming while paused. In error states the toggle acts as "stop retrying".
pub fn pause_resume_enabled(sync_state: SyncState, login_state: Option<bool>) -> bool {
    sync_state.can_prepare_migration()
        || sync_state == SyncState::PreparingMigration
        || login_state == Some(true)
            && matches!(
                sync_state,
                SyncState::Synced
                    | SyncState::Scanning
                    | SyncState::Syncing
                    | SyncState::Paused
                    | SyncState::AttentionRequired
                    | SyncState::Error
                    | SyncState::Offline
            )
}

/// The label for the pause/resume menu item in the current state
pub fn pause_resume_label(sync_state: SyncState) -> String {
    if sync_state.can_prepare_migration() || sync_state == SyncState::MigrationPrepared {
        return rust_i18n::t!("menu.prepare_migration").to_string();
    }
    if sync_state == SyncState::Paused {
        rust_i18n::t!("menu.resume").to_string()
    } else {
        rust_i18n::t!("menu.pause").to_string()
    }
}

/// Text for the structurally stable current-transfer menu row.
///
/// Native tray menus can be dismissed when their structure is replaced while
/// open. Keep the row present between transfers and use an idle label instead
/// of adding/removing it for every file in a batch.
pub fn transfer_menu_text(current_transfer_text: Option<&str>) -> String {
    current_transfer_text
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| rust_i18n::t!("menu.no_active_transfer").to_string())
}

/// Tray menu action
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    OpenFolder,
    OpenWebUI,
    Login,
    /// The in-app login flow persisted a Filen CLI session.
    LoginCompleted,
    Logout,
    /// Pause syncing when active, resume when paused
    TogglePause,
    RecentActivity,
    Settings,
    ShowLogs,
    About,
    CheckForUpdates,
    Quit,
}

/// Platform-agnostic tray interface
pub trait TrayInterface: Send + Sync {
    /// Update the tray icon and the reason shown below the status line.
    /// `animation_frame` is used to animate loading indicators (cycles 0, 1, 2)
    fn update_icon(&self, state: SyncState, reason: Option<SyncReason>, animation_frame: u8);

    /// Update the status text in the menu
    fn update_status(&self, text: &str);

    /// Update the pending file count (shown below status when syncing)
    fn update_pending_count(&self, count: u32);

    /// Update the storage info in the menu
    #[allow(dead_code)]
    fn update_storage(&self, text: &str);

    /// Set the login state
    /// - None: Starting/unknown (hide Login/Logout buttons)
    /// - Some(true): Logged in (show Logout button)
    /// - Some(false): Not logged in (show Login button)
    fn set_login_state(&self, state: Option<bool>);

    /// Set whether the user is logged in (affects menu items)
    /// Convenience method that calls set_login_state(Some(logged_in))
    #[allow(dead_code)]
    fn set_logged_in(&self, logged_in: bool) {
        self.set_login_state(Some(logged_in));
    }

    /// Update the current transfer display.
    /// - None: Show the idle transfer label
    /// - Some(transfer): Show the current file and progress
    fn update_current_transfer(&self, transfer: Option<&CurrentTransfer>);

    /// Update the time of the last successful sync (pre-formatted for display)
    fn update_last_synced(&self, time_text: Option<&str>);
}

#[cfg(target_os = "macos")]
pub use macos::create_tray;

#[cfg(target_os = "linux")]
pub use linux::create_tray;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_get_animated_dots_cycles() {
        assert_eq!(get_animated_dots(0), ".");
        assert_eq!(get_animated_dots(1), "..");
        assert_eq!(get_animated_dots(2), "...");
        // Should cycle back
        assert_eq!(get_animated_dots(3), ".");
        assert_eq!(get_animated_dots(4), "..");
        assert_eq!(get_animated_dots(5), "...");
    }

    #[test]
    fn held_pass_offers_pause_and_displays_review_hint() {
        assert!(pause_resume_enabled(
            SyncState::AttentionRequired,
            Some(true)
        ));
        assert_eq!(
            get_pending_text(SyncState::AttentionRequired, None, 0, 0, None),
            rust_i18n::t!("menu.review_sync").to_string()
        );
    }

    #[test]
    fn sync_reason_takes_priority_over_remaining_work_and_last_sync_time() {
        let reason = SyncReason::PermissionDenied;
        for state in [SyncState::Error, SyncState::AttentionRequired] {
            assert_eq!(
                get_pending_text(state, Some(reason), 3, 0, Some("14:23")),
                reason.hint()
            );
            assert!(tooltip_title(state, 3).contains(&state.status_text()));
        }
        assert_eq!(
            get_pending_text(SyncState::Synced, Some(reason), 0, 0, Some("14:23")),
            get_pending_text(SyncState::Synced, None, 0, 0, Some("14:23"))
        );
    }

    #[test]
    fn missing_reason_has_a_fallback_distinct_from_the_status() {
        let text = get_pending_text(SyncState::Error, None, 0, 0, None);
        assert_eq!(text, rust_i18n::t!("sync_reason.unknown"));
        assert_ne!(text, SyncState::Error.status_text());
    }

    #[test]
    fn missing_backend_suggests_reinstalling_menubar() {
        assert_eq!(
            get_pending_text(SyncState::CliNotFound, None, 0, 0, None),
            rust_i18n::t!("menu.reinstall_backend").to_string()
        );
    }

    #[test]
    fn test_get_pending_text_offline() {
        rust_i18n::set_locale("en");
        let text = get_pending_text(SyncState::Offline, None, 5, 0, None);
        // Should show offline message regardless of pending count
        assert!(!text.contains("5"));
    }

    #[test]
    fn test_get_pending_text_scanning_shows_dots() {
        let text = get_pending_text(SyncState::Scanning, None, 0, 0, None);
        assert_eq!(text, ".");
        let text = get_pending_text(SyncState::Scanning, None, 0, 1, None);
        assert_eq!(text, "..");
        let text = get_pending_text(SyncState::Scanning, None, 0, 2, None);
        assert_eq!(text, "...");
    }

    #[test]
    fn test_get_pending_text_starting_shows_dots() {
        let text = get_pending_text(SyncState::Starting, None, 0, 0, None);
        assert_eq!(text, ".");
    }

    #[test]
    fn test_get_pending_text_synced_zero_files() {
        rust_i18n::set_locale("en");
        let text = get_pending_text(SyncState::Synced, None, 0, 0, None);
        // Should show "up to date" message
        assert!(!text.contains("remaining"));
    }

    #[test]
    fn test_get_pending_text_synced_shows_last_synced_time() {
        rust_i18n::set_locale("en");
        let text = get_pending_text(SyncState::Synced, None, 0, 0, Some("14:23"));
        assert!(text.contains("14:23"));
    }

    #[test]
    fn test_get_pending_text_paused_shows_hint() {
        rust_i18n::set_locale("en");
        let text = get_pending_text(SyncState::Paused, None, 0, 0, None);
        assert!(!text.is_empty());
        assert!(!text.contains("remaining"));
    }

    #[test]
    fn test_get_pending_text_syncing_with_files() {
        rust_i18n::set_locale("en");
        let text = get_pending_text(SyncState::Syncing, None, 5, 0, None);
        // Should contain some indication of files remaining
        assert!(!text.is_empty());
    }

    #[test]
    fn test_pause_resume_label() {
        rust_i18n::set_locale("en");
        assert_ne!(
            pause_resume_label(SyncState::Paused),
            pause_resume_label(SyncState::Syncing)
        );
    }

    #[test]
    fn migration_controls_work_without_a_rust_login_and_stop_after_verification() {
        use crate::state::MigrationHoldReason;
        let held = SyncState::MigrationHeld(MigrationHoldReason::Verification);
        for state in [
            SyncState::MigrationPaused,
            held,
            SyncState::PreparingMigration,
        ] {
            assert!(pause_resume_enabled(state, None));
        }
        assert!(!pause_resume_enabled(SyncState::MigrationPrepared, None));
        assert_eq!(
            get_pending_text(held, None, 0, 0, None),
            MigrationHoldReason::Verification.hint()
        );
        assert_ne!(
            get_pending_text(SyncState::MigrationPrepared, None, 0, 0, None),
            get_pending_text(SyncState::Synced, None, 0, 0, None)
        );
    }

    #[test]
    fn test_pause_resume_enabled_only_when_logged_in() {
        assert!(!pause_resume_enabled(SyncState::Syncing, Some(false)));
        assert!(!pause_resume_enabled(SyncState::Syncing, None));
        assert!(pause_resume_enabled(SyncState::Syncing, Some(true)));
        assert!(pause_resume_enabled(SyncState::Paused, Some(true)));
        assert!(!pause_resume_enabled(SyncState::NotLoggedIn, Some(true)));
        assert!(!pause_resume_enabled(SyncState::CliNotFound, Some(true)));
    }

    #[test]
    fn test_transfer_menu_text_uses_current_transfer() {
        assert_eq!(
            transfer_menu_text(Some("↑ archive.zip (42%)")),
            "↑ archive.zip (42%)"
        );
    }

    #[test]
    fn test_transfer_menu_text_uses_localized_idle_label() {
        rust_i18n::set_locale("en");
        assert_eq!(transfer_menu_text(None), "No active transfer");
    }
}
