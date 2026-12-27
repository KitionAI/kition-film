//! Time conversion and frame-space paths read more than effect values.
mod common;
use common::*;
use kition_film_kit::FilmDocument;
use kition_film_project::{ClipId, ItemId, Track, TrackId, TrackKind};
use kition_kit::KitDocument;
use serde_json::{Value, json};

/// What `kit.json` keeps for an agent instead of the editor's `command` (`agent.editorOnly`).
fn kept_way(command: &str) -> String {
    let manifest: Value = serde_json::from_str(include_str!("../../../kit.json")).unwrap();
    manifest["agent"]["editorOnly"]
        .get(command)
        .or_else(|| manifest["agent"]["editorOnly"].get(format!("{}.*", command.split('.').next().unwrap_or_default())))
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| panic!("{command} is not the editor's"))
        .to_owned()
}

/// The agent's `step` (one of the editor's commands) is refused with `unknown-command` naming the
/// kept way, and the file stays as it was.
async fn assert_refused_for_an_agent(f: &Fixture, basis: &str, step: Value) {
    let command = step["command"].as_str().unwrap().to_owned();
    let before = std::fs::read(f.file()).unwrap();
    let error = f.refused("run", json!({"basis":basis,"steps":[step]})).await;
    assert_eq!(error["error"]["code"], "unknown-command", "{command}: {error}");
    let kept: String = kept_way(&command).chars().take(40).collect();
    assert!(error["error"]["message"].as_str().unwrap_or_default().contains(&kept), "{command}: {error}");
    assert_eq!(std::fs::read(f.file()).unwrap(), before, "{command}: the refused call leaves the file as it was");
}

/// The agent's `step` (one of the agent's commands in a form it no longer takes) is refused with
/// `invalid-params` whose message contains `kept` (the agent's form), and the file stays as it was.
async fn assert_form_refused_for_an_agent(f: &Fixture, basis: &str, step: Value, kept: &str) {
    let command = step["command"].as_str().unwrap().to_owned();
    let before = std::fs::read(f.file()).unwrap();
    let error = f.refused("run", json!({"basis":basis,"steps":[step]})).await;
    assert_eq!(error["error"]["code"], "invalid-params", "{command}: {error}");
    assert!(error["error"]["message"].as_str().unwrap_or_default().contains(kept), "{command}: {error}");
    assert_eq!(std::fs::read(f.file()).unwrap(), before, "{command}: the refused call leaves the file as it was");
}

