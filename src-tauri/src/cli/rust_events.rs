//! JSON Lines emitted by `filen-cli-rs 0.3.1 --json sync` for the single configured pair.

use super::{is_network_error, update_transfer, TransferData};
use crate::activity::ActivityHistory;
use crate::state::{AppState, SyncState, TransferDirection};
use serde::{de::IgnoredAny, Deserialize};

#[derive(Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
enum Event {
    PassStarted,
    AwaitingRemote,
    Scanning,
    Planned {
        actions: u32,
    },
    Progress {
        path: String,
        direction: Direction,
        bytes: u64,
        total: u64,
    },
    Uploaded {
        path: String,
    },
    Downloaded {
        path: String,
    },
    CreatingLocalDir,
    CreatingRemoteDir,
    TrashingRemote,
    DeletingLocal,
    MovingLocal,
    MovingRemote,
    AlreadyInSync,
    ActionFailed {
        error: String,
    },
    PassFailed {
        error: String,
    },
    ResolveFailed,
    Refused,
    Interrupted,
    Conflict,
    DeletionsHeld,
    MovedAside,
    PassCompleted(Report),
    WatchStatus {
        state: String,
        consecutive_failures: u32,
        last_error: Option<String>,
        last_error_kind: Option<String>,
        local_events_degraded: Option<String>,
        remote_events_degraded: Option<String>,
    },
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Direction {
    Upload,
    Download,
}

#[derive(Deserialize)]
struct Report {
    // Require these fields: a truncated or incompatible report cannot prove success.
    uploaded: u64,
    downloaded: u64,
    local_dirs_created: u64,
    remote_dirs_created: u64,
    locally_deleted: u64,
    remotely_trashed: u64,
    moved_local: u64,
    moved_remote: u64,
    conflicts: Vec<IgnoredAny>,
    held_deletions: u64,
    errors: Vec<String>,
    unsyncable: Vec<IgnoredAny>,
    moved_aside: Vec<IgnoredAny>,
    interrupted: u64,
    paused: bool,
}

impl Report {
    fn issue(&self) -> Option<SyncState> {
        if !self.errors.is_empty() {
            return Some(if self.errors.iter().all(|error| is_network_error(error)) {
                SyncState::Offline
            } else {
                SyncState::Error
            });
        }
        if self.interrupted > 0 {
            return Some(SyncState::Error);
        }
        (self.paused
            || self.held_deletions > 0
            || !self.conflicts.is_empty()
            || !self.unsyncable.is_empty()
            || !self.moved_aside.is_empty())
        .then_some(SyncState::AttentionRequired)
    }
}

fn failure_state(message: &str) -> SyncState {
    if message.contains("of kind Unauthenticated") {
        SyncState::AttentionRequired
    } else if is_network_error(message) {
        SyncState::Offline
    } else {
        SyncState::Error
    }
}

// The CLI writes command failures as a nested JSON object to stderr. In
// particular, a remote directory or sign-in that needs a prompt exits with 2.
#[derive(Deserialize)]
struct FailureEnvelope {
    error: Failure,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Failure {
    message: String,
    kind: String,
    exit_code: i32,
}

pub(super) fn terminal_failure(line: &str) -> Option<SyncState> {
    let error = serde_json::from_str::<FailureEnvelope>(line).ok()?.error;
    if error.kind == "usage" || error.exit_code == 2 {
        return Some(SyncState::AttentionRequired);
    }
    Some(failure_state(&error.message))
}

#[derive(Default)]
pub(super) struct RustSyncEvents {
    // A refusal is emitted separately and omitted from pass_completed.
    pass_issue: Option<SyncState>,
    watch_needs_attention: bool,
}

impl RustSyncEvents {
    async fn mark_issue(&mut self, state: &AppState, issue: SyncState) {
        // A held path must not hide a failed transfer in the same pass.
        let issue = match (self.pass_issue, issue) {
            (Some(SyncState::Error), _) => SyncState::Error,
            (Some(SyncState::Offline), SyncState::AttentionRequired) => SyncState::Offline,
            (_, issue) => issue,
        };
        self.pass_issue = Some(issue);
        state.set_current_transfer(None).await;
        state.set_sync_state(issue).await;
    }

