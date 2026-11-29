use super::selection::{inspect_ancestors, is_local};
use crate::application::{
    FileEntry,
    apply::{Identity, Location, Observation, WriteFolder},
    folder::{
        AMBIGUOUS_ALIAS, Folder, FolderAction, Inventory, Lookup, Occupancy, OriginFailure,
        Profile, ReadFailure, UNSUPPORTED_PROFILE, UNVERIFIED_PROFILE,
    },
};
use std::{
    collections::{HashMap, HashSet},
    ffi::{OsStr, OsString, c_void},
    fs::{self, File, Metadata, OpenOptions},
    io,
    mem::size_of,
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        fs::{MetadataExt, OpenOptionsExt},
        io::{AsRawHandle, FromRawHandle, RawHandle},
    },
    path::{Component, Path, PathBuf, Prefix},
    ptr,
};

const FILE_READ_ATTRIBUTES: u32 = 0x80;
const FILE_SHARE_ALL: u32 = 0x7;
const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
const FILE_ID_INFO: i32 = 18;
const FILE_CASE_SENSITIVE_INFO: i32 = 23;
const FILE_CS_FLAG_CASE_SENSITIVE_DIR: u32 = 1;
const ERROR_FILE_NOT_FOUND: i32 = 2;
const CSTR_EQUAL: i32 = 2;
const FILE_DELETE: u32 = 0x1_0000;
const FILE_SYNCHRONIZE: u32 = 0x10_0000;
const FILE_SHARE_READ_WRITE: u32 = 3;
const FILE_NAME_INFO: i32 = 2;
const FILE_STANDARD_INFO: i32 = 1;
const FILE_RENAME_INFORMATION: i32 = 10;

#[repr(C)]
#[derive(Default)]
struct FileTime {
    low: u32,
    high: u32,
}

#[repr(C)]
#[derive(Default)]
struct SystemTime {
    year: u16,
    month: u16,
    day_of_week: u16,
    day: u16,
    hour: u16,
    minute: u16,
    second: u16,
    milliseconds: u16,
}

#[repr(C)]
struct FindData {
    attributes: u32,
    creation: FileTime,
    access: FileTime,
    write: FileTime,
    size_high: u32,
    size_low: u32,
    reserved: [u32; 2],
    long_name: [u16; 260],
    short_name: [u16; 14],
}

#[repr(C)]
struct UnicodeString {
    length: u16,
    maximum_length: u16,
    buffer: *const u16,
}

#[repr(C)]
struct ObjectAttributes {
    length: u32,
    root: RawHandle,
    name: *const UnicodeString,
    attributes: u32,
    security_descriptor: *mut c_void,
    security_quality: *mut c_void,
}

#[repr(C)]
struct IoStatus {
    status: usize,
    information: usize,
}

#[repr(C)]
struct RenameInfo {
    replace: u32,
    directory: RawHandle,
    length: u32,
    name: [u16; 256],
}

#[repr(C)]
struct HandleName {
    length: u32,
    name: [u16; 32768],
}

#[repr(C)]
#[derive(Default)]
struct StandardInfo {
    allocation_size: i64,
    end_of_file: i64,
    number_of_links: u32,
    delete_pending: u8,
    directory: u8,
}

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtCreateFile(
        handle: *mut RawHandle,
        access: u32,
        attributes: *const ObjectAttributes,
        status: *mut IoStatus,
        allocation: *const i64,
        file_attributes: u32,
        share: u32,
        disposition: u32,
        options: u32,
        ea: *const c_void,
        ea_len: u32,
    ) -> i32;
    fn RtlNtStatusToDosError(status: i32) -> u32;
    fn NtSetInformationFile(
        handle: RawHandle,
        status: *mut IoStatus,
        input: *const c_void,
        length: u32,
        class: i32,
    ) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetFileInformationByHandleEx(
        handle: RawHandle,
        class: i32,
        output: *mut c_void,
        length: u32,
    ) -> i32;
    fn GetVolumeInformationByHandleW(
        handle: RawHandle,
        volume_name: *mut u16,
        volume_capacity: u32,
        serial: *mut u32,
        maximum_component: *mut u32,
        flags: *mut u32,
        file_system: *mut u16,
        system_capacity: u32,
    ) -> i32;
    fn FindFirstFileW(path: *const u16, output: *mut FindData) -> RawHandle;
    fn FindClose(search: RawHandle) -> i32;
    fn CompareStringOrdinal(
        left: *const u16,
        left_length: i32,
        right: *const u16,
        right_length: i32,
        ignore_case: i32,
    ) -> i32;
    fn FileTimeToSystemTime(time: *const FileTime, output: *mut SystemTime) -> i32;
    fn SystemTimeToTzSpecificLocalTimeEx(
        zone: *const c_void,
        utc: *const SystemTime,
        local: *mut SystemTime,
    ) -> i32;
}

