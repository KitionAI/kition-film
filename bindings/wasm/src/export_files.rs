//! Each export reads the document's lent media and writes to its own destination.
//! A stepped encoder retains its writer until the job finishes.
use std::collections::BTreeMap;
use std::io;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use kition_film_engine::Services;
use kition_kit::outputs::{OutputInfo, Outputs};
use kition_media_source::reader::SharedReader;

use super::{KitServices, mime_of};

/// The most bytes of finished pictures one export keeps here: a page's engine addresses 4 GiB in
/// all, with the project, its media and the picture being made.
pub(super) const EXPORT_ROOM: u64 = 2 * 1024 * 1024 * 1024;

#[derive(Default)]
pub(super) struct ExportFiles(Mutex<BTreeMap<String, Vec<u8>>>);

impl ExportFiles {
    pub(super) fn take(&self, outputs: &mut Outputs) -> Vec<OutputInfo> {
        let files = std::mem::take(&mut *self.0.lock().unwrap_or_else(PoisonError::into_inner));
        files
            .into_iter()
            .map(|(path, bytes)| {
                let path = Path::new(&path);
                let name = path.file_name().and_then(|name| name.to_str()).unwrap_or_default();
                let extension = path.extension().and_then(|ext| ext.to_str()).unwrap_or_default().to_ascii_lowercase();
                outputs.keep(bytes, name, mime_of(&extension))
            })
            .collect()
    }
}

pub(super) struct ExportWriter {
    pub inputs: Arc<KitServices>,
    pub files: Arc<ExportFiles>,
    pub native: bool,
}

impl Services for ExportWriter {
    fn read_file(&self, path: &str) -> io::Result<Vec<u8>> {
        self.inputs.read_file(path)
    }

    fn reader(&self, path: &str) -> Option<io::Result<SharedReader>> {
        self.inputs.reader(path)
    }

    fn file_size(&self, path: &str) -> io::Result<u64> {
        self.inputs.file_size(path)
    }

    fn read_range(&self, path: &str, offset: u64, len: usize) -> io::Result<Vec<u8>> {
        self.inputs.read_range(path, offset, len)
    }

    fn write_file(&self, path: &str, bytes: &[u8]) -> io::Result<()> {
        if self.native {
            if let Some(folder) = Path::new(path).parent().filter(|dir| !dir.as_os_str().is_empty()) {
                std::fs::create_dir_all(folder)?;
            }
            return kition_film_engine::FsServices.write_file(path, bytes);
        }
        self.files.0.lock().unwrap_or_else(PoisonError::into_inner).insert(path.to_owned(), bytes.to_vec());
        Ok(())
    }

    fn export_in_memory(&self) -> bool {
        true
    }

    fn export_room(&self) -> Option<u64> {
        (!self.native).then_some(EXPORT_ROOM)
    }
}
