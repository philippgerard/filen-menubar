//! Tray action handlers using the command pattern
//!
//! Each tray menu action is implemented as a separate handler function,
//! making them easier to test and maintain. The handlers are organized
//! by functionality and can be executed independently.

use crate::cli::CliManager;
use crate::config::Config;
use crate::credentials::CredentialManager;
use crate::logging;
use crate::state::{AppState, SyncState};
use crate::tray::TrayInterface;
use std::sync::Arc;
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};

const LOGIN_WINDOW_WIDTH: f64 = 420.0;
// The packaged macOS window needs extra vertical allowance for its native
// title bar and WebKit font metrics. Linux keeps the compact KDE-sized dialog.
const LOGIN_WINDOW_HEIGHT: f64 = if cfg!(target_os = "macos") {
    475.0
} else {
    445.0
};
const ACTIVITY_WINDOW_WIDTH: f64 = 660.0;
const ACTIVITY_WINDOW_HEIGHT: f64 = if cfg!(target_os = "macos") {
    560.0
} else {
    540.0
};
const ACTIVITY_WINDOW_MIN_WIDTH: f64 = 500.0;
const ACTIVITY_WINDOW_MIN_HEIGHT: f64 = 360.0;

/// Context required for executing tray actions
pub struct ActionContext<'a> {
    pub app_state: &'a AppState,
    pub cli_manager: &'a CliManager,
    pub config: &'a Config,
    pub credentials: &'a CredentialManager,
    pub tray: &'a Arc<dyn TrayInterface>,
    pub app_handle: &'a tauri::AppHandle,
}

/// Open the local sync folder in the system file manager
pub fn open_folder(config: &Config) {
    let Ok((local, _)) = config.sync_paths() else {
        return;
    };
    log::info!("Opening sync folder: {:?}", local);
    if let Err(e) = open::that(local) {
        log::error!("Failed to open folder: {}", e);
    }
}

/// Open the Filen web UI in the default browser
pub fn open_web_ui() {
    log::info!("Opening Filen web UI");
    if let Err(e) = open::that("https://app.filen.io") {
        log::error!("Failed to open web UI: {}", e);
    }
}

/// Handle login action - use an existing session or show the in-app login window
pub async fn login(ctx: &ActionContext<'_>) {
    log::info!("Login requested");

    match ctx.credentials.exists().await {
        Ok(true) => start_authenticated_sync(ctx).await,
        Ok(false) => {
            if let Err(error) = open_login_window(ctx.app_handle) {
                log::error!("Failed to open login window: {error}");
                ctx.app_handle
                    .dialog()
                    .message(rust_i18n::t!("dialog.login_window_failed_message"))
                    .title(rust_i18n::t!("dialog.login_help_title"))
                    .kind(MessageDialogKind::Error)
                    .blocking_show();
            }
        }
        Err(error) => {
            log::error!("Could not check the Filen session: {error}");
            ctx.app_handle
                .dialog()
                .message(rust_i18n::t!("dialog.session_failed"))
                .title(rust_i18n::t!("dialog.login_help_title"))
                .kind(MessageDialogKind::Error)
                .blocking_show();
        }
    }
}

/// Complete a successful in-app login by starting the normal sync process.
pub async fn login_completed(ctx: &ActionContext<'_>) {
    log::info!("In-app login completed");
    start_authenticated_sync(ctx).await;
}

async fn start_authenticated_sync(ctx: &ActionContext<'_>) {
    ctx.app_state.set_logged_in(true).await;
    ctx.app_state.set_sync_state(SyncState::Scanning).await;
    ctx.tray.set_login_state(Some(true));
    ctx.tray.update_status(&SyncState::Scanning.status_text());

    if let Err(error) = ctx.cli_manager.start_sync(ctx.config).await {
        log::error!("Failed to start sync: {error}");
        let state = error.start_failure_state(ctx.config.rust_migrate_classic_pair);
        ctx.app_state.set_sync_state(state).await;
        ctx.tray.update_status(&state.status_text());
    }
}

fn open_login_window(app_handle: &tauri::AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    if let Some(window) = app_handle.get_webview_window("login") {
        window.show()?;
        window.set_focus()?;
        return Ok(());
    }

    WebviewWindowBuilder::new(app_handle, "login", WebviewUrl::App("login.html".into()))
        .title(rust_i18n::t!("login.window_title"))
        .inner_size(LOGIN_WINDOW_WIDTH, LOGIN_WINDOW_HEIGHT)
        .min_inner_size(LOGIN_WINDOW_WIDTH, LOGIN_WINDOW_HEIGHT)
        .resizable(false)
        .center()
        .build()?
        .set_focus()?;

    Ok(())
}

