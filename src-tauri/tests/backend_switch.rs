//! Exercise the on-disk upgrade and rollback paths without using a Filen account.
#![cfg(unix)]

use filen_menubar_lib::{
    cli::{bundled_cli_version_output, CliManager, FilenCliRuntime},
    config::{CliBackend, Config, RustPair},
    state::{AppState, MigrationHoldReason, StateSnapshot, SyncState},
};
use serde_json::{json, Value};
use std::{
    env, fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};
use tokio::sync::watch;

const CHILD_HOME: &str = "MENUBAR_BACKEND_SWITCH_TEST_HOME";

#[test]
fn existing_classic_install_can_try_rust_and_switch_back() {
    if let Some(home) = env::var_os(CHILD_HOME) {
        let home = PathBuf::from(home);
        assert_eq!(env::var_os("HOME").as_deref(), Some(home.as_os_str()));
        assert_eq!(
            fs::read(home.join(".fixture")).unwrap(),
            b"isolated test home"
        );
        if env::var_os("FILEN_MENUBAR_CONFIG_NAME").is_some() {
            check_dedicated_settings();
        } else {
            run_fixture(&home);
        }
        return;
    }

    // dirs reads HOME/XDG process-wide. Re-enter this test with a private
    // environment instead of changing the environment of parallel tests.
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().canonicalize().unwrap();
    fs::write(home.join(".fixture"), b"isolated test home").unwrap();
    let child = Command::new(env::current_exe().unwrap())
        .args([
            "--exact",
            "existing_classic_install_can_try_rust_and_switch_back",
            "--nocapture",
        ])
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", &home)
        .env_remove("FILEN_MENUBAR_CONFIG_NAME")
        .env(CHILD_HOME, &home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("XDG_DATA_HOME", home.join(".local/share"))
        .env("FILEN_EMAIL", "classic@example.invalid")
        .env("FILEN_PASSWORD", "fixture-only")
        .current_dir(&home)
        .output()
        .unwrap();
    assert!(
        child.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&child.stdout),
        String::from_utf8_lossy(&child.stderr)
    );
}

fn check_dedicated_settings() {
    let main_config = Config::config_path().unwrap();
    assert!(main_config.ends_with("config.rust-main.json"));
    let classic_config = main_config.with_file_name("config.json");
    let classic_settings = fs::read(&classic_config).unwrap();
    assert!(Config::load().is_err());
    assert!(!main_config.exists());
    fs::write(&main_config, &classic_settings).unwrap();
    assert!(Config::load().is_err());
    let mut main: Config = serde_json::from_slice(&classic_settings).unwrap();
    main.backend = CliBackend::Rust;
    main.rust_pair = None;
    main.rust_use_main_pair = true;
    main.auto_start = true;
    main.save().unwrap();
    let loaded = Config::load().unwrap();
    assert!(loaded.rust_use_main_pair && loaded.auto_start);
    assert_eq!(fs::read(classic_config).unwrap(), classic_settings);
}

fn install_fake(path: &Path, script: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, script).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
}

async fn wait_for_state(changes: &mut watch::Receiver<StateSnapshot>, expected: SyncState) {
    tokio::time::timeout(
        Duration::from_secs(5),
        changes.wait_for(|snapshot| snapshot.sync_state == expected),
    )
    .await
    .expect("the fake CLI did not publish the expected state")
    .unwrap();
}

