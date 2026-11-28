mod actions;
pub mod activity;
mod activity_view;
mod credentials;
mod logging;
mod login;
mod tray;
mod update;

// Public modules for integration testing
pub mod cli;
pub mod config;
pub mod error;
pub mod state;

use actions::ActionContext;
use activity::{default_activity_path, ActivityHistory};
use activity_view::ActivityCommandContext;
use cli::{CliManager, FilenCliRuntime};
use config::{CliBackend, Config};
use credentials::CredentialManager;
use login::{LoginCommandContext, LoginManager};
use state::{AppState, StateSnapshot, SyncState};
use std::sync::Arc;
use tauri::{path::BaseDirectory, Manager};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};
use tokio::sync::{mpsc, watch};
use tray::{TrayAction, TrayInterface};

// Initialize i18n with locale files
rust_i18n::i18n!("locales", fallback = "en");

/// Initialize the locale based on config or system settings
fn init_locale(config: &Config) {
    let locale = if let Some(ref locale) = config.locale {
        locale.clone()
    } else {
        // Detect system locale, default to "en"
        sys_locale::get_locale()
            .map(|l| l.split('-').next().unwrap_or("en").to_string())
            .unwrap_or_else(|| "en".to_string())
    };

    log::info!("Setting locale to: {}", locale);
    rust_i18n::set_locale(&locale);
}

/// Handle tray menu actions by dispatching to the appropriate handler
async fn handle_tray_action(
    action: TrayAction,
    ctx: &ActionContext<'_>,
    app_handle: &tauri::AppHandle,
    login_manager: &LoginManager,
) {
    match action {
        TrayAction::OpenFolder => actions::open_folder(ctx.config),
        TrayAction::OpenWebUI => actions::open_web_ui(),
        TrayAction::Login => actions::login(ctx).await,
        TrayAction::LoginCompleted => actions::login_completed(ctx).await,
        TrayAction::Logout => actions::logout(ctx).await,
        TrayAction::TogglePause => actions::toggle_pause(ctx).await,
        TrayAction::RecentActivity => actions::show_recent_activity(app_handle),
        TrayAction::Settings => actions::open_settings(),
        TrayAction::ShowLogs => actions::show_logs(),
        TrayAction::About => {
            if let Err(error) = actions::show_about(app_handle) {
                log::error!("Failed to open About window: {error}");
            }
        }
        TrayAction::CheckForUpdates => actions::check_for_updates(app_handle).await,
        TrayAction::Quit => {
            login_manager.cancel();
            actions::quit(ctx.cli_manager, app_handle).await;
        }
    }
}

/// Format the last-synced timestamp for menu display
fn format_last_synced(snapshot: &StateSnapshot) -> Option<String> {
    snapshot
        .last_synced
        .as_ref()
        .map(|dt| dt.strftime("%H:%M").to_string())
}

/// Apply a state snapshot to the tray UI
fn apply_state_to_tray(
    tray: &Arc<dyn TrayInterface>,
    snapshot: &StateSnapshot,
    animation_frame: u8,
) {
    tray.update_status(&snapshot.sync_state.status_text());
    tray.update_last_synced(format_last_synced(snapshot).as_deref());
    tray.update_icon(snapshot.sync_state, animation_frame);
    tray.update_pending_count(snapshot.pending_count);
    tray.update_current_transfer(snapshot.current_transfer.as_ref());
}

/// States whose tray icon is animated; only these need per-frame icon updates
fn is_animated_state(state: SyncState) -> bool {
    matches!(
        state,
        SyncState::Starting
            | SyncState::Scanning
            | SyncState::Syncing
            | SyncState::PreparingMigration
    )
}

/// States in which the 500ms timer must run: animated icons plus the
/// offline-retry and error-backoff counters. In all other states the status
/// loop blocks solely on the watch channel, so the app is fully quiescent
/// at rest.
fn needs_timer_tick(state: SyncState) -> bool {
    is_animated_state(state) || state == SyncState::Offline || state == SyncState::Error
}

