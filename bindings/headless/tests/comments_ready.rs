//! The seven comment commands as an agent runs them, in every kit alike (KitCommon CM-C2a), through
//! kition-sdk's shared contract (`kition_headless::comments_ready`) against the backend `kition-film`
//! serves: a thread on a clip, moved to a time of its sequence, and `orphaned` once its clip is gone
//! (case `film.review.comments/agent`).
#![allow(clippy::unwrap_used, clippy::panic)]

use std::path::Path;
use std::sync::Arc;

use kition_film_kit::FilmDocument;
use kition_headless::comments_ready::{self, CommentPlace, CommentPlaces, Comments, Orphan, Selection};
use kition_headless::{FileIdentity, Headless, KitInfo};
use kition_kit::KitDocument;
use kition_kit::comments::CommentMembers;
use serde_json::{Value, json};

#[path = "../src/files.rs"]
mod files;
use files::FilmFiles;

const MANIFEST: &str = include_str!("../../../kit.json");

/// The matte of `conformance/basic.kfilm` and the sequence it is on, by the ids `film_inspect` reads.
const CLIP: &str = "clip:9";
const SEQUENCE: &str = "sequence:7";
/// 1.5 s, as the editor writes a time (`kdm.Tick`).
const TICKS: i64 = 381_024_000_000;

fn kit() -> Headless<FilmDocument> {
    let info = KitInfo::from_manifest(MANIFEST, kition_film_kit::files::AGENT_FILE_COMMANDS, kition_film_kit::EDITOR_STATE).unwrap();
    Headless::<FilmDocument>::with_kdm_state_port(info).with_comment_members().with_file_identity(FileIdentity::Embedded(Arc::new(FilmFiles)))
}

fn places() -> CommentPlaces {
    CommentPlaces {
        // The sequence is filled in from the clip.
        anchor: CommentPlace {
            listed: json!({ "ids": [CLIP], "page": SEQUENCE, "label": "The matte" }),
            ..CommentPlace::new(json!({ "ids": [CLIP], "label": "The matte" }))
        },
        elsewhere: CommentPlace {
            editor: Some(json!({ "page": SEQUENCE, "time": TICKS, "label": "A beat" })),
            ..CommentPlace::new(json!({ "page": SEQUENCE, "time": 1.5, "label": "A beat" }))
        },
        orphan: Orphan::After(vec![("edit.delete".to_owned(), json!({ "ids": [CLIP] }))]),
    }
}

/// Selects what an anchor is on as the person does: the clip on the Timeline, or the moment under the
/// playhead with nothing selected.
fn select(doc: &mut FilmDocument, anchor: &Value) -> Result<(), String> {
    let clips: Vec<u64> =
        (anchor["ids"].as_array().into_iter().flatten()).filter_map(|id| id.as_str()?.strip_prefix("clip:")?.parse().ok()).collect();
    doc.execute("timeline.select", json!({ "clips": clips }))?;
    if let Some(time) = anchor["time"].as_i64() {
        doc.execute("playhead.set", json!({ "time": time }))?;
    }
    Ok(())
}

#[test]
fn an_agents_comments_are_as_in_every_kit() {
    let repo = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    kition_film_kit::serve_agents();
    let comments = Comments {
        file: "basic.kfilm",
        places: |_| Ok(places()),
        select: Selection::By(select),
        role: |doc: &mut FilmDocument, role| doc.set_comment_role(role),
        undoes: true,
    };
    if let Err(failures) = comments_ready::check(MANIFEST, repo, kit, comments) {
        panic!("{failures:#?}");
    }
}