#[tokio::main(flavor = "current_thread")]
async fn run_fixture(home: &Path) {
    let config_path = Config::config_path().unwrap();
    let rust_dir = Config::rust_data_dir().unwrap();
    let classic_pairs = Config::sync_pairs_path().unwrap();
    let rust_cli = home.join("bundled helpers/filen-cli-rs");
    for path in [&config_path, &rust_dir, &classic_pairs, &rust_cli] {
        assert!(
            path.starts_with(home),
            "refusing to use path outside the temporary home: {path:?}"
        );
    }
    let classic_local = home.join("Original sync folder");
    let classic_data = home.join(".filen-cli");
    let rust_local = home.join("Rust trial");
    fs::create_dir(&classic_local).unwrap();
    fs::create_dir(&rust_local).unwrap();
    fs::create_dir_all(config_path.parent().unwrap()).unwrap();
    let legacy = json!({
        "localPath": classic_local, "remotePath": "/", "syncMode": "twoWay",
        "autoStart": false, "ignore": ["*.tmp"], "excludeDotFiles": true
    });
    fs::write(&config_path, serde_json::to_vec(&legacy).unwrap()).unwrap();
    let mut config = Config::load().unwrap();
    assert_eq!(config.backend, CliBackend::Classic);
    assert_eq!(config.write_sync_pairs().unwrap(), classic_pairs);
    let original_pair = fs::read(&classic_pairs).unwrap();

    let sentinels = [
        (
            classic_data.join("sync/state/v2/test-pair/previousRemoteTree"),
            "stale tree",
        ),
        (
            classic_data.join("sync/state/v3/test-pair/previousRemoteTree"),
            "current tree",
        ),
        (
            classic_data.join(".filen-cli-keep-me-logged-in"),
            "classic session",
        ),
        (classic_local.join("keep.txt"), "local contents"),
    ];
    for (path, contents) in &sentinels {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }

    config.backend = CliBackend::Rust;
    config.rust_pair = Some(RustPair {
        local_path: rust_local.clone(),
        remote_path: "/Rust trial".into(),
    });
    config.save().unwrap();
    let config = Config::load().unwrap();
    let rust_pairs = config.write_sync_pairs().unwrap();
    assert_eq!(rust_pairs, rust_dir.join("syncPairs.json"));
    let pairs: Value = serde_json::from_slice(&fs::read(&rust_pairs).unwrap()).unwrap();
    assert_eq!(pairs[0]["local"], rust_local.to_str().unwrap());
    assert_eq!(pairs[0]["remote"], "/Rust trial");
    assert_eq!(pairs[0]["ignore"], json!(["*.tmp"]));
    assert_eq!(pairs[0]["excludeDotFiles"], true);

    install_fake(
        &rust_cli,
        r#"#!/bin/sh
set -eu
[ "$1" = --skip-update ] && [ "$2" = --no-log-file ] && [ "$3" = --config-dir ] && [ "$4" -ef . ] || exit 10
[ "${FILEN_EMAIL-unset}" = unset ] && [ "${FILEN_PASSWORD-unset}" = unset ] && [ "$FILEN_CLI_TESTING_DISABLE_AUTODETECTED_AUTH_CONFIG" = 1 ] || exit 11
shift 4
if [ "$1" = --version ]; then echo 'Filen CLI 0.3.1-menubar.4'; exit; fi
[ "$#" = 4 ] && [ "$1" = --no-input ] && [ "$2" = --json ] && [ "$3" = sync ] && [ "$4" -ef syncPairs.json ] || exit 12
held=1
[ ! -f clean-pass ] || held=0
echo '{"event":"pass_started"}'
printf '{"event":"pass_completed","uploaded":0,"downloaded":0,"local_dirs_created":0,"remote_dirs_created":0,"locally_deleted":0,"remotely_trashed":0,"moved_local":0,"moved_remote":0,"conflicts":[],"errors":[],"held_deletions":%d,"unsyncable":[],"moved_aside":[],"interrupted":0,"paused":false}\n' "$held"
exec sleep 30
"#,
    );
    let state = AppState::new();
    let mut changes = state.subscribe();
    let manager = CliManager::new(
        state.clone(),
        FilenCliRuntime::rust_beta(rust_cli, rust_dir.clone()),
    );
    assert!(manager.is_cli_available().await);
    manager.start_sync(&config).await.unwrap();
    wait_for_state(&mut changes, SyncState::AttentionRequired).await;
    assert!(state.get_last_synced().await.is_none());
    manager.stop_sync().await;
    assert!(!manager.is_running().await);
    fs::write(rust_dir.join("clean-pass"), b"").unwrap();
    manager.start_sync(&config).await.unwrap();
    wait_for_state(&mut changes, SyncState::Synced).await;
    assert!(state.get_last_synced().await.is_some());
    manager.stop_sync().await;
    assert!(!manager.is_running().await);
    for (path, contents) in &sentinels {
        assert_eq!(fs::read_to_string(path).unwrap(), *contents);
    }
    assert_eq!(fs::read(&classic_pairs).unwrap(), original_pair);

    // Main-pair opt-in retains the same path/mode/rules as Classic. Generate
    // it in independent state so either backend and the trial remain usable.
    let mut main = Config::load().unwrap();
    main.rust_use_main_pair = true;
    assert!(main.write_sync_pairs().is_err());
    main.rust_pair = None;
    main.save().unwrap();
    let mut main = Config::load().unwrap();
    let main_dir = main.selected_rust_data_dir().unwrap();
    assert_eq!(main_dir, rust_dir.with_file_name("rust-cli-main"));
    for internal in [
        home.to_path_buf(),
        classic_data.clone(),
        rust_dir.clone(),
        config_path.parent().unwrap().to_path_buf(),
    ] {
        let mut invalid = main.clone();
        invalid.local_path = internal;
        assert!(invalid.ensure_sync_folder().is_err());
    }
    let trial_pair = fs::read(&rust_pairs).unwrap();
    assert_eq!(
        main.write_sync_pairs().unwrap(),
        main_dir.join("syncPairs.json")
    );
    assert_eq!(
        fs::read(main_dir.join("syncPairs.json")).unwrap(),
        original_pair
    );
    assert_eq!(fs::read(&rust_pairs).unwrap(), trial_pair);
    assert_eq!(fs::read(&classic_pairs).unwrap(), original_pair);

    let mut rollback = Config::load().unwrap();
    rollback.backend = CliBackend::Classic;
    rollback.save().unwrap();
    let rollback = Config::load().unwrap();
    assert_eq!(
        rollback.sync_paths().unwrap(),
        (classic_local.as_path(), "/")
    );
    let dedicated = Command::new(env::current_exe().unwrap())
        .args([
            "--exact",
            "existing_classic_install_can_try_rust_and_switch_back",
            "--nocapture",
        ])
        .env("FILEN_MENUBAR_CONFIG_NAME", "rust-main")
        .output()
        .unwrap();
    assert!(
        dedicated.status.success(),
        "{}",
        String::from_utf8_lossy(&dedicated.stderr)
    );
    let node = home.join("classic-helper");
    install_fake(
        &node,
        &format!(
            r#"#!/bin/sh
set -eu
[ "$1" = --disable-warning=DEP0169 ] && [ "$3" = --skip-update ] && [ "$4" = --data-dir ] && [ -f "$5/.filen-cli-keep-me-logged-in" ] || exit 20
if [ "$6" = --version ]; then echo '{}'; exit; fi
[ "$#" = 9 ] && [ "$6" = --verbose ] && [ "$7" = sync ] && [ "$9" = --continuous ] || exit 21
printf '%s' "$8" > "$5/last-pair-path"
echo '{{"type":"cycleSuccess"}}'
exec sleep 30
"#,
            bundled_cli_version_output()
        ),
    );
    let state = AppState::new();
    let mut changes = state.subscribe();
    let classic = CliManager::new(
        state,
        FilenCliRuntime::new(node, home.join("filen-cli.cjs"), classic_data.clone()),
    );
    assert!(classic.is_cli_available().await);
    classic.start_sync(&rollback).await.unwrap();
    wait_for_state(&mut changes, SyncState::Synced).await;
    let migration_exe = home.join("migration-helper");
    install_fake(
        &migration_exe,
        r#"#!/bin/sh
set -eu
[ "$1" = --skip-update ] && [ "$2" = --no-log-file ] && [ "$3" = --config-dir ] && [ "$4" -ef . ] || exit 31
shift 4
[ "$#" = 6 ] && [ "$1" = --no-input ] && [ "$2" = --json ] && [ "$3" = sync ] && [ "$4" = --require-existing-pair ] && [ "$5" = --migrate-classic-pair ] && [ "$6" -ef syncPairs.json ] || exit 32
echo launched >> runs
case "$(cat outcome)" in
    hold) echo '{"event":"classicMigrationHeld","reason":"verification"}'; exit 1 ;;
    missing) echo '{"event":"pass_completed"}'; exit 0 ;;
    bad-exit) echo '{"event":"classicMigrationPrepared"}'; exit 1 ;;
    slow) exec sleep 30 ;;
    success) echo '{"event":"classicMigrationPrepared"}' ;;
    *) exit 33 ;;
