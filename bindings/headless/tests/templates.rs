//! `template.instantiate` (`KitTemplates 1.0`) on the Film kit, checked by the SDK's template
//! conformance check (`kition_headless::template_ready`) against the backend the executable serves:
//! a `.kfilm` embeds its KDM state, so a project made from a template is a new document (TI1)
//! with none of the template author's comment threads unless the caller keeps them (TI5), and a
//! template package carries the LUT text the project refers to (TI3). The page's fork
//! (`FilmDocument::fork_file`, the engine's static `forkFile`) runs the same code as headless.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::collections::BTreeSet;
use std::sync::Arc;

use kition_film_kit::FilmDocument;
use kition_film_project::ProjectLut;
use kition_headless::template_ready::{self, Template, TemplateProbe};
use kition_headless::{FileIdentity, Headless, KitInfo};
use kition_kit::KitDocument;
use kition_kit::template::{InstantiateFormatParams, TemplateComments};
use kition_package::Object;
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
        json!({ "anchor": { "page": format!("sequence:{sequence}"), "point": { "x": 1.0 } }, "body": "The client's logo goes here", "author": "user:ann" }),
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
    kition_package::scan_document(&bytes, &mut referred);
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
    if let Err(failures) = template_ready::check(MANIFEST, &templates, &FilmProbe, backend) {
        panic!("{failures:#?}");
    }
}

#[test]
fn the_page_forks_and_instantiates_as_headless_does() {
    let template = reviewed();
    let identity = FileIdentity::Embedded(Arc::new(FilmFiles));
    let id = |file: &[u8]| identity.identity(file).unwrap().map(|id| id.to_string());
    let forked = FilmDocument::fork_file(&template, "film").unwrap();
    assert!(id(&forked).is_some() && id(&forked) != id(&template), "the page's fork is a new document");
    assert_eq!(template_ready::kdm_comments(&FilmFiles, &forked).unwrap(), 1, "a fork keeps the comments; instantiating decides");

    let params = |comments| InstantiateFormatParams { comments, now: "2026-12-19T09:30:00Z".into(), ..InstantiateFormatParams::default() };
    let dropped = FilmDocument::instantiate_format(&forked, "film", &params(TemplateComments::Drop)).unwrap();
    assert_eq!((dropped.format.as_str(), dropped.lossy.len()), ("film", 0));
    assert_eq!(template_ready::kdm_comments(&FilmFiles, &dropped.bytes).unwrap(), 0);
    assert_eq!(id(&dropped.bytes), id(&forked), "leaving the comments out keeps the document");
    FilmDocument::open("New.kfilm", &dropped.bytes).unwrap();
    let kept = FilmDocument::instantiate_format(&forked, "film", &params(TemplateComments::Keep)).unwrap();
    assert_eq!(kept.bytes, forked, "with keep the project is the fork");
}
