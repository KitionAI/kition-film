//! `template.instantiate` (`KitTemplates 1.0`) on the Film kit, checked by the SDK's template
//! conformance check (`kition_headless::template_ready`) against the backend the executable serves:
//! a `.kfilm` embeds its KDM state, so a project made from a template is a new document (TI1)
//! with none of the template author's comment threads unless the caller keeps them (TI5), and a
//! template package carries the LUT text the project refers to (TI3). The page's steps
//! (`FilmDocument::fork_file` and `instantiate_format`, the engine's static `forkFile` and
//! `instantiateFormat`) are checked on the same samples (`check_with_page`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::collections::BTreeSet;
use std::sync::Arc;

use kition_film_kit::FilmDocument;
use kition_film_project::ProjectLut;
use kition_headless::template_ready::{self, Object, Page, Template, TemplateProbe};
use kition_headless::{FileIdentity, Headless, KitInfo};
use kition_kit::KitDocument;
use serde_json::{Value, json};

#[path = "../src/files.rs"]
mod files;
use files::FilmFiles;

const MANIFEST: &str = include_str!("../../../kit.json");

/// The text of a LUT the project imported: it keeps it as an attachment.
const LUT: &str = "LUT_1D_SIZE 2\n0 0 0\n1 1 1\n";

fn run(doc: &mut FilmDocument, command: &str, params: Value) -> Value {
    doc.execute(command, params.clone()).unwrap_or_else(|e| panic!("{command} {params}: {e}"))
}

fn backend() -> Headless<FilmDocument> {
    let info = KitInfo::from_manifest(MANIFEST, kition_film_kit::files::AGENT_FILE_COMMANDS, kition_film_kit::EDITOR_STATE).unwrap();
    Headless::<FilmDocument>::with_kdm_state_port(info).with_file_identity(FileIdentity::Embedded(Arc::new(FilmFiles)))
}

/// A project's comments are the `Comment` objects of its KDM state; a `.kfilm` keeps no past.
struct FilmProbe;

impl TemplateProbe for FilmProbe {
    fn comments(&self, file: &[u8], _format: &str) -> Result<usize, String> {
        template_ready::kdm_comments(&FilmFiles, file)
    }
}

/// An opening sequence with one matte and one comment thread at a time of the sequence.
fn reviewed() -> Vec<u8> {
    let mut doc = FilmDocument::create("Review.kfilm", 64, 36).unwrap();
    let matte = run(&mut doc, "item.newColorMatte", json!({ "color": {"rgb": "#ff0000"}, "duration": 508032000000_i64 }));
    run(&mut doc, "timeline.place", json!({ "item": matte["item"], "track": "V1", "time": 0 }));
    let sequence = doc.inspect().unwrap()["project"]["activeSequence"].as_u64().unwrap();
    run(
        &mut doc,
        "comment.add",
        json!({ "anchor": { "page": format!("sequence:{sequence}"), "time": 254_016_000_000_i64 }, "body": "The client's logo goes here", "author": "user:ann" }),
    );
    doc.save(None).unwrap()
}

/// A project with a LUT of its own: the file refers to the LUT's text by its hash.
fn graded() -> (Vec<u8>, String) {
    let doc = FilmDocument::create("Graded.kfilm", 64, 36).unwrap();
    let mut project = kdm_model::file::decode(&doc.save(None).unwrap()).unwrap().project;
    project.luts.push(ProjectLut { id: "look".into(), name: "Look".into(), source_path: None, format: "cube".into(), text: LUT.into() });
    let bytes = kdm_model::file::encode_project(&project).unwrap();
    let hash = kition_kit::kdm::asset::sha256_hex(LUT.as_bytes());
    let mut referred = BTreeSet::new();
    template_ready::scan_document(&bytes, &mut referred);
    assert_eq!(referred, BTreeSet::from([hash.clone()]), "the project refers to the LUT by its hash");
    (bytes, hash)
}

#[test]
fn film_projects_instantiate_from_templates_by_the_rules() {
    let (graded, hash) = graded();
    let templates = [
        Template::new("review.kfilm", reviewed()).comments(1),
        Template::new("graded.kfilm", graded).objects([(hash, Object { bytes: LUT.as_bytes().to_vec(), mime: "text/plain".into() })]),
    ];
    if let Err(failures) = template_ready::check_with_page(MANIFEST, &templates, &FilmProbe, Page::of::<FilmDocument>(), backend) {
        panic!("{failures:#?}");
    }
}