/// Stop the CLI process tree before Unix terminates the app.
///
/// Home Manager and other application updaters normally stop GUI apps with
/// SIGTERM. Without an explicit handler, the OS exits this process immediately
/// and does not run Rust destructors, leaving the long-running Filen CLI
/// orphaned. Tray-menu quits already call the same cleanup path in actions.rs.
#[cfg(unix)]
fn install_termination_signal_handler(
    app_handle: tauri::AppHandle,
    cli_manager: Arc<CliManager>,
    login_manager: Arc<LoginManager>,
) {
    tauri::async_runtime::spawn(async move {
        use tokio::signal::unix::{signal, SignalKind};

        let mut sigterm = match signal(SignalKind::terminate()) {
            Ok(signal) => signal,
            Err(error) => {
                log::error!("Failed to install SIGTERM handler: {}", error);
                return;
            }
        };
        let mut sigint = match signal(SignalKind::interrupt()) {
            Ok(signal) => signal,
            Err(error) => {
                log::error!("Failed to install SIGINT handler: {}", error);
                return;
            }
        };

        tokio::select! {
            _ = sigterm.recv() => log::info!("Received SIGTERM, shutting down"),
            _ = sigint.recv() => log::info!("Received SIGINT, shutting down"),
        }

        login_manager.cancel();
        cli_manager.stop_sync().await;
        if let Err(error) = cli_manager.activity_history().flush().await {
            log::warn!("Failed to flush recent activity during shutdown: {error}");
        }
        app_handle.exit(0);
    });
}