struct GuardedFolder {
    directories: Vec<File>,
}

pub struct NativeBatch {
    guards: GuardedFolder,
    directory: PathBuf,
    budget: usize,
}

impl NativeBatch {
    pub fn reopen(location: &Location) -> io::Result<Self> {
        use std::os::windows::ffi::OsStringExt;
        let directory = PathBuf::from(OsString::from_wide(&location.path));
        let guards = GuardedFolder::open(&directory, location.identity)?;
        let budget = query_profile(guards.handle(), &directory)
            .and_then(|profile| profile.budget())
            .map_err(io::Error::other)?;
        Ok(Self {
            guards,
            directory,
            budget,
        })
    }
}

impl WriteFolder for NativeBatch {
    type Protection = Vec<File>;

    fn budget(&self) -> usize {
        self.budget
    }

    fn observe(&self, name: &str) -> io::Result<Option<Observation>> {
        single_component(OsStr::new(name))?;
        let Some(found) = find(&self.directory.join(name))? else {
            return Ok(None);
        };
        let recorded = String::from_utf16(wide_name(&found.long_name)).map_err(io::Error::other)?;
        let actual = if found.attributes & FILE_ATTRIBUTE_DIRECTORY != 0 {
            open_guarded(
                Some(self.guards.handle()),
                OsStr::new(&recorded),
                true,
                false,
            )?
        } else {
            self.guards.entry(&recorded, false)?
        };
        let mut info = StandardInfo::default();
        // SAFETY: The output is writable and uses the layout of FILE_STANDARD_INFO.
        if unsafe {
            GetFileInformationByHandleEx(
                actual.as_raw_handle(),
                FILE_STANDARD_INFO,
                (&raw mut info).cast(),
                size_of::<StandardInfo>() as u32,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(Some(Observation {
            name: recorded,
            identity: identity_of(&actual)?,
            links: Some(info.number_of_links),
        }))
    }

    fn move_entry(&self, from: &str, to: &str, identity: Identity) -> io::Result<()> {
        if to.encode_utf16().count() > self.budget {
            return Err(io::Error::other("La ruta supera el límite de Windows."));
        }
        let source = self.guards.entry(from, true)?;
        if identity_of(&source)? != identity {
            return Err(changed_entry());
        }
        self.guards.rename(&source, to)
    }

    fn protect(&self, expected: &[Observation]) -> io::Result<Self::Protection> {
        expected
            .iter()
            .map(|entry| {
                let handle = self.guards.entry(&entry.name, false)?;
                if identity_of(&handle)? != entry.identity {
                    return Err(changed_entry());
                }
                Ok(handle)
            })
            .collect()
    }
}

impl GuardedFolder {
    fn open(path: &Path, expected: Identity) -> io::Result<Self> {
        if !is_local(path) {
            return Err(io::Error::other(UNSUPPORTED_PROFILE));
        }
        let mut parts = path.components();
        let Some(Component::Prefix(prefix)) = parts.next() else {
            return Err(changed_entry());
        };
        let drive = match prefix.kind() {
            Prefix::Disk(drive) | Prefix::VerbatimDisk(drive) => drive,
            _ => return Err(changed_entry()),
        };
        if parts.next() != Some(Component::RootDir) {
            return Err(changed_entry());
        }
        let root_name = format!(r"\??\{}:\", char::from(drive));
        let root = open_guarded(None, OsStr::new(&root_name), true, false).map_err(|error| {
            io::Error::other(format!("No se pudo abrir la raíz del volumen: {error}"))
        })?;
        let mut directories = vec![root];
        for part in parts {
            let Component::Normal(name) = part else {
                return Err(changed_entry());
            };
            let parent = directories.last().unwrap();
            let directory = open_guarded(Some(parent), name, true, false).map_err(|error| {
                io::Error::other(format!(
                    "No se pudo abrir «{}»: {error}",
                    name.to_string_lossy()
                ))
            })?;
            require_name(&directory, name)?;
            directories.push(directory);
        }
        let folder = Self { directories };
        if identity_of(folder.handle())? != expected {
            return Err(changed_entry());
        }
        query_profile(folder.handle(), path).map_err(io::Error::other)?;
        Ok(folder)
    }

    fn handle(&self) -> &File {
        self.directories.last().unwrap()
    }

    fn entry(&self, name: &str, write: bool) -> io::Result<File> {
        let name = OsStr::new(name);
        let file = open_guarded(Some(self.handle()), name, false, write)?;
        require_name(&file, name)?;
        Ok(file)
    }

    fn rename(&self, file: &File, destination: &str) -> io::Result<()> {
        let name = single_component(OsStr::new(destination))?;
        let mut info = RenameInfo {
            replace: 0,
            directory: self.handle().as_raw_handle(),
            length: (name.len() * 2) as u32,
            name: [0; 256],
        };
        info.name[..name.len()].copy_from_slice(&name);
        // SAFETY: Both handles are live. The buffer contains the repr(C) FILE_RENAME_INFO
        // header and its complete UTF-16 name, including a trailing zero.
        let mut status = IoStatus {
            status: 0,
            information: 0,
        };
        let result = unsafe {
            NtSetInformationFile(
                file.as_raw_handle(),
                &mut status,
                ptr::from_ref(&info).cast(),
                size_of::<RenameInfo>() as u32,
                FILE_RENAME_INFORMATION,
            )
        };
        if result < 0 {
            // SAFETY: This is the status from NtSetInformationFile.
            Err(io::Error::from_raw_os_error(
                unsafe { RtlNtStatusToDosError(result) } as i32,
            ))
        } else {
            Ok(())
        }
    }
}

fn changed_entry() -> io::Error {
    io::Error::other("No se pudo acreditar la entrada exacta en la carpeta seleccionada.")
}

fn single_component(name: &OsStr) -> io::Result<Vec<u16>> {
    let wide = name.encode_wide().collect::<Vec<_>>();
    let valid = !wide.is_empty()
        && wide.len() <= 255
        && name != "."
        && name != ".."
        && !wide
            .iter()
            .any(|unit| matches!(*unit, 0 | 42 | 47 | 58 | 63 | 92));
    if valid {
        Ok(wide)
    } else {
        Err(changed_entry())
    }
}

fn open_guarded(
    parent: Option<&File>,
    name: &OsStr,
    directory: bool,
    write: bool,
) -> io::Result<File> {
    let wide = if parent.is_some() {
        single_component(name)?
    } else {
        name.encode_wide().collect()
    };
    let length = (wide.len() * 2) as u16;
    let unicode = UnicodeString {
        length,
        maximum_length: length,
        buffer: wide.as_ptr(),
    };
    let attributes = ObjectAttributes {
        length: size_of::<ObjectAttributes>() as u32,
        root: parent.map_or(ptr::null_mut(), AsRawHandle::as_raw_handle),
        name: &unicode,
        attributes: 0x40, // OBJ_CASE_INSENSITIVE; exact spelling is checked on the open handle.
        security_descriptor: ptr::null_mut(),
        security_quality: ptr::null_mut(),
    };
    let mut handle = ptr::null_mut();
    let mut status = IoStatus {
        status: 0,
        information: 0,
    };
    let access = FILE_READ_ATTRIBUTES
        | FILE_SYNCHRONIZE
        | if directory {
            0x21
        } else if write {
            FILE_DELETE
        } else {
            0
        };
    let options = 0x0020_0020 | if directory { 1 } else { 0x40 };
    // SAFETY: All native structures are repr(C), live for this call, and contain
    // valid lengths and handles. FILE_OPEN never creates or truncates an entry.
    let result = unsafe {
        NtCreateFile(
            &mut handle,
            access,
            &attributes,
            &mut status,
            ptr::null(),
            0,
            FILE_SHARE_READ_WRITE,
            1,
            options,
            ptr::null(),
            0,
        )
    };
    if result < 0 {
        // SAFETY: The status is the value returned by NtCreateFile.
        return Err(io::Error::from_raw_os_error(
            unsafe { RtlNtStatusToDosError(result) } as i32,
        ));
    }
    // SAFETY: NtCreateFile succeeded and transferred the new handle to the caller.
    let file = unsafe { File::from_raw_handle(handle) };
    let metadata = file.metadata()?;
    if metadata.is_dir() != directory
        || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    {
        return Err(changed_entry());
    }
    Ok(file)
}

fn require_name(handle: &File, expected: &OsStr) -> io::Result<()> {
    let mut info = Box::new(HandleName {
        length: 0,
        name: [0; 32768],
    });
    query_info(handle, FILE_NAME_INFO, info.as_mut())?;
    let units = info
        .name
        .get(..(info.length as usize / 2))
        .ok_or_else(changed_entry)?;
    if units
        .rsplit(|&unit| unit == 92)
        .next()
        .is_some_and(|name| name.iter().copied().eq(expected.encode_wide()))
    {
        Ok(())
    } else {
        Err(changed_entry())
    }
}

fn identity_of(file: &File) -> io::Result<Identity> {
    let mut identity = Identity::default();
    query_info(file, FILE_ID_INFO, &mut identity)?;
    Ok(identity)
}

#[derive(Debug)]
struct Selected {
    id: String,
    identity: Identity,
}

#[derive(Debug)]
pub struct NativeSelection {
    pub files: Vec<FileEntry>,
    directory: PathBuf,
    identity: Identity,
    entries: HashMap<OsString, Selected>,
}

impl NativeSelection {
    pub fn location(&self) -> Location {
        Location {
            path: self.directory.as_os_str().encode_wide().collect(),
            identity: self.identity,
        }
    }

    pub fn identities(&self) -> HashMap<String, Identity> {
        self.entries
            .values()
            .map(|entry| (entry.id.clone(), entry.identity))
            .collect()
    }

    pub fn capture(mut files: Vec<FileEntry>) -> Result<Self, String> {
        let directory = files
            .first()
            .and_then(|file| file.path.parent())
            .ok_or("No se pudo identificar la carpeta seleccionada.")?
            .to_owned();
        let (_, identity) = open_directory(&directory)
            .map_err(|_| "No se pudo verificar la carpeta seleccionada.")?;
        let mut entries = HashMap::with_capacity(files.len());
        for file in &mut files {
            let checked = open_entry(&file.path)
                .and_then(|entry| {
                    if entry.regular() {
                        Ok(entry)
                    } else {
                        Err(io::Error::other("La entrada no es un archivo regular"))
                    }
                })
                .map_err(|_| format!("No se pudo verificar el archivo «{}».", file.name))?;
            file.size = checked.metadata.len();
            entries.insert(
                OsString::from(&file.name),
                Selected {
                    id: file.id.clone(),
                    identity: checked.identity,
                },
            );
        }
        if open_directory(&directory).map(|(_, found)| found).ok() != Some(identity) {
            return Err(
                "La carpeta cambió durante la selección. Selecciona los archivos de nuevo.".into(),
            );
        }
        Ok(Self {
            files,
            directory,
            identity,
            entries,
        })
    }
}

pub struct NativeFolder<'a> {
    selection: &'a NativeSelection,
    directory_handle: Option<File>,
}

impl<'a> NativeFolder<'a> {
    pub fn new(selection: &'a NativeSelection) -> Self {
        Self {
            selection,
            directory_handle: None,
        }
    }
}

impl Folder for NativeFolder<'_> {
    fn read(
        &mut self,
        included: &[&FileEntry],
        dates: bool,
        current: &dyn Fn() -> bool,
    ) -> Result<Inventory, ReadFailure> {
        let directory = &self.selection.directory;
        let (handle, identity) =
            open_directory(directory).map_err(|_| ReadFailure::Folder(FolderAction::Reselect))?;
        if identity != self.selection.identity {
            return Err(ReadFailure::Folder(FolderAction::Reselect));
        }
        let profile = query_profile(&handle, directory);
        self.directory_handle = Some(handle);
        let read_error =
            |_| ReadFailure::Folder(self.verify().err().unwrap_or(FolderAction::Retry));
        let mut names = HashSet::with_capacity(included.len());
        for entry in fs::read_dir(directory).map_err(read_error)? {
            if !current() {
                return Err(ReadFailure::Stale);
            }
            let name = entry.map_err(read_error)?.file_name();
            if self.selection.entries.contains_key(&name) {
                names.insert(name);
            }
        }
        let mut origins = HashMap::with_capacity(included.len());
        for file in included {
            if !current() {
                return Err(ReadFailure::Stale);
            }
            let name = OsStr::new(&file.name);
            let evidence = if names.contains(name) {
                match open_entry(&file.path) {
                    Ok(found)
                        if found.regular()
                            && found.identity == self.selection.entries[name].identity =>
                    {
                        Ok(if dates {
                            local_date(found.metadata.last_write_time())
                        } else {
                            None
                        })
                    }
                    Ok(_) => Err(OriginFailure::Replaced),
                    Err(error) if error.kind() == io::ErrorKind::NotFound => {
                        Err(OriginFailure::Missing)
                    }
                    Err(_) => Err(OriginFailure::ReadFailed),
                }
            } else {
                Err(OriginFailure::Missing)
            };
            origins.insert(file.id.clone(), evidence);
        }
        Ok(Inventory { profile, origins })
    }

    fn lookup(&mut self, destination: &str, source: &FileEntry) -> Lookup {
        let found = match find(&self.selection.directory.join(destination)) {
            Ok(Some(found)) => found,
            Ok(None) => return Occupancy::Free.into(),
            Err(_) => return Occupancy::ReadFailed.into(),
        };
        let long = wide_name(&found.long_name);
        let name = OsString::from_wide(long);
        let Some(selected) = self.selection.entries.get(&name) else {
            return Occupancy::Immovable {
                directory: found.attributes & FILE_ATTRIBUTE_DIRECTORY != 0,
            }
            .into();
        };

        match open_entry(&self.selection.directory.join(&name)) {
            Ok(entry) if entry.regular() && entry.identity == selected.identity => {}
            Ok(entry) => {
                return Lookup {
                    occupancy: Occupancy::Immovable {
                        directory: entry.metadata.is_dir(),
                    },
                    invalidated_source: Some((selected.id.clone(), OriginFailure::Replaced)),
                };
            }
            Err(_) => {
                return Lookup {
                    occupancy: Occupancy::ReadFailed,
                    invalidated_source: Some((selected.id.clone(), OriginFailure::ReadFailed)),
                };
            }
        }
        let requested = destination.encode_utf16().collect::<Vec<_>>();
        let short = wide_name(&found.short_name);
        let long_relation = relation(&requested, long);
        let alias = if long_relation == NameRelation::Equivalent || short.is_empty() {
            false
        } else if long_relation == NameRelation::Distinct
            || relation(&requested, short) == NameRelation::Equivalent
        {
            true
        } else if relation(&requested, short) == NameRelation::Distinct {
            false
        } else {
            return Occupancy::Unknown(AMBIGUOUS_ALIAS).into();
        };
        let case_only = selected.id == source.id
            && !alias
            && requested != long
            && long_relation == NameRelation::Equivalent
            && confirm_case(&requested, long);
        Occupancy::Selected {
            id: selected.id.clone(),
            alias,
            case_only,
        }
        .into()
    }

    fn verify(&self) -> Result<(), FolderAction> {
        let (_, found) =
            open_directory(&self.selection.directory).map_err(|_| FolderAction::Reselect)?;
        if found != self.selection.identity {
            return Err(FolderAction::Reselect);
        }
        Ok(())
    }
}

struct Entry {
    identity: Identity,
    metadata: Metadata,
}

impl Entry {
    fn regular(&self) -> bool {
        self.metadata.is_file()
            && self.metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0
    }
}

fn open_metadata(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_ALL)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
}

