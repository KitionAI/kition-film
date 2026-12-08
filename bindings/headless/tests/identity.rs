//! `file.identity` and `file.fork` (Kit Process Protocol section 5.6, KitModel M7a)
//! through the real `kition-film` process: a `.kfilm` embeds its replica as the project's content
//! (`content.json`, with `meta.json`'s copy of the docId), so a byte copy is the same document and
//! a fork is a new one with the same objects and ids. An empty `.kfilm` (made for the kit before it
//! saved a project there) carries no identity and forks into the same bytes; a project in the
//! earlier JSON layout is refused.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::path::{Path, PathBuf};
use std::time::Duration;

use kition_film_kit::FilmDocument;
use kition_kit::KitDocument;
use kition_kit::kdm::{ActorId, Replica};
use kition_kit::session::KitModel;
use kition_kit_host::{HeadlessKit, LaunchOptions};
use serde_json::json;

const LIMIT: Duration = Duration::from_secs(30);

fn workspace(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("kition-film-identity-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::canonicalize(dir).unwrap()
}

async fn launch(dir: &Path) -> HeadlessKit {
    let mut options = LaunchOptions::new(env!("CARGO_BIN_EXE_kition-film"));
    options.workspace = Some(dir.to_path_buf());
    HeadlessKit::launch(options).await.unwrap()
}

/// A saved project: one sequence with a color matte on it, and an entry this build does not know.
fn film() -> Vec<u8> {
    let mut doc = FilmDocument::create("Cut.kfilm", 1920, 1080).unwrap();
    let matte = doc.execute("item.newColorMatte", json!({"color": {"rgb": "#FF0000"}, "duration": {"seconds": 2.0}})).unwrap();
    doc.execute("timeline.place", json!({"item": matte["item"], "track": "V1", "time": {"seconds": 0.0}})).unwrap();
    let saved = doc.save(None).unwrap();
    let mut parts = kition_film_format::container::read(&saved).unwrap();
    parts.extra.push(("notes/kept.txt".into(), b"an entry another program wrote".to_vec()));
    kition_film_format::container::write(&parts).unwrap()
}

/// An empty `.kfilm` carries no identity and forks into the same bytes, never replacing a file;
/// a project in the earlier JSON layout is refused as unsupported by both methods, and the fork
/// writes nothing.
#[tokio::test]
async fn a_film_carries_no_identity_and_forks_into_the_same_bytes() {
    let dir = workspace("plain");
    std::fs::write(dir.join("New.kfilm"), b"").unwrap();
    let old = br#"{"format":"kition-film.project","schema_version":1,"project":{"name":"Old"}}"#;
    std::fs::write(dir.join("Old.kfilm"), old).unwrap();
    let kit = launch(&dir).await;
    assert!(kit.serves("file.identity"), "{}", kit.capabilities());

    assert_eq!(kit.identity("New.kfilm", LIMIT).await.unwrap().doc_id, None, "an empty file embeds no replica");
    let empty = kit.fork("New.kfilm", "NewCopy.kfilm", LIMIT).await.unwrap();
    assert_eq!(empty.doc_id, None);
    assert_eq!(std::fs::read(dir.join("NewCopy.kfilm")).unwrap(), b"");
    let taken = kit.fork("New.kfilm", "NewCopy.kfilm", LIMIT).await.unwrap_err();
    assert_eq!(taken.reason(), Some("file_conflict"), "{taken}");

    let refused = kit.identity("Old.kfilm", LIMIT).await.unwrap_err();
    assert_eq!(refused.reason(), Some("unsupported_format"), "{refused}");
    let refused = kit.fork("Old.kfilm", "OldCopy.kfilm", LIMIT).await.unwrap_err();
    assert_eq!(refused.reason(), Some("unsupported_format"), "{refused}");
    assert!(!dir.join("OldCopy.kfilm").exists(), "the refused fork writes nothing");
    assert_eq!(std::fs::read(dir.join("Old.kfilm")).unwrap(), old, "the source is unchanged");
    kit.shutdown(Duration::from_secs(5)).await;
    let _ = std::fs::remove_dir_all(dir);
}

/// A saved project tells its identity (the docId `meta.json` and the content name), and a byte
/// copy the same one; a fork is a new document with the same project, ids and unknown entries,
/// which opens, edits, saves and reopens under its own id; a fork never replaces a file.
#[tokio::test]
async fn a_film_tells_its_identity_and_forks_into_a_new_document() {
    let dir = workspace("embedded");
    let bytes = film();
    std::fs::write(dir.join("Cut.kfilm"), &bytes).unwrap();
    std::fs::copy(dir.join("Cut.kfilm"), dir.join("Copy.kfilm")).unwrap();
    let kit = launch(&dir).await;

    let source_id = kit.identity("Cut.kfilm", LIMIT).await.unwrap().doc_id.expect("a saved project has an identity");
    let source = kition_film_format::container::read(&bytes).unwrap();
    assert_eq!(source.meta.doc_id, source_id, "meta.json's copy names the same document");
    assert_eq!(kit.identity("Copy.kfilm", LIMIT).await.unwrap().doc_id.as_deref(), Some(source_id.as_str()), "a byte copy is the same document");

    let fork = kit.fork("Cut.kfilm", "Fork.kfilm", LIMIT).await.unwrap();
    let fork_id = fork.doc_id.clone().expect("the fork's identity");
    assert_ne!(fork_id, source_id);
    assert_eq!(fork.name, "Fork.kfilm");
    assert!(!fork.version.is_empty());
    assert_eq!(kit.identity("Fork.kfilm", LIMIT).await.unwrap().doc_id.as_deref(), Some(fork_id.as_str()), "the forked file carries the new id");
    assert_eq!(std::fs::read(dir.join("Cut.kfilm")).unwrap(), bytes, "the source is unchanged");

    let fork_bytes = std::fs::read(dir.join("Fork.kfilm")).unwrap();
    let forked = kition_film_format::container::read(&fork_bytes).unwrap();
    assert_eq!(forked.meta.doc_id, fork_id, "meta.json's copy of the docId is the fork's");
    let schema = <kdm_model::FilmModel as KitModel>::schema();
    let content = Replica::load(schema, &forked.content, ActorId::random()).unwrap();
    assert_eq!(content.doc_id().to_string(), fork_id, "the fork's content is the new document");
    assert_eq!(forked.extra, source.extra, "entries the kit does not know are kept");
    let (a, b) = (kdm_model::file::decode(&bytes).unwrap().project, kdm_model::file::decode(&fork_bytes).unwrap().project);
    assert_eq!(serde_json::to_value(&a).unwrap(), serde_json::to_value(&b).unwrap(), "the same project, with the same ids");

    let mut opened = FilmDocument::open("Fork.kfilm", &fork_bytes).unwrap();
    assert_eq!(opened.doc_id().as_deref(), Some(fork_id.as_str()));
    opened.execute("sequence.addTracks", json!({})).unwrap();
    let edited = opened.save(None).unwrap();
    assert_eq!(kdm_model::file::doc_id_of(&edited).as_deref(), Some(fork_id.as_str()), "an edited fork saves under its id");
    let state = kit.open("Fork.kfilm", true, LIMIT).await.unwrap();
    assert!(state["documentId"].is_string(), "{state}");

    let taken = kit.fork("Copy.kfilm", "Fork.kfilm", LIMIT).await.unwrap_err();
    assert_eq!(taken.reason(), Some("file_conflict"), "{taken}");
    assert_eq!(std::fs::read(dir.join("Fork.kfilm")).unwrap(), fork_bytes, "the first fork is kept");
    kit.shutdown(Duration::from_secs(5)).await;
    let _ = std::fs::remove_dir_all(dir);
}
