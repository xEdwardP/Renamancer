#![cfg(windows)]

use renombrador_core::{
    application::{
        MoveKind, Status,
        apply::{
            self, Attempt, Batch, BatchJournal, BatchStatus, Direction, Event, PlanRow, WriteFolder,
        },
    },
    infrastructure::{
        folder::{NativeBatch, NativeSelection},
        journal::LockedJournal,
        selection::read_selection,
    },
};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

fn make_batch(directory: &Path, renames: &[(&str, &str, MoveKind)]) -> (Batch, NativeBatch) {
    let paths = renames
        .iter()
        .map(|(name, _, _)| directory.join(name))
        .collect::<Vec<_>>();
    let selection = NativeSelection::capture(read_selection(&paths).unwrap()).unwrap();
    let rows = renames
        .iter()
        .map(|(name, destination, movement)| {
            let id = selection
                .files
                .iter()
                .find(|file| file.name == *name)
                .unwrap()
                .id
                .clone();
            PlanRow {
                id,
                original: (*name).into(),
                proposed: Some((*destination).into()),
                status: Some(Status::Ready),
                reason: None,
                cause: None,
                movement: Some(movement.clone()),
            }
        })
        .collect::<Vec<_>>();
    let folder = NativeBatch::reopen(&selection.location()).unwrap();
    let batch = Batch::prepare(
        selection.location(),
        &rows,
        &selection.identities(),
        &folder,
    )
    .unwrap();
    (batch, folder)
}

#[test]
fn a_failed_cleanup_keeps_the_reversal_incident_and_the_v1_close() {
    struct FailedRemoval<'a>(&'a mut LockedJournal);
    impl BatchJournal for FailedRemoval<'_> {
        fn record(&mut self, event: &Event) -> io::Result<()> {
            self.0.record(event)
        }
        fn remove(&mut self) -> io::Result<()> {
            Err(io::Error::other("Retiro simulado"))
        }
    }

    let directory = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    fs::write(directory.path().join("orig.txt"), b"original").unwrap();
    let (batch, folder) = make_batch(
        directory.path(),
        &[("orig.txt", "final.txt", MoveKind::Free)],
    );
    let mut journal = LockedJournal::acquire(data.path()).unwrap().unwrap();
    journal.publish(&batch).unwrap();
    fs::write(directory.path().join("final.txt"), b"ajeno").unwrap();
    let outcome = apply::execute(&batch, &mut FailedRemoval(&mut journal), &folder);
    assert_eq!(outcome.report.batch_status, BatchStatus::Reverted);
    assert!(matches!(
        outcome.report.incident.as_ref().unwrap().phase,
        apply::IncidentPhase::Forward
    ));
    assert!(
        outcome
            .cleanup_issue
            .as_deref()
            .unwrap()
            .contains("Retiro simulado")
    );
    let pending = journal.load().unwrap().unwrap();
    let closed = pending.progress.closed.unwrap();
    assert_eq!(closed.batch_status, BatchStatus::Reverted);
    assert!(matches!(
        closed.incident.unwrap().phase,
        apply::IncidentPhase::Forward
    ));
    assert_eq!(
        fs::read(directory.path().join("orig.txt")).unwrap(),
        b"original"
    );
    assert_eq!(
        fs::read(directory.path().join("final.txt")).unwrap(),
        b"ajeno"
    );
}

#[test]
fn an_existing_v1_close_can_be_verified_and_removed() {
    use io::Write;

    let directory = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    fs::write(directory.path().join("orig.txt"), b"original").unwrap();
    let (batch, folder) = make_batch(
        directory.path(),
        &[("orig.txt", "final.txt", MoveKind::Free)],
    );
    let mut journal = LockedJournal::acquire(data.path()).unwrap().unwrap();
    journal.publish(&batch).unwrap();
    let close = r#"{"kind":"closed","report":{"lotId":"LOT_ID","batchStatus":"kept","incident":null,"rows":[{"originalName":"orig.txt","proposedName":"final.txt","currentName":"orig.txt","expectedName":"final.txt","status":"notAttempted","reason":null,"previewStatus":"ready"}]}}"#;
    writeln!(
        fs::OpenOptions::new()
            .append(true)
            .open(data.path().join("batch.pending.jsonl"))
            .unwrap(),
        "{}",
        close.replace("LOT_ID", &batch.lot_id),
    )
    .unwrap();

    let pending = journal.load().unwrap().unwrap();
    assert_eq!(pending.batch.version, 1);
    let _guards = apply::protect_closed(&pending.batch, &pending.progress, &folder).unwrap();
    journal.sync_pending().unwrap();
    journal.remove().unwrap();
    assert!(journal.load().unwrap().is_none());
    assert_eq!(
        fs::read(directory.path().join("orig.txt")).unwrap(),
        b"original"
    );
}

