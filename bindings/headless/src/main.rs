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
//! machine: as in the page, its fonts are the files the kit brings and those the host lends.

use std::sync::Arc;

use kition_headless::{FileIdentity, Headless, KitInfo};

mod files;
use files::FilmFiles;

// The commands in `SANDBOXED` name files but read them through lent files (the workspace,
// never the process's file system), so the agent may use them.
const SANDBOXED: &[&str] = kition_film_kit::files::AGENT_FILE_COMMANDS;
/// `inspect()` keys about the editing session rather than the file.
const VOLATILE: &[&str] = kition_film_kit::EDITOR_STATE;

fn main() -> std::process::ExitCode {
    // Its fonts are files the kit brings, asked of the host once a project's text needs one.
    kition_film_kit::fonts_from_package();
    kition_film_kit::serve_agents();
    let kit = KitInfo::from_manifest(include_str!("../../../kit.json"), SANDBOXED, VOLATILE)
        .and_then(|kit| kit.with_resources(include_str!("../../../resources.lock.json")));
    let kit = match kit {
        Ok(kit) => kit,
        Err(error) => {
            eprintln!("kit: {error}");
            return std::process::ExitCode::from(2);
        }
    };
    let backend = Headless::<kition_film_kit::FilmDocument>::with_kdm_state_port(kit.clone())
        .with_comment_members()
        .with_file_identity(FileIdentity::Embedded(Arc::new(FilmFiles)));
    kition_headless::serve_backend(&kit, backend)
}