/// Start the status update loop
///
/// This uses a hybrid approach:
/// - Reactive updates via watch channel when state changes
/// - Timer-based updates for icon animation (every 500ms)
/// - Auto-retry logic for offline state (every 30s)
/// - Auto-restart logic for error state with exponential backoff
async fn status_update_loop(
    // Subscribed by the caller BEFORE this task is spawned, so state changes
    // notified during startup cannot be missed
    mut state_rx: watch::Receiver<StateSnapshot>,
    tray: Arc<dyn TrayInterface>,
    cli_manager: Arc<CliManager>,
    config: Config,
) {
    log::info!("Status update loop started");

    // Animation timer (500ms for smooth icon pulsing)
    let mut animation_interval = tokio::time::interval(tokio::time::Duration::from_millis(500));
    // The timer is gated off while idle; don't fire a burst of catch-up
    // ticks when it is re-enabled after a long pause
    animation_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut animation_frame = 0u8;
    let mut offline_ticks = 0u32;

    // Error restart state with exponential backoff
    // Delays: 5s, 10s, 20s, 40s, 60s (capped)
    let mut error_ticks = 0u32;
    let mut error_restart_delay_secs = 5u32;
    const MAX_ERROR_RESTART_DELAY_SECS: u32 = 60;

    // Track current state for animation updates
    let mut current_snapshot = StateSnapshot::default();

    loop {
        tokio::select! {
            // React to state changes immediately
            result = state_rx.changed() => {
                if result.is_err() {
                    // Channel closed, shouldn't happen but handle gracefully
                    log::error!("State watch channel closed");
                    break;
                }

                current_snapshot = state_rx.borrow().clone();
                log::debug!("Reactive state update: {:?}", current_snapshot.sync_state);
                apply_state_to_tray(&tray, &current_snapshot, animation_frame);

                // Reset counters on state change
                if current_snapshot.sync_state != SyncState::Offline {
                    offline_ticks = 0;
                }
                if current_snapshot.sync_state != SyncState::Error {
                    error_ticks = 0;
                    // Reset backoff only once a sync cycle actually completes.
                    // (Syncing is not enough: a crash-looping CLI can briefly
                    // reach Syncing each round, which would defeat the backoff.)
                    if current_snapshot.sync_state == SyncState::Synced {
                        error_restart_delay_secs = 5;
                    }
                }
            }

            // Animation timer for icon pulsing and auto-retry; disabled
            // entirely while idle (Synced/Paused/NotLoggedIn/CliNotFound)
            _ = animation_interval.tick(), if needs_timer_tick(current_snapshot.sync_state) => {
                animation_frame = (animation_frame + 1) % 4;

                // Update icon animation frame - only animated states need
                // per-frame updates; idle states would just spam the tray
                // (on Linux every update is a D-Bus round trip)
                if config.backend == CliBackend::Rust
                    && matches!(current_snapshot.sync_state, SyncState::Error | SyncState::Offline)
                    && cli_manager.is_running().await {
                    // The Rust watch owns reconnects while its process is alive.
                    continue;
                }
                if is_animated_state(current_snapshot.sync_state) {
                    tray.update_icon(current_snapshot.sync_state, animation_frame);
                }

                // Auto-retry when offline: attempt to reconnect every ~30 seconds
                // (60 ticks at 500ms intervals = 30 seconds)
                if current_snapshot.sync_state == SyncState::Offline {
                    offline_ticks += 1;
                    if offline_ticks >= 60 {
                        offline_ticks = 0;
                        log::info!("Attempting to reconnect after offline state...");
                        if let Some(permit) = cli_manager.retry_sync_permit() {
                            if let Err(e) = cli_manager
                                .start_sync_if_permitted(&config, permit)
                                .await
                            {
                                log::debug!("Reconnect attempt failed: {}", e);
                            }
                        }
                    }
                }

                // Auto-restart on error: restart CLI with exponential backoff
                // This handles CLI crashes (e.g., RangeError in Node.js)
                if current_snapshot.sync_state == SyncState::Error {
                    error_ticks += 1;
                    // Convert delay seconds to ticks (2 ticks per second at 500ms intervals)
                    let delay_ticks = error_restart_delay_secs * 2;
                    if error_ticks >= delay_ticks {
                        error_ticks = 0;
                        log::info!(
                            "Attempting to restart sync after CLI error (delay was {}s)...",
                            error_restart_delay_secs
                        );
                        // Increase backoff for the NEXT attempt regardless of
                        // whether the spawn succeeds: a CLI that starts fine
                        // but crashes moments later must also back off,
                        // otherwise it restarts at the minimum delay forever.
                        // Reset happens when a sync cycle completes (Synced).
                        error_restart_delay_secs =
                            (error_restart_delay_secs * 2).min(MAX_ERROR_RESTART_DELAY_SECS);
                        if let Some(permit) = cli_manager.retry_sync_permit() {
                            if let Err(e) = cli_manager
                                .start_sync_if_permitted(&config, permit)
                                .await
                            {
                                log::warn!("Restart attempt failed: {}", e);
                            }
                        }
                    }
                }
            }
        }
    }
}

fn bundled_program(
    _app: &tauri::App,
    backend: CliBackend,
) -> Result<std::path::PathBuf, Box<dyn std::error::Error>> {
    #[cfg(debug_assertions)]
    {
        let name = match backend {
            CliBackend::Classic => "filen-cli-node",
            CliBackend::Rust => "filen-cli-rs",
        };
        let generated = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("generated")
            .join(name);
        if generated.is_file() {
            return Ok(generated);
        }
    }

    #[cfg(target_os = "macos")]
    {
        let name = match backend {
            CliBackend::Classic => "filen-menubar-cli",
            CliBackend::Rust => "filen-cli-rs",
        };
        Ok(std::env::current_exe()?
            .parent()
            .and_then(std::path::Path::parent)
            .ok_or_else(|| std::io::Error::other("app executable has no Contents directory"))?
            .join("Helpers")
            .join(name))
    }
    #[cfg(target_os = "linux")]
    {
        let resource = match backend {
            CliBackend::Classic => "filen-cli/node",
            CliBackend::Rust => "filen-cli/filen-cli-rs",
        };
        Ok(_app.path().resolve(resource, BaseDirectory::Resource)?)
    }
}

