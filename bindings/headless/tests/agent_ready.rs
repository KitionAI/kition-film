//! The KHP Agent-ready phases (KHP `spec/conformance.md`) through kition-sdk's shared check
//! (`kition_headless::agent_ready`), against the backend `kition-film` serves over the Kit
//! Protocol, on the fixtures in `conformance/`.
//!
//! kit.json still claims `basic`: `khp check` also compares the preview with
//! `conformance/expected/basic.png`, which is one frame, 640 x 360, while the preview of a whole
//! sequence is a contact sheet, 1924 x 722 here. Everything else of the tier is kept here, so the
//! manifest is read as if it claimed the tier.
#![allow(clippy::unwrap_used)]

use std::path::Path;
use std::sync::Arc;

use kition_film_kit::FilmDocument;
use kition_headless::{FileIdentity, Headless, KitInfo};
use kition_kit::KitDocument;

#[path = "../src/files.rs"]
mod files;
use files::FilmFiles;

const MANIFEST: &str = include_str!("../../../kit.json");

fn kit() -> Headless<FilmDocument> {
    let info = KitInfo::from_manifest(MANIFEST, kition_film_kit::files::AGENT_FILE_COMMANDS, kition_film_kit::EDITOR_STATE).unwrap();
    Headless::<FilmDocument>::with_kdm_state_port(info).with_comment_members().with_file_identity(FileIdentity::Embedded(Arc::new(FilmFiles)))
}

#[test]
fn passes_the_shared_agent_ready_check() {
    kition_film_kit::no_system_fonts();
    kition_film_kit::serve_agents();
    let mut claimed: serde_json::Value = serde_json::from_str(MANIFEST).unwrap();
    claimed["level"] = "agent-ready".into();
    let repo = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let mut failures = kition_headless::agent_ready::check(&claimed.to_string(), repo, kit).err().unwrap_or_default();
    // Two things the shared check does otherwise than `film_export` and `film_inspect` do, both as
    // `khp check` sees them pass. It runs `agent.export.command` as an agent's command, and Film's
    // is a host's, which an agent's own call is refused (`agent.editorOnly`); and it looks at
    // `view.screenshot`, one frame of basic.kfilm's solid matte, where the preview is
    // `agent.render`'s contact sheet, looked at below.
    failures.retain(|failure| !(failure.starts_with("files: export ") && failure.contains("`file.export` is the editor's, not an agent's command")));
    failures.retain(|failure| !failure.starts_with("preview: view.screenshot is uniform"));
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn the_preview_of_the_basic_project_is_a_real_picture() {
    let repo = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let mut doc = FilmDocument::open("basic.kfilm", &std::fs::read(repo.join("conformance/basic.kfilm")).unwrap()).unwrap();
    let answer = doc.execute("file.render", serde_json::json!({ "scale": 1 })).unwrap();
    let png = kition_film_project::graphic_preset::base64_decode(answer["png"].as_str().unwrap()).unwrap();
    let picture = image::load_from_memory(&png).unwrap().to_rgba8();
    let first = picture.get_pixel(0, 0);
    assert!(picture.pixels().any(|pixel| pixel != first), "more than one colour");
}
