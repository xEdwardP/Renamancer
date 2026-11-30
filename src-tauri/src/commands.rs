use crate::state::{Operation, PreviewResponse, RevisionNotice, Selection, SelectionState};
use renombrador_core::{
    application::{
        EditPreview, PreviewRequest, Revision,
        apply::{self, Batch, BatchJournal, BatchStatus, Report},
        calculate_preview,
    },
    infrastructure::{
        folder::{NativeBatch, NativeFolder, NativeSelection},
        journal::{LockedJournal, Pending},
        selection,
    },
};
use serde::{Deserialize, Serialize};
use std::{io, path::Path};
use tauri::{AppHandle, Manager, Runtime, State, WebviewWindow, async_runtime::spawn_blocking};
use tauri_plugin_dialog::DialogExt;

#[derive(Serialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum PickResult {
    Cancelled,
    Rejected { reason: String },
    Replaced { selection: Selection },
    Busy { operation: Operation },
}

#[tauri::command]
pub async fn pick_files(
    window: WebviewWindow,
    state: State<'_, SelectionState>,
) -> Result<PickResult, String> {
    let _reservation = match state.reserve(Operation::Selecting) {
        Ok(reservation) => reservation,
        Err(operation) => return Ok(PickResult::Busy { operation }),
    };
    let chosen = spawn_blocking(move || {
        window
            .dialog()
            .file()
            .set_parent(&window)
            .set_title("Seleccionar archivos")
            .blocking_pick_files()
            .map(|files| {
                let paths = files
                    .into_iter()
                    .map(|file| file.into_path())
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|_| "Selecciona únicamente archivos locales.".to_owned())?;
                selection::read_selection(&paths).and_then(NativeSelection::capture)
            })
    })
    .await
    .map_err(|_| "No se pudo abrir el selector de archivos.".to_owned())?;

    Ok(match chosen {
        None => PickResult::Cancelled,
        Some(Err(reason)) => PickResult::Rejected { reason },
        Some(Ok(selection)) => PickResult::Replaced {
            selection: state.replace(selection),
        },
    })
}

