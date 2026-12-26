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

/// The most bytes of finished pictures an export keeps for the caller: a page's engine addresses
/// 4 GiB in all, with the project, its media and the picture being made.
const EXPORT_ROOM: u64 = 2 * 1024 * 1024 * 1024;

#[derive(Default)]
pub(super) struct ExportFiles(Mutex<Held>);

/// The finished files, and their bytes together.
#[derive(Default)]
struct Held {
    files: BTreeMap<String, Vec<u8>>,
    bytes: u64,
}

impl ExportFiles {
    /// Keeps a file until the export ends. A single file is kept whatever its size: it was made in
    /// memory. More of them are refused past `room`: a compressed picture says its size only now.
    fn keep(&self, path: &str, bytes: &[u8], room: u64) -> io::Result<()> {
        let mut held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let together = held.bytes.saturating_add(bytes.len() as u64);
        if !held.files.is_empty() && together > room {
            return Err(io::Error::other(kition_film_engine::export_tools::NO_EXPORT_ROOM));
        }
        held.bytes = together;
        held.files.insert(path.to_owned(), bytes.to_vec());
        Ok(())
    }

    pub(super) fn take(&self, outputs: &mut Outputs) -> Vec<OutputInfo> {
        let held = std::mem::take(&mut *self.0.lock().unwrap_or_else(PoisonError::into_inner));
        held.files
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
        self.files.keep(path, bytes, EXPORT_ROOM)
    }

    fn export_in_memory(&self) -> bool {
        true
    }

    fn export_room(&self) -> Option<u64> {
        (!self.native).then_some(EXPORT_ROOM)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A compressed picture says its size only when it is made: the export ends at the first one
    /// there is no room for. One file alone is kept whatever its size.
    #[test]
    fn finished_files_are_kept_up_to_the_room_there_is() {
        let files = ExportFiles::default();
        files.keep("a.mp4", &[0; 40], 10).unwrap();
        assert!(files.keep("b.png", &[0; 1], 10).unwrap_err().to_string().contains("a shorter time span"));
        assert_eq!(files.take(&mut Outputs::default()).len(), 1);
        files.keep("a.png", &[0; 6], 10).unwrap();
        files.keep("b.png", &[0; 4], 10).unwrap();
        assert!(files.keep("c.png", &[0; 1], 10).is_err());
    }
}
