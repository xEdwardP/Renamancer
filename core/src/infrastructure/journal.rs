use crate::application::apply::{Batch, BatchJournal, Event, Progress};
use std::{
    fs::{self, File, OpenOptions, TryLockError},
    io::{self, Write},
    path::{Path, PathBuf},
};

pub struct LockedJournal {
    _lock: File,
    directory: PathBuf,
}

pub struct Pending {
    pub batch: Batch,
    pub progress: Progress,
    pub position: String,
}

impl LockedJournal {
    pub fn acquire(directory: &Path) -> io::Result<Option<Self>> {
        fs::create_dir_all(directory)?;
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(3);
        }
        let lock = options.open(directory.join("batch.lock"))?;
        match lock.try_lock() {
            Ok(()) => Ok(Some(Self {
                _lock: lock,
                directory: directory.into(),
            })),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(error)) => Err(error),
        }
    }

    fn pending(&self) -> PathBuf {
        self.directory.join("batch.pending.jsonl")
    }
    fn preparing(&self) -> PathBuf {
        self.directory.join("batch.prepare.jsonl")
    }

    pub fn load(&mut self) -> io::Result<Option<Pending>> {
        let path = self.pending();
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                remove_if_present(&self.preparing())?;
                return Ok(None);
            }
            Err(error) => return Err(error),
        };
        let end = bytes
            .iter()
            .rposition(|&byte| byte == b'\n')
            .map(|index| index + 1)
            .ok_or_else(|| io::Error::other("La cabecera del diario está incompleta."))?;
        let mut lines = bytes[..end - 1].split(|&byte| byte == b'\n');
        let batch: Batch = serde_json::from_slice(lines.next().unwrap_or_default())?;
        let events = lines
            .map(serde_json::from_slice)
            .collect::<Result<Vec<Event>, _>>()?;
        let progress = Progress::read(&batch, &events)?;
        let file = OpenOptions::new().write(true).open(path)?;
        if bytes.len() != end {
            file.set_len(end as u64)?;
        }
        if progress.closed.is_none() {
            file.sync_all()?;
        }
        Ok(Some(Pending {
            batch,
            progress,
            position: events.len().to_string(),
        }))
    }

    pub fn publish(&self, batch: &Batch) -> io::Result<()> {
        batch.validate()?;
        let path = self.preparing();
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)?;
        append(&mut file, batch)?;
        drop(file);
        publish_noreplace(&path, &self.pending())
    }

    pub fn sync_pending(&self) -> io::Result<()> {
        OpenOptions::new()
            .write(true)
            .open(self.pending())?
            .sync_all()
    }
}

impl BatchJournal for LockedJournal {
    fn record(&mut self, event: &Event) -> io::Result<()> {
        let mut file = OpenOptions::new().append(true).open(self.pending())?;
        append(&mut file, event)
    }

    fn remove(&mut self) -> io::Result<()> {
        remove_if_present(&self.pending())
    }
}

fn append(file: &mut File, record: &impl serde::Serialize) -> io::Result<()> {
    let mut bytes = serde_json::to_vec(record)?;
    bytes.push(b'\n');
    file.write_all(&bytes)?;
    file.sync_all()
}

fn remove_if_present(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

#[cfg(windows)]
fn publish_noreplace(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
    }
    let from = from
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect::<Vec<_>>();
    let to = to.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    // SAFETY: The paths are NUL-terminated and withheld from any other app instance
    // by the lock. MOVEFILE_WRITE_THROUGH requests persistence without replacement.
    if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 8) } == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(not(windows))]
fn publish_noreplace(_: &Path, _: &Path) -> io::Result<()> {
    Err(io::Error::other("La aplicación de lotes requiere Windows."))
}
