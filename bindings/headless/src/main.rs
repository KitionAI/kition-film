//! `kition-film`: the Film kit for Kition's agent. The same document the in-page editor
//! runs (`kition-film-kit`), served headless over the Kit Protocol by `kition-headless`, as the
//! kit's `kit.json` declares it, with the object model
//! (`model.describe`, `model.batch`) over the document's change exchange, and the identity a file
//! carries (`file.identity`, `file.fork`): a `.kfilm` embeds its KDM state as the project's content
//! (`content.json`, with `meta.json`'s copy of the docId), so a byte copy is the same document and
//! a fork is a new one ([`FilmFiles`]).
//!
//! Its documents reach files only through the host (KHP A29): every session the SDK creates keeps
//! off the file system (`Session::host_files_only`), and the process reads no font folder of the
//! machine (as in the page, the kit's own fonts and those the host adds are the only ones).

use std::sync::Arc;

use kition_headless::{FileIdentity, Headless, KitInfo};

/// Where a `.kfilm` file keeps the project's KDM state (`file.identity` and `file.fork`, Kit Process
/// Protocol section 5.6): `content.json`, the project's content. A fork's file holds the copy's
/// content there, with `meta.json`'s copy of the docId the copy's, every other entry kept
/// (`kdm_model::file::replace_kdm_state`).
struct FilmFiles;

fn unsupported(error: impl std::fmt::Display) -> kition_kit_server::RpcError {
    kition_kit_server::RpcError::kit_detail(kition_kit_server::ErrorReason::UnsupportedFormat, error.to_string())
}

impl kition_headless::EmbeddedKdmState for FilmFiles {
    fn schema(&self) -> Arc<kition_kit::kdm::Schema> {
        <kdm_model::FilmModel as kition_kit::session::KitModel>::schema()
    }

    fn kdm_state(&self, file: &[u8]) -> Result<Option<Vec<u8>>, kition_kit_server::RpcError> {
        kdm_model::file::embedded_kdm_state(file).map_err(unsupported)
    }

    fn replace(&self, file: &[u8], snapshot: &[u8]) -> Result<Vec<u8>, kition_kit_server::RpcError> {
        kdm_model::file::replace_kdm_state(file, snapshot).map_err(unsupported)
    }
}

// The commands in `SANDBOXED` name files but read them through lent files (the workspace,
// never the process's file system), so the agent may use them.
const SANDBOXED: &[&str] = kition_film_kit::files::AGENT_FILE_COMMANDS;
/// `inspect()` keys about the editing session rather than the file.
const VOLATILE: &[&str] = kition_film_kit::EDITOR_STATE;

fn main() -> std::process::ExitCode {
    kition_film_kit::no_system_fonts();
    kition_film_kit::serve_agents();
    let kit = match KitInfo::from_manifest(include_str!("../../../kit.json"), SANDBOXED, VOLATILE) {
        Ok(kit) => kit,
        Err(error) => {
            eprintln!("kit: {error}");
            return std::process::ExitCode::from(2);
        }
    };
    let backend =
        Headless::<kition_film_kit::FilmDocument>::with_kdm_state_port(kit.clone()).with_file_identity(FileIdentity::Embedded(Arc::new(FilmFiles)));
    kition_headless::serve_backend(&kit, backend)
}
