//! JSON Lines emitted by `filen-cli-rs 0.3.1 --json sync` for the single configured pair.

use super::{is_network_error, text_preview, update_transfer, TransferData};
use crate::activity::ActivityHistory;
use crate::state::{AppState, SyncIssue, SyncReason, SyncState, TransferDirection};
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
    ResolveFailed {
        message: Option<String>,
    },
    Refused {
        reason: Option<String>,
    },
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
    fn issue(&self) -> Option<SyncIssue> {
        if !self.errors.is_empty() {
            // A summary may start with a generic wrapper or a network failure
            // and include the actionable file error later.
            let mut issue = SyncIssue::Offline;
            for error in &self.errors {
                if !is_network_error(error) {
                    let reason = SyncReason::from_message(error, SyncReason::PassFailed);
                    issue = SyncIssue::Error(reason);
                    if reason != SyncReason::PassFailed {
                        break;
                    }
                }
            }
            return Some(issue);
        }
        if self.interrupted > 0 {
            return Some(SyncIssue::Error(SyncReason::Interrupted));
        }
        let reason = if self.paused {
            SyncReason::Paused
        } else if self.held_deletions > 0 {
            SyncReason::DeletionsHeld
        } else if !self.conflicts.is_empty() {
            SyncReason::Conflict
        } else if !self.unsyncable.is_empty() {
            SyncReason::Unsyncable
        } else if !self.moved_aside.is_empty() {
            SyncReason::MovedAside
        } else {
            return None;
        };
        Some(SyncIssue::Attention(reason))
    }
}