#[test]
fn publishes_and_applies_a_cycle_and_case_change_without_replacing_entries() {
    let sandbox = tempfile::tempdir().unwrap();
    let directory = sandbox.path().join("archivos");
    let data = sandbox.path().join("datos");
    fs::create_dir(&directory).unwrap();
    for (name, content) in [("a.txt", "alfa"), ("b.txt", "beta"), ("c.txt", "gamma")] {
        fs::write(directory.join(name), content).unwrap();
    }
    let (batch, folder) = make_batch(
        &directory,
        &[
            ("a.txt", "b.txt", MoveKind::DependsOn("f1".into())),
            ("b.txt", "a.txt", MoveKind::DependsOn("f0".into())),
            ("c.txt", "C.txt", MoveKind::CaseOnly),
        ],
    );
    let mut journal = LockedJournal::acquire(&data).unwrap().unwrap();
    assert!(LockedJournal::acquire(&data).unwrap().is_none());
    journal.publish(&batch).unwrap();
    let report = apply::execute(&batch, &mut journal, &folder).report;
    assert_eq!(report.batch_status, BatchStatus::Applied, "{report:?}");
    assert_eq!(fs::read(directory.join("a.txt")).unwrap(), b"beta");
    assert_eq!(fs::read(directory.join("b.txt")).unwrap(), b"alfa");
    assert_eq!(folder.observe("C.txt").unwrap().unwrap().name, "C.txt");
    assert!(journal.load().unwrap().is_none());
}

#[test]
fn occupied_later_destination_rolls_back_previous_changes_and_preserves_occupant() {
    let sandbox = tempfile::tempdir().unwrap();
    let dir = sandbox.path().join("archivos");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("a.txt"), "alfa").unwrap();
    fs::write(dir.join("b.txt"), "beta").unwrap();
    let (batch, folder) = make_batch(
        &dir,
        &[
            ("a.txt", "x.txt", MoveKind::Free),
            ("b.txt", "y.txt", MoveKind::Free),
        ],
    );
    let mut journal = LockedJournal::acquire(&sandbox.path().join("datos"))
        .unwrap()
        .unwrap();
    journal.publish(&batch).unwrap();
    fs::write(dir.join("y.txt"), "tercero").unwrap();
    let report = apply::execute(&batch, &mut journal, &folder).report;
    assert_eq!(report.batch_status, BatchStatus::Reverted, "{report:?}");
    assert_eq!(fs::read(dir.join("a.txt")).unwrap(), b"alfa");
    assert_eq!(fs::read(dir.join("b.txt")).unwrap(), b"beta");
    assert_eq!(fs::read(dir.join("y.txt")).unwrap(), b"tercero");
    assert!(!dir.join("x.txt").exists());
    assert!(journal.load().unwrap().is_none());
}

fn start_move(
    batch: &Batch,
    index: usize,
    journal: &mut LockedJournal,
    folder: &NativeBatch,
) -> Attempt {
    let step = &batch.steps[index];
    let attempt = Attempt {
        step: index,
        direction: Direction::Forward,
        number: 1,
    };
    journal
        .record(&Event::Intent {
            attempt,
            source: folder.observe(&step.from).unwrap(),
            destination: folder.observe(&step.to).unwrap(),
        })
        .unwrap();
    folder
        .move_entry(&step.from, &step.to, batch.entries[step.entry].identity)
        .unwrap();
    attempt
}

#[test]
fn subprocess_journal_writer() {
    let Some(data) = std::env::var_os("RENAMANCER_TEST_PENDING_PATH").map(PathBuf::from) else {
        return;
    };
    let mut journal = LockedJournal::acquire(&data).unwrap().unwrap();
    let pending = journal.load().unwrap().unwrap();
    let folder = NativeBatch::reopen(&pending.batch.folder).unwrap();
    start_move(&pending.batch, 0, &mut journal, &folder);
    std::process::exit(23);
}