/// Show the persistent file-operation history in a local app window.
pub fn show_recent_activity(app_handle: &tauri::AppHandle) {
    log::info!("Recent activity requested");

    if let Err(error) = open_activity_window(app_handle) {
        log::error!("Failed to open recent activity window: {error}");
        app_handle
            .dialog()
            .message(rust_i18n::t!("dialog.activity_window_failed_message"))
            .title(rust_i18n::t!("activity.window_title"))
            .kind(MessageDialogKind::Error)
            .blocking_show();
    }
}

fn focus_existing_window(app_handle: &tauri::AppHandle, label: &str) -> tauri::Result<bool> {
    let Some(window) = app_handle.get_webview_window(label) else {
        return Ok(false);
    };
    window.show()?;
    window.unminimize()?;
    window.set_focus()?;
    Ok(true)
}

fn open_activity_window(app_handle: &tauri::AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    if focus_existing_window(app_handle, "activity")? {
        return Ok(());
    }

    WebviewWindowBuilder::new(
        app_handle,
        "activity",
        WebviewUrl::App("activity.html".into()),
    )
    .title(rust_i18n::t!("activity.window_title"))
    .inner_size(ACTIVITY_WINDOW_WIDTH, ACTIVITY_WINDOW_HEIGHT)
    .min_inner_size(ACTIVITY_WINDOW_MIN_WIDTH, ACTIVITY_WINDOW_MIN_HEIGHT)
    .resizable(true)
    .center()
    .build()?
    .set_focus()?;

    Ok(())
}

/// Handle pause/resume action - pause syncing when active, resume when paused
pub async fn toggle_pause(ctx: &ActionContext<'_>) {
    let current = ctx.app_state.get_sync_state().await;
    if ctx.config.rust_migrate_classic_pair {
        if current == SyncState::PreparingMigration {
            ctx.cli_manager.stop_sync().await;
            ctx.app_state
                .set_sync_state(SyncState::MigrationPaused)
                .await;
        } else if current.can_prepare_migration() {
            ctx.app_state
                .set_sync_state(SyncState::PreparingMigration)
                .await;
            if let Err(error) = ctx.cli_manager.start_sync(ctx.config).await {
                log::error!("Failed to start migration preparation: {error}");
                ctx.app_state
                    .set_sync_state(error.start_failure_state(true))
                    .await;
            }
        }
        return;
    }
    if current == SyncState::Paused {
        log::info!("Resume requested");
        ctx.app_state.set_sync_state(SyncState::Scanning).await;
        if let Err(e) = ctx.cli_manager.start_sync(ctx.config).await {
            log::error!("Failed to resume sync: {}", e);
            ctx.app_state
                .set_sync_state(e.start_failure_state(false))
                .await;
        }
    } else {
        log::info!("Pause requested");
        ctx.cli_manager.stop_sync().await;
        // stop_sync only sets Paused when a process was running; ensure the
        // user's intent is reflected even if the CLI had already died
        // (e.g. pausing while in Error or Offline state stops the auto-retry)
        ctx.app_state.set_sync_state(SyncState::Paused).await;
    }
}

/// Handle logout action - show confirmation dialog and stop sync
pub async fn logout(ctx: &ActionContext<'_>) {
    log::info!("Logout requested");

    let confirmed = ctx
        .app_handle
        .dialog()
        .message(rust_i18n::t!("dialog.logout_message"))
        .title(rust_i18n::t!("dialog.logout_title"))
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancelCustom(
            rust_i18n::t!("dialog.logout_confirm").to_string(),
            rust_i18n::t!("dialog.logout_cancel").to_string(),
        ))
        .blocking_show();

    if confirmed {
        log::info!("Logout confirmed");
        ctx.cli_manager.stop_sync().await;
        if let Err(error) = ctx.credentials.delete().await {
            log::error!("Could not log out of Filen: {error}");
            ctx.app_state.set_sync_state(SyncState::Paused).await;
            ctx.app_handle
                .dialog()
                .message(rust_i18n::t!("dialog.logout_failed"))
                .title(rust_i18n::t!("dialog.logout_title"))
                .kind(MessageDialogKind::Error)
                .blocking_show();
            return;
        }
        ctx.app_state.set_logged_in(false).await;
        ctx.app_state.set_sync_state(SyncState::NotLoggedIn).await;
        ctx.tray.set_login_state(Some(false));
        ctx.tray
            .update_status(&SyncState::NotLoggedIn.status_text());
    } else {
        log::info!("Logout cancelled");
    }
}