#[tokio::test(flavor = "multi_thread")]
async fn effect_apply_on_the_selection_is_refused_for_an_agent() {
    let f = Fixture::new(3);
    let (sequence, _) = f.inspect().await;
    let clips = v1(&sequence);
    let view = f.kits.open(kition_kits::Caller::User, FILE).await.unwrap();
    f.kits
        .execute(
            kition_kits::Caller::User,
            view.kit_id,
            &view.document_id,
            "timeline.select",
            json!({"clips":[clips[2]]}).as_object().unwrap().clone(),
        )
        .await
        .unwrap();
    let (_, basis) = f.inspect().await;
    f.colleague(&[("clip.rename", json!({"clip":clips[0],"name":"Independent"}))]);
    assert_form_refused_for_an_agent(
        &f,
        &basis,
        json!({"command":"effect.apply","params":{"effect":"gaussianBlur"}}),
        "`effect` is \"gaussianBlur\": expected an object",
    )
    .await;
    f.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn effect_frame_and_tick_addresses_are_refused_for_an_agent() {
    for command in ["effect.setParam", "effect.toggleAnimation", "effect.addKeyframe"] {
        for frames in [true, false] {
            let f = Fixture::new(2);
            let (sequence, basis) = f.inspect().await;
            f.colleague(&[("sequence.settings", json!({"fps":30}))]);
            let mut params = json!({"clip":v1(&sequence)[0],"effect":"opacity","param":"opacity"});
            if command == "effect.setParam" {
                params["value"] = json!(50);
            }
            params[if frames { "frame" } else { "time" }] = json!(if frames { 10 } else { SECOND / 2 });
            let step = json!({"command":command,"params":params});
            if command == "effect.setParam" {
                assert_form_refused_for_an_agent(&f, &basis, step, "has no parameter `clip` (it takes `effect`, `id`").await;
            } else {
                assert_refused_for_an_agent(&f, &basis, step).await;
            }
            f.shutdown().await;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn effect_mask_paths_after_a_size_or_name_change_are_refused_for_an_agent() {
    for change in ["source-size", "sequence-size", "source-name", "sequence-name"] {
        let mut doc = FilmDocument::open(FILE, &project(2)).unwrap();
        let clip = doc.inspect().unwrap()["sequence"]["video"][0]["items"][0]["clip"].clone();
        doc.execute("mask.add", json!({"clip":clip,"shape":"rectangle"})).unwrap();
        doc.execute("timeline.select", json!({"clips":[clip]})).unwrap();
        doc.execute("clip.scaleToFrameSize", json!({})).unwrap();
        let f = Fixture::from_bytes(&doc.save(None).unwrap(), Default::default());
        let (sequence, basis) = f.inspect().await;
        let source = sequence["video"][0]["items"][0]["item"].as_u64().unwrap();
        if change.starts_with("source") {
            rewrite(&f.file(), |project| {
                let source = project.item_mut(ItemId(source)).unwrap();
                if change == "source-size" {
                    source.as_media_mut().unwrap().info.video.as_mut().unwrap().width = 640;
                } else {
                    source.name = "Independent".into();
                }
            });
        } else {
            f.colleague(&[(
                "sequence.settings",
                if change == "sequence-size" { json!({"width":640,"height":360}) } else { json!({"name":"Independent"}) },
            )]);
        }
        assert_form_refused_for_an_agent(
            &f,
            &basis,
            json!({"command":"effect.setParam","params":{
                "clip":clip,"effect":"opacity","param":"path","mask":0,
                "value":{"closed":true,"vertices":[{"p":[20,20]},{"p":[100,20]},{"p":[100,100]}]}
            }}),
            "has no parameter `clip` (it takes `effect`, `id`",
        )
        .await;
        f.shutdown().await;
    }
}

fn first_matte(details: &Value) -> &Value {
    let video = details["sequences"][0]["tracks"].as_array().unwrap().iter().find(|track| track["label"] == "V1").unwrap();
    &video["clips"][0]
}

#[tokio::test(flavor = "multi_thread")]
async fn effect_removal_with_a_fresh_basis_keeps_the_intrinsic_stack() {
    let f = Fixture::new(1);
    let (original, _) = f.read().await;
    let matte = first_matte(&original);
    assert_eq!(matte["effects"].as_array().unwrap().len(), 3);
    let effect = json!({"kind":"brightnessContrast","contrast":20});
    let apply = json!({"command":"effect.apply","params":{"id":matte["id"],"effect":effect}});
    f.ok("run", json!({"steps":[apply]})).await;

    let (with_effect, basis) = f.read().await;
    let added = &first_matte(&with_effect)["effects"][0];
    assert_eq!(added["kind"], "brightnessContrast");
    assert_eq!(added["contrast"].as_f64(), Some(20.0));
    let remove = json!({"command":"effect.remove","params":{"id":matte["id"],"effect":0}});
    f.ok("run", json!({"basis":basis,"steps":[remove]})).await;

    let (reopened, _) = f.read().await;
    assert_eq!(first_matte(&reopened), matte, "only the added effect should be removed");
    f.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn effect_removal_checks_the_stack_but_allows_a_rename() {
    for changed_stack in [true, false] {
        let f = Fixture::new(1);
        let (sequence, _) = f.inspect().await;
        let clip = v1(&sequence)[0];
        f.colleague(&[("effect.apply", json!({"clips":[clip],"effect":"gaussianBlur"}))]);
        let (details, basis) = f.read().await;
        assert_eq!(first_matte(&details)["effects"][0]["kind"], "gaussianBlur");
        let step = json!({"command":"effect.remove","params":{"id":clip_id(clip),"effect":0}});
        let run = json!({"basis":basis,"steps":[step]});
        if changed_stack {
            f.colleague(&[("effect.toggleEnabled", json!({"clip":clip,"index":0}))]);
            let edited = std::fs::read(f.file()).unwrap();
            let refusal = f.refused("run", run).await;
            assert_eq!(refusal["error"]["code"], "conflict", "{refusal}");
            assert_eq!(std::fs::read(f.file()).unwrap(), edited);
        } else {
            f.colleague(&[("clip.rename", json!({"clip":clip,"name":"Renamed"}))]);
            f.ok("run", run).await;
            let (after, _) = f.read().await;
            assert_eq!(first_matte(&after)["name"], "Renamed");
            assert_eq!(first_matte(&after)["effects"].as_array().unwrap().len(), 3);
        }
        f.shutdown().await;
    }
}

/// The kinds of the effects saved on `clip`, whichever track it is on.
fn effects_on_disk(f: &Fixture, clip: u64) -> Vec<String> {
    let saved = kdm_model::file::decode(&std::fs::read(f.file()).unwrap()).unwrap().project;
    let (_, clip) = saved.sequences().find_map(|item| item.as_sequence()?.find_item(ClipId(clip))).unwrap();
    clip.effects.iter().map(|effect| effect.effect.clone()).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn effect_removal_is_refused_on_a_locked_track() {
    for after_reading in [false, true] {
        let f = Fixture::new(1);
        let (sequence, _) = f.inspect().await;
        let clip = v1(&sequence)[0];
        let lock = |locked: bool| ("timeline.setTrack", json!({"track":"V1","locked":locked}));
        f.colleague(&[("effect.apply", json!({"clips":[clip],"effect":"gaussianBlur"}))]);
        if !after_reading {
            f.colleague(&[lock(true)]);
        }
        let (_, basis) = f.read().await;
        if after_reading {
            f.colleague(&[lock(true)]);
        }
        let kept = std::fs::read(f.file()).unwrap();
        let step = json!({"command":"effect.remove","params":{"id":clip_id(clip),"effect":0}});
        let refusal = f.refused("run", json!({"basis":basis,"steps":[step]})).await;
        let message = refusal["error"]["message"].as_str().unwrap();
        if after_reading {
            assert_eq!(refusal["error"]["code"], "conflict", "{refusal}");
            assert!(message.contains(&f.track("V1").await), "the conflict does not name the track: {refusal}");
        } else {
            assert!(message.contains("locked"), "the refusal does not name the lock: {refusal}");
        }
        assert_eq!(std::fs::read(f.file()).unwrap(), kept, "a refused removal changed the film");
        // unlocked again, the same step works
        f.colleague(&[lock(false)]);
        let (_, basis) = f.read().await;
        f.ok("run", json!({"basis":basis,"steps":[step]})).await;
        assert!(!effects_on_disk(&f, clip).contains(&"gaussianBlur".to_owned()));
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn effect_removal_follows_its_clip_to_a_new_track_unless_that_is_locked() {
    for locked in [false, true] {
        let f = Fixture::new(1);
        let (sequence, _) = f.inspect().await;
        let clip = v1(&sequence)[0];
        f.colleague(&[("effect.apply", json!({"clips":[clip],"effect":"gaussianBlur"}))]);
        let (_, basis) = f.read().await;
        // Somebody moves the clip to a track that was not there when the agent looked.
        rewrite(&f.file(), |project| {
            let sequence = project.sequences().next().unwrap().id;
            let item = project.sequence_mut(sequence).unwrap().video_tracks[0].items.remove(0);
            let mut track = Track::new(TrackId(project.alloc_id()), TrackKind::Video, "Colleague lane".into());
            track.items.push(item);
            track.locked = locked;
            project.sequence_mut(sequence).unwrap().video_tracks.push(track);
        });
        let kept = std::fs::read(f.file()).unwrap();
        let step = json!({"command":"effect.remove","params":{"id":clip_id(clip),"effect":0}});
        let run = json!({"basis":basis,"steps":[step]});
        if locked {
            f.refused("run", run).await;
            assert_eq!(std::fs::read(f.file()).unwrap(), kept, "a refused removal changed the film");
        } else {
            f.ok("run", run).await;
        }
        assert_eq!(effects_on_disk(&f, clip).contains(&"gaussianBlur".to_owned()), locked);
        f.shutdown().await;
    }
}

/// Steps that change the effects of `clip` other than by removing one: another effect, a value of the
/// first, and keys for it.
fn effect_changes(clip: u64) -> [Value; 3] {
    let id = clip_id(clip);
    let keys = json!([{"time":0,"value":2},{"time":0.5,"value":10}]);
    [
        json!({"command":"effect.apply","params":{"id":id,"effect":{"kind":"brightnessContrast","contrast":20}}}),
        json!({"command":"effect.setParam","params":{"id":id,"effect":0,"param":"blurriness","value":10}}),
        json!({"command":"effect.setParam","params":{"id":id,"effect":0,"param":"blurriness","keys":keys}}),
    ]
}

/// The effects saved on `clip`, whichever track it is on, with their values and keyframes.
fn effects_saved(f: &Fixture, clip: u64) -> Vec<kition_film_project::EffectInstance> {
    let saved = kdm_model::file::decode(&std::fs::read(f.file()).unwrap()).unwrap().project;
    saved.sequences().find_map(|item| item.as_sequence()?.find_item(ClipId(clip))).unwrap().1.effects.clone()
}

#[tokio::test(flavor = "multi_thread")]
async fn effect_changes_are_refused_on_a_locked_track() {
    for after_reading in [false, true] {
        let f = Fixture::new(1);
        let (sequence, _) = f.inspect().await;
        let clip = v1(&sequence)[0];
        let lock = |locked: bool| ("timeline.setTrack", json!({"track":"V1","locked":locked}));
        f.colleague(&[("effect.apply", json!({"clips":[clip],"effect":"gaussianBlur"}))]);
        for step in effect_changes(clip) {
            if !after_reading {
                f.colleague(&[lock(true)]);
            }
            let (_, basis) = f.read().await;
            if after_reading {
                f.colleague(&[lock(true)]);
            }
            let kept = std::fs::read(f.file()).unwrap();
            let refusal = f.refused("run", json!({"basis":basis,"steps":[step]})).await;
            let (message, track) = (refusal["error"]["message"].as_str().unwrap(), f.track("V1").await);
            assert!(message.contains(&track), "{step}: the refusal does not name the track: {refusal}");
            if after_reading {
                assert_eq!(refusal["error"]["code"], "conflict", "{step}: {refusal}");
            } else {
                for word in [&clip_id(clip), "is on V1", "locked: false"] {
                    assert!(message.contains(word), "{step}: the refusal does not say {word}: {refusal}");
                }
            }
            assert_eq!(std::fs::read(f.file()).unwrap(), kept, "{step}: a refused change changed the film");
            // unlocked again, the same step works
            f.colleague(&[lock(false)]);
            let before = effects_saved(&f, clip);
            let (_, basis) = f.read().await;
            f.ok("run", json!({"basis":basis,"steps":[step]})).await;
            assert_ne!(effects_saved(&f, clip), before, "{step}");
        }
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_effect_value_follows_its_clip_to_a_new_track_unless_that_is_locked() {
    for locked in [false, true] {
        let f = Fixture::new(1);
        let (sequence, _) = f.inspect().await;
        let clip = v1(&sequence)[0];
        f.colleague(&[("effect.apply", json!({"clips":[clip],"effect":"gaussianBlur"}))]);
        let (_, basis) = f.read().await;
        // Somebody moves the clip to a track that was not there when the agent looked.
        rewrite(&f.file(), |project| {
            let sequence = project.sequences().next().unwrap().id;
            let item = project.sequence_mut(sequence).unwrap().video_tracks[0].items.remove(0);
            let mut track = Track::new(TrackId(project.alloc_id()), TrackKind::Video, "Colleague lane".into());
            track.items.push(item);
            track.locked = locked;
            project.sequence_mut(sequence).unwrap().video_tracks.push(track);
        });
        let kept = std::fs::read(f.file()).unwrap();
        let [_, value, _] = effect_changes(clip);
        let run = json!({"basis":basis,"steps":[value]});
        if locked {
            f.refused("run", run).await;
            assert_eq!(std::fs::read(f.file()).unwrap(), kept, "a refused change changed the film");
        } else {
            f.ok("run", run).await;
        }
        let blur = effects_saved(&f, clip)[0].param("blurriness").unwrap().value.as_f64();
        assert_eq!(blur == Some(10.0), !locked, "{blur:?}");
        f.shutdown().await;
    }
}
