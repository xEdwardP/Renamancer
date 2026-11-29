#[cfg(windows)]
pub use super::windows::{NativeBatch, NativeFolder, NativeSelection};

#[cfg(not(windows))]
pub use unsupported::{NativeBatch, NativeFolder, NativeSelection};

#[cfg(not(windows))]
mod unsupported {
    use crate::application::{
        FileEntry,
        apply::{Identity, Location, Observation, WriteFolder},
        folder::{
            Folder, FolderAction, Inventory, Lookup, Occupancy, ReadFailure, UNSUPPORTED_PROFILE,
        },
    };
    use std::{collections::HashMap, io};

    #[derive(Debug)]
    pub struct NativeSelection {
        pub files: Vec<FileEntry>,
    }

    impl NativeSelection {
        pub fn location(&self) -> Location {
            Location {
                path: Vec::new(),
                identity: Identity::default(),
            }
        }

        pub fn identities(&self) -> HashMap<String, Identity> {
            HashMap::new()
        }

        pub fn capture(_files: Vec<FileEntry>) -> Result<Self, String> {
            Err(UNSUPPORTED_PROFILE.into())
        }
    }

    pub struct NativeBatch;

    impl NativeBatch {
        pub fn reopen(_: &Location) -> io::Result<Self> {
            Err(io::Error::other(UNSUPPORTED_PROFILE))
        }
    }

    impl WriteFolder for NativeBatch {
        type Protection = ();
        fn budget(&self) -> usize {
            0
        }
        fn observe(&self, _: &str) -> io::Result<Option<Observation>> {
            Err(io::Error::other(UNSUPPORTED_PROFILE))
        }
        fn move_entry(&self, _: &str, _: &str, _: Identity) -> io::Result<()> {
            Err(io::Error::other(UNSUPPORTED_PROFILE))
        }
        fn protect(&self, _: &[Observation]) -> io::Result<()> {
            Err(io::Error::other(UNSUPPORTED_PROFILE))
        }
    }

    pub struct NativeFolder;

    impl NativeFolder {
        pub fn new(_selection: &NativeSelection) -> Self {
            Self
        }
    }

    impl Folder for NativeFolder {
        fn read(
            &mut self,
            _: &[&FileEntry],
            _: bool,
            _: &dyn Fn() -> bool,
        ) -> Result<Inventory, ReadFailure> {
            Err(ReadFailure::Folder(FolderAction::Reselect))
        }

        fn lookup(&mut self, _: &str, _: &FileEntry) -> Lookup {
            Occupancy::Unknown(UNSUPPORTED_PROFILE).into()
        }

        fn verify(&self) -> Result<(), FolderAction> {
            Err(FolderAction::Reselect)
        }
    }
}