/// Open the configuration file in a text editor
pub fn open_settings() {
    log::info!("Settings requested");

    if let Ok(config_path) = Config::config_path() {
        #[cfg(target_os = "macos")]
        {
            if let Err(e) = std::process::Command::new("open")
                .arg("-a")
                .arg("TextEdit")
                .arg(&config_path)
                .spawn()
            {
                log::error!("Failed to open config in TextEdit: {}", e);
            }
        }

        #[cfg(target_os = "linux")]
        {
            // On Linux, try xdg-open first, fall back to common editors
            let opened = std::process::Command::new("xdg-open")
                .arg(&config_path)
                .spawn()
                .is_ok()
                || std::process::Command::new("gedit")
                    .arg(&config_path)
                    .spawn()
                    .is_ok()
                || std::process::Command::new("kate")
                    .arg(&config_path)
                    .spawn()
                    .is_ok()
                || std::process::Command::new("xed")
                    .arg(&config_path)
                    .spawn()
                    .is_ok()
                || std::process::Command::new("nano")
                    .arg(&config_path)
                    .spawn()
                    .is_ok();

            if !opened {
                log::error!(
                    "Failed to open config file. Please edit manually: {:?}",
                    config_path
                );
            }
        }

        #[cfg(not(any(target_os = "macos", target_os = "linux")))]
        {
            if let Err(e) = open::that(&config_path) {
                log::error!("Failed to open config: {}", e);
            }
        }
    }
}

/// Open the log directory in the system file manager
pub fn show_logs() {
    log::info!("Show logs requested");
    let log_dir = logging::get_log_dir();

    // Create the directory if it doesn't exist
    if let Err(e) = std::fs::create_dir_all(&log_dir) {
        log::error!("Failed to create log directory: {}", e);
    }

    if let Err(e) = open::that(&log_dir) {
        log::error!("Failed to open log directory: {}", e);
    }
}

#[derive(serde::Serialize)]
pub struct AboutCopy {
    locale: String,
    version: String,
    description: String,
    licenses: String,
}

#[tauri::command]
pub fn about_copy() -> AboutCopy {
    AboutCopy {
        locale: rust_i18n::locale().to_string(),
        version: rust_i18n::t!("about.version", version = env!("CARGO_PKG_VERSION")).to_string(),
        description: rust_i18n::t!("about.description").to_string(),
        licenses: rust_i18n::t!("about.licenses").to_string(),
    }
}

pub fn show_about(app_handle: &tauri::AppHandle) -> tauri::Result<()> {
    if focus_existing_window(app_handle, "about")? {
        return Ok(());
    }
    WebviewWindowBuilder::new(app_handle, "about", WebviewUrl::App("about.html".into()))
        .title(rust_i18n::t!("menu.about"))
        .inner_size(380.0, 400.0)
        .resizable(false)
        .center()
        .build()?
        .set_focus()
}

/// Closing a utility window must leave the tray and its sync process running.
pub fn hide_utility_window_on_close(window: &tauri::Window, event: &tauri::WindowEvent) {
    if !matches!(window.label(), "activity" | "about") {
        return;
    }

    if let tauri::WindowEvent::CloseRequested { api, .. } = event {
        api.prevent_close();
        if let Err(error) = window.hide() {
            log::error!("Failed to hide {} window: {error}", window.label());
        }
    }
}

/// Handle the "Check for Updates..." action.
///
/// Asks GitHub for the latest release and reports the result via a dialog:
/// - newer version available -> offer to open the release page
/// - already up to date -> confirm
/// - check failed (offline, etc.) -> error dialog
///
/// This only runs when the user explicitly clicks the menu item; there is no
/// automatic background polling.
pub async fn check_for_updates(app_handle: &tauri::AppHandle) {
    log::info!("Checking for updates");

    match crate::update::check_for_update().await {
        Ok(Some(info)) => prompt_update_available(app_handle, &info),
        Ok(None) => {
            log::info!("No update available; running the latest version");
            let current = env!("CARGO_PKG_VERSION");
            app_handle
                .dialog()
                .message(rust_i18n::t!(
                    "dialog.up_to_date_message",
                    current = current
                ))
                .title(rust_i18n::t!("dialog.up_to_date_title"))
                .kind(MessageDialogKind::Info)
                .blocking_show();
        }
        Err(e) => {
            log::warn!("Update check failed: {e}");
            app_handle
                .dialog()
                .message(rust_i18n::t!("dialog.update_check_failed_message"))
                .title(rust_i18n::t!("dialog.update_check_failed_title"))
                .kind(MessageDialogKind::Error)
                .blocking_show();
        }
    }
}