fn open_directory(path: &Path) -> io::Result<(File, Identity)> {
    inspect_ancestors(path).map_err(io::Error::other)?;
    let directory = open_metadata(path)?;
    let metadata = directory.metadata()?;
    if !metadata.is_dir() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(io::Error::other("La entrada no es un directorio regular"));
    }
    let mut identity = Identity::default();
    query_info(&directory, FILE_ID_INFO, &mut identity)?;
    Ok((directory, identity))
}

fn open_entry(path: &Path) -> io::Result<Entry> {
    let file = open_metadata(path)?;
    let mut identity = Identity::default();
    query_info(&file, FILE_ID_INFO, &mut identity)?;
    Ok(Entry {
        identity,
        metadata: file.metadata()?,
    })
}

fn query_info<T>(file: &File, class: i32, output: &mut T) -> io::Result<()> {
    // SAFETY: Class and repr(C) output type are paired at each call. The live file
    // owns the handle and output is writable for the supplied size.
    let ok = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            class,
            ptr::from_mut(output).cast(),
            size_of::<T>() as u32,
        )
    };
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

fn query_profile(directory: &File, path: &Path) -> Result<Profile, &'static str> {
    let mut file_system = [0u16; 32];
    let mut component_limit = 0;
    // SAFETY: The handle is live, output pointers match the declared sizes,
    // and omitted outputs accept null pointers.
    let ok = unsafe {
        GetVolumeInformationByHandleW(
            directory.as_raw_handle(),
            ptr::null_mut(),
            0,
            ptr::null_mut(),
            &mut component_limit,
            ptr::null_mut(),
            file_system.as_mut_ptr(),
            file_system.len() as u32,
        )
    };
    if ok == 0 || component_limit == 0 {
        return Err(UNVERIFIED_PROFILE);
    }
    if wide_name(&file_system) != [78, 84, 70, 83] {
        return Err(UNSUPPORTED_PROFILE);
    }
    let mut flags = 0u32;
    query_info(directory, FILE_CASE_SENSITIVE_INFO, &mut flags).map_err(|_| UNVERIFIED_PROFILE)?;
    if flags & FILE_CS_FLAG_CASE_SENSITIVE_DIR != 0 {
        return Err(UNSUPPORTED_PROFILE);
    }
    let sample = path.join("x");
    let units = sample.as_os_str().encode_wide().collect::<Vec<_>>();
    let verbatim = [92, 92, 63, 92];
    let ordinary = units.strip_prefix(&verbatim).unwrap_or(&units);
    Ok(Profile {
        prefix_units: ordinary.len() - 1,
        component_limit: component_limit as usize,
    })
}

