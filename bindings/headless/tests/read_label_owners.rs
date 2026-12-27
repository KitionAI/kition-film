//! Field patches keep their owning sequence, not a track index.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod common;
use common::*;
use kition_film_kit::FilmDocument;
use kition_film_project::{ClipId, ItemId, Label, Track, TrackId, TrackKind};
use kition_kit::KitDocument;
use serde_json::json;

async fn field_pairs(commands: &[&str], explicit: bool) {
    let mut failures = Vec::new();
    for command in commands.iter().copied() {
        for change in ["none", "video-track", "audio-track", "sequence", "track-sequence", "label"] {
            let mut doc = FilmDocument::open(FILE, &project(1)).unwrap();
            let sequence = ItemId(doc.inspect().unwrap()["sequence"]["id"].as_u64().unwrap());
            let other = ItemId(doc.execute("sequence.new", json!({"name":"Another sequence"})).unwrap()["sequence"].as_u64().unwrap());
            doc.execute("sequence.open", json!({"id":sequence.0})).unwrap();
            let f = Fixture::from_bytes(&doc.save(None).unwrap(), Default::default());
            let (q, _) = f.inspect().await;
            let clip = ClipId(v1(&q)[0]);
            let view = f.kits.open(kition_kits::Caller::User, FILE).await.unwrap();
            f.kits
                .execute(
                    kition_kits::Caller::User,
                    view.kit_id,
                    &view.document_id,
                    "timeline.select",
                    json!({"clips":[clip.0]}).as_object().unwrap().clone(),
                )
                .await
                .unwrap();
            let selected =
                f.kits.context(kition_kits::Caller::User, view.kit_id, &view.document_id, "context.get", Default::default()).await.unwrap().unwrap();
            assert_eq!(selected["state"]["selection"], json!([clip.0]), "fixture selection: {selected}");
            let (_, basis) = f.inspect().await;
            let selected =
                f.kits.context(kition_kits::Caller::User, view.kit_id, &view.document_id, "context.get", Default::default()).await.unwrap().unwrap();
            assert_eq!(selected["state"]["selection"], json!([clip.0]), "inspection changed fixture selection: {selected}");
            if change != "none" {
                rewrite(&f.file(), |p| {
                    if change == "label" {
                        let it = p.sequence_mut(sequence).unwrap().find_item_mut(clip).unwrap().1;
                        if command == "clip.rename" {
                            it.name = "Colleague".into();
                        } else if command == "clip.enable" {
                            it.enabled = !it.enabled;
                        } else {
                            it.label = if it.label == Label::Green { Label::Iris } else { Label::Green };
                        }
                        return;
                    }
                    if change == "track-sequence" {
                        let track = p.sequence_mut(sequence).unwrap().video_tracks.remove(0);
                        p.sequence_mut(other).unwrap().video_tracks.push(track);
                        return;
                    }
                    let item = p.sequence_mut(sequence).unwrap().video_tracks[0].items.remove(0);
                    if change == "sequence" {
                        p.sequence_mut(other).unwrap().video_tracks[0].items.push(item);
                    } else if change == "audio-track" {
                        p.sequence_mut(sequence).unwrap().audio_tracks[0].items.push(item);
                    } else {
                        let mut track = Track::new(TrackId(p.alloc_id()), TrackKind::Video, "Colleague lane".into());
                        track.items.push(item);
                        p.sequence_mut(sequence).unwrap().video_tracks.push(track);
                    }
                });
            }
            // The agent writes each field with `clip.set` on the clip's id; the selection-based
            // spellings are the editor's.
            let step = if !explicit {
                json!({"command":command,"params":if command == "edit.label" {json!({"label":"violet"})} else {json!({})}})
            } else if command == "clip.rename" {
                json!({"command":"clip.set","params":{"ids":[clip_id(clip.0)],"name":"Agent"}})
            } else if command == "clip.enable" {
                json!({"command":"clip.set","params":{"ids":[clip_id(clip.0)],"enabled":false}})
            } else {
                json!({"command":"clip.set","params":{"ids":[clip_id(clip.0)],"label":if command.ends_with(".blue") {"blue"} else {"violet"}}})
            };
            let before = std::fs::read(f.file()).unwrap();
            let result = f.call("run", json!({"basis":basis,"steps":[step]})).await;
            let name = format!("{command}/explicit={explicit}/{change}");
            if !explicit {
                // `edit.label` and its colour commands are the editor's; their premises are
                // asserted on the editor's path (wasm tests `declarations_independent/core.rs` row
                // "edit.label", `labels_compare.rs`
                // `label_paths_compare_all_target_presence_and_selection_combinations`).
                let refused = result.as_ref().expect_err(&name);
                assert_eq!(refused["error"]["code"], "unknown-command", "{name}: {refused}");
                assert!(
                    refused["error"]["message"].as_str().unwrap_or_default().contains("clip.set {ids, name?, enabled?, label?"),
                    "{name}: {refused}"
                );
                assert_eq!(std::fs::read(f.file()).unwrap(), before, "{name}");
            } else if change == "label" {
                if !result.as_ref().is_err_and(|error| error["error"]["code"] == "conflict") {
                    failures.push(format!(
                        "{name}: required conflict, got {}",
                        result.as_ref().map(|_| "applied".to_owned()).unwrap_or_else(|error| error["error"].to_string())
                    ));
                } else if change == "label" {
                    let error = result.as_ref().unwrap_err();
                    assert!(
                        error["conflicts"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .any(|conflict| conflict["id"] == clip_id(clip.0) && conflict["reason"] == "changed"),
                        "{name}: {error}"
                    );
                }
            } else if let Err(error) = result {
                failures.push(format!("{name}: a track change is unrelated: {}", error["error"]));
            } else {
                // An agent names the clip by its id, unique in the whole file (R1): a clip another
                // program moved to another sequence is still the clip the write names.
                let saved = kdm_model::file::decode(&std::fs::read(f.file()).unwrap()).unwrap();
                let owner = if matches!(change, "sequence" | "track-sequence") { other } else { sequence };
                let (_, target) = saved.project.sequence(owner).unwrap().find_item(clip).unwrap();
                let correct = if command == "clip.rename" {
                    target.name == "Agent"
                } else if command == "clip.enable" {
                    !target.enabled
                } else {
                    target.label == if command.ends_with(".blue") { Label::Blue } else { Label::Violet }
                };
                if !correct {
                    failures.push(format!("{name}: reported success without assigning the field"));
                }
            }
            f.shutdown().await;
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[tokio::test(flavor = "multi_thread")]
async fn explicit_field_patches_follow_the_clip_across_sequences_and_track_moves() {
    field_pairs(&["edit.label", "edit.label.violet", "edit.label.blue", "clip.rename", "clip.enable"], true).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn labelling_the_selection_is_refused_for_an_agent() {
    field_pairs(&["edit.label", "edit.label.violet", "edit.label.blue"], false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_clip_moved_to_a_new_locked_track_keeps_its_name_label_and_enabled_state() {
    for locked in [false, true] {
        let f = Fixture::from_bytes(&project(1), Default::default());
        let (q, basis) = f.inspect().await;
        let clip = ClipId(v1(&q)[0]);
        // Somebody moves the clip to a track that was not there when the agent looked.
        rewrite(&f.file(), |p| {
            let sequence = p.sequences().next().unwrap().id;
            let item = p.sequence_mut(sequence).unwrap().video_tracks[0].items.remove(0);
            let mut track = Track::new(TrackId(p.alloc_id()), TrackKind::Video, "Colleague lane".into());
            track.items.push(item);
            track.locked = locked;
            p.sequence_mut(sequence).unwrap().video_tracks.push(track);
        });
        let before = std::fs::read(f.file()).unwrap();
        let params = json!({"ids":[clip_id(clip.0)],"name":"Agent","label":"violet","enabled":false});
        let result = f.call("run", json!({"basis":basis,"steps":[{"command":"clip.set","params":params}]})).await;
        if locked {
            assert!(result.is_err(), "a locked track accepted the edit");
            assert_eq!(std::fs::read(f.file()).unwrap(), before);
        } else {
            result.unwrap();
            let saved = kdm_model::file::decode(&std::fs::read(f.file()).unwrap()).unwrap().project;
            let (_, target) = saved.sequences().find_map(|item| item.as_sequence()?.find_item(clip)).unwrap();
            assert_eq!((target.name.as_str(), target.label, target.enabled), ("Agent", Label::Violet, false));
        }
        f.shutdown().await;
    }
}
