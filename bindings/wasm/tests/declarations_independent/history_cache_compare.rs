//! lib.rs (undo to show_restored_sequence) restores the caller's own KDM state history. A step the
//! KDM state no longer holds is restored from the history's own snapshot of the project, and refused
//! when that snapshot is older than a change somebody else made, or is a comment's step, which is in no
//! snapshot (kdm_bridge.rs, step_in and lost_comment to step_kdm); the steps under such a comment can
//! then be undone. A bin the step did not change keeps the order it has when somebody else changed
//! the project since, and one it changed takes the step's own (changed_bins, arranged_view).
//! After the step, fix_state chooses among surviving open tabs if the active sequence disappeared.
//! Only then does it filter the Timeline selections against the destination. These checks cannot
//! change the step chosen by history or its contents.
//! Neither resolves an edit from Program time. previews.rs (bar_json) deletes cached files;
//! host sessions use PreviewStore::off_disk, whose file set stays empty.
use super::direct_media_compare::program;
use kition_film_kit::FilmDocument;
use kition_kit::{EditorState, KitDocument, Under};
use serde_json::json;

pub const PATHS: &[(&str, &str)] = &[
    ("edit.undo", "history"),
    ("edit.redo", "history"),
    ("sequence.deleteRenderFiles", "all preview files"),
    ("sequence.deleteRenderFilesInToOut", "range previews"),
];
pub fn compared_path(command: &str, path: &str) -> bool {
    let hash = |s: &str| s.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100000001b3));
    PATHS.contains(&(command, path))
        && hash(include_str!("../../../../crates/engine/engine/src/lib.rs")) == 0x636defbe14779aad
        && hash(include_str!("../../../../crates/engine/engine/src/previews.rs")) == 0x8191f10050a26155
}
pub fn more(command: &str) -> Vec<&'static str> {
    if command.starts_with("edit.") { vec!["coarse-active-state"] } else { vec!["unconsumed-program-material"] }
}

#[test]
fn history_and_off_disk_cache_paths_compare_empty_and_populated_sequences() {
    for populated in [false, true] {
        let mut doc = FilmDocument::create("Edit.kfilm", 64, 36).unwrap();
        let sequence = doc.inspect().unwrap()["sequence"]["id"].as_u64().unwrap();
        if populated {
            let source = doc.execute("item.newBarsAndTone", json!({"duration":508032000000_i64})).unwrap()["item"].clone();
            doc.execute("timeline.place", json!({"item":source,"track":"V1","time":0})).unwrap();
        }
        for marks in [false, true] {
            if marks {
                doc.execute("marker.markIn", json!({"time":0})).unwrap();
                doc.execute("marker.markOut", json!({"time":254_016_000_000i64})).unwrap();
            }
            let project = kdm_model::file::decode(&doc.save(None).unwrap()).unwrap().project;
            for at in [0, 254_016_000_000i64, 762_048_000_000i64] {
                doc.execute("playhead.set", json!({"time":at})).unwrap();
                let at = doc.inspect().unwrap()["playhead"].as_i64().unwrap();
                for &(command, path) in PATHS {
                    assert!(compared_path(command, path));
                    let spec = doc.commands().into_iter().find(|s| s.id == command).unwrap();
                    let history = command.starts_with("edit.");
                    assert!(spec.mutates && spec.targets.is_none() && spec.objects.is_empty() && spec.object_types.is_empty());
                    assert_eq!(spec.reads, if history { vec![EditorState::Part, EditorState::Active] } else { vec![EditorState::Part] });
                    assert!(spec.places.is_empty() && spec.name_params.is_empty() && spec.name_field.is_none() && spec.index.is_none());
                    assert!(!spec.index_numbers && !spec.index_reversed);
                    for params in [json!({}), json!({"scope":"agent"}), json!({"scope":"person"})] {
                        assert_eq!(
                            doc.under(command, &params).unwrap(),
                            Some(if history { Under::default() } else { program(&project, sequence, at) }),
                            "{command}/{params}"
                        );
                    }
                    if !history && spec.enabled {
                        let before = doc.save(None).unwrap();
                        assert_eq!(doc.execute(command, json!({})).unwrap()["deleted"], 0);
                        assert_eq!(doc.save(None).unwrap(), before);
                    }
                }
            }
        }
    }
}

#[test]
fn tab_fallback_after_simplify_keeps_the_next_edit_on_the_open_source() {
    use kition_film_engine::project::ItemId;

    let mut doc = FilmDocument::create("History.kfilm", 64, 36).unwrap();
    let first = doc.inspect().unwrap()["sequence"]["id"].as_u64().unwrap();
    let source = doc.execute("sequence.new", json!({"name":"Lyrics"})).unwrap()["sequence"].as_u64().unwrap();
    doc.execute("sequence.close", json!({"id":first})).unwrap();
    let copy = doc.execute("sequence.simplify", json!({"closeGaps":true})).unwrap()["sequence"].as_u64().unwrap();
    assert_eq!(doc.inspect().unwrap()["sequence"]["id"], copy);

    assert_eq!(doc.under("edit.undo", &json!({})).unwrap(), Some(Under::default()));
    assert!(doc.undo().unwrap().0);
    assert_eq!(doc.inspect().unwrap()["sequence"]["id"], source, "undoing Simplify switched to a closed sequence");
    assert_eq!(doc.under("edit.redo", &json!({})).unwrap(), Some(Under::default()));
    assert!(doc.redo().unwrap().0);
    assert_eq!(doc.inspect().unwrap()["sequence"]["id"], source);
    assert!(doc.undo().unwrap().0);

    doc.execute("caption.newTrack", json!({})).unwrap();
    let project = kdm_model::file::decode(&doc.save(None).unwrap()).unwrap().project;
    assert!(project.sequence(ItemId(copy)).is_none());
    assert!(project.sequence(ItemId(first)).unwrap().caption_tracks.is_empty());
    assert_eq!(project.sequence(ItemId(source)).unwrap().caption_tracks.len(), 1);
}