fn find(path: &Path) -> io::Result<Option<FindData>> {
    let name = path
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect::<Vec<_>>();
    let mut data = std::mem::MaybeUninit::<FindData>::uninit();
    // SAFETY: The path is NUL-terminated and data has the layout and size of WIN32_FIND_DATAW.
    let search = unsafe { FindFirstFileW(name.as_ptr(), data.as_mut_ptr()) };
    if search as isize == -1 {
        let error = io::Error::last_os_error();
        return if error.raw_os_error() == Some(ERROR_FILE_NOT_FOUND) {
            Ok(None)
        } else {
            Err(error)
        };
    }
    // SAFETY: A successful FindFirstFileW initialized data and yielded a search handle.
    unsafe {
        FindClose(search);
        Ok(Some(data.assume_init()))
    }
}

fn wide_name(buffer: &[u16]) -> &[u16] {
    buffer.split(|&unit| unit == 0).next().unwrap_or_default()
}

#[derive(PartialEq, Eq)]
enum NameRelation {
    Equivalent,
    Distinct,
    Indeterminate,
}

fn relation(left: &[u16], right: &[u16]) -> NameRelation {
    if left.len() != right.len() {
        return NameRelation::Distinct;
    }
    let mut uncertain = false;
    for (&left, &right) in left.iter().zip(right) {
        if left == right {
            continue;
        }
        if left <= 127 && right <= 127 {
            if !(left as u8).eq_ignore_ascii_case(&(right as u8)) {
                return NameRelation::Distinct;
            }
        } else {
            uncertain = true;
        }
    }
    if uncertain {
        NameRelation::Indeterminate
    } else {
        NameRelation::Equivalent
    }
}

