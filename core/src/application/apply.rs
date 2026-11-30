use super::{EditPreview, FileEntry, MoveKind, PlanCause, Status};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    io,
};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[repr(C)]
pub struct Identity {
    pub volume: u64,
    pub file: [u8; 16],
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Location {
    pub path: Vec<u16>,
    pub identity: Identity,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Observation {
    pub name: String,
    pub identity: Identity,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub links: Option<u32>,
}

pub trait WriteFolder {
    type Protection;
    fn budget(&self) -> usize;
    fn observe(&self, name: &str) -> io::Result<Option<Observation>>;
    fn move_entry(&self, from: &str, to: &str, identity: Identity) -> io::Result<()>;
    fn protect(&self, expected: &[Observation]) -> io::Result<Self::Protection>;
}

pub trait BatchJournal {
    fn record(&mut self, event: &Event) -> io::Result<()>;
    fn remove(&mut self) -> io::Result<()>;
}

#[derive(Clone, Debug)]
pub struct PlanRow {
    pub id: String,
    pub original: String,
    pub proposed: Option<String>,
    pub status: Option<Status>,
    pub reason: Option<String>,
    pub movement: Option<MoveKind>,
    pub cause: Option<PlanCause>,
}

impl PartialEq for PlanRow {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
            && self.original == other.original
            && self.proposed == other.proposed
            && self.status == other.status
            && self.movement == other.movement
            && self.cause == other.cause
    }
}

impl Eq for PlanRow {}

pub fn projection(preview: &EditPreview, files: &[FileEntry]) -> Vec<PlanRow> {
    let EditPreview::Ready { rows } = preview else {
        return Vec::new();
    };
    let names: HashMap<_, _> = files
        .iter()
        .map(|file| (file.id.as_str(), &file.name))
        .collect();
    rows.iter()
        .filter_map(|row| {
            Some(PlanRow {
                id: row.file_id.clone(),
                original: (*names.get(row.file_id.as_str())?).clone(),
                proposed: row.proposed_name.clone(),
                status: row.status,
                reason: row.reason.clone(),
                cause: row.plan_cause.clone(),
                movement: (row.status == Some(Status::Ready))
                    .then(|| row.move_kind.clone())
                    .flatten(),
            })
        })
        .collect()
}

#[derive(Debug, Deserialize, Serialize)]
pub struct Participant {
    pub original: String,
    pub destination: String,
    pub temporary: Option<String>,
    pub identity: Identity,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct Step {
    pub entry: usize,
    pub from: String,
    pub to: String,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct Batch {
    pub version: u32,
    pub lot_id: UuidText,
    pub folder: Location,
    pub entries: Vec<Participant>,
    pub omitted: Vec<ReportRow>,
    pub steps: Vec<Step>,
}

pub type UuidText = String;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Direction {
    Forward,
    Reverse,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct Attempt {
    pub step: usize,
    pub direction: Direction,
    pub number: usize,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Event {
    Intent {
        attempt: Attempt,
        source: Option<Observation>,
        destination: Option<Observation>,
    },
    Result {
        attempt: Attempt,
        succeeded: bool,
        reason: Option<String>,
    },
    Reconciled {
        attempt: Attempt,
        unchanged: bool,
    },
    Rechecked {
        attempt: Attempt,
    },
    Closed {
        report: Report,
    },
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum BatchStatus {
    PreparationFailed,
    Applied,
    Reverted,
    Kept,
    Pending,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub lot_id: Option<String>,
    pub batch_status: BatchStatus,
    pub incident: Option<Incident>,
    pub rows: Vec<ReportRow>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum IncidentPhase {
    Preparation,
    Forward,
    Reverse,
    Journal,
    Verification,
    Cleanup,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Incident {
    pub phase: IncidentPhase,
    pub message: String,
}

impl Incident {
    fn new(phase: IncidentPhase, cause: impl ToString) -> Self {
        Self {
            phase,
            message: cause.to_string(),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportRow {
    pub original_name: String,
    pub proposed_name: Option<String>,
    pub current_name: Option<String>,
    pub expected_name: Option<String>,
    pub status: RowResult,
    pub reason: Option<String>,
    pub preview_status: Option<Status>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RowResult {
    Applied,
    Restored,
    FailedWithoutMove,
    UnchangedAfterInterruption,
    NotAttempted,
    Omitted,
    Pending,
}

impl Report {
    pub fn preparation_failed(rows: &[PlanRow], cause: impl ToString) -> Self {
        Self {
            lot_id: None,
            batch_status: BatchStatus::PreparationFailed,
            incident: Some(Incident::new(IncidentPhase::Preparation, cause)),
            rows: rows.iter().map(ReportRow::before_moving).collect(),
        }
    }
}

impl ReportRow {
    fn before_moving(row: &PlanRow) -> Self {
        let status = if row.status == Some(Status::Ready) {
            RowResult::NotAttempted
        } else {
            RowResult::Omitted
        };
        Self {
            original_name: row.original.clone(),
            proposed_name: row.proposed.clone(),
            current_name: None,
            expected_name: None,
            status,
            reason: row.reason.clone(),
            preview_status: row.status,
        }
    }
}

fn invalid() -> io::Error {
    io::Error::other("El diario del lote contiene una secuencia inválida.")
}

fn component(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name
            .chars()
            .any(crate::domain::file_name::invalid_character)
        && !name.ends_with(['.', ' '])
        && name.encode_utf16().count() <= 255
}

impl Batch {
    pub fn prepare(
        folder: Location,
        rows: &[PlanRow],
        identities: &HashMap<String, Identity>,
        fs: &impl WriteFolder,
    ) -> io::Result<Self> {
        let uuid = Uuid::new_v4();
        let mut dependent = HashSet::new();
        for row in rows {
            match &row.movement {
                Some(MoveKind::DependsOn(other)) => {
                    dependent.insert(row.id.as_str());
                    dependent.insert(other.as_str());
                }
                Some(MoveKind::CaseOnly) => {
                    dependent.insert(row.id.as_str());
                }
                _ => {}
            }
        }
        let mut reserved = HashSet::new();
        for row in rows {
            reserved.insert(row.original.to_ascii_uppercase());
            if let Some(name) = &row.proposed {
                reserved.insert(name.to_ascii_uppercase());
            }
        }
        let mut entries = Vec::new();
        let mut omitted = Vec::new();
        for row in rows {
            if row.status != Some(Status::Ready) {
                omitted.push(ReportRow::before_moving(row));
                continue;
            }
            let identity = *identities.get(&row.id).ok_or_else(invalid)?;
            let destination = row.proposed.clone().ok_or_else(invalid)?;
            if row.movement.is_none()
                || !component(&row.original)
                || !component(&destination)
                || row.original.encode_utf16().count() > fs.budget()
                || destination.encode_utf16().count() > fs.budget()
            {
                return Err(invalid());
            }
            let temporary =
                if dependent.contains(row.id.as_str()) {
                    let mut available = None;
                    for attempt in 0..32 {
                        let name = temporary_name(uuid, entries.len(), attempt);
                        if name.len() <= fs.budget()
                            && !reserved.contains(&name)
                            && fs.observe(&name)?.is_none()
                        {
                            reserved.insert(name.clone());
                            available = Some(name);
                            break;
                        }
                    }
                    Some(available.ok_or_else(|| {
                        io::Error::other("No se encontró un nombre temporal seguro.")
                    })?)
                } else {
                    None
                };
            entries.push(Participant {
                original: row.original.clone(),
                destination,
                temporary,
                identity,
            });
        }
        let steps = planned_steps(&entries);
        let batch = Self {
            version: 1,
            lot_id: uuid.to_string(),
            folder,
            entries,
            omitted,
            steps,
        };
        batch.validate()?;
        Ok(batch)
    }

    pub fn validate(&self) -> io::Result<()> {
        if self.version != 1
            || Uuid::parse_str(&self.lot_id).is_err()
            || self.entries.is_empty()
            || self.folder.path.is_empty()
            || self.folder.path.contains(&0)
            || self.entries.iter().any(|entry| {
                !component(&entry.original)
                    || !component(&entry.destination)
                    || entry
                        .temporary
                        .as_deref()
                        .is_some_and(|name| !component(name))
            })
        {
            return Err(invalid());
        }
        let planned = planned_steps(&self.entries);
        if !planned
            .iter()
            .map(|s| (&s.entry, &s.from, &s.to))
            .eq(self.steps.iter().map(|s| (&s.entry, &s.from, &s.to)))
        {
            return Err(invalid());
        }
        Ok(())
    }
}

fn planned_steps(entries: &[Participant]) -> Vec<Step> {
    let mut steps = Vec::new();
    for (entry, item) in entries
        .iter()
        .enumerate()
        .filter(|(_, item)| item.temporary.is_none())
    {
        steps.push(Step {
            entry,
            from: item.original.clone(),
            to: item.destination.clone(),
        });
    }
    for (entry, item) in entries.iter().enumerate() {
        if let Some(name) = &item.temporary {
            steps.push(Step {
                entry,
                from: item.original.clone(),
                to: name.clone(),
            });
        }
    }
    for (entry, item) in entries.iter().enumerate() {
        if let Some(name) = &item.temporary {
            steps.push(Step {
                entry,
                from: name.clone(),
                to: item.destination.clone(),
            });
        }
    }
    steps
}

fn temporary_name(uuid: Uuid, ordinal: usize, attempt: usize) -> String {
    const SPACE: u64 = 36_u64.pow(7);
    let mut number = (u64::from_be_bytes(uuid.as_bytes()[8..].try_into().unwrap()) % SPACE
        + (ordinal as u64 % SPACE) * 32
        + attempt as u64)
        % SPACE;
    let mut name = *b"R0000000.TMP";
    for unit in name[1..8].iter_mut().rev() {
        *unit = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ"[(number % 36) as usize];
        number /= 36;
    }
    String::from_utf8(name.to_vec()).unwrap()
}

#[derive(Default)]
pub struct Progress {
    active: Option<Attempt>,
    forward: HashSet<usize>,
    reversed: HashSet<usize>,
    unclear: HashMap<usize, Attempt>,
    prior_sources: HashMap<usize, Option<Observation>>,
    failures: HashMap<usize, String>,
    observed_unchanged: HashSet<usize>,
    attempts: HashMap<(usize, bool), usize>,
    reverting: bool,
    pub closed: Option<Report>,
}

impl Progress {
    pub fn read(batch: &Batch, events: &[Event]) -> io::Result<Self> {
        batch.validate()?;
        let mut progress = Self::default();
        for event in events {
            progress.accept(batch, event)?;
        }
        Ok(progress)
    }

    fn accept(&mut self, batch: &Batch, event: &Event) -> io::Result<()> {
        if self.closed.is_some() {
            return Err(invalid());
        }
        match event {
            Event::Closed { report } => {
                if self.active.is_some()
                    || !self.unclear.is_empty()
                    || report.lot_id.as_deref() != Some(&batch.lot_id)
                    || matches!(
                        report.batch_status,
                        BatchStatus::Pending | BatchStatus::PreparationFailed
                    )
                {
                    return Err(invalid());
                }
                self.closed = Some(report.clone());
            }
            Event::Intent {
                attempt, source, ..
            } => {
                let key = (attempt.step, attempt.direction == Direction::Reverse);
                let next = self.attempts.get(&key).copied().unwrap_or(0) + 1;
                if attempt.step >= batch.steps.len()
                    || self.active.is_some()
                    || self.unclear.contains_key(&attempt.step)
                    || attempt.number != next
                    || (key.1
                        && (!self.forward.contains(&attempt.step)
                            || self.reversed.contains(&attempt.step)))
                    || (!key.1
                        && (attempt.step != self.forward.len() || next > 1 || self.reverting))
                {
                    return Err(invalid());
                }
                self.attempts.insert(key, next);
                self.prior_sources.insert(attempt.step, source.clone());
                self.reverting |= key.1;
                self.active = Some(*attempt);
            }
            Event::Result {
                attempt,
                succeeded,
                reason,
            } => {
                if self.active != Some(*attempt) {
                    return Err(invalid());
                }
                self.active = None;
                self.prior_sources.remove(&attempt.step);
                if *succeeded {
                    if attempt.direction == Direction::Forward {
                        self.forward.insert(attempt.step);
                    } else {
                        self.reversed.insert(attempt.step);
                    }
                } else {
                    self.reverting = true;
                    if let Some(reason) = reason {
                        self.failures.insert(attempt.step, reason.clone());
                    }
                }
            }
            Event::Reconciled { attempt, unchanged } => {
                if self.active != Some(*attempt) {
                    return Err(invalid());
                }
                self.active = None;
                self.reverting = true;
                if *unchanged {
                    self.prior_sources.remove(&attempt.step);
                    self.observed_unchanged.insert(attempt.step);
                } else {
                    self.unclear.insert(attempt.step, *attempt);
                }
            }
            Event::Rechecked { attempt } => {
                if self.unclear.remove(&attempt.step) != Some(*attempt) {
                    return Err(invalid());
                }
                self.prior_sources.remove(&attempt.step);
                self.observed_unchanged.insert(attempt.step);
            }
        }
        Ok(())
    }

    fn record(
        &mut self,
        batch: &Batch,
        journal: &mut impl BatchJournal,
        event: Event,
    ) -> io::Result<()> {
        journal.record(&event)?;
        self.accept(batch, &event)
    }
}

fn run_step(
    batch: &Batch,
    progress: &mut Progress,
    journal: &mut impl BatchJournal,
    fs: &impl WriteFolder,
    step: usize,
    direction: Direction,
) -> Result<Result<(), String>, Incident> {
    let plan = &batch.steps[step];
    let reverse = direction == Direction::Reverse;
    let (from, to) = if reverse {
        (&plan.to, &plan.from)
    } else {
        (&plan.from, &plan.to)
    };
    let number = progress
        .attempts
        .get(&(step, reverse))
        .copied()
        .unwrap_or(0)
        + 1;
    let attempt = Attempt {
        step,
        direction,
        number,
    };
    let source = fs
        .observe(from)
        .map_err(|error| Incident::new(IncidentPhase::Verification, error))?;
    let destination = fs
        .observe(to)
        .map_err(|error| Incident::new(IncidentPhase::Verification, error))?;
    progress
        .record(
            batch,
            journal,
            Event::Intent {
                attempt,
                source,
                destination,
            },
        )
        .map_err(|error| Incident::new(IncidentPhase::Journal, error))?;
    let result = fs
        .move_entry(from, to, batch.entries[plan.entry].identity)
        .map_err(|error| error.to_string());
    progress
        .record(
            batch,
            journal,
            Event::Result {
                attempt,
                succeeded: result.is_ok(),
                reason: result.as_ref().err().cloned(),
            },
        )
        .map_err(|error| Incident::new(IncidentPhase::Journal, error))?;
    Ok(result)
}

#[derive(Debug)]
pub struct ExecutionOutcome {
    pub report: Report,
    pub cleanup_issue: Option<String>,
}

impl From<Report> for ExecutionOutcome {
    fn from(report: Report) -> Self {
        Self {
            report,
            cleanup_issue: None,
        }
    }
}

pub fn execute(
    batch: &Batch,
    journal: &mut impl BatchJournal,
    fs: &impl WriteFolder,
) -> ExecutionOutcome {
    let mut progress = Progress::default();
    for step in 0..batch.steps.len() {
        match run_step(batch, &mut progress, journal, fs, step, Direction::Forward) {
            Ok(Ok(())) => {}
            Ok(Err(reason)) => {
                return reverse(
                    batch,
                    &mut progress,
                    journal,
                    fs,
                    Some(Incident::new(IncidentPhase::Forward, reason)),
                );
            }
            Err(incident) => {
                return report(batch, &progress, fs, BatchStatus::Pending, Some(incident)).into();
            }
        }
    }
    finish(
        batch,
        &mut progress,
        journal,
        fs,
        BatchStatus::Applied,
        None,
    )
}

fn reconcile(
    batch: &Batch,
    progress: &mut Progress,
    journal: &mut impl BatchJournal,
    fs: &impl WriteFolder,
) -> io::Result<()> {
    let mut attempts = progress.unclear.values().copied().collect::<Vec<_>>();
    attempts.sort_by_key(|intent| intent.step);
    if let Some(attempt) = progress.active {
        attempts.insert(0, attempt);
    }
    for attempt in attempts {
        let step = &batch.steps[attempt.step];
        let (from, to) = if attempt.direction == Direction::Forward {
            (&step.from, &step.to)
        } else {
            (&step.to, &step.from)
        };
        let expected = batch.entries[step.entry].identity;
        let recorded = progress
            .prior_sources
            .get(&attempt.step)
            .and_then(Option::as_ref);
        let unchanged = matches!(fs.observe(from), Ok(Some(found)) if found.name == *from && found.identity == expected && Some(&found) == recorded)
            && matches!(fs.observe(to), Ok(found) if found.as_ref().is_none_or(|item| item.identity != expected));
        if progress.active == Some(attempt) {
            progress.record(batch, journal, Event::Reconciled { attempt, unchanged })?;
        } else if unchanged {
            progress.record(batch, journal, Event::Rechecked { attempt })?;
        }
    }
    Ok(())
}

pub fn revert(
    batch: &Batch,
    progress: &mut Progress,
    journal: &mut impl BatchJournal,
    fs: &impl WriteFolder,
) -> ExecutionOutcome {
    if let Err(error) = reconcile(batch, progress, journal, fs) {
        return report(
            batch,
            progress,
            fs,
            BatchStatus::Pending,
            Some(Incident::new(IncidentPhase::Journal, error)),
        )
        .into();
    }
    reverse(batch, progress, journal, fs, None)
}

fn reverse(
    batch: &Batch,
    progress: &mut Progress,
    journal: &mut impl BatchJournal,
    fs: &impl WriteFolder,
    mut incident: Option<Incident>,
) -> ExecutionOutcome {
    let mut blocked = HashSet::new();
    for &index in progress.unclear.keys() {
        let step = &batch.steps[index];
        blocked.insert(step.from.to_ascii_lowercase());
        blocked.insert(step.to.to_ascii_lowercase());
    }
    for index in (0..batch.steps.len()).rev() {
        if !progress.forward.contains(&index) || progress.reversed.contains(&index) {
            continue;
        }
        let step = &batch.steps[index];
        let from = step.from.to_ascii_lowercase();
        let to = step.to.to_ascii_lowercase();
        if blocked.contains(&from) || blocked.contains(&to) {
            blocked.extend([from, to]);
            continue;
        }
        match run_step(batch, progress, journal, fs, index, Direction::Reverse) {
            Ok(Ok(())) => {}
            Ok(Err(reason)) => {
                incident.get_or_insert_with(|| Incident::new(IncidentPhase::Reverse, reason));
                blocked.extend([from, to]);
            }
            Err(incident) => {
                return report(batch, progress, fs, BatchStatus::Pending, Some(incident)).into();
            }
        }
    }
    if !blocked.is_empty() {
        return report(batch, progress, fs, BatchStatus::Pending, incident).into();
    }
    finish(
        batch,
        progress,
        journal,
        fs,
        BatchStatus::Reverted,
        incident,
    )
}

fn locations(batch: &Batch, progress: &Progress) -> Vec<String> {
    let mut names = batch
        .entries
        .iter()
        .map(|entry| entry.original.clone())
        .collect::<Vec<_>>();
    for (index, step) in batch.steps.iter().enumerate() {
        if progress.forward.contains(&index) {
            names[step.entry] = step.to.clone();
        }
    }
    for (index, step) in batch.steps.iter().enumerate().rev() {
        if progress.reversed.contains(&index) {
            names[step.entry] = step.from.clone();
        }
    }
    names
}

pub fn can_keep(batch: &Batch, progress: &Progress, fs: &impl WriteFolder) -> bool {
    progress.active.is_none() && progress.unclear.is_empty()
        && locations(batch, progress).iter().zip(&batch.entries).all(|(name, entry)| {
            (name == &entry.original || name == &entry.destination)
                && matches!(fs.observe(name), Ok(Some(found)) if found.name == *name && found.identity == entry.identity)
        })
}

pub fn inspect(batch: &Batch, progress: &Progress, fs: &impl WriteFolder) -> Report {
    report(batch, progress, fs, BatchStatus::Pending, None)
}

pub fn protect_closed<F: WriteFolder>(
    batch: &Batch,
    progress: &Progress,
    folder: &F,
) -> io::Result<F::Protection> {
    let closed = progress.closed.as_ref().ok_or_else(invalid)?;
    let mut expected = Vec::with_capacity(batch.entries.len());
    for (entry, row) in batch.entries.iter().zip(&closed.rows) {
        let name = row.current_name.as_ref().ok_or_else(invalid)?;
        if row.original_name != entry.original
            || (name != &entry.original && name != &entry.destination)
        {
            return Err(invalid());
        }
        expected.push(Observation {
            name: name.clone(),
            identity: entry.identity,
            links: None,
        });
    }
    if expected.len() != batch.entries.len() {
        return Err(invalid());
    }
    let guards = folder.protect(&expected)?;
    verify_temporaries(batch, folder)?;
    Ok(guards)
}

fn verify_temporaries(batch: &Batch, folder: &impl WriteFolder) -> io::Result<()> {
    for entry in &batch.entries {
        if let Some(name) = &entry.temporary
            && folder
                .observe(name)?
                .is_some_and(|found| found.identity == entry.identity)
        {
            return Err(io::Error::other(
                "Una entrada del lote conserva un nombre temporal.",
            ));
        }
    }
    Ok(())
}

pub fn keep(
    batch: &Batch,
    progress: &mut Progress,
    journal: &mut impl BatchJournal,
    fs: &impl WriteFolder,
) -> ExecutionOutcome {
    if !can_keep(batch, progress, fs) {
        return report(
            batch,
            progress,
            fs,
            BatchStatus::Pending,
            Some(Incident::new(
                IncidentPhase::Verification,
                "El lote aún requiere comprobación o reversión.",
            )),
        )
        .into();
    }
    finish(batch, progress, journal, fs, BatchStatus::Kept, None)
}

fn finish(
    batch: &Batch,
    progress: &mut Progress,
    journal: &mut impl BatchJournal,
    fs: &impl WriteFolder,
    status: BatchStatus,
    incident: Option<Incident>,
) -> ExecutionOutcome {
    let expected = locations(batch, progress)
        .into_iter()
        .zip(&batch.entries)
        .map(|(name, entry)| Observation {
            name,
            identity: entry.identity,
            links: None,
        })
        .collect::<Vec<_>>();
    let _guards = match fs.protect(&expected) {
        Ok(guards) => guards,
        Err(error) => {
            return report(
                batch,
                progress,
                fs,
                BatchStatus::Pending,
                Some(Incident::new(IncidentPhase::Verification, error)),
            )
            .into();
        }
    };
    if let Err(error) = verify_temporaries(batch, fs) {
        return report(
            batch,
            progress,
            fs,
            BatchStatus::Pending,
            Some(Incident::new(IncidentPhase::Verification, error)),
        )
        .into();
    }
    let result = report(batch, progress, fs, status, incident);
    if let Err(error) = progress.record(
        batch,
        journal,
        Event::Closed {
            report: result.clone(),
        },
    ) {
        return report(
            batch,
            progress,
            fs,
            BatchStatus::Pending,
            Some(Incident::new(IncidentPhase::Journal, error)),
        )
        .into();
    }
    let cleanup_issue = journal
        .remove()
        .err()
        .map(|error| format!("El lote se resolvió. Queda pendiente retirar el diario: {error}"));
    ExecutionOutcome {
        report: result,
        cleanup_issue,
    }
}

fn report(
    batch: &Batch,
    progress: &Progress,
    fs: &impl WriteFolder,
    status: BatchStatus,
    incident: Option<Incident>,
) -> Report {
    let expected = locations(batch, progress);
    let mut rows = batch
        .entries
        .iter()
        .enumerate()
        .map(|(index, entry)| {
            let linked = |step: usize| batch.steps[step].entry == index;
            let unclear = progress.unclear.keys().copied().any(linked)
                || progress.active.is_some_and(|attempt| linked(attempt.step));
            let current = (!unclear)
                .then(|| fs.observe(&expected[index]).ok().flatten())
                .flatten()
                .filter(|found| found.name == expected[index] && found.identity == entry.identity)
                .map(|found| found.name);
            let reason = progress
                .failures
                .iter()
                .filter(|(step, _)| linked(**step))
                .min_by_key(|(step, _)| **step)
                .map(|(_, message)| message.clone());
            let moved = progress.forward.iter().copied().any(linked);
            let state = match current.as_deref() {
                None => RowResult::Pending,
                Some(name) if status == BatchStatus::Pending && name != entry.original => {
                    RowResult::Pending
                }
                Some(name) if name == entry.destination => RowResult::Applied,
                Some(_) if moved => RowResult::Restored,
                Some(_) if reason.is_some() => RowResult::FailedWithoutMove,
                Some(_) if progress.observed_unchanged.iter().copied().any(linked) => {
                    RowResult::UnchangedAfterInterruption
                }
                Some(_) => RowResult::NotAttempted,
            };
            ReportRow {
                original_name: entry.original.clone(),
                proposed_name: Some(entry.destination.clone()),
                current_name: current,
                expected_name: Some(if status == BatchStatus::Pending && moved {
                    entry.original.clone()
                } else {
                    entry.destination.clone()
                }),
                status: state,
                reason: reason.or_else(|| {
                    (state == RowResult::Pending)
                        .then(|| "Hace falta comprobar o restaurar la entrada.".into())
                }),
                preview_status: Some(Status::Ready),
            }
        })
        .collect::<Vec<_>>();
    rows.extend(batch.omitted.clone());
    Report {
        lot_id: Some(batch.lot_id.clone()),
        batch_status: status,
        incident,
        rows,
    }
}