#[tauri::command]
pub fn notify_preview_revision(
    state: State<'_, SelectionState>,
    request: Revision,
) -> RevisionNotice {
    state.notify(request)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfirmRequest {
    #[serde(flatten)]
    revision: Revision,
    confirmation_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryRequest {
    lot_id: String,
    observed_position: Option<String>,
    recovery_token: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(
    tag = "status",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Recovery {
    NoPending {
        closed_report: Option<Report>,
    },
    Busy {
        operation: Operation,
    },
    Pending {
        lot_id: String,
        observed_position: String,
        recovery_token: String,
        can_revert: bool,
        can_keep: bool,
        report: Report,
    },
    Unreadable {
        reason: String,
    },
    CleanupPending {
        lot_id: String,
        reason: String,
        report: Option<Report>,
    },
}

#[derive(Debug, Serialize)]
#[serde(
    tag = "status",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum BatchResponse {
    PreviewChanged {
        preview: PreviewResponse,
    },
    StaleConfirmation,
    Busy {
        operation: Operation,
    },
    Rejected,
    RecoveryRequired {
        recovery: Recovery,
    },
    RecoveryChanged {
        recovery: Recovery,
        reason: &'static str,
    },
    Result {
        report: Report,
        cleanup_issue: Option<String>,
    },
}

#[tauri::command]
pub fn reject_preview(state: State<'_, SelectionState>, request: Revision) -> BatchResponse {
    match state.reject(request) {
        Ok(()) => BatchResponse::Rejected,
        Err(Some(operation)) => BatchResponse::Busy { operation },
        Err(None) => BatchResponse::StaleConfirmation,
    }
}

#[tauri::command]
pub async fn apply_batch<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, SelectionState>,
    request: ConfirmRequest,
) -> Result<BatchResponse, String> {
    let data = app
        .path()
        .app_local_data_dir()
        .map_err(|error| error.to_string())?;
    let (reservation, confirmation) = match state.claim(request.revision, &request.confirmation_id)
    {
        Ok(claim) => claim,
        Err(Some(operation)) => return Ok(BatchResponse::Busy { operation }),
        Err(None) => return Ok(BatchResponse::StaleConfirmation),
    };
    let state = state.inner().clone();
    spawn_blocking(move || {
        let _reservation = reservation;
        let mut journal = match LockedJournal::acquire(&data) {
            Ok(Some(journal)) => journal,
            Ok(None) => {
                state.restore_confirmation(confirmation);
                return Ok(BatchResponse::Busy {
                    operation: Operation::OtherInstance,
                });
            }
            Err(error) => return Err(error.to_string()),
        };
        let recovery = current_recovery(&mut journal);
        if !matches!(recovery, Recovery::NoPending { .. }) {
            return Ok(BatchResponse::RecoveryRequired { recovery });
        }
        let preview = calculate_preview(
            &confirmation.selection.files,
            &confirmation.request,
            &mut NativeFolder::new(&confirmation.selection),
            &|| true,
        );
        let plan = apply::projection(&preview, &confirmation.selection.files);
        if plan != confirmation.rows || !matches!(preview, EditPreview::Ready { .. }) {
            return Ok(BatchResponse::PreviewChanged {
                preview: state.refreshed(confirmation, preview),
            });
        }
        let location = confirmation.selection.location();
        let opened = NativeBatch::reopen(&location);
        let outcome = match opened.and_then(|folder| {
            let batch = Batch::prepare(
                location,
                &plan,
                &confirmation.selection.identities(),
                &folder,
            )?;
            journal.publish(&batch)?;
            Ok(apply::execute(&batch, &mut journal, &folder))
        }) {
            Ok(outcome) => outcome,
            Err(error) => Report::preparation_failed(&plan, error).into(),
        };
        state.invalidate_selection();
        Ok(BatchResponse::Result {
            report: outcome.report,
            cleanup_issue: outcome.cleanup_issue,
        })
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn check_pending_batch(
    app: AppHandle,
    state: State<'_, SelectionState>,
) -> Result<Recovery, String> {
    let data = app
        .path()
        .app_local_data_dir()
        .map_err(|error| error.to_string())?;
    let reservation = match state.reserve(Operation::Recovering) {
        Ok(reservation) => reservation,
        Err(operation) => return Ok(Recovery::Busy { operation }),
    };
    spawn_blocking(move || {
        let _reservation = reservation;
        match LockedJournal::acquire(&data) {
            Ok(Some(mut journal)) => current_recovery(&mut journal),
            Ok(None) => Recovery::Busy {
                operation: Operation::OtherInstance,
            },
            Err(error) => Recovery::Unreadable {
                reason: error.to_string(),
            },
        }
    })
    .await
    .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn revert_pending_batch(
    app: AppHandle,
    state: State<'_, SelectionState>,
    request: RecoveryRequest,
) -> Result<BatchResponse, String> {
    recover(app, state, request, false).await
}

#[tauri::command]
pub async fn keep_pending_batch(
    app: AppHandle,
    state: State<'_, SelectionState>,
    request: RecoveryRequest,
) -> Result<BatchResponse, String> {
    recover(app, state, request, true).await
}

async fn recover(
    app: AppHandle,
    state: State<'_, SelectionState>,
    request: RecoveryRequest,
    keep: bool,
) -> Result<BatchResponse, String> {
    let data = app
        .path()
        .app_local_data_dir()
        .map_err(|error| error.to_string())?;
    let reservation = match state.reserve(Operation::Recovering) {
        Ok(reservation) => reservation,
        Err(operation) => return Ok(BatchResponse::Busy { operation }),
    };
    let state = state.inner().clone();
    spawn_blocking(move || {
        let _reservation = reservation;
        let response = recover_locked(&data, request, keep);
        if matches!(&response, BatchResponse::Result { report, .. } if report.batch_status != BatchStatus::Pending) {
            state.invalidate_selection();
        }
        response
    }).await.map_err(|error| error.to_string())
}

fn recover_locked(data: &Path, request: RecoveryRequest, keep: bool) -> BatchResponse {
    let changed = |recovery| BatchResponse::RecoveryChanged {
        recovery,
        reason: "El lote disponible para recuperar cambió. Comprueba el aviso vigente.",
    };
    let mut journal = match LockedJournal::acquire(data) {
        Ok(Some(journal)) => journal,
        Ok(None) => {
            return BatchResponse::Busy {
                operation: Operation::OtherInstance,
            };
        }
        Err(error) => {
            return changed(Recovery::Unreadable {
                reason: error.to_string(),
            });
        }
    };
    let mut pending = match journal.load() {
        Ok(Some(pending)) => pending,
        Ok(None) => {
            return changed(Recovery::NoPending {
                closed_report: None,
            });
        }
        Err(error) => {
            return changed(Recovery::Unreadable {
                reason: error.to_string(),
            });
        }
    };
    if pending.progress.closed.is_some() || pending.batch.lot_id != request.lot_id {
        return changed(current_recovery(&mut journal));
    }
    let folder = match NativeBatch::reopen(&pending.batch.folder) {
        Ok(folder) => folder,
        Err(error) => {
            return changed(Recovery::Unreadable {
                reason: error.to_string(),
            });
        }
    };
    if keep {
        let observed = pending_recovery(&pending, &folder);
        if !matches!(&observed, Recovery::Pending { observed_position, recovery_token, can_keep: true, .. }
            if request.observed_position.as_ref() == Some(observed_position) && request.recovery_token.as_ref() == Some(recovery_token))
        {
            return changed(observed);
        }
    }
    let outcome = if keep {
        apply::keep(&pending.batch, &mut pending.progress, &mut journal, &folder)
    } else {
        apply::revert(&pending.batch, &mut pending.progress, &mut journal, &folder)
    };
    BatchResponse::Result {
        report: outcome.report,
        cleanup_issue: outcome.cleanup_issue,
    }
}

fn settle_closed<Journal, Guards>(
    journal: &mut Journal,
    lot_id: String,
    report: Report,
    protect: impl FnOnce() -> io::Result<Guards>,
    sync: impl FnOnce(&Journal) -> io::Result<()>,
    remove: impl FnOnce(&mut Journal) -> io::Result<()>,
) -> Recovery {
    let _guards = match protect().and_then(|guards| {
        sync(journal)?;
        Ok(guards)
    }) {
        Ok(guards) => guards,
        Err(error) => {
            return Recovery::CleanupPending {
                lot_id,
                reason: error.to_string(),
                report: None,
            };
        }
    };
    match remove(journal) {
        Ok(()) => Recovery::NoPending {
            closed_report: Some(report),
        },
        Err(error) => Recovery::CleanupPending {
            lot_id,
            reason: error.to_string(),
            report: Some(report),
        },
    }
}

fn current_recovery(journal: &mut LockedJournal) -> Recovery {
    match journal.load() {
        Ok(Some(pending)) => {
            if let Some(report) = &pending.progress.closed {
                return settle_closed(
                    journal,
                    pending.batch.lot_id.clone(),
                    report.clone(),
                    || {
                        let folder = NativeBatch::reopen(&pending.batch.folder)?;
                        let guards =
                            apply::protect_closed(&pending.batch, &pending.progress, &folder)?;
                        Ok((folder, guards))
                    },
                    LockedJournal::sync_pending,
                    BatchJournal::remove,
                );
            }
            match NativeBatch::reopen(&pending.batch.folder) {
                Ok(folder) => pending_recovery(&pending, &folder),
                Err(error) => Recovery::Unreadable {
                    reason: error.to_string(),
                },
            }
        }
        Ok(None) => Recovery::NoPending {
            closed_report: None,
        },
        Err(error) => Recovery::Unreadable {
            reason: error.to_string(),
        },
    }
}

#[cfg(test)]
mod cleanup_tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn only_a_verified_and_synchronized_close_can_supply_a_report() {
        struct Guard<'a>(&'a Cell<bool>);
        impl Drop for Guard<'_> {
            fn drop(&mut self) {
                self.0.set(false);
            }
        }

        for point in ["protection", "sync", "remove", "none"] {
            let held = Cell::new(false);
            let report = Report {
                lot_id: Some("lot-a".into()),
                batch_status: BatchStatus::Reverted,
                incident: None,
                rows: vec![],
            };
            let outcome = settle_closed(
                &mut (),
                "lot-a".into(),
                report,
                || {
                    if point == "protection" {
                        return Err(io::Error::other(point));
                    }
                    held.set(true);
                    Ok(Guard(&held))
                },
                |_| {
                    assert!(held.get());
                    if point == "sync" {
                        Err(io::Error::other(point))
                    } else {
                        Ok(())
                    }
                },
                |_| {
                    assert!(held.get());
                    if point == "remove" {
                        Err(io::Error::other(point))
                    } else {
                        Ok(())
                    }
                },
            );
            assert!(!held.get());
            let json = serde_json::to_value(outcome).unwrap();
            if point == "none" {
                assert_eq!(json["status"], "noPending");
                assert_eq!(json["closedReport"]["lotId"], "lot-a");
            } else {
                assert_eq!(json["status"], "cleanupPending");
                assert_eq!(json["lotId"], "lot-a");
                assert_eq!(json["reason"], point);
                assert_eq!(json["report"].is_object(), point == "remove");
            }
        }
    }
}

fn pending_recovery(pending: &Pending, folder: &NativeBatch) -> Recovery {
    let report = apply::inspect(&pending.batch, &pending.progress, folder);
    let token = serde_json::to_string(&report);
    let can_keep = token.is_ok() && apply::can_keep(&pending.batch, &pending.progress, folder);
    Recovery::Pending {
        lot_id: pending.batch.lot_id.clone(),
        observed_position: pending.position.clone(),
        recovery_token: token.unwrap_or_default(),
        can_revert: true,
        can_keep,
        report,
    }
}

#[tauri::command]
pub async fn generate_preview(
    state: State<'_, SelectionState>,
    request: PreviewRequest,
) -> Result<PreviewResponse, &'static str> {
    state.preview(request).await
}