#[test]
fn interruption_between_move_and_result_releases_lock_and_preserves_ambiguous_entry() {
    let sandbox = tempfile::tempdir().unwrap();
    let dir = sandbox.path().join("archivos");
    let data = sandbox.path().join("datos");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("a.txt"), "alfa").unwrap();
    let (batch, folder) = make_batch(&dir, &[("a.txt", "x.txt", MoveKind::Free)]);
    let journal = LockedJournal::acquire(&data).unwrap().unwrap();
    journal.publish(&batch).unwrap();
    drop(journal);
    drop(folder);
    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "subprocess_journal_writer"])
        .env("RENAMANCER_TEST_PENDING_PATH", &data)
        .status()
        .unwrap();
    assert_eq!(child.code(), Some(23));
    let mut journal = LockedJournal::acquire(&data).unwrap().unwrap();
    let mut pending = journal.load().unwrap().unwrap();
    let folder = NativeBatch::reopen(&pending.batch.folder).unwrap();
    assert_eq!(
        apply::revert(&pending.batch, &mut pending.progress, &mut journal, &folder)
            .report
            .batch_status,
        BatchStatus::Pending
    );
    assert_eq!(fs::read(dir.join("x.txt")).unwrap(), b"alfa");
    assert!(journal.load().unwrap().is_some());
}

#[test]
fn retrying_a_partial_reversal_skips_the_restored_file_and_keeps_the_occupant() {
    let sandbox = tempfile::tempdir().unwrap();
    let dir = sandbox.path().join("archivos");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("a.txt"), "alfa").unwrap();
    fs::write(dir.join("b.txt"), "beta").unwrap();
    let (batch, folder) = make_batch(
        &dir,
        &[
            ("a.txt", "x.txt", MoveKind::Free),
            ("b.txt", "y.txt", MoveKind::Free),
        ],
    );
    let mut journal = LockedJournal::acquire(&sandbox.path().join("datos"))
        .unwrap()
        .unwrap();
    journal.publish(&batch).unwrap();
    for index in 0..batch.steps.len() {
        let attempt = start_move(&batch, index, &mut journal, &folder);
        journal
            .record(&Event::Result {
                attempt,
                succeeded: true,
                reason: None,
            })
            .unwrap();
    }
    fs::write(dir.join("b.txt"), "tercero").unwrap();
    let mut pending = journal.load().unwrap().unwrap();
    let report = apply::revert(&pending.batch, &mut pending.progress, &mut journal, &folder).report;
    assert_eq!(report.batch_status, BatchStatus::Pending, "{report:?}");
    assert_eq!(fs::read(dir.join("b.txt")).unwrap(), b"tercero");
    assert_eq!(fs::read(dir.join("y.txt")).unwrap(), b"beta");
    assert_eq!(fs::read(dir.join("a.txt")).unwrap(), b"alfa");
    assert!(!dir.join("x.txt").exists());
    fs::rename(dir.join("b.txt"), dir.join("tercero.txt")).unwrap();
    let mut pending = journal.load().unwrap().unwrap();
    assert_eq!(pending.batch.lot_id, batch.lot_id);
    let report = apply::revert(&pending.batch, &mut pending.progress, &mut journal, &folder).report;
    assert_eq!(report.batch_status, BatchStatus::Reverted, "{report:?}");
    assert_eq!(fs::read(dir.join("b.txt")).unwrap(), b"beta");
    assert_eq!(fs::read(dir.join("tercero.txt")).unwrap(), b"tercero");
    assert_eq!(fs::read(dir.join("a.txt")).unwrap(), b"alfa");
    assert!(journal.load().unwrap().is_none());
}

#[test]
fn journal_recovers_only_a_truncated_tail_and_preserves_a_complete_invalid_record() {
    use std::io::Write;
    let sandbox = tempfile::tempdir().unwrap();
    let dir = sandbox.path().join("archivos");
    let data = sandbox.path().join("datos");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("a.txt"), "alfa").unwrap();
    let (batch, _) = make_batch(&dir, &[("a.txt", "x.txt", MoveKind::Free)]);
    let mut journal = LockedJournal::acquire(&data).unwrap().unwrap();
    journal.publish(&batch).unwrap();
    let path = data.join("batch.pending.jsonl");
    let original = fs::read(&path).unwrap();
    let append = |bytes: &[u8]| {
        fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap()
            .write_all(bytes)
            .unwrap()
    };
    append(b"{\"kind\":");
    assert!(journal.load().unwrap().is_some());
    assert_eq!(fs::read(&path).unwrap(), original);
    append(b"{\"kind\":\"desconocido\"}\n");
    let corrupt = fs::read(&path).unwrap();
    assert!(journal.load().is_err());
    assert_eq!(fs::read(&path).unwrap(), corrupt);
    assert_eq!(fs::read(dir.join("a.txt")).unwrap(), b"alfa");
    assert!(!dir.join("x.txt").exists());
}