fn selected_runtime(
    app: &tauri::App,
    config: &Config,
) -> Result<FilenCliRuntime, Box<dyn std::error::Error>> {
    let cli_program = bundled_program(app, config.backend)?;
    if config.backend == CliBackend::Rust {
        return Ok(FilenCliRuntime::rust_beta(
            cli_program,
            config.selected_rust_data_dir()?,
        ));
    }
    let cli_entrypoint = app
        .path()
        .resolve("filen-cli/filen-cli.cjs", BaseDirectory::Resource)?;
    let cli_data_dir = CredentialManager::default_data_dir()
        .ok_or_else(|| std::io::Error::other("could not determine the Filen CLI data directory"))?;
    Ok(FilenCliRuntime::new(
        cli_program,
        cli_entrypoint,
        cli_data_dir,
    ))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let config = Config::load().and_then(|config| {
        init_locale(&config);
        if let Err(error) = config.ensure_sync_folder() {
            if config.backend == CliBackend::Rust {
                return Err(error);
            }
            eprintln!("Could not prepare the classic sync folder: {error}");
        }
        Ok(config)
    });
    let config = match config {
        Ok(config) => config,
        Err(error) => {
            let path = Config::config_path().unwrap_or_default();
            let message = format!("{}\n\n{}", path.display(), error);
            eprintln!("{message}");
            tauri::Builder::default()
                .plugin(tauri_plugin_dialog::init())
                .setup(move |app| {
                    let handle = app.handle().clone();
                    app.dialog()
                        .message(message)
                        .title("Filen Menubar")
                        .kind(MessageDialogKind::Error)
                        .show(move |_| handle.exit(1));
                    Ok(())
                })
                .run(tauri::generate_context!())
                .expect("error displaying configuration failure");
            return;
        }
    };

    // Initialize logging (file logging only if enabled in config)
    match logging::init_logging(config.logging_enabled, config.log_level) {
        Ok(log_path) => {
            log::info!("Starting Filen Menubar");
            if config.logging_enabled {
                log::info!("Log file: {:?}", log_path);
            }
            log::info!("Loaded config: {:?}", config);
        }
        Err(e) => {
            eprintln!("Failed to initialize logging: {}", e);
        }
    }

    // Create app state
    let app_state = AppState::new();
    // Subscribe immediately, before any task can change state: a watch
    // receiver only sees changes made after subscription, so subscribing
    // inside the (later-spawned) status loop could miss startup transitions
    let state_rx = app_state.subscribe();
    let activity_path = default_activity_path().map(|path| match config.backend {
        CliBackend::Classic => path,
        CliBackend::Rust => path.with_file_name("rust-activity-history.json"),
    });
    let activity_history = Arc::new(match activity_path {
        Some(path) => ActivityHistory::load_or_empty(path),
        None => {
            log::warn!(
                "No application data directory is available; recent activity will not persist"
            );
            ActivityHistory::in_memory()
        }
    });
    // Create action channel
    let (action_tx, mut action_rx) = mpsc::unbounded_channel::<TrayAction>();

    // Store shared state for the action handler
    let config_clone = config.clone();
    let app_state_clone = app_state.clone();
    let activity_history_clone = activity_history.clone();

    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            actions::about_copy,
            activity_view::activity_copy,
            activity_view::recent_activity,
            activity_view::clear_activity,
            login::login_copy,
            login::start_login,
            login::submit_two_factor,
            login::cancel_login,
            login::close_login
        ])
        .plugin(tauri_plugin_dialog::init())
        .on_window_event(|window, event| {
            login::handle_window_event(window, event);
            actions::hide_utility_window_on_close(window, event);
        })
        .setup(move |app| {
            let cli_runtime = selected_runtime(app, &config_clone)?;
            let credentials = Arc::new(CredentialManager::for_runtime(&cli_runtime));
            credentials.ensure_data_dir()?;
            log::info!(
                "Selected {:?} backend at {} using {}",
                config_clone.backend,
                cli_runtime.command().display(),
                cli_runtime.data_dir().display()
            );

            let cli_manager = Arc::new(CliManager::with_activity(
                app_state_clone.clone(),
                activity_history_clone.clone(),
                cli_runtime.clone(),
            ));
            let login_manager = Arc::new(LoginManager::new(cli_runtime));
            app.manage(LoginCommandContext::new(
                login_manager.clone(),
                action_tx.clone(),
            ));
            app.manage(ActivityCommandContext::new(activity_history_clone.clone()));

            // Create the tray icon
            // On Linux with ksni 0.3, the spawn is async, so we need block_on
            #[cfg(target_os = "linux")]
            let tray =
                tauri::async_runtime::block_on(tray::create_tray(app.handle(), action_tx.clone()))
                    .expect("Failed to create tray");
            #[cfg(not(target_os = "linux"))]
            let tray =
                tray::create_tray(app.handle(), action_tx.clone()).expect("Failed to create tray");

            let app_handle = app.handle().clone();
            let config = config_clone.clone();
            let app_state = app_state_clone.clone();
            let activity_history = activity_history_clone.clone();
            // Subscribe before any startup sync can emit activity so neither
            // persistence nor an open window can miss the first mutation.
            let activity_persist_rx = activity_history.subscribe();
            let activity_window_rx = activity_history.subscribe();

            #[cfg(unix)]
            install_termination_signal_handler(
                app_handle.clone(),
                cli_manager.clone(),
                login_manager.clone(),
            );

            tauri::async_runtime::spawn(activity_view::persist_activity_updates(
                activity_history.clone(),
                activity_persist_rx,
            ));
            tauri::async_runtime::spawn(activity_view::forward_activity_updates(
                activity_window_rx,
                app_handle.clone(),
            ));

            // Spawn action handler
            let tray_for_handler = tray.clone();
            let app_state_for_handler = app_state.clone();
            let cli_manager_for_handler = cli_manager.clone();
            let config_for_handler = config.clone();
            let app_handle_for_handler = app_handle.clone();
            let login_manager_for_handler = login_manager.clone();
            let credentials_for_handler = credentials.clone();

            tauri::async_runtime::spawn(async move {
                while let Some(action) = action_rx.recv().await {
                    let ctx = ActionContext {
                        app_state: &app_state_for_handler,
                        cli_manager: &cli_manager_for_handler,
                        config: &config_for_handler,
                        credentials: &credentials_for_handler,
                        tray: &tray_for_handler,
                        app_handle: &app_handle_for_handler,
                    };
                    handle_tray_action(
                        action,
                        &ctx,
                        &app_handle_for_handler,
                        &login_manager_for_handler,
                    )
                    .await;
                }
            });

            // Spawn status update loop
            let tray_for_status = tray.clone();
            let cli_manager_for_status = cli_manager.clone();
            let config_for_status = config.clone();

            tauri::async_runtime::spawn(async move {
                status_update_loop(
                    state_rx,
                    tray_for_status,
                    cli_manager_for_status,
                    config_for_status,
                )
                .await;
            });

            // Check for existing CLI session and auto-start if configured
            let app_state_for_autostart = app_state.clone();
            let cli_manager_for_autostart = cli_manager.clone();
            let config_for_autostart = config.clone();
            let tray_for_autostart = tray.clone();
            let credentials_for_autostart = credentials.clone();

            tauri::async_runtime::spawn(async move {
                log::info!("Starting initialization check...");

                // Check if CLI is available. The probe owns its five-second
                // timeout and kills the child on timeout.
                log::info!("Checking CLI availability...");
                let cli_available = cli_manager_for_autostart.is_cli_available().await;
                log::info!("CLI availability check complete: {}", cli_available);

                let (new_state, login_state) = if !cli_available {
                    log::error!("Selected Filen CLI is missing or has the wrong version");
                    (SyncState::CliNotFound, None)
                } else if config_for_autostart.rust_migrate_classic_pair {
                    // The one-shot helper verifies the Classic account and imports
                    // its login only if the private Rust profile has none.
                    let state = if config_for_autostart.auto_start {
                        SyncState::PreparingMigration
                    } else {
                        SyncState::MigrationPaused
                    };
                    (state, None)
                } else {
                    match credentials_for_autostart.exists().await {
                        Ok(false) => (SyncState::NotLoggedIn, Some(false)),
                        Ok(true) if config_for_autostart.auto_start => {
                            (SyncState::Scanning, Some(true))
                        }
                        Ok(true) if config_for_autostart.backend == CliBackend::Rust => {
                            (SyncState::Paused, Some(true))
                        }
                        Ok(true) => (SyncState::Synced, Some(true)),
                        Err(error) => {
                            log::error!("Could not check the Filen session: {error}");
                            (SyncState::Error, Some(false))
                        }
                    }
                };
                // Capture auto-start intent before publishing Scanning. If a
                // user pauses or logs out after seeing that state, stop_sync
                // invalidates this permit and the later launch is discarded.
                let startup_sync_permit = matches!(
                    new_state,
                    SyncState::Scanning | SyncState::Syncing | SyncState::PreparingMigration
                )
                .then(|| cli_manager_for_autostart.request_sync_start());

                log::info!(
                    "Setting state to: {:?}, login_state: {:?}",
                    new_state,
                    login_state
                );

                // Update app state
                app_state_for_autostart.set_sync_state(new_state).await;
                if let Some(logged_in) = login_state {
                    if logged_in {
                        app_state_for_autostart.set_logged_in(true).await;
                    }
                }

                // Update tray
                if let Some(ls) = login_state {
                    tray_for_autostart.set_login_state(Some(ls));
                }
                tray_for_autostart.update_status(&new_state.status_text());
                tray_for_autostart.update_icon(new_state, 0);

                log::info!("Initialization complete, state: {:?}", new_state);

                // Start sync if needed (after state is set)
                if let Some(permit) = startup_sync_permit {
                    if let Err(e) = cli_manager_for_autostart
                        .start_sync_if_permitted(&config_for_autostart, permit)
                        .await
                    {
                        log::error!("Failed to auto-start sync: {}", e);
                        let state =
                            e.start_failure_state(config_for_autostart.rust_migrate_classic_pair);
                        app_state_for_autostart.set_sync_state(state).await;
                        tray_for_autostart.update_status(&state.status_text());
                    }
                }
            });

            // Hide from dock on macOS
            #[cfg(target_os = "macos")]
            {
                app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            }

            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app_handle, event| {
            if let tauri::RunEvent::ExitRequested { code, api, .. } = event {
                let login_context = app_handle.state::<LoginCommandContext>();
                if login_context.should_prevent_exit(code) {
                    log::info!("Keeping tray app alive after closing login window");
                    api.prevent_exit();
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn last_synced_displays_the_recorded_local_wall_time() {
        let snapshot = StateSnapshot {
            last_synced: Some("2026-07-14T23:42:18[Atlantic/Reykjavik]".parse().unwrap()),
            ..StateSnapshot::default()
        };
        assert_eq!(format_last_synced(&snapshot).as_deref(), Some("23:42"));
        let snapshot = StateSnapshot {
            last_synced: Some("2026-07-14T23:42:18[Asia/Tokyo]".parse().unwrap()),
            ..StateSnapshot::default()
        };
        assert_eq!(format_last_synced(&snapshot).as_deref(), Some("23:42"));
        assert!(format_last_synced(&StateSnapshot::default()).is_none());
    }
}
