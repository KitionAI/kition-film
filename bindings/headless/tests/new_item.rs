//! `clip.set {ids, item}` through the kits' MCP server's tools, on projects a person's editor made:
//! the clips linked to the ones named follow or the whole change is refused, a subclip has the
//! picture and the sound of its parent, and the change rests on what it read to decide.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use kition_film_kit::FilmDocument;
use kition_film_project::{AudioChannelMap, AudioChannels, ClipId, EffectInstance, ItemId, Keyframe, Param, ParamValue, Project, TrackItem};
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

/// Gives the item `id` as many streams of sound as `channels` has numbers, with that many channels each.
fn sounds(f: &Fixture, id: &str, channels: &[u32]) {
    let id: u64 = id.trim_start_matches("item:").parse().unwrap();
    rewrite(&f.file(), |project: &mut Project| {
        let info = &mut project.item_mut(ItemId(id)).unwrap().as_media_mut().unwrap().info;
        let one = info.audio_streams[0].clone();
        info.audio_streams = channels.iter().map(|channels| kition_media_source::AudioStreamInfo { channels: *channels, ..one.clone() }).collect();
    });
}

/// The two clips are still there and linked, and both play `item`.
fn both_play(film: &Film, item: &str) -> [TrackItem; 2] {
    let [picture, sound] = clips(&film.f).try_into().unwrap();
    assert_eq!((picture.id.0, sound.id.0), (film.video, film.audio));
    assert!(picture.link.is_some() && picture.link == sound.link, "they are still linked");
    assert_eq!((item_id(picture.item.0).as_str(), item_id(sound.item.0).as_str()), (item, item));
    [picture, sound]
}