/// Show the "update available" dialog and open the release page if the user accepts.
fn prompt_update_available(app_handle: &tauri::AppHandle, info: &crate::update::UpdateInfo) {
    let current = env!("CARGO_PKG_VERSION");
    let message = rust_i18n::t!(
        "dialog.update_available_message",
        version = &info.version,
        current = current
    );

    let open = app_handle
        .dialog()
        .message(message)
        .title(rust_i18n::t!("dialog.update_available_title"))
        .kind(MessageDialogKind::Info)
        .buttons(MessageDialogButtons::OkCancelCustom(
            rust_i18n::t!("dialog.update_download").to_string(),
            rust_i18n::t!("dialog.update_later").to_string(),
        ))
        .blocking_show();

    if open {
        log::info!("Opening release page: {}", info.url);
        if let Err(e) = open::that(&info.url) {
            log::error!("Failed to open release page: {e}");
        }
    } else {
        log::info!("User dismissed update notification for {}", info.version);
    }
}

/// Handle quit action - stop sync and exit the application
pub async fn quit(cli_manager: &CliManager, app_handle: &tauri::AppHandle) {
    log::info!("Quit requested");
    cli_manager.stop_sync().await;
    if let Err(error) = cli_manager.activity_history().flush().await {
        log::warn!("Failed to flush recent activity before quitting: {error}");
    }
    app_handle.exit(0);
}

#[cfg(test)]
mod tests {
    use super::*;

    // Note: Most action handlers involve system interactions (opening files,
    // showing dialogs, etc.) that can't be easily unit tested without mocking.
    // These tests focus on verifying the code structure is correct.

    #[test]
    fn test_action_context_fields() {
        // Compile-time test to ensure ActionContext has the expected fields
        // by referencing each field in a type-checking context
        fn _verify_context_types(
            app_state: &AppState,
            cli_manager: &CliManager,
            config: &Config,
            credentials: &CredentialManager,
            tray: &Arc<dyn TrayInterface>,
            app_handle: &tauri::AppHandle,
        ) {
            let ctx = ActionContext {
                app_state,
                cli_manager,
                config,
                credentials,
                tray,
                app_handle,
            };
            // Access fields to verify they exist with correct types
            let _: &AppState = ctx.app_state;
            let _: &CliManager = ctx.cli_manager;
            let _: &Config = ctx.config;
            let _: &CredentialManager = ctx.credentials;
            let _: &Arc<dyn TrayInterface> = ctx.tray;
            let _: &tauri::AppHandle = ctx.app_handle;
        }
    }

    #[test]
    fn test_login_window_height_matches_platform() {
        assert_eq!(LOGIN_WINDOW_WIDTH, 420.0);

        if cfg!(target_os = "macos") {
            assert_eq!(LOGIN_WINDOW_HEIGHT, 475.0);
        } else {
            assert_eq!(LOGIN_WINDOW_HEIGHT, 445.0);
        }
    }

    #[test]
    fn about_identifies_the_running_version_and_bundled_licenses() {
        let copy = about_copy();
        assert!(copy.version.contains(env!("CARGO_PKG_VERSION")));
        for term in ["MIT", "Classic", "Rust", "AGPL"] {
            assert!(copy.licenses.contains(term));
        }
    }

    #[test]
    fn test_activity_window_size_is_resizable_utility_window() {
        assert_eq!(ACTIVITY_WINDOW_WIDTH, 660.0);
        assert_eq!(ACTIVITY_WINDOW_MIN_WIDTH, 500.0);
        assert_eq!(ACTIVITY_WINDOW_MIN_HEIGHT, 360.0);

        if cfg!(target_os = "macos") {
            assert_eq!(ACTIVITY_WINDOW_HEIGHT, 560.0);
        } else {
            assert_eq!(ACTIVITY_WINDOW_HEIGHT, 540.0);
        }
    }

    #[test]
    fn test_config_path_exists_for_settings() {
        // Verify Config::config_path() returns a result
        // This tests the precondition for open_settings()
        let result = Config::config_path();
        assert!(result.is_ok(), "Config path should be determinable");
    }

    #[test]
    fn test_log_dir_is_valid_path() {
        // Verify logging::get_log_dir() returns a valid path
        // This tests the precondition for show_logs()
        let log_dir = logging::get_log_dir();
        // Path should not be empty
        assert!(!log_dir.as_os_str().is_empty());
    }

    // Note: We don't test open_folder, show_logs, open_web_ui directly
    // because they trigger system dialogs/file managers which would
    // interfere with automated testing.
}