    pub(super) async fn record(
        &mut self,
        state: Option<&AppState>,
        activity: &ActivityHistory,
        line: Option<&str>,
    ) {
        let event = match line.map(serde_json::from_str::<Event>) {
            Some(Ok(event)) => event,
            _ => {
                log::warn!("Incomplete or invalid Rust CLI sync record");
                if let Some(state) = state {
                    self.mark_issue(state, SyncState::Error).await;
                }
                return;
            }
        };

        // A graceful stop can finish transfers after the caller has cancelled
        // this generation. Keep those receipts, while only the active worker
        // can publish tray state. stop_sync joins us before the next worker.
        let copy = match &event {
            Event::Uploaded { path } => Some(("uploadFile", path)),
            Event::Downloaded { path } => Some(("downloadFile", path)),
            _ => None,
        };
        if let Some((operation, path)) = copy {
            activity.record_transfer(&TransferData {
                operation: Some(operation.into()),
                transfer_type: Some("success".into()),
                relative_path: Some(path.clone()),
                bytes: None,
                size: None,
            });
        }
        let Some(state) = state else {
            return;
        };

        match event {
            Event::PassStarted => {
                self.pass_issue = None;
                state.set_pending_count(0).await;
                state.set_current_transfer(None).await;
                state.set_sync_state(SyncState::Scanning).await;
            }
            Event::AwaitingRemote | Event::Scanning if self.pass_issue.is_none() => {
                state.set_sync_state(SyncState::Scanning).await;
            }
            Event::Planned { actions } => {
                state.set_pending_count(actions).await;
                if actions > 0 && self.pass_issue.is_none() {
                    state.set_sync_state(SyncState::Syncing).await;
                }
            }
            Event::Progress {
                path,
                direction,
                bytes,
                total,
            } => {
                if self.pass_issue.is_none() {
                    let direction = match direction {
                        Direction::Upload => TransferDirection::Upload,
                        Direction::Download => TransferDirection::Download,
                    };
                    update_transfer(state, direction, &path, bytes, total).await;
                    state.set_sync_state(SyncState::Syncing).await;
                }
            }
            // The CLI confirms file transfers when they land. For other planned
            // operations it reports dispatch, with the outcome in the pass summary.
            Event::CreatingLocalDir
            | Event::CreatingRemoteDir
            | Event::TrashingRemote
            | Event::DeletingLocal
            | Event::MovingLocal
            | Event::MovingRemote
            | Event::AlreadyInSync
            | Event::Uploaded { .. }
            | Event::Downloaded { .. } => {
                state
                    .set_pending_count(state.get_pending_count().await.saturating_sub(1))
                    .await;
                if matches!(event, Event::Uploaded { .. } | Event::Downloaded { .. }) {
                    state.set_current_transfer(None).await;
                }
            }
            Event::PassFailed { error } | Event::ActionFailed { error } => {
                log::warn!("Rust CLI sync failed: {error}");
                self.mark_issue(state, failure_state(&error)).await;
            }
            Event::ResolveFailed | Event::Refused | Event::Interrupted => {
                self.mark_issue(state, SyncState::Error).await
            }
            Event::Conflict | Event::DeletionsHeld | Event::MovedAside => {
                self.mark_issue(state, SyncState::AttentionRequired).await
            }
            Event::PassCompleted(report) => {
                log::info!(
                    "Rust pass completed: uploads={}, downloads={}, created_dirs={}, deletions={}, moves={}, conflicts={}, errors={}, held={}, unsyncable={}, moved_aside={}, interrupted={}, paused={}",
                    report.uploaded,
                    report.downloaded,
                    report.local_dirs_created.saturating_add(report.remote_dirs_created),
                    report.locally_deleted.saturating_add(report.remotely_trashed),
                    report.moved_local.saturating_add(report.moved_remote),
                    report.conflicts.len(),
                    report.errors.len(),
                    report.held_deletions,
                    report.unsyncable.len(),
                    report.moved_aside.len(),
                    report.interrupted,
                    report.paused,
                );
                state.set_pending_count(0).await;
                state.set_current_transfer(None).await;
                if let Some(issue) = report.issue() {
                    self.mark_issue(state, issue).await;
                } else if let Some(issue) = self.pass_issue {
                    state.set_sync_state(issue).await;
                } else if self.watch_needs_attention {
                    state.set_sync_state(SyncState::AttentionRequired).await;
                } else {
                    state.set_last_synced_now().await;
                    state.set_sync_state(SyncState::Synced).await;
                }
            }
            Event::WatchStatus {
                state: watch,
                consecutive_failures,
                last_error,
                last_error_kind,
                local_events_degraded,
                remote_events_degraded,
            } => {
                self.watch_needs_attention = watch != "running"
                    || local_events_degraded.is_some()
                    || remote_events_degraded.is_some();
                if last_error_kind.as_deref() == Some("Unauthenticated") {
                    // The watch supplies the typed cause after the less specific pass_failed.
                    self.pass_issue = Some(SyncState::AttentionRequired);
                    state.set_current_transfer(None).await;
                    state.set_sync_state(SyncState::AttentionRequired).await;
                } else if consecutive_failures > 0 {
                    state
                        .set_sync_state(failure_state(last_error.as_deref().unwrap_or("")))
                        .await;
                } else if self.watch_needs_attention {
                    state.set_sync_state(SyncState::AttentionRequired).await;
                }
            }
            Event::Other | Event::Scanning | Event::AwaitingRemote => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activity::ActivityOperation;
    use serde_json::{json, Value};

    fn clean_pass() -> Value {
        json!({"event":"pass_completed", "uploaded":0, "downloaded":0,
               "local_dirs_created":0, "remote_dirs_created":0, "locally_deleted":0,
               "remotely_trashed":0, "moved_local":0, "moved_remote":0, "conflicts":[], "errors":[], "held_deletions":0,
            "unsyncable":[], "moved_aside":[], "interrupted":0,"paused":false})
    }

    async fn emit(
        events: &mut RustSyncEvents,
        state: &AppState,
        activity: &ActivityHistory,
        value: Value,
    ) {
        events
            .record(Some(state), activity, Some(&value.to_string()))
            .await;
    }

    #[tokio::test]
    async fn only_settled_file_transfers_enter_history() {
        let mut events = RustSyncEvents::default();
        let state = AppState::new();
        let activity = ActivityHistory::in_memory();
        for event in [
            json!({"event":"pass_started","mode":"twoWay"}),
            json!({"event":"planned","actions":3}),
            json!({"event":"creating_remote_dir","path":"work"}),
            json!({"event":"progress","direction":"download","path":"work/a","bytes":12,"total":24}),
        ] {
            emit(&mut events, &state, &activity, event).await;
        }
        assert_eq!(state.get_pending_count().await, 2);
        assert_eq!(state.get_current_transfer().await.unwrap().bytes, 12);
        assert!(activity.snapshot_newest_first().is_empty());
        emit(
            &mut events,
            &state,
            &activity,
            json!({"event":"downloaded","path":"work/a"}),
        )
        .await;
        emit(
            &mut events,
            &state,
            &activity,
            json!({"event":"uploaded","path":"work/b"}),
        )
        .await;
        let entries = activity.snapshot_newest_first();
        assert_eq!(state.get_pending_count().await, 0);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].operation, ActivityOperation::UploadFile);
        assert_eq!(entries[1].operation, ActivityOperation::DownloadFile);
        assert_eq!(entries[1].relative_path, "work/a");
        emit(&mut events, &state, &activity, clean_pass()).await;
        assert_eq!(state.get_sync_state().await, SyncState::Synced);
        assert!(state.get_last_synced().await.is_some());
    }

