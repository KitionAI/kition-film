//! `clip.set {ids, item}` through the kits' MCP server's tools, on projects a person's editor made:
//! the clips linked to the ones named follow or the whole change is refused, a subclip has the
//! picture and the sound of its parent, and the change rests on what it read to decide.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use kition_film_kit::FilmDocument;
use kition_film_project::{ClipId, EffectInstance, Project, TrackItem};
use kition_kit::KitDocument;
use kition_kits::tools::CallOptions;
use serde_json::{Value, json};

/// A take with picture and sound on V1 and A1, linked, and the items to put in its place.
struct Film {
    f: Fixture,
    video: u64,
    audio: u64,
    take: String,
    subclip: String,
    picture: String,
}

fn film() -> Film {
    let mut doc = FilmDocument::create(FILE, 64, 36).unwrap();
    let mut run = |command: &str, params: Value| doc.execute(command, params).unwrap_or_else(|error| panic!("{command}: {error}"));
    let mut take = |seconds: i64| run("item.newBarsAndTone", json!({ "duration": seconds * SECOND }))["item"].clone();
    let (first, second) = (take(2), take(4));
    let subclip = run("clip.makeSubclip", json!({ "id": second, "start": SECOND, "end": 3 * SECOND }))["item"].clone();
    let picture = run("item.newColorMatte", json!({ "color": { "rgb": "#ff0000" }, "duration": 2 * SECOND }))["item"].clone();
    run("timeline.place", json!({ "item": first, "time": 0 }));
    let f = Fixture::from_bytes(&doc.save(None).unwrap(), CallOptions::default());
    let clips = clips(&f);
    assert_eq!(clips.len(), 2, "a picture and its sound");
    assert!(clips[0].link.is_some() && clips[0].link == clips[1].link, "they are linked");
    Film { f, video: clips[0].id.0, audio: clips[1].id.0, take: item_id(second), subclip: item_id(subclip), picture: item_id(picture) }
}

/// The clips of the file, the pictures first.
fn clips(f: &Fixture) -> Vec<TrackItem> {
    let project = kdm_model::file::open_file(&std::fs::read(f.file()).unwrap()).unwrap().project;
    project.sequences().flat_map(|item| item.as_sequence().unwrap().all_tracks().flat_map(|track| track.items.clone()).collect::<Vec<_>>()).collect()
}

fn change(f: &Fixture, id: u64, change: impl Fn(&mut TrackItem)) {
    rewrite(&f.file(), |project: &mut Project| {
        let sequence = project.sequences().next().unwrap().id;
        change(project.sequence_mut(sequence).unwrap().find_item_mut(ClipId(id)).unwrap().1);
    });
}

fn replace(clip: u64, item: &str) -> Value {
    json!([{ "command": "clip.set", "params": { "ids": [clip_id(clip)], "item": item } }])
}

/// The words the change is refused with; the file stays as it was.
async fn refused(f: &Fixture, steps: Value) -> String {
    let before = std::fs::read(f.file()).unwrap();
    let refused = f.refused("run", json!({ "steps": steps })).await;
    assert_eq!(std::fs::read(f.file()).unwrap(), before, "{refused}");
    refused["error"]["message"].as_str().unwrap().to_owned()
}

/// `EffectInstance` of the remix, on or off.
fn remix(enabled: bool) -> EffectInstance {
    EffectInstance {
        effect: "remix".into(),
        enabled,
        params: Default::default(),
        masks: Vec::new(),
        post_fader: false,
        audio_mixing: false,
        layer: None,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn linked_clips_all_take_the_new_item_or_none_does() {
    let Film { f, video, audio, take, picture, .. } = film();
    let said = refused(&f, replace(video, &picture)).await;
    assert!(said.contains(&clip_id(audio)) && said.contains("linked") && said.contains("no sound"), "{said}");
    f.ok("run", json!({ "steps": replace(audio, &take) })).await;
    assert!(clips(&f).iter().all(|clip| item_id(clip.item.0) == take), "the picture follows its sound");
    f.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_subclip_has_the_picture_and_the_sound_of_its_parent() {
    let Film { f, audio, subclip, .. } = film();
    f.ok("run", json!({ "steps": replace(audio, &subclip) })).await;
    assert!(clips(&f).iter().all(|clip| item_id(clip.item.0) == subclip), "{:?}", clips(&f));
    f.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_clip_of_a_second_sound_takes_no_item_with_one() {
    let Film { f, audio, take, .. } = film();
    change(&f, audio, |clip| clip.audio_stream = 1);
    let said = refused(&f, replace(audio, &take)).await;
    assert!(said.contains("sound stream 2"), "{said}");
    f.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_remixed_clip_keeps_its_item() {
    for enabled in [true, false] {
        let Film { f, video, audio, take, .. } = film();
        change(&f, audio, |clip| clip.effects.push(remix(enabled)));
        let (_, basis) = f.read().await;
        let said = refused(&f, replace(video, &take)).await;
        assert!(said.contains(&clip_id(audio)) && said.contains("remixed"), "{said}");
        // Another takes the remix away after it was read: what was decided with it gives way.
        change(&f, audio, |clip| clip.effects.retain(|effect| effect.effect != "remix"));
        let answer = f.refused("run", json!({ "basis": basis, "steps": replace(video, &take) })).await;
        assert_eq!(answer["error"]["code"], "conflict", "{answer}");
        let (_, basis) = f.read().await;
        f.ok("run", json!({ "basis": basis, "steps": replace(video, &take) })).await;
        f.shutdown().await;
    }
}