esac
"#,
    );
    let migration_state = AppState::new();
    let mut migration_changes = migration_state.subscribe();
    let migration = CliManager::new(
        migration_state.clone(),
        FilenCliRuntime::rust_beta(migration_exe, main_dir.clone()),
    );
    main.rust_migrate_classic_pair = true;
    fs::write(
        main_dir.join("syncPairs.json"),
        b"untouched while Classic is active",
    )
    .unwrap();
    assert!(matches!(
        migration.start_sync(&main).await,
        Err(filen_menubar_lib::error::CliError::WriterBusy)
    ));
    assert_eq!(
        fs::read(main_dir.join("syncPairs.json")).unwrap(),
        b"untouched while Classic is active"
    );
    assert!(!main_dir.join("runs").exists());
    classic.stop_sync().await;
    let linked = classic_local.join("keep.txt");
    fs::remove_file(main_dir.join("syncPairs.json")).unwrap();
    std::os::unix::fs::symlink(&linked, main_dir.join("syncPairs.json")).unwrap();
    fs::write(main_dir.join("outcome"), "slow").unwrap();
    migration.start_sync(&main).await.unwrap();
    assert_eq!(fs::read_to_string(&linked).unwrap(), "local contents");
    assert!(matches!(
        classic.start_sync(&rollback).await,
        Err(filen_menubar_lib::error::CliError::WriterBusy)
    ));
    migration.stop_sync().await;
    for (outcome, expected) in [
        (
            "hold",
            SyncState::MigrationHeld(MigrationHoldReason::Verification),
        ),
        (
            "missing",
            SyncState::MigrationHeld(MigrationHoldReason::Unknown),
        ),
        (
            "bad-exit",
            SyncState::MigrationHeld(MigrationHoldReason::Unknown),
        ),
        ("success", SyncState::MigrationPrepared),
    ] {
        fs::write(main_dir.join("outcome"), outcome).unwrap();
        migration.start_sync(&main).await.unwrap();
        wait_for_state(&mut migration_changes, expected).await;
        assert!(!migration.is_running().await);
        assert!(migration_state.get_last_synced().await.is_none());
    }
    migration.stop_sync().await;
    assert_eq!(
        fs::read_to_string(classic_data.join("last-pair-path")).unwrap(),
        classic_pairs.to_str().unwrap()
    );
    assert_eq!(fs::read(&classic_pairs).unwrap(), original_pair);
    for (path, contents) in &sentinels {
        assert_eq!(fs::read_to_string(path).unwrap(), *contents);
    }
}