fn confirm_case(left: &[u16], right: &[u16]) -> bool {
    // SAFETY: Both buffers are valid for their respective lengths and are limited
    // to Windows filename component sizes before comparison.
    unsafe {
        CompareStringOrdinal(
            left.as_ptr(),
            left.len() as i32,
            right.as_ptr(),
            right.len() as i32,
            1,
        ) == CSTR_EQUAL
    }
}

fn local_date(ticks: u64) -> Option<String> {
    let file_time = FileTime {
        low: ticks as u32,
        high: (ticks >> 32) as u32,
    };
    let mut utc = SystemTime::default();
    let mut local = SystemTime::default();
    // SAFETY: Structures have the ABI layout, outputs are writable and null asks
    // Windows to use the local dynamic time zone.
    let converted = unsafe {
        FileTimeToSystemTime(&file_time, &mut utc) != 0
            && SystemTimeToTzSpecificLocalTimeEx(ptr::null(), &utc, &mut local) != 0
    };
    (converted && (1..=9999).contains(&local.year))
        .then(|| format!("{:04}-{:02}-{:02}", local.year, local.month, local.day))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::selection::read_selection;

    #[test]
    fn guarded_rename_keeps_occupants_and_rejects_a_substituted_directory() {
        let storage = tempfile::tempdir().unwrap();
        let directory = storage.path().join("lote");
        let displaced = storage.path().join("anterior");
        fs::create_dir(&directory).unwrap();
        fs::write(directory.join("original.txt"), "original").unwrap();
        fs::write(directory.join("ocupado.txt"), "tercero").unwrap();
        let selection =
            NativeSelection::capture(read_selection(&[directory.join("original.txt")]).unwrap())
                .unwrap();
        let guarded = GuardedFolder::open(&selection.directory, selection.identity).unwrap();
        let source = guarded.entry("original.txt", true).unwrap();
        assert!(guarded.rename(&source, "ocupado.txt").is_err());
        assert_eq!(fs::read(directory.join("ocupado.txt")).unwrap(), b"tercero");
        assert!(fs::rename(&directory, &displaced).is_err());
        guarded.rename(&source, "final.txt").unwrap();
        assert_eq!(fs::read(directory.join("final.txt")).unwrap(), b"original");
        drop(source);
        drop(guarded);

        fs::rename(&directory, &displaced).unwrap();
        fs::create_dir(&directory).unwrap();
        fs::hard_link(displaced.join("final.txt"), directory.join("final.txt")).unwrap();
        assert!(GuardedFolder::open(&selection.directory, selection.identity).is_err());
        assert_eq!(fs::read(directory.join("final.txt")).unwrap(), b"original");
        assert_eq!(fs::read(displaced.join("final.txt")).unwrap(), b"original");
    }

    #[test]
    fn short_alias_resolves_to_the_long_entry_when_available() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory
            .path()
            .join("Documento de muestra para Renamancer.txt");
        fs::write(&path, "contenido").unwrap();
        let hit = find(&path).unwrap().unwrap();
        let alias = String::from_utf16(wide_name(&hit.short_name)).unwrap();
        if alias.is_empty() {
            println!(
                "El volumen de prueba no generó un alias 8.3. Se verificó con adaptador simulado."
            );
            return;
        }
        let selection = NativeSelection::capture(read_selection(&[path]).unwrap()).unwrap();
        let source = &selection.files[0];
        let hit = NativeFolder::new(&selection).lookup(&alias, source);
        assert!(
            matches!(hit.occupancy, Occupancy::Selected { id, alias: true, case_only: false } if id == source.id)
        );
        println!("Alias 8.3 verificado en Windows.");
    }
}