async fn as_person(f: &Fixture, command: &str, params: Value) {
    let person = kition_kits::Caller::User;
    let view = f.kits.open(person, FILE).await.unwrap();
    f.kits.execute(person, view.kit_id, &view.document_id, command, params.as_object().unwrap().clone()).await.unwrap();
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
    // Also when a person has turned Linked Selection off in the editor, which stays off.
    for linked in [true, false] {
        let film = film();
        as_person(&film.f, "sequence.linkedSelection", json!({ "on": linked })).await;
        let said = refused(&film.f, replace(film.video, &film.picture)).await;
        assert!(said.contains(&clip_id(film.audio)) && said.contains("linked") && said.contains("no sound"), "{said}");
        film.f.ok("run", json!({ "steps": replace(film.audio, &film.take) })).await;
        both_play(&film, &film.take);
        film.f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_subclip_has_the_picture_and_the_sound_of_its_parent() {
    let film = film();
    film.f.ok("run", json!({ "steps": replace(film.audio, &film.subclip) })).await;
    let whole = both_play(&film, &film.subclip)[1].duration;
    let (seen, _) = film.f.read().await;
    let item = seen["items"].as_array().unwrap().iter().find(|item| item["id"] == film.subclip.as_str()).unwrap().clone();
    assert_eq!((&item["video"], &item["audio"]), (&json!(true), &json!(true)), "{item}");
    // Placed above a sound that is there, its own goes on a free track.
    let track = json!({ "sequence": seen["sequences"][0]["id"], "kind": "video" });
    let upper = film.f.ok("run", json!({ "steps": [{ "command": "sequence.addTracks", "params": track }] })).await;
    let upper = upper["completed"][0]["result"]["id"].clone();
    let place = json!([{ "command": "timeline.place", "params": { "item": film.subclip, "track": upper, "start": 0 } }]);
    film.f.ok("run", json!({ "steps": place })).await;
    let all = clips(&film.f);
    assert_eq!(all.len(), 4, "{all:?}");
    assert!(all.iter().any(|clip| clip.id.0 == film.audio && clip.duration == whole), "the sound that was there is whole");
    film.f.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_clip_keeps_its_fade_when_its_source_in_moves() {
    let film = film();
    // Louder over the whole of the clip, from its source In (0) on.
    change(&film.f, film.audio, |clip| {
        let keys = [(clip.source_in, -20.0), (clip.duration, -6.0)].map(|(time, level)| Keyframe::new(time, ParamValue::Float(level)));
        let volume = clip.effects.iter_mut().find(|effect| effect.effect == "volume").unwrap();
        volume.params.insert("level".into(), Param { value: ParamValue::Float(0.0), keyframes: keys.to_vec() });
    });
    let times = |clip: &TrackItem| -> Vec<i64> {
        let effect = clip.effects.iter().find(|effect| effect.effect == "volume").unwrap();
        effect.params["level"].keyframes.iter().map(|key| key.time.0 - clip.source_in.0).collect()
    };
    let whole = clips(&film.f)[1].duration.0;
    let answer = film.f.ok("run", json!({ "steps": replace(film.video, &film.subclip) })).await;
    assert_eq!(answer["completed"][0]["result"]["sourceInClamped"].as_array().unwrap().len(), 2, "{answer}");
    let [_, sound] = both_play(&film, &film.subclip);
    assert_eq!((sound.source_in.0, times(&sound)), (SECOND, vec![0, whole]), "the fade is where it was in the clip");
    // One step, there and back.
    film.f.ok("run", json!({ "steps": [{ "command": "edit.undo", "params": {} }] })).await;
    let sound = &clips(&film.f)[1];
    assert_eq!((sound.source_in.0, times(sound)), (0, vec![0, whole]));
    assert_ne!(item_id(sound.item.0), film.subclip);
    film.f.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_clip_keeps_the_channels_it_plays() {
    for (channels, kept) in [(2, vec![1]), (1, vec![])] {
        let film = film();
        sounds(&film.f, &film.take, &[channels]);
        change(&film.f, film.audio, |clip| clip.source_channels = vec![1]);
        film.f.ok("run", json!({ "steps": replace(film.audio, &film.take) })).await;
        let [_, sound] = both_play(&film, &film.take);
        assert_eq!(sound.source_channels, kept, "of a sound with {channels}");
        film.f.shutdown().await;
    }
}

/// A clip without a choice of channels of its own plays the first two of its sound: with a new item that
/// has a choice for the clips placed from it, it plays the first two still.
#[tokio::test(flavor = "multi_thread")]
async fn a_clip_keeps_the_channels_it_played_without_a_choice() {
    // The channels of each sound of the old item and of the new one, the sound the clip plays, and the
    // channels stored after: none for the first two, or the new item's choice for a clip that had one.
    for (old, new, stream, kept) in [(&[2][..], &[2][..], 0, &[][..]), (&[6], &[2], 0, &[]), (&[2, 2], &[2, 2], 1, &[]), (&[1], &[2], 0, &[1])] {
        let film = film();
        sounds(&film.f, &item_id(clips(&film.f)[1].item.0), old);
        sounds(&film.f, &film.take, new);
        let take: u64 = film.take.trim_start_matches("item:").parse().unwrap();
        rewrite(&film.f.file(), |project: &mut Project| {
            let media = project.item_mut(ItemId(take)).unwrap().as_media_mut().unwrap();
            media.interpret.audio_channels = Some(AudioChannelMap { format: AudioChannels::Mono, clips: vec![vec![1]] });
        });
        change(&film.f, film.audio, |clip| (clip.source_channels, clip.audio_stream) = (Vec::new(), stream));
        film.f.ok("run", json!({ "steps": replace(film.video, &film.take) })).await;
        let [_, sound] = both_play(&film, &film.take);
        assert_eq!((&sound.source_channels[..], sound.audio_stream), (kept, stream), "from {old:?} to {new:?}");
        film.f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_clip_of_a_second_sound_takes_no_item_with_one() {
    let film = film();
    let old = item_id(clips(&film.f)[1].item.0);
    sounds(&film.f, &old, &[2, 2]);
    change(&film.f, film.audio, |clip| clip.audio_stream = 1);
    let said = refused(&film.f, replace(film.audio, &film.take)).await;
    assert!(said.contains("sound stream 2"), "{said}");
    sounds(&film.f, &film.take, &[2, 2]);
    let (_, basis) = film.f.read().await;
    film.f.ok("run", json!({ "basis": basis, "steps": replace(film.audio, &film.take) })).await;
    assert_eq!(both_play(&film, &film.take)[1].audio_stream, 1);
    film.f.shutdown().await;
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

#[tokio::test(flavor = "multi_thread")]
async fn what_decided_a_refusal_gives_way_and_the_rest_does_not() {
    // Another adds a remix to the linked sound after it was read: that is told, not a refusal.
    let film = film();
    let (_, basis) = film.f.read().await;
    change(&film.f, film.audio, |clip| clip.effects.push(remix(false)));
    let answer = film.f.refused("run", json!({ "basis": basis, "steps": replace(film.video, &film.take) })).await;
    assert_eq!(answer["error"]["code"], "conflict", "{answer}");
    assert!(answer.to_string().contains(&clip_id(film.audio)), "{answer}");
    change(&film.f, film.audio, |clip| clip.effects.retain(|effect| effect.effect != "remix"));
    // What an effect is set to does not decide which item the clip can play.
    let (_, basis) = film.f.read().await;
    for (clip, effect, param) in [(film.video, "opacity", "opacity"), (film.audio, "volume", "level")] {
        change(&film.f, clip, |clip| {
            let effect = clip.effects.iter_mut().find(|found| found.effect == effect).unwrap();
            effect.params.get_mut(param).unwrap().value = ParamValue::Float(0.3);
        });
    }
    film.f.ok("run", json!({ "basis": basis, "steps": replace(film.audio, &film.take) })).await;
    let [picture, _] = both_play(&film, &film.take);
    let opacity = picture.effects.iter().find(|effect| effect.effect == "opacity").unwrap();
    assert_eq!(opacity.params["opacity"].value, ParamValue::Float(0.3), "their change stays");
    film.f.shutdown().await;
}