#[test]
fn a_missing_intent_or_an_unconfirmed_result_stops_further_moves() {
    struct BoundaryFailure<'a> {
        journal: &'a mut LockedJournal,
        during_result: bool,
    }

    impl BatchJournal for BoundaryFailure<'_> {
        fn record(&mut self, event: &Event) -> io::Result<()> {
            if self.during_result {
                self.journal.record(event)?;
                if matches!(event, Event::Intent { .. }) {
                    return Ok(());
                }
            }
            Err(io::Error::other("Fallo simulado al sincronizar el diario."))
        }

        fn remove(&mut self) -> io::Result<()> {
            panic!("Un lote pendiente debe conservar su diario.");
        }
    }

    let sandbox = tempfile::tempdir().unwrap();
    let dir = sandbox.path().join("archivos");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("a.txt"), "alfa").unwrap();
    fs::write(dir.join("b.txt"), "beta").unwrap();
    let (batch, folder) = make_batch(
        &dir,
        &[
            ("a.txt", "x.txt", MoveKind::Free),
            ("b.txt", "y.txt", MoveKind::Free),
        ],
    );
    let mut journal = LockedJournal::acquire(&sandbox.path().join("datos"))
        .unwrap()
        .unwrap();
    journal.publish(&batch).unwrap();
    let mut failed = BoundaryFailure {
        journal: &mut journal,
        during_result: false,
    };
    assert_eq!(
        apply::execute(&batch, &mut failed, &folder)
            .report
            .batch_status,
        BatchStatus::Pending
    );
    assert_eq!(fs::read(dir.join("a.txt")).unwrap(), b"alfa");
    assert!(!dir.join("x.txt").exists());

    let mut failed = BoundaryFailure {
        journal: &mut journal,
        during_result: true,
    };
    assert_eq!(
        apply::execute(&batch, &mut failed, &folder)
            .report
            .batch_status,
        BatchStatus::Pending
    );
    assert_eq!(fs::read(dir.join("x.txt")).unwrap(), b"alfa");
    assert_eq!(fs::read(dir.join("b.txt")).unwrap(), b"beta");
    assert!(!dir.join("y.txt").exists());

    let mut pending = journal.load().unwrap().unwrap();
    let report = apply::revert(&pending.batch, &mut pending.progress, &mut journal, &folder).report;
    assert_eq!(report.batch_status, BatchStatus::Reverted, "{report:?}");
    assert_eq!(fs::read(dir.join("a.txt")).unwrap(), b"alfa");
    assert_eq!(fs::read(dir.join("b.txt")).unwrap(), b"beta");
    assert!(journal.load().unwrap().is_none());
}

#[test]
fn measures_five_hundred_moves_with_the_native_journal() {
    let sandbox = tempfile::tempdir().unwrap();
    let dir = sandbox.path().join("archivos");
    fs::create_dir(&dir).unwrap();
    let names = (0..500)
        .map(|index| (format!("origen-{index}.txt"), format!("final-{index}.txt")))
        .collect::<Vec<_>>();
    for (index, (from, _)) in names.iter().enumerate() {
        fs::write(dir.join(from), index.to_string()).unwrap();
    }
    let renames = names
        .iter()
        .map(|(from, to)| (from.as_str(), to.as_str(), MoveKind::Free))
        .collect::<Vec<_>>();
    let (batch, folder) = make_batch(&dir, &renames);
    let mut journal = LockedJournal::acquire(&sandbox.path().join("datos"))
        .unwrap()
        .unwrap();
    let start = std::time::Instant::now();
    journal.publish(&batch).unwrap();
    let finished = apply::execute(&batch, &mut journal, &folder).report;
    let elapsed = start.elapsed();
    assert_eq!(
        finished.batch_status,
        BatchStatus::Applied,
        "{:?}",
        finished.incident
    );
    assert!(journal.load().unwrap().is_none());
    for (index, (_, to)) in names.iter().enumerate() {
        assert_eq!(fs::read_to_string(dir.join(to)).unwrap(), index.to_string());
    }
    println!(
        "500 cambios independientes, diario y verificación final: {:.1} ms",
        elapsed.as_secs_f64() * 1000.
    );
}