fn failure(message: &str, fallback: SyncReason) -> SyncIssue {
    if message.contains("of kind Unauthenticated") {
        SyncIssue::Attention(SyncReason::Authentication)
    } else if is_network_error(message) {
        SyncIssue::Offline
    } else {
        SyncIssue::Error(SyncReason::from_message(message, fallback))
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

pub(super) fn terminal_failure(line: &str) -> Option<SyncIssue> {
    let error = serde_json::from_str::<FailureEnvelope>(line).ok()?.error;
    if error.kind == "usage" || error.exit_code == 2 {
        return Some(SyncIssue::Attention(SyncReason::from_message(
            &error.message,
            SyncReason::InputRequired,
        )));
    }
    Some(failure(&error.message, SyncReason::Exited(error.exit_code)))
}

#[derive(Default)]
pub(super) struct RustSyncEvents {
    // A refusal is emitted separately and omitted from pass_completed.
    pass_issue: Option<SyncIssue>,
    watch_issue: Option<SyncReason>,
}

impl RustSyncEvents {
    async fn mark_issue(&mut self, state: &AppState, issue: SyncIssue) {
        // A held path must not hide a failed transfer in the same pass.
        let issue = match (self.pass_issue, issue) {
            (
                Some(previous @ SyncIssue::Error(_)),
                SyncIssue::Offline
                | SyncIssue::Attention(_)
                | SyncIssue::Error(SyncReason::PassFailed | SyncReason::ActionFailed),
            ) => previous,
            (Some(SyncIssue::Offline), SyncIssue::Attention(_)) => SyncIssue::Offline,
            (_, issue) => issue,
        };
        self.pass_issue = Some(issue);
        state.set_current_transfer(None).await;
        state.set_issue(issue).await;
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
                    self.mark_issue(state, SyncIssue::Error(SyncReason::InvalidRecord))
                        .await;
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
            Event::PassFailed { error } => {
                log::warn!("Rust CLI sync failed: {:?}", text_preview(&error, 1024));
                self.mark_issue(state, failure(&error, SyncReason::PassFailed))
                    .await;
            }
            Event::ActionFailed { error } => {
                log::warn!("Rust CLI action failed: {:?}", text_preview(&error, 1024));
                self.mark_issue(state, failure(&error, SyncReason::ActionFailed))
                    .await;
            }
            Event::ResolveFailed { message } => {
                let error = message.as_deref().unwrap_or_default();
                log::debug!("Rust CLI resolve failed: {:?}", text_preview(error, 1024));
                let reason = SyncReason::from_message(error, SyncReason::ResolveFailed);
                self.mark_issue(state, SyncIssue::Error(reason)).await;
            }
            Event::Refused { reason } => {
                let message = reason.as_deref().unwrap_or_default();
                log::debug!("Rust CLI refusal: {:?}", text_preview(message, 1024));
                let reason = SyncReason::from_message(message, SyncReason::Refused);
                self.mark_issue(state, SyncIssue::Error(reason)).await;
            }
            Event::Interrupted => {
                self.mark_issue(state, SyncIssue::Error(SyncReason::Interrupted))
                    .await
            }
            Event::Conflict => {
                self.mark_issue(state, SyncIssue::Attention(SyncReason::Conflict))
                    .await
            }
            Event::DeletionsHeld => {
                self.mark_issue(state, SyncIssue::Attention(SyncReason::DeletionsHeld))
                    .await
            }
            Event::MovedAside => {
                self.mark_issue(state, SyncIssue::Attention(SyncReason::MovedAside))
                    .await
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
                if let Some(error) = report.errors.first() {
                    log::debug!("First Rust pass error: {:?}", text_preview(error, 1024));
                }
                if let Some(issue) = report.issue() {
                    self.mark_issue(state, issue).await;
                } else if let Some(issue) = self.pass_issue {
                    state.set_issue(issue).await;
                } else if let Some(reason) = self.watch_issue {
                    state.set_issue(SyncIssue::Attention(reason)).await;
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
                self.watch_issue = if watch == "paused" {
                    Some(SyncReason::Paused)
                } else if local_events_degraded.is_some() {
                    Some(SyncReason::LocalWatch)
                } else if remote_events_degraded.is_some() {
                    Some(SyncReason::RemoteWatch)
                } else if watch != "running" {
                    Some(SyncReason::WatchFailed)
                } else {
                    None
                };
                if last_error_kind.as_deref() == Some("Unauthenticated") {
                    // The watch supplies the typed cause after the less specific pass_failed.
                    let issue = SyncIssue::Attention(SyncReason::Authentication);
                    self.pass_issue = Some(issue);
                    state.set_current_transfer(None).await;
                    state.set_issue(issue).await;
                } else if consecutive_failures > 0 {
                    let message = last_error.as_deref().unwrap_or_default();
                    log::debug!(
                        "Rust watch failure {consecutive_failures}: {:?}",
                        text_preview(message, 1024)
                    );
                    // A path in the message may itself contain a phrase such
                    // as "Permission denied". Prefer a specific SDK error kind.
                    let issue = match SyncReason::from_message(
                        last_error_kind.as_deref().unwrap_or_default(),
                        SyncReason::WatchFailed,
                    ) {
                        SyncReason::WatchFailed => failure(message, SyncReason::WatchFailed),
                        reason => SyncIssue::Error(reason),
                    };
                    let issue = match (issue, self.pass_issue) {
                        (
                            SyncIssue::Error(SyncReason::WatchFailed),
                            Some(previous @ SyncIssue::Error(_)),
                        ) => previous,
                        (issue, _) => issue,
                    };
                    state.set_issue(issue).await;
                } else if let Some(reason) = self.watch_issue {
                    state
                        .set_issue(self.pass_issue.unwrap_or(SyncIssue::Attention(reason)))
                        .await;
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
    async fn a_failed_action_keeps_its_cause_through_the_summary_until_retry() {
        let state = AppState::new();
        let activity = ActivityHistory::in_memory();
        let mut events = RustSyncEvents::default();
        let rx = state.subscribe();
        let mut summary = clean_pass();
        summary["errors"] = json!(["one operation failed"]);
        for event in [
            json!({"event":"action_failed","error":"EACCES: /private/path\nuser@example.org"}),
            json!({"event":"action_failed","error":"another operation failed"}),
            json!({"event":"deletions_held"}),
            summary,
            json!({"event":"watch_status","state":"running","consecutive_failures":0,"local_events_degraded":"unavailable"}),
            json!({"event":"watch_status","state":"running","consecutive_failures":1}),
        ] {
            emit(&mut events, &state, &activity, event).await;
            assert_eq!(rx.borrow().sync_state, SyncState::Error);
            assert_eq!(rx.borrow().reason, Some(SyncReason::PermissionDenied));
        }
        emit(
            &mut events,
            &state,
            &activity,
            json!({"event":"pass_started"}),
        )
        .await;
        assert_eq!(rx.borrow().reason, None);
        emit(&mut events, &state, &activity, clean_pass()).await;
        assert_eq!(rx.borrow().sync_state, SyncState::Synced);
        assert_eq!(rx.borrow().reason, None);
    }

    #[tokio::test]
    async fn report_and_watch_only_errors_have_specific_causes() {
        let state = AppState::new();
        let activity = ActivityHistory::in_memory();
        let mut events = RustSyncEvents::default();
        let rx = state.subscribe();
        let mut summary = clean_pass();
        summary["errors"] = json!([
            "connection reset",
            "unknown failure",
            "No space left on device"
        ]);
        emit(&mut events, &state, &activity, summary).await;
        assert_eq!(rx.borrow().reason, Some(SyncReason::StorageFull));
        emit(
            &mut events,
            &state,
            &activity,
            json!({
                "event":"watch_status", "state":"running", "consecutive_failures":1,
                "last_error":"database is locked"
            }),
        )
        .await;
        assert_eq!(rx.borrow().reason, Some(SyncReason::DatabaseLocked));
        emit(
            &mut events,
            &state,
            &activity,
            json!({
                "event":"watch_status", "state":"running", "consecutive_failures":2,
                "last_error":"operation failed", "last_error_kind":"MaxStorageReached"
            }),
        )
        .await;
        assert_eq!(rx.borrow().reason, Some(SyncReason::QuotaExceeded));
    }

    #[tokio::test]
    async fn typed_watch_error_takes_priority_over_words_in_the_path() {
        let state = AppState::new();
        let activity = ActivityHistory::in_memory();
        let mut events = RustSyncEvents::default();
        for path in ["Permission denied.txt", "network/notes.txt"] {
            emit(
                &mut events,
                &state,
                &activity,
                json!({
                    "event":"watch_status", "state":"running", "consecutive_failures":1,
                    "last_error":format!("upload failed for {path}"),
                    "last_error_kind":"MaxStorageReached"
                }),
            )
            .await;
            assert_eq!(state.get_sync_state().await, SyncState::Error);
            assert_eq!(
                state.subscribe().borrow().reason,
                Some(SyncReason::QuotaExceeded)
            );
        }
    }

    #[tokio::test]
    async fn storage_halts_distinguish_local_disk_space_from_remote_quota() {
        for (error, kind, expected) in [
            (
                "the local disk is full: no further downloads were started this pass",
                "IO",
                SyncReason::StorageFull,
            ),
            (
                "the account's storage is full: no further uploads were started this pass",
                "MaxStorageReached",
                SyncReason::QuotaExceeded,
            ),
        ] {
            let state = AppState::new();
            let activity = ActivityHistory::in_memory();
            let mut events = RustSyncEvents::default();
            let mut summary = clean_pass();
            summary["errors"] = json!([error]);
            let watch = json!({"event":"watch_status","state":"running","consecutive_failures":1,
                               "last_error_kind":kind,"last_error":error});
            for record in [summary, watch] {
                emit(&mut events, &state, &activity, record).await;
                assert_eq!(state.subscribe().borrow().reason, Some(expected));
            }
        }
    }

    #[tokio::test]
    async fn paused_watcher_identifies_the_pair_as_paused() {
        let state = AppState::new();
        let activity = ActivityHistory::in_memory();
        let mut events = RustSyncEvents::default();
        emit(
            &mut events,
            &state,
            &activity,
            json!({
                "event":"watch_status","state":"paused","consecutive_failures":0
            }),
        )
        .await;
        assert_eq!(state.get_sync_state().await, SyncState::AttentionRequired);
        assert_eq!(state.subscribe().borrow().reason, Some(SyncReason::Paused));
    }

    #[tokio::test]
    async fn refusal_or_corrupt_record_blocks_success_until_the_next_pass() {
        let state = AppState::new();
        let activity = ActivityHistory::in_memory();
        let mut events = RustSyncEvents::default();
        for (record, reason) in [
            (
                Some(r#"{"event":"resolve_failed","path":"x","message":"Permission denied"}"#),
                SyncReason::PermissionDenied,
            ),
            (
                Some(r#"{"event":"refused","reason":"unsafe root"}"#),
                SyncReason::UnsafeRoot,
            ),
            (
                Some(r#"{"event":"pass_completed"}"#),
                SyncReason::InvalidRecord,
            ),
            (None, SyncReason::InvalidRecord),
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
            assert_eq!(state.subscribe().borrow().reason, Some(reason));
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
        assert_eq!(
            state.subscribe().borrow().reason,
            Some(SyncReason::Authentication)
        );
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
        assert_eq!(
            state.subscribe().borrow().reason,
            Some(SyncReason::LocalWatch)
        );
        assert!(state.get_last_synced().await.is_none());
    }
}