    #[tokio::test]
    async fn only_a_clean_report_marks_a_pass_synced() {
        for (field, problem, expected) in [
            ("conflicts", json!(["a"]), SyncState::AttentionRequired),
            ("held_deletions", json!(5), SyncState::AttentionRequired),
            (
                "unsyncable",
                json!([{"path":"a","reason":"collision"}]),
                SyncState::AttentionRequired,
            ),
            ("moved_aside", json!(["a"]), SyncState::AttentionRequired),
            ("paused", json!(true), SyncState::AttentionRequired),
            ("errors", json!(["Permission denied"]), SyncState::Error),
            ("errors", json!(["Connection refused"]), SyncState::Offline),
            ("interrupted", json!(1), SyncState::Error),
        ] {
            let state = AppState::new();
            let activity = ActivityHistory::in_memory();
            let mut events = RustSyncEvents::default();
            emit(
                &mut events,
                &state,
                &activity,
                json!({"event":"pass_started"}),
            )
            .await;
            let mut report = clean_pass();
            report[field] = problem;
            emit(&mut events, &state, &activity, report).await;
            assert_eq!(state.get_sync_state().await, expected, "{field}");
            assert!(state.get_last_synced().await.is_none(), "{field}");
        }
    }

    #[tokio::test]
    async fn refusal_or_corrupt_record_blocks_success_until_the_next_pass() {
        let state = AppState::new();
        let activity = ActivityHistory::in_memory();
        let mut events = RustSyncEvents::default();
        for record in [
            Some(r#"{"event":"refused","reason":"unsafe root"}"#),
            Some(r#"{"event":"pass_completed"}"#),
            None,
        ] {
            emit(
                &mut events,
                &state,
                &activity,
                json!({"event":"pass_started"}),
            )
            .await;
            events.record(Some(&state), &activity, record).await;
            emit(&mut events, &state, &activity, clean_pass()).await;
            assert_eq!(state.get_sync_state().await, SyncState::Error);
            assert!(state.get_last_synced().await.is_none());
        }
        emit(
            &mut events,
            &state,
            &activity,
            json!({"event":"pass_started"}),
        )
        .await;
        emit(&mut events, &state, &activity, clean_pass()).await;
        assert_eq!(state.get_sync_state().await, SyncState::Synced);
    }

    #[tokio::test]
    async fn watch_names_rejected_session_after_failed_pass() {
        let state = AppState::new();
        let activity = ActivityHistory::in_memory();
        let mut events = RustSyncEvents::default();
        emit(
            &mut events,
            &state,
            &activity,
            json!({"event":"pass_failed","error":"server rejected request"}),
        )
        .await;
        emit(&mut events, &state, &activity, json!({"event":"watch_status","state":"running","last_error_kind":"Unauthenticated","consecutive_failures":1})).await;
        assert_eq!(state.get_sync_state().await, SyncState::AttentionRequired);
    }

    #[tokio::test]
    async fn degraded_watch_survives_a_clean_pass() {
        let state = AppState::new();
        let activity = ActivityHistory::in_memory();
        let mut events = RustSyncEvents::default();
        emit(
            &mut events,
            &state,
            &activity,
            json!({"event":"pass_started"}),
        )
        .await;
        emit(&mut events,&state,&activity,json!({"event":"watch_status","state":"running","consecutive_failures":0,"local_events_degraded":"unavailable"})).await;
        emit(&mut events, &state, &activity, clean_pass()).await;
        assert_eq!(state.get_sync_state().await, SyncState::AttentionRequired);
        assert!(state.get_last_synced().await.is_none());
    }
}
