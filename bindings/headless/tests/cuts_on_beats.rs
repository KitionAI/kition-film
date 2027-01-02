//! A film cut to its music, through the kits' MCP server's tools on the `kition-film` executable, as
//! an agent cuts it: what is written to touch in seconds touches in frames, closing a gap of a frame
//! or two leaves every later cut on its beat, an insert names what it cut on the other tracks, a roll
//! leaves the linked sound as its description says, a refused ripple says what an agent can do, what is
//! linked stays together and a locked track as it is, an answer says what was done and what was left (a gap
//! that stays, a linked clip not cut), a delete that deletes nothing is refused, and `effect.list` refuses
//! an effect there is none of.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use kition_film_kit::FilmDocument;
use kition_film_project::{Sequence, Track};
use kition_kit::KitDocument;
use kition_kits::tools::CallOptions;
use serde_json::{Value, json};

/// Two seconds of picture with sound, 48 frames at 24 fps.
const BARS: &[u8] = include_bytes!("../../../web/public/sample/clips/bars.mp4");
/// A frame at 24 fps, in seconds and in ticks.
const FRAME: f64 = 1.0 / 24.0;
const FRAME_TICKS: i64 = SECOND / 24;

/// An empty project of `numerator / denominator` fps with `song.wav` (12 s) and `bars.mp4` beside it.
async fn film(numerator: u32, denominator: u32) -> Fixture {
    let f = Fixture::from_bytes(&project(0), CallOptions::default());
    std::fs::write(f.workspace.path().join("song.wav"), kition_media_source::pcm::write_wav_f32(&vec![0.0; 12 * 48_000 * 2], 2, 48_000)).unwrap();
    std::fs::write(f.workspace.path().join("bars.mp4"), BARS).unwrap();
    let sequence = f.read().await.0["sequences"][0]["id"].clone();
    let rate = json!({ "numerator": numerator, "denominator": denominator });
    step(&f, "sequence.settings", json!({ "id": sequence, "frameRate": rate })).await;
    f
}

/// One `film_run` of one step: the step's answer.
async fn step(f: &Fixture, command: &str, params: Value) -> Value {
    f.ok("run", json!({ "steps": [{ "command": command, "params": params }] })).await["completed"][0]["result"].clone()
}

/// One `film_run` of one step that must be refused: the refusal; the file stays as it was.
async fn refused(f: &Fixture, command: &str, params: Value) -> String {
    let before = std::fs::read(f.file()).unwrap();
    let refused = f.refused("run", json!({ "steps": [{ "command": command, "params": params }] })).await;
    assert_eq!(std::fs::read(f.file()).unwrap(), before, "{refused}");
    refused["error"]["message"].as_str().unwrap().to_owned()
}

async fn import(f: &Fixture, path: &str) -> Value {
    step(f, "file.import", json!({ "path": path })).await["id"].clone()
}

async fn matte(f: &Fixture) -> Value {
    step(f, "item.newColorMatte", json!({ "color": { "rgb": "#336699" } })).await["id"].clone()
}

/// Places `item` and answers the id of its clip on `track`.
async fn place(f: &Fixture, item: &Value, track: &str, start: f64, duration: f64, source_in: f64) -> Value {
    let params = json!({ "item": item, "track": track, "start": start, "duration": duration, "sourceIn": source_in });
    step(f, "timeline.place", params).await["ids"][0].clone()
}

/// The sequence in the file.
fn sequence(f: &Fixture) -> Sequence {
    let project = kdm_model::file::open_file(&std::fs::read(f.file()).unwrap()).unwrap().project;
    project.sequences().next().unwrap().as_sequence().unwrap().clone()
}

/// The start and the end of each clip of `track`, in ticks.
fn spans(track: &Track) -> Vec<(i64, i64)> {
    track.items.iter().map(|clip| (clip.start.0, clip.end().0)).collect()
}

fn frames(spans: &[(i64, i64)]) -> Vec<(i64, i64)> {
    spans.iter().map(|(start, end)| (start / FRAME_TICKS, end / FRAME_TICKS)).collect()
}

/// The `film.gap` findings an agent reads.
async fn gaps(f: &Fixture) -> Vec<Value> {
    let found = f.ok("check", json!({})).await["diagnostics"].as_array().unwrap().clone();
    found.into_iter().filter(|found| found["code"] == "film.gap").collect()
}

/// Runs a finding's fix as it is given.
async fn fix(f: &Fixture, found: &Value) {
    step(f, found["fix"]["command"].as_str().unwrap(), found["fix"]["params"].clone()).await;
}

fn message(found: &Value) -> &str {
    found["message"].as_str().unwrap()
}

fn has_fix(found: &Value) -> bool {
    found.get("fix").is_some_and(|fix| !fix.is_null())
}

/// Places a part of `item`, a picture with sound, from its half second on: the ids of its picture and
/// its sound.
async fn shoot(f: &Fixture, item: &Value, track: &str, start: f64, duration: f64) -> [Value; 2] {
    let params = json!({ "item": item, "track": track, "start": start, "duration": duration, "sourceIn": 0.5 });
    let ids = step(f, "timeline.place", params).await["ids"].as_array().unwrap().clone();
    ids.try_into().unwrap()
}

async fn lock(f: &Fixture, track: &str, locked: bool) {
    step(f, "timeline.setTrack", json!({ "ids": [track], "locked": locked })).await;
}

/// The film as a person left it in the editor, where an agent has no command for `change`; the agent has
/// read it since, and goes on from there.
async fn arrange(f: &Fixture, change: impl FnOnce(&mut Sequence)) {
    rewrite(&f.file(), |project| {
        let id = project.sequences().next().unwrap().id;
        change(project.sequence_mut(id).unwrap());
    });
    let (seen, basis) = f.read().await;
    let settings = json!({ "id": seen["sequences"][0]["id"], "width": seen["sequences"][0]["width"] });
    f.ok("run", json!({ "basis": basis, "steps": [{ "command": "sequence.settings", "params": settings }] })).await;
}

/// Runs a command of the editor as the person who has the film open there.
async fn as_person(f: &Fixture, command: &str, params: Value) -> Value {
    let person = kition_kits::Caller::User;
    let view = f.kits.open(person, FILE).await.unwrap();
    f.kits.execute(person, view.kit_id, &view.document_id, command, params.as_object().unwrap().clone()).await.unwrap().result.unwrap_or_default()
}

// Times.

/// Each kind of thing that is written as a start and a duration, on sixteen beats: where one ends,
/// the next starts, though no beat is on a frame.
#[tokio::test(flavor = "multi_thread")]
async fn what_touches_in_seconds_touches_in_frames() {
    // A beat a little shorter and a little longer than a whole number of frames, at three rates.
    for (numerator, denominator, bpm) in [(24, 1, 140.0), (24, 1, 132.0), (30_000, 1001, 145.0), (24_000, 1001, 140.0)] {
        let f = film(numerator, denominator).await;
        let at = format!("{bpm} bpm at {numerator}/{denominator}");
        let (v1, v2) = (f.track("V1").await, f.track("V2").await);
        let sequence_id = f.read().await.0["sequences"][0]["id"].clone();
        let captions = step(&f, "caption.newTrack", json!({ "sequence": sequence_id })).await["id"].clone();
        let (card, song) = (matte(&f).await, import(&f, "song.wav").await);
        let cuts: Vec<f64> = (0..=17).map(|n| f64::from(n) * 60.0 / bpm).collect();
        let shot = |n: usize| (cuts[n], cuts[n + 1] - cuts[n]);
        let mut steps = Vec::new();
        for (start, duration) in (0..16).map(shot) {
            for (command, params) in [
                ("timeline.place", json!({ "item": card, "track": v1, "start": start, "duration": duration })),
                (
                    "graphics.add",
                    json!({ "track": v2, "start": start, "duration": duration, "layers": [{ "kind": "shape", "shape": "rectangle", "width": 9, "height": 9 }] }),
                ),
                ("caption.add", json!({ "track": captions, "text": "la", "start": start, "duration": duration })),
                ("marker.add", json!({ "sequence": sequence_id, "start": start, "duration": duration })),
            ] {
                steps.push(json!({ "command": command, "params": params }));
            }
        }
        let sounds: Vec<Value> = (0..16).map(shot).map(|(start, duration)| json!({ "item": song, "start": start, "duration": duration })).collect();
        steps.push(json!({ "command": "timeline.placeMany", "params": { "sequence": sequence_id, "items": sounds } }));
        // A run takes at most 50 steps: the first twelve beats in one, the last four and the sounds in the next.
        let mut answers: Vec<Value> = Vec::new();
        for steps in steps.chunks(4 * 12) {
            let ran = f.ok("run", json!({ "steps": steps })).await;
            answers.extend(ran["completed"].as_array().unwrap().iter().map(|step| step["result"].clone()));
        }
        // What a place answers is what it did, neither longer nor shorter.
        for kind in 0..4 {
            let answered: Vec<(f64, f64)> = answers[..64]
                .iter()
                .skip(kind)
                .step_by(4)
                .map(|answer| (answer["start"].as_f64().unwrap(), answer["duration"].as_f64().unwrap()))
                .collect();
            for pair in answered.windows(2) {
                assert!((pair[0].0 + pair[0].1 - pair[1].0).abs() < 1e-6, "{at}: {pair:?} of step {kind}");
            }
        }

        let half = SECOND * i64::from(denominator) / i64::from(numerator) / 2 + 1;
        let touch = |what: &str, spans: &[(i64, i64)], first: usize| {
            assert_eq!(spans.len(), 16, "{at}: {what}");
            for (n, (start, end)) in spans.iter().enumerate() {
                for (time, cut) in [(start, cuts[first + n]), (end, cuts[first + n + 1])] {
                    let off = (*time as f64 - cut * SECOND as f64).abs();
                    assert!(off <= half as f64, "{at}: {what} {n} is on the frame nearest its beat");
                }
            }
            for (n, pair) in spans.windows(2).enumerate() {
                assert_eq!(pair[0].1, pair[1].0, "{at}: {what} {n} ends where the next starts");
            }
        };
        let sixteen = |what: &str, first: usize| {
            let q = sequence(&f);
            match what {
                "shot" => touch(what, &spans(&q.video_tracks[0]), first),
                "title" => touch(what, &spans(&q.video_tracks[1]), first),
                "sound" => touch(what, &spans(&q.audio_tracks[0]), first),
                "caption" => {
                    touch(what, &q.caption_tracks[0].captions.iter().map(|c| (c.start.0, c.end().0)).collect::<Vec<_>>(), first);
                }
                _ => {
                    let mut markers: Vec<(i64, i64)> = q.markers.iter().map(|m| (m.start.0, m.start.0 + m.duration.0)).collect();
                    markers.sort_unstable();
                    touch(what, &markers, first);
                }
            }
        };
        for what in ["shot", "title", "sound", "caption", "marker"] {
            sixteen(what, 0);
        }

        // The same when captions and markers are written again, a beat later, from the last on.
        let mut steps = Vec::new();
        for n in (0..16).rev() {
            let (start, duration) = shot(n + 1);
            for (command, made) in [("caption.set", 2), ("marker.edit", 3)] {
                steps.push(json!({ "command": command, "params": { "id": answers[n * 4 + made]["id"], "start": start, "duration": duration } }));
            }
        }
        f.ok("run", json!({ "steps": steps })).await;
        for what in ["caption", "marker"] {
            sixteen(what, 1);
        }
        f.shutdown().await;
    }
}

/// 1.0625 s is 25.5 frames: whether it is written as a start or as the end of a start and a length,
/// rounded to ticks one by one, it is on the earlier frame, as everywhere in Kition.
#[tokio::test(flavor = "multi_thread")]
async fn a_time_halfway_between_two_frames_is_one_frame_whoever_writes_it() {
    let shots = [(0.2501220703125, 0.8123779296875), (1.0625, 1.0)];
    for order in [[0, 1], [1, 0]] {
        let f = film(24, 1).await;
        let (v1, card) = (f.track("V1").await, matte(&f).await);
        for (start, duration) in order.map(|n| shots[n]) {
            place(&f, &card, &v1, start, duration, 0.0).await;
        }
        assert_eq!(frames(&spans(&sequence(&f).video_tracks[0])), [(6, 25), (25, 49)], "in the order {order:?}");
        f.shutdown().await;
    }
}

/// Two shots both shorter than a frame cannot touch and both be there: a length that covers no frame is
/// refused, for each kind of thing that has one.
#[tokio::test(flavor = "multi_thread")]
async fn a_length_that_covers_no_frame_is_refused() {
    let f = film(24, 1).await;
    let (v1, card, song) = (f.track("V1").await, matte(&f).await, import(&f, "song.wav").await);
    let sequence_id = f.read().await.0["sequences"][0]["id"].clone();
    let captions = step(&f, "caption.newTrack", json!({ "sequence": sequence_id })).await["id"].clone();
    let layers = json!([{ "kind": "text", "text": "Title" }]);
    for start in [0.0, 0.01] {
        for (command, params) in [
            ("timeline.place", json!({ "item": card, "track": v1, "start": start, "duration": 0.01 })),
            ("graphics.add", json!({ "track": v1, "start": start, "duration": 0.01, "layers": layers })),
            ("caption.add", json!({ "track": captions, "text": "la", "start": start, "duration": 0.01 })),
            ("timeline.placeMany", json!({ "sequence": sequence_id, "items": [{ "item": song, "start": start, "duration": 0.01 }] })),
        ] {
            let said = refused(&f, command, params).await;
            assert!(said.contains("covers no frame"), "{command} at {start}: {said}");
        }
    }
    // As short, over the middle of a frame: it has that frame.
    place(&f, &card, &v1, 0.015, 0.01, 0.0).await;
    assert_eq!(frames(&spans(&sequence(&f).video_tracks[0])), [(0, 1)]);
    f.shutdown().await;
}

/// A sound file of one beat, on each beat for as long as the beat has frames: where the beat has a frame
/// more, the file ends before it, and the answer says where each is and which are short.
#[tokio::test(flavor = "multi_thread")]
async fn placed_sounds_are_answered_as_they_are() {
    let f = film(24, 1).await;
    let beat = 60.0 / 140.0;
    let samples = (beat * 48_000.0) as usize;
    let kick = kition_media_source::pcm::write_wav_f32(&vec![0.0; samples * 2], 2, 48_000);
    std::fs::write(f.workspace.path().join("kick.wav"), kick).unwrap();
    let kick = import(&f, "kick.wav").await;
    let sequence_id = f.read().await.0["sequences"][0]["id"].clone();
    let items: Vec<Value> = (0..8).map(|n| json!({ "item": kick, "start": f64::from(n) * beat, "duration": beat })).collect();
    let answer = step(&f, "timeline.placeMany", json!({ "sequence": sequence_id, "items": items })).await;

    let q = sequence(&f);
    let clips: Vec<_> = q.audio_tracks.iter().flat_map(|track| &track.items).collect();
    let seconds = |ticks: i64| ticks as f64 / SECOND as f64;
    let same = |answered: &Value, ticks: i64| (answered.as_f64().unwrap() - seconds(ticks)).abs() < 1e-6;
    let placed = answer["placed"].as_array().unwrap_or_else(|| panic!("where each is: {answer}"));
    assert_eq!((placed.len(), answer["ids"].as_array().unwrap().len()), (8, 8), "{answer}");
    let mut short = 0;
    for (n, placed) in placed.iter().enumerate() {
        let clip = clips.iter().find(|clip| placed["id"] == clip_id(clip.id.0)).unwrap();
        assert_eq!(answer["ids"][n], placed["id"]);
        assert!(same(&placed["start"], clip.start.0) && same(&placed["duration"], clip.duration.0), "{placed} is {clip:?}");
        let frame = |n: usize| (n as f64 * beat * 24.0).round() as i64 * FRAME_TICKS;
        assert_eq!(clip.start.0, frame(n), "on its beat, in the order written");
        let missing = frame(n + 1) - clip.end().0;
        let said = answer["short"].as_array().unwrap().iter().find(|short| short["id"] == placed["id"]);
        assert_eq!(said.is_some(), missing > 0, "beat {n}: {answer}");
        if let Some(said) = said {
            short += 1;
            assert!(same(&said["duration"], missing), "beat {n}: {said}");
        }
    }
    assert!((1..8).contains(&short), "beats of ten frames and of eleven: {answer}");
    f.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_added_caption_is_answered_as_it_is_stored() {
    let f = film(24, 1).await;
    let sequence_id = f.read().await.0["sequences"][0]["id"].clone();
    let track = step(&f, "caption.newTrack", json!({ "sequence": sequence_id })).await["id"].clone();
    let caption = |start: f64| json!({ "track": track, "text": "la", "start": start, "duration": 1 });
    step(&f, "caption.add", caption(1.0)).await;
    let answer = step(&f, "caption.add", caption(0.5)).await;
    let stored: Vec<(i64, i64)> = sequence(&f).caption_tracks[0].captions.iter().map(|c| (c.start.0, c.end().0)).collect();
    assert_eq!(frames(&stored), [(12, 24), (24, 48)], "it ends where the next one starts");
    assert_eq!((answer["start"].as_f64(), answer["duration"].as_f64()), (Some(0.5), Some(0.5)), "{answer}");
    f.shutdown().await;
}

// Gaps.

#[tokio::test(flavor = "multi_thread")]
async fn closing_a_slip_of_a_frame_leaves_every_other_cut_where_it_is() {
    let f = film(24, 1).await;
    let v1 = f.track("V1").await;
    let (bars, card) = (import(&f, "bars.mp4").await, matte(&f).await);
    // Five shots, each a frame or two short of the next one's beat.
    place(&f, &bars, &v1, 0.0, 1.0 - FRAME, 0.0).await;
    for (n, short) in [(1, 2.0), (2, 1.0), (3, 2.0), (4, 1.0)] {
        place(&f, &card, &v1, f64::from(n), 1.0 - short * FRAME, 0.0).await;
    }
    let starts: Vec<i64> = spans(&sequence(&f).video_tracks[0]).iter().map(|span| span.0).collect();
    let person = std::fs::read(f.file()).unwrap();

    for left in (1..=4).rev() {
        let found = gaps(&f).await;
        assert_eq!(found.len(), left, "{found:?}");
        assert!(message(&found[0]).contains("no other cut moves"), "{}", message(&found[0]));
        assert_eq!((&found[0]["fix"]["command"], &found[0]["fix"]["params"]["edge"]), (&json!("timeline.trim"), &json!("out")), "{found:?}");
        fix(&f, &found[0]).await;
        let q = sequence(&f);
        assert_eq!(spans(&q.video_tracks[0]).iter().map(|span| span.0).collect::<Vec<_>>(), starts, "every cut is on its beat");
    }
    assert!(gaps(&f).await.is_empty());
    let q = sequence(&f);
    assert_eq!(frames(&spans(&q.video_tracks[0])), [(0, 24), (24, 48), (48, 72), (72, 96), (96, 119)]);
    assert_eq!(frames(&spans(&q.audio_tracks[0])), [(0, 24)], "the linked sound ends with its picture");

    // A person's own check closes each gap, short or long, with the editor's Close Gap.
    let mut doc = FilmDocument::open(FILE, &person).unwrap();
    while let Some(found) = doc.check().into_iter().find(|found| found.code == "film.gap") {
        let fix = found.fix.unwrap();
        assert_eq!(fix.command, "sequence.closeGap", "{}", found.message);
        assert_eq!(fix.params.as_ref().unwrap()["track"], "V1");
        doc.execute(&fix.command, fix.params.unwrap()).unwrap();
    }
    std::fs::write(f.file(), doc.save(None).unwrap()).unwrap();
    assert_eq!(frames(&spans(&sequence(&f).video_tracks[0])), [(0, 23), (23, 45), (45, 68), (68, 90), (90, 113)]);
    f.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_slip_no_clip_before_it_can_cover_starts_the_next_one_earlier() {
    let f = film(24, 1).await;
    let v1 = f.track("V1").await;
    let bars = import(&f, "bars.mp4").await;
    // All of the file, then a part from its half second on, then all of it twice.
    for (start, duration, source_in) in [(0.0, 2.0, 0.0), (2.0 + FRAME, 1.0, 0.5), (4.0, 2.0, 0.0), (6.0 + FRAME, 2.0, 0.0)] {
        place(&f, &bars, &v1, start, duration, source_in).await;
    }
    let found = gaps(&f).await;
    assert_eq!(found.len(), 3, "{found:?}");
    assert_eq!(found[0]["fix"]["params"]["edge"], "in", "{found:?}");
    assert!(message(&found[0]).contains("cannot end later: no other cut moves"), "{}", message(&found[0]));
    fix(&f, &found[0]).await;
    let q = sequence(&f);
    for track in [&q.video_tracks[0], &q.audio_tracks[0]] {
        assert_eq!(frames(&spans(track)), [(0, 48), (48, 73), (96, 144), (145, 193)], "the picture and its sound, and nothing else");
        assert_eq!(track.items[1].source_in.0, SECOND / 2 - FRAME_TICKS, "it shows what it showed, and a frame before it");
    }

    // A longer gap is closed by moving what is after it, and the finding says so.
    let found = gaps(&f).await;
    assert_eq!(found.len(), 2, "{found:?}");
    assert_eq!(found[0]["fix"]["command"], "timeline.move", "{found:?}");
    assert!(message(&found[0]).contains("every later cut moves"), "{}", message(&found[0]));
    // Two whole files a frame apart: neither has a frame more, so there is no fix.
    assert!(found[1].get("fix").is_none_or(Value::is_null), "{found:?}");
    assert!(message(&found[1]).contains("Neither clip can cover it"), "{}", message(&found[1]));
    f.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_slip_is_not_covered_over_the_sound_beside_it() {
    let f = film(24, 1).await;
    let (v1, a1) = (f.track("V1").await, f.track("A1").await);
    let (bars, card, song) = (import(&f, "bars.mp4").await, matte(&f).await, import(&f, "song.wav").await);
    place(&f, &bars, &v1, 0.0, 1.0, 0.0).await;
    place(&f, &card, &v1, 1.0 + FRAME, 1.0, 1.0).await;
    // The linked sound of the first shot has no room to end later: the song starts there.
    place(&f, &song, &a1, 1.0, 3.0, 0.0).await;
    let found = gaps(&f).await;
    assert_eq!(found[0]["fix"]["params"]["edge"], "in", "{found:?}");
    fix(&f, &found[0]).await;
    let q = sequence(&f);
    assert_eq!(frames(&spans(&q.video_tracks[0])), [(0, 24), (24, 49)]);
    assert_eq!(frames(&spans(&q.audio_tracks[0])), [(0, 24), (24, 96)]);
    f.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn no_fix_of_a_gap_changes_a_locked_track() {
    let f = film(24, 1).await;
    let (v1, a1) = (f.track("V1").await, f.track("A1").await);
    let (bars, card) = (import(&f, "bars.mp4").await, matte(&f).await);
    // A frame of black, which the shot before it can cover and the one after it cannot, and a second.
    place(&f, &bars, &v1, 0.0, 1.0 - FRAME, 0.0).await;
    place(&f, &bars, &v1, 1.0, 1.0, 0.0).await;
    place(&f, &bars, &v1, 3.0, 1.0, 0.0).await;
    for (track, label) in [(&a1, "A1"), (&v1, "V1")] {
        lock(&f, track, true).await;
        let found = gaps(&f).await;
        assert_eq!(found.len(), 2, "{found:?}");
        for found in &found {
            assert!(!has_fix(found), "{label} is locked: {found}");
            assert!(message(found).contains(&format!("{label}, which is locked")), "{}", message(found));
        }
        lock(&f, track, false).await;
    }
    let commands: Vec<Value> = gaps(&f).await.iter().map(|found| found["fix"]["command"].clone()).collect();
    assert_eq!(commands, ["timeline.trim", "timeline.move"], "unlocked, both close");

    // With media before it and nothing linked to it, the shot after covers the frame beside a locked sound.
    place(&f, &card, &v1, 1.0, 1.0, 1.0).await;
    lock(&f, &a1, true).await;
    let sounds = spans(&sequence(&f).audio_tracks[0]);
    let found = gaps(&f).await;
    assert_eq!(found[0]["fix"]["params"]["edge"], "in", "{found:?}");
    fix(&f, &found[0]).await;
    let q = sequence(&f);
    assert_eq!(frames(&spans(&q.video_tracks[0]))[..2], [(0, 23), (23, 48)]);
    assert_eq!(spans(&q.audio_tracks[0]), sounds);
    f.shutdown().await;
}

/// In a J or an L cut the sound ends elsewhere than its picture, and a trim of the two moves that cut as
/// well: a fix that says no other cut moves is not one of these.
#[tokio::test(flavor = "multi_thread")]
async fn a_split_edit_keeps_both_its_cuts() {
    let f = film(24, 1).await;
    let v1 = f.track("V1").await;
    let (bars, card) = (import(&f, "bars.mp4").await, matte(&f).await);
    place(&f, &bars, &v1, 0.0, 1.0 - FRAME, 0.0).await;
    place(&f, &card, &v1, 1.0, 1.0, 0.0).await;
    arrange(&f, |q| q.audio_tracks[0].items[0].duration.0 = SECOND * 3 / 2).await;
    let found = gaps(&f).await;
    assert!(!has_fix(&found[0]), "{found:?}");
    assert!(message(&found[0]).contains("ends at 1.5 s, a cut a trim moves too"), "{}", message(&found[0]));
    // The shot after it starts earlier when it can.
    place(&f, &card, &v1, 1.0, 1.0, 1.0).await;
    let found = gaps(&f).await;
    assert_eq!(found[0]["fix"]["params"]["edge"], "in", "{found:?}");
    fix(&f, &found[0]).await;
    let q = sequence(&f);
    assert_eq!((frames(&spans(&q.video_tracks[0])), frames(&spans(&q.audio_tracks[0]))), (vec![(0, 23), (23, 48)], vec![(0, 36)]));
    f.shutdown().await;
}

// Linked clips and locked tracks.

#[tokio::test(flavor = "multi_thread")]
async fn a_locked_track_keeps_the_title_and_its_clip_properties() {
    let f = film(24, 1).await;
    let (v1, v2) = (f.track("V1").await, f.track("V2").await);
    let add = json!({ "track": v1, "start": 0, "duration": 2, "layers": [{ "kind": "text", "text": "A" }] });
    let title = step(&f, "graphics.add", add).await["id"].clone();
    let other = place(&f, &matte(&f).await, &v2, 0.0, 2.0, 0.0).await;
    let edit = json!({ "id": title, "layers": [{ "kind": "text", "text": "B" }] });
    lock(&f, &v1, true).await;
    let before = std::fs::read(f.file()).unwrap();
    for (command, params) in [
        ("graphics.set", edit.clone()),
        ("clip.set", json!({ "ids": [title], "enabled": false })),
        ("clip.set", json!({ "ids": [title], "label": "rose" })),
        ("clip.set", json!({ "ids": [other, title], "name": "Both" })),
    ] {
        let (_, basis) = f.read().await;
        let result = f.call("run", json!({ "basis": basis, "steps": [{ "command": command, "params": params }] })).await;
        let error = result.expect_err("a locked title accepted an edit");
        let why = error["error"]["message"].as_str().unwrap();
        assert!(why.contains(&title.to_string()) && why.contains(&v1) && why.contains("locked: false"), "{command}: {why}");
        assert_eq!(std::fs::read(f.file()).unwrap(), before, "{command}");
    }

    lock(&f, &v1, false).await;
    step(&f, "graphics.set", edit).await;
    step(&f, "clip.set", json!({ "ids": [title], "name": "Mine", "label": "rose", "enabled": false })).await;
    let (seen, _) = f.read().await;
    let tracks = seen["sequences"][0]["tracks"].as_array().unwrap();
    let saved = &tracks.iter().find(|t| t["id"] == v1).unwrap()["clips"][0];
    assert_eq!(saved["layers"][0]["text"], "B");
    assert_eq!(saved["name"], "Mine");
    assert_eq!(saved["label"], "rose");
    assert_eq!(saved["enabled"], false);

    for locked in [true, false] {
        lock(&f, &v1, locked).await;
        let checks = f.ok("check", json!({})).await;
        let disabled = checks["diagnostics"].as_array().unwrap().iter().find(|d| d["code"] == "film.disabled-clip").unwrap();
        assert_eq!(has_fix(disabled), !locked, "{disabled}");
        if !locked {
            fix(&f, disabled).await;
            assert!(sequence(&f).video_tracks[0].items[0].enabled);
        }
    }
    f.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_change_of_what_is_on_a_locked_track_is_refused() {
    let f = film(24, 1).await;
    let (v1, a1) = (f.track("V1").await, f.track("A1").await);
    let (bars, other, card) = (import(&f, "bars.mp4").await, import(&f, "bars.mp4").await, matte(&f).await);
    place(&f, &card, &v1, 0.0, 1.0, 0.0).await;
    let [shot, sound] = shoot(&f, &bars, &v1, 1.0, 1.0).await;
    place(&f, &card, &v1, 2.0, 1.0, 1.0).await;
    for (track, clip, on) in [(&a1, &sound, true), (&a1, &sound, false), (&v1, &shot, true), (&v1, &shot, false)] {
        as_person(&f, "sequence.linkedSelection", json!({ "on": on })).await;
        lock(&f, track, true).await;
        for (command, params) in [
            ("timeline.trim", json!({ "id": shot, "edge": "out", "delta": -FRAME })),
            ("timeline.trim", json!({ "id": shot, "mode": "ripple", "edge": "out", "delta": -FRAME })),
            ("timeline.trim", json!({ "id": shot, "mode": "rate", "edge": "out", "delta": -FRAME })),
            ("timeline.trim", json!({ "id": shot, "mode": "slip", "delta": FRAME })),
            ("timeline.trim", json!({ "id": shot, "mode": "slide", "delta": FRAME })),
            ("clip.set", json!({ "ids": [shot], "speed": 2 })),
            ("clip.set", json!({ "ids": [shot], "reverse": true })),
            ("clip.set", json!({ "ids": [shot], "item": other })),
        ] {
            let said = refused(&f, command, params.clone()).await;
            let unlock = format!("timeline.setTrack {{ids: [\"{track}\"], locked: false}}");
            assert!(said.contains(&clip.to_string()) && said.contains(&unlock), "{command} {params}: {said}");
        }
        lock(&f, track, false).await;
    }
    // A roll moves the cut of the pictures alone, so a locked sound is not in its way.
    lock(&f, &a1, true).await;
    step(&f, "timeline.trim", json!({ "id": shot, "mode": "roll", "edge": "in", "delta": FRAME })).await;
    let q = sequence(&f);
    assert_eq!(frames(&spans(&q.video_tracks[0])), [(0, 25), (25, 48), (48, 72)]);
    assert_eq!(frames(&spans(&q.audio_tracks[0])), [(24, 48)]);
    f.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn linked_clips_follow_an_agent_whatever_a_person_has_set() {
    for on in [true, false] {
        let f = film(24, 1).await;
        let v1 = f.track("V1").await;
        let (bars, other) = (import(&f, "bars.mp4").await, import(&f, "bars.mp4").await);
        let [shot, _] = shoot(&f, &bars, &v1, 0.0, 1.0).await;
        let [next, _] = shoot(&f, &bars, &v1, 1.0, 1.0).await;
        as_person(&f, "sequence.linkedSelection", json!({ "on": on })).await;
        let both = |expected: &[(i64, i64)], done: &str| {
            let q = sequence(&f);
            for track in [&q.video_tracks[0], &q.audio_tracks[0]] {
                assert_eq!(frames(&spans(track)), expected, "Linked Selection {on}, {done}");
            }
        };
        // The way timeline.trim gives to move a cut and its sound's: two regular trims.
        step(&f, "timeline.trim", json!({ "id": next, "edge": "in", "delta": FRAME })).await;
        step(&f, "timeline.trim", json!({ "id": shot, "edge": "out", "delta": FRAME })).await;
        both(&[(0, 25), (25, 48)], "trimmed");
        step(&f, "clip.set", json!({ "ids": [next], "speed": 0.5, "item": other })).await;
        both(&[(0, 25), (25, 71)], "slowed down");
        let q = sequence(&f);
        let items = [&q.video_tracks[0], &q.audio_tracks[0]].map(|track| item_id(track.items[1].item.0));
        assert_eq!(items, [other.as_str().unwrap(), other.as_str().unwrap()], "Linked Selection {on}");
        step(&f, "edit.delete", json!({ "ids": [shot], "ripple": true })).await;
        both(&[(0, 46)], "deleted");
        let now = as_person(&f, "sequence.linkedSelection", json!({})).await;
        assert_eq!(now["linkedSelection"], !on, "what the person has set stays, and this turns it over: {now}");
        f.shutdown().await;
    }
}

/// What changes the named clip alone, its name, its label and whether it is shown, does not wait for what
/// another did to the clip linked to it, whatever Linked Selection is.
#[tokio::test(flavor = "multi_thread")]
async fn a_clip_changed_alone_does_not_rest_on_the_one_linked_to_it() {
    for on in [true, false] {
        let f = film(24, 1).await;
        let v1 = f.track("V1").await;
        let bars = import(&f, "bars.mp4").await;
        let [shot, _] = shoot(&f, &bars, &v1, 0.0, 1.0).await;
        as_person(&f, "sequence.linkedSelection", json!({ "on": on })).await;
        let (_, basis) = f.read().await;
        rewrite(&f.file(), |project| {
            let id = project.sequences().next().unwrap().id;
            project.sequence_mut(id).unwrap().audio_tracks[0].items[0].enabled = false;
        });
        let set = json!({ "ids": [shot], "name": "Opening", "label": "mango", "enabled": false });
        f.ok("run", json!({ "basis": basis, "steps": [{ "command": "clip.set", "params": set }] })).await;
        let q = sequence(&f);
        let [picture, sound] = [&q.video_tracks[0].items[0], &q.audio_tracks[0].items[0]];
        assert_eq!((picture.name.as_str(), picture.enabled, sound.enabled), ("Opening", false, false), "Linked Selection {on}");
        assert_ne!((&picture.name, picture.label), (&sound.name, sound.label), "the picture alone");
        f.shutdown().await;
    }
}

// Inserts.

#[tokio::test(flavor = "multi_thread")]
async fn an_insert_on_another_track_keeps_the_sound_of_what_it_moves() {
    for together in [false, true] {
        let f = film(24, 1).await;
        let (v1, v2, a2) = (f.track("V1").await, f.track("V2").await, f.track("A2").await);
        let (bars, song) = (import(&f, "bars.mp4").await, import(&f, "song.wav").await);
        let [first, _] = shoot(&f, &bars, &v1, 1.0, 1.0).await;
        let [second, _] = shoot(&f, &bars, &v1, 3.0, 1.0).await;
        let music = place(&f, &song, &a2, 0.0, 8.0, 0.0).await;
        let sequence_id = f.read().await.0["sequences"][0]["id"].clone();
        let captions = step(&f, "caption.newTrack", json!({ "sequence": sequence_id })).await["id"].clone();
        let words = step(&f, "caption.add", json!({ "track": captions, "text": "la", "start": 0, "duration": 8 })).await["id"].clone();
        let mut moves = vec![json!({ "id": first, "track": v2, "start": 1 })];
        if together {
            moves.push(json!({ "id": second, "track": v2, "start": 3 }));
        }
        let answer = step(&f, "timeline.move", json!({ "moves": moves, "insert": true })).await;
        let q = sequence(&f);
        let [below, above, sounds] = [&q.video_tracks[0], &q.video_tracks[1], &q.audio_tracks[0]].map(|track| frames(&spans(track)));
        // The room it opened moved the second shot and its sound along, unless they were moved there too.
        let (left, moved, kept): (&[_], &[_], &[_]) =
            if together { (&[], &[(24, 48), (72, 96)], &[(24, 48), (72, 96)]) } else { (&[(96, 120)], &[(24, 48)], &[(24, 48), (96, 120)]) };
        assert_eq!((&below[..], &above[..], &sounds[..]), (left, moved, kept), "each sound is under its picture");
        assert!(answer.get("unsynced").is_none(), "{answer}");
        let cut = answer["cut"].as_array().unwrap();
        let named: Vec<_> = cut.iter().map(|cut| (&cut["id"], cut["start"].as_f64(), cut["duration"].as_f64())).collect();
        let room = if together { 3.0 } else { 1.0 };
        assert_eq!(named, [&music, &words].map(|id| (id, Some(1.0), Some(room))), "{answer}");
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_insert_says_what_it_moved_away_from_its_sound() {
    let f = film(24, 1).await;
    let (v1, a1, a2) = (f.track("V1").await, f.track("A1").await, f.track("A2").await);
    let (bars, card, song) = (import(&f, "bars.mp4").await, matte(&f).await, import(&f, "song.wav").await);
    let [shot, sound] = shoot(&f, &bars, &v1, 2.0, 1.0).await;
    place(&f, &song, &a2, 0.0, 8.0, 0.0).await;
    // The person took the sync lock off the song's track: an insert leaves it as it is.
    arrange(&f, |q| q.audio_tracks[1].sync_lock = false).await;
    let insert = |start: f64| json!({ "item": card, "track": v1, "start": start, "duration": 1, "insert": true });
    let answer = step(&f, "timeline.place", insert(1.0)).await;
    assert_eq!((&answer["cut"], answer.get("unsynced")), (&json!([]), None), "{answer}");
    let q = sequence(&f);
    assert_eq!((frames(&spans(&q.audio_tracks[0])), frames(&spans(&q.audio_tracks[1]))), (vec![(72, 96)], vec![(0, 192)]));

    // The sound's own track locked, it stays while its picture moves along.
    lock(&f, &a1, true).await;
    let answer = step(&f, "timeline.place", insert(1.0)).await;
    assert_eq!(answer["unsynced"], json!([shot, sound]), "{answer}");
    // Moved back over it, at last to where they play together, and away from it once more.
    for (start, apart) in [(3.5, None), (3.0, None), (3.25, Some(json!([shot, sound]))), (3.0, None)] {
        let answer = step(&f, "timeline.move", json!({ "moves": [{ "id": shot, "start": start }] })).await;
        assert_eq!(answer.get("unsynced"), apart.as_ref(), "moved to {start}: {answer}");
    }
    // In the middle of the picture: the rest of it goes on without its sound.
    let answer = step(&f, "timeline.place", insert(3.5)).await;
    let rest = sequence(&f).video_tracks[0].items.iter().find(|clip| clip.start.0 == SECOND * 9 / 2).map(|clip| clip_id(clip.id.0)).unwrap();
    assert_eq!(answer["unsynced"], json!([sound, rest]), "{answer}");
    let described = f.ok("commands", json!({ "query": "timeline.place", "limit": 500 })).await.to_string();
    assert!(described.contains("on every other one that is not locked and has its sync lock on"), "{described}");
    f.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_insert_names_what_it_cut_on_the_other_tracks() {
    let f = film(24, 1).await;
    let (v1, v2, a1) = (f.track("V1").await, f.track("V2").await, f.track("A1").await);
    let (card, song) = (matte(&f).await, import(&f, "song.wav").await);
    let music = place(&f, &song, &a1, 0.0, 8.0, 0.0).await;
    let shot = place(&f, &card, &v1, 0.0, 4.0, 0.0).await;
    let title = json!({ "track": v2, "start": 1, "duration": 2, "layers": [{ "kind": "text", "text": "Title" }] });
    let title = step(&f, "graphics.add", title).await["id"].clone();
    let last = place(&f, &card, &v1, 4.0, 2.0, 0.0).await;

    // Over what is there, nothing else is cut, and the answer has nothing to name.
    let answer = step(&f, "timeline.place", json!({ "item": card, "track": v1, "start": 6, "duration": 1 })).await;
    assert!(answer.get("cut").is_none(), "{answer}");
    let answer = step(&f, "timeline.place", json!({ "item": card, "track": v1, "start": 2, "duration": 1, "insert": true })).await;
    let cut = answer["cut"].as_array().unwrap();
    let named: Vec<&Value> = cut.iter().map(|cut| &cut["id"]).collect();
    assert_eq!(named.len(), 2, "the song and the title, not the shot it was put into: {answer}");
    assert!(named.contains(&&music) && named.contains(&&title) && !named.contains(&&shot), "{answer}");
    let song_cut = cut.iter().find(|cut| cut["id"] == music).unwrap();
    assert_eq!((song_cut["start"].as_f64(), song_cut["duration"].as_f64()), (Some(2.0), Some(1.0)), "the silence it left: {answer}");
    let q = sequence(&f);
    assert_eq!(frames(&spans(&q.audio_tracks[0])), [(0, 48), (72, 216)]);
    assert_eq!(song_cut["rest"], clip_id(q.audio_tracks[0].items[1].id.0), "the rest of the song");

    // A move that inserts says the same: the last shot, a second into the film.
    let answer = step(&f, "timeline.move", json!({ "moves": [{ "id": last, "start": 1 }], "insert": true })).await;
    let song_cut = answer["cut"].as_array().unwrap().iter().find(|cut| cut["id"] == music).unwrap_or_else(|| panic!("the song: {answer}"));
    assert_eq!((song_cut["start"].as_f64(), song_cut["duration"].as_f64()), (Some(1.0), Some(2.0)), "{answer}");
    f.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_locked_track_keeps_its_music_whole_under_an_insert() {
    let f = film(24, 1).await;
    let (v1, a1) = (f.track("V1").await, f.track("A1").await);
    let (card, song) = (matte(&f).await, import(&f, "song.wav").await);
    place(&f, &song, &a1, 0.0, 8.0, 0.0).await;
    place(&f, &card, &v1, 0.0, 4.0, 0.0).await;
    let last = place(&f, &card, &v1, 4.0, 1.0, 0.0).await;
    step(&f, "timeline.setTrack", json!({ "ids": [a1], "locked": true })).await;
    let placed = step(&f, "timeline.place", json!({ "item": card, "track": v1, "start": 2, "duration": 1, "insert": true })).await;
    let moved = step(&f, "timeline.move", json!({ "moves": [{ "id": last, "start": 1 }], "insert": true })).await;
    assert_eq!((&placed["cut"], &moved["cut"]), (&json!([]), &json!([])));
    assert_eq!(frames(&spans(&sequence(&f).audio_tracks[0])), [(0, 192)], "the song is as it was");
    f.shutdown().await;
}

// Rolls.

/// The description's words on a roll: it moves the cut on its own track alone, and the same roll
/// between the linked clips, or two regular trims, moves both.
#[tokio::test(flavor = "multi_thread")]
async fn a_roll_leaves_the_linked_sound_and_the_ways_to_move_both_do() {
    let f = film(24, 1).await;
    let v1 = f.track("V1").await;
    let bars = import(&f, "bars.mp4").await;
    let mut shots = Vec::new();
    for start in [0.0, 1.0] {
        shots.push(
            step(&f, "timeline.place", json!({ "item": bars, "track": v1, "start": start, "duration": 1, "sourceIn": 0.5 })).await["ids"].clone(),
        );
    }
    let cuts = || {
        let q = sequence(&f);
        [&q.video_tracks[0], &q.audio_tracks[0]].map(|track| {
            let spans = frames(&spans(track));
            assert_eq!((spans.len(), spans[0].1), (2, spans[1].0), "the cut is closed: {spans:?}");
            spans[0].1
        })
    };
    let roll = |id: Value| json!({ "id": id, "mode": "roll", "edge": "out", "delta": 2.0 * FRAME });
    step(&f, "timeline.trim", roll(shots[0][0].clone())).await;
    assert_eq!(cuts(), [26, 24], "the picture's cut alone");
    step(&f, "timeline.trim", roll(shots[0][1].clone())).await;
    assert_eq!(cuts(), [26, 26], "the sound's by the same delta");
    // Two regular trims, first of the clip that gives way.
    for (id, edge) in [(&shots[1][0], "in"), (&shots[0][0], "out")] {
        step(&f, "timeline.trim", json!({ "id": id, "edge": edge, "delta": 2.0 * FRAME })).await;
    }
    assert_eq!(cuts(), [28, 28]);
    let described = f.ok("commands", json!({ "query": "timeline.trim", "limit": 500 })).await.to_string();
    assert!(described.contains("in every mode but roll"), "{described}");
    f.shutdown().await;
}

// Ripples.

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_ripple_says_what_an_agent_can_do() {
    let f = film(24, 1).await;
    let (v1, a1) = (f.track("V1").await, f.track("A1").await);
    let (card, song) = (matte(&f).await, import(&f, "song.wav").await);
    place(&f, &song, &a1, 0.0, 8.0, 0.0).await;
    let first = place(&f, &card, &v1, 0.0, 2.0, 0.0).await;
    let second = place(&f, &card, &v1, 2.0, 2.0, 0.0).await;
    place(&f, &card, &v1, 4.0, 2.0, 0.0).await;
    let lock = |locked: bool| json!({ "ids": [a1], "locked": locked });
    for (command, params) in [
        ("edit.delete", json!({ "ids": [first], "ripple": true })),
        ("timeline.trim", json!({ "id": second, "mode": "ripple", "edge": "out", "delta": -1 })),
    ] {
        let said = refused(&f, command, params.clone()).await;
        assert!(said.contains(&format!("timeline.setTrack {{ids: [\"{a1}\"], locked: true}}")), "{command}: {said}");
        assert!(said.contains("A1") && !said.contains("sync"), "{command}: it names the track, and no lock an agent has not: {said}");
        // What it says, done: the film closes up and the song is as it was.
        step(&f, "timeline.setTrack", lock(true)).await;
        step(&f, command, params).await;
        step(&f, "timeline.setTrack", lock(false)).await;
        assert_eq!(frames(&spans(&sequence(&f).audio_tracks[0])), [(0, 192)], "{command}");
    }
    assert_eq!(frames(&spans(&sequence(&f).video_tracks[0])), [(0, 24), (24, 72)]);
    f.shutdown().await;
}

/// A picture and a sound that are not linked, named together, are in the way of nothing they leave.
#[tokio::test(flavor = "multi_thread")]
async fn clips_deleted_together_close_up_as_one() {
    let f = film(24, 1).await;
    let (v1, a1, a2) = (f.track("V1").await, f.track("A1").await, f.track("A2").await);
    let (card, song) = (matte(&f).await, import(&f, "song.wav").await);
    let (mut shots, mut sounds) = (Vec::new(), Vec::new());
    for start in 0..4 {
        shots.push(place(&f, &card, &v1, f64::from(start), 1.0, 0.0).await);
        sounds.push(place(&f, &song, &a1, f64::from(start), 1.0, 0.0).await);
    }
    for (n, ids) in [[&shots[0], &sounds[0]], [&sounds[1], &shots[1]]].into_iter().enumerate() {
        step(&f, "edit.delete", json!({ "ids": ids, "ripple": true })).await;
        let q = sequence(&f);
        for track in [&q.video_tracks[0], &q.audio_tracks[0]] {
            assert_eq!(frames(&spans(track)), [(0, 24), (24, 48), (48, 72)][..3 - n]);
        }
    }
    // Another track in the way is the one named, not the ones they are deleted from.
    place(&f, &song, &a2, 0.0, 2.0, 0.0).await;
    let said = refused(&f, "edit.delete", json!({ "ids": [shots[2], sounds[2]], "ripple": true })).await;
    assert!(said.contains(&a2) && !said.contains(&a1) && !said.contains(&v1), "{said}");
    f.shutdown().await;
}

// What a delete or a cut left as it was.

#[tokio::test(flavor = "multi_thread")]
async fn a_clip_on_a_locked_track_is_not_deleted_and_the_refusal_names_it() {
    let f = film(24, 1).await;
    let (v1, a1) = (f.track("V1").await, f.track("A1").await);
    let (bars, card) = (import(&f, "bars.mp4").await, matte(&f).await);
    let [shot, sound] = shoot(&f, &bars, &v1, 0.0, 1.0).await;
    let next = place(&f, &card, &v1, 1.0, 1.0, 0.0).await;
    let whole = sequence(&f);
    for ripple in [false, true] {
        // The clip named, alone or after one that may go; then the one linked to it.
        for (locked, label, ids, at) in
            [(&v1, "V1", json!([shot]), &shot), (&v1, "V1", json!([next, shot]), &next), (&a1, "A1", json!([shot]), &sound)]
        {
            lock(&f, locked, true).await;
            let said = refused(&f, "edit.delete", json!({ "ids": ids, "ripple": ripple })).await;
            assert!(said.contains("nothing was changed") && said.contains(&at.to_string()), "{said}");
            assert!(said.contains(&format!("is on {label} (\"{}\"), which is locked", locked.as_str())), "{said}");
            assert_eq!(said.contains("which is linked to what this changes"), at == &sound, "{said}");
            lock(&f, locked, false).await;
        }
        let q = sequence(&f);
        assert_eq!((&q.video_tracks[0].items, &q.audio_tracks[0].items), (&whole.video_tracks[0].items, &whole.audio_tracks[0].items));
    }
    // A clip elsewhere goes whatever is locked, and one goes with its locked track.
    lock(&f, &a1, true).await;
    step(&f, "edit.delete", json!({ "ids": [next] })).await;
    step(&f, "edit.delete", json!({ "ids": [a1, sound, shot] })).await;
    let q = sequence(&f);
    assert!(q.video_tracks[0].items.is_empty() && q.audio_tracks.iter().all(|t| format!("track:{}", t.id.0) != a1), "{q:?}");
    f.shutdown().await;
}

/// The clip of a locked track was refused, and the track named instead took it along.
#[tokio::test(flavor = "multi_thread")]
async fn a_locked_track_is_not_deleted_with_what_is_on_it() {
    let f = film(24, 1).await;
    let (v1, v2, a1) = (f.track("V1").await, f.track("V2").await, f.track("A1").await);
    let (bars, card) = (import(&f, "bars.mp4").await, matte(&f).await);
    let [shot, sound] = shoot(&f, &bars, &v1, 0.0, 1.0).await;
    let next = place(&f, &card, &v1, 1.0, 1.0, 0.0).await;
    let sequence_id = f.read().await.0["sequences"][0]["id"].clone();
    let c1 = step(&f, "caption.newTrack", json!({ "sequence": sequence_id })).await["id"].as_str().unwrap().to_owned();
    let line = step(&f, "caption.add", json!({ "track": c1, "text": "la", "start": 0, "duration": 1 })).await["id"].clone();
    let whole = sequence(&f);
    for ripple in [false, true] {
        // The track alone, with a part of its clips, and with clips of other tracks.
        for (locked, label, ids, kept) in [
            (&v1, "V1", json!([v1]), &shot),
            (&v1, "V1", json!([v1, shot]), &next),
            (&v1, "V1", json!([next, v1]), &shot),
            (&a1, "A1", json!([a1]), &sound),
            (&a1, "A1", json!([next, a1]), &sound),
            (&c1, "C1", json!([c1]), &line),
            (&c1, "C1", json!([v2, c1]), &line),
        ] {
            lock(&f, locked, true).await;
            let said = refused(&f, "edit.delete", json!({ "ids": ids, "ripple": ripple })).await;
            assert!(said.contains(&format!("nothing was changed: this also deletes {kept} on {label} (\"{locked}\"), which is locked")), "{said}");
            assert!(said.contains(&format!("timeline.setTrack {{ids: [\"{locked}\"], locked: false}}")), "{said}");
            lock(&f, locked, false).await;
        }
        let q = sequence(&f);
        assert_eq!((&q.video_tracks, &q.audio_tracks, &q.caption_tracks), (&whole.video_tracks, &whole.audio_tracks, &whole.caption_tracks));
    }
    // One with nothing on it goes locked or not, and unlocked, the others go with what is on them.
    lock(&f, &v2, true).await;
    step(&f, "edit.delete", json!({ "ids": [v2] })).await;
    step(&f, "edit.delete", json!({ "ids": [v1, a1, c1] })).await;
    let q = sequence(&f);
    let left = [q.video_tracks.len(), q.audio_tracks.len(), q.caption_tracks.len()];
    assert_eq!(left, [whole.video_tracks.len() - 2, whole.audio_tracks.len() - 1, 0]);
    assert!(q.all_tracks().all(|track| track.items.is_empty()), "{q:?}");
    f.shutdown().await;
}

/// A locked track named with its clips took them along and left the picture linked to its sound.
#[tokio::test(flavor = "multi_thread")]
async fn a_locked_track_named_with_its_clips_takes_what_is_linked_to_them() {
    let f = film(24, 1).await;
    let (v1, a1) = (f.track("V1").await, f.track("A1").await);
    let (bars, card) = (import(&f, "bars.mp4").await, matte(&f).await);
    let [shot, sound] = shoot(&f, &bars, &v1, 0.0, 1.0).await;
    let next = place(&f, &card, &v1, 1.0, 1.0, 0.0).await;
    lock(&f, &a1, true).await;
    lock(&f, &v1, true).await;
    let said = refused(&f, "edit.delete", json!({ "ids": [a1, sound] })).await;
    assert!(said.contains(&shot.to_string()), "{said}");
    lock(&f, &v1, false).await;
    step(&f, "edit.delete", json!({ "ids": [a1, sound] })).await;
    let q = sequence(&f);
    let left: Vec<String> = q.video_tracks[0].items.iter().map(|clip| format!("clip:{}", clip.id.0)).collect();
    assert_eq!(json!(left), json!([next]));
    assert!(q.audio_tracks.iter().all(|t| format!("track:{}", t.id.0) != a1), "{q:?}");
    f.shutdown().await;
}

/// A clip that goes because it is linked to a named one is not named: its own locked track stays, in
/// whatever order the tracks are given.
#[tokio::test(flavor = "multi_thread")]
async fn a_locked_track_named_with_its_clips_does_not_open_the_lock_of_another() {
    let f = film(24, 1).await;
    let (v1, a1) = (f.track("V1").await, f.track("A1").await);
    let bars = import(&f, "bars.mp4").await;
    let [_, sound] = shoot(&f, &bars, &v1, 0.0, 1.0).await;
    lock(&f, &a1, true).await;
    lock(&f, &v1, true).await;
    let before = sequence(&f);
    for ids in [json!([a1, v1, sound]), json!([v1, a1, sound])] {
        refused(&f, "edit.delete", json!({ "ids": ids })).await;
        assert_eq!(sequence(&f), before);
    }
    f.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_delete_of_a_clip_there_is_none_of_is_refused_and_deletes_nothing() {
    let f = film(24, 1).await;
    let v1 = f.track("V1").await;
    let card = matte(&f).await;
    let first = place(&f, &card, &v1, 0.0, 1.0, 0.0).await;
    place(&f, &card, &v1, 1.0, 1.0, 0.0).await;
    for ripple in [false, true] {
        for ids in [json!(["clip:99999"]), json!([first, "clip:99999"])] {
            let said = refused(&f, "edit.delete", json!({ "ids": ids, "ripple": ripple })).await;
            assert!(said.contains("\"clip:99999\"") && said.contains("no sequence has such a clip"), "{said}");
        }
    }
    // The same clip named twice is one clip.
    step(&f, "edit.delete", json!({ "ids": [first, first], "ripple": true })).await;
    assert_eq!(frames(&spans(&sequence(&f).video_tracks[0])), [(0, 24)]);
    f.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_ripple_delete_names_the_gaps_that_stay() {
    let f = film(24, 1).await;
    let (v1, a1) = (f.track("V1").await, f.track("A1").await);
    let (card, song) = (matte(&f).await, import(&f, "song.wav").await);
    let mut shots = Vec::new();
    for start in 0..6 {
        shots.push(place(&f, &card, &v1, f64::from(start), 1.0, 0.0).await);
    }
    // A sound that goes, 0 to 1 s; one that stays, 2 to 3.5 s; one that goes, 5 to 5.5 s.
    let gone = place(&f, &song, &a1, 0.0, 1.0, 0.0).await;
    place(&f, &song, &a1, 2.0, 1.5, 0.0).await;
    let last = place(&f, &song, &a1, 5.0, 0.5, 0.0).await;
    // The first second closes. The third shot's is under the sound that stays, and so is the first half of the fourth's.
    let answer = step(&f, "edit.delete", json!({ "ids": [shots[0], gone, shots[2], shots[3], last], "ripple": true })).await;
    let open = answer["open"].as_array().unwrap_or_else(|| panic!("the gap: {answer}"));
    assert_eq!((open.len(), &open[0]["track"]), (1, &json!(v1)), "{answer}");
    assert_eq!((open[0]["start"].as_f64(), open[0]["duration"].as_f64()), (Some(1.0), Some(1.5)), "{answer}");
    let q = sequence(&f);
    // 1 to 2 s, then the gap, then 4 to 6 s, up by the first second and the half that closed.
    assert_eq!(frames(&spans(&q.video_tracks[0])), [(0, 24), (60, 84), (84, 108)]);
    assert_eq!(frames(&spans(&q.audio_tracks[0])), [(24, 60)]);
    // Where every gap closes, and where none was to, the answer has nothing to say.
    for (id, ripple) in [(&shots[1], true), (&shots[4], false)] {
        let answer = step(&f, "edit.delete", json!({ "ids": [id], "ripple": ripple })).await;
        assert!(answer.get("open").is_none(), "{answer}");
    }
    f.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cut_says_which_linked_clip_it_left_whole_and_cuts_no_locked_one() {
    let f = film(24, 1).await;
    let (v1, a1) = (f.track("V1").await, f.track("A1").await);
    let bars = import(&f, "bars.mp4").await;
    let [shot, sound] = shoot(&f, &bars, &v1, 0.0, 1.0).await;
    lock(&f, &a1, true).await;
    let answer = step(&f, "timeline.razor", json!({ "id": shot, "time": 0.5 })).await;
    assert_eq!((answer["ids"].as_array().unwrap().len(), &answer["uncut"]), (1, &json!([sound])), "{answer}");
    let q = sequence(&f);
    assert_eq!(frames(&spans(&q.video_tracks[0])), [(0, 12), (12, 24)]);
    assert_eq!(frames(&spans(&q.audio_tracks[0])), [(0, 24)]);
    // What is named is cut or the cut is refused.
    for id in [&json!(a1), &sound] {
        let said = refused(&f, "timeline.razor", json!({ "id": id, "time": 0.5 })).await;
        assert!(said.contains("nothing was changed") && said.contains(&format!("A1 (\"{a1}\"), which is locked")), "{said}");
    }
    lock(&f, &a1, false).await;
    let answer = step(&f, "timeline.razor", json!({ "id": sound, "time": 0.25 })).await;
    assert!(answer.get("uncut").is_none(), "{answer}");
    f.shutdown().await;
}

// The music under the voice.

/// A stereo sound of `seconds` at 48 kHz: a tone of `hertz` at `level`.
fn tone(seconds: usize, hertz: f64, level: f64) -> Vec<u8> {
    let wave = |n: usize| ((n / 2) as f64 / 48_000.0 * hertz * std::f64::consts::TAU).sin() * level;
    kition_media_source::pcm::write_wav_f32(&(0..seconds * 48_000 * 2).map(|n| wave(n) as f32).collect::<Vec<_>>(), 2, 48_000)
}

/// How loud the tone of `hertz` is in the exported film from `start` to `end` seconds, in dB.
fn loudness(mix: &kition_media_source::SharedSource, hertz: f64, start: f64, end: f64) -> f64 {
    let (from, frames) = ((start * 48_000.0) as i64, ((end - start) * 48_000.0) as usize);
    let left = mix.audio(from, frames, 48_000).unwrap().channels[0].clone();
    let (mut re, mut im) = (0.0, 0.0);
    for (n, x) in left.iter().enumerate() {
        let angle = n as f64 / 48_000.0 * hertz * std::f64::consts::TAU;
        (re, im) = (re + f64::from(*x) * angle.cos(), im + f64::from(*x) * angle.sin());
    }
    20.0 * (re.hypot(im) * 2.0 / frames as f64).max(1e-9).log10()
}

/// A film of twelve seconds with a voice from 4 to 6 s and another sound from 8 to 9 s, and the song.
async fn spoken_film(voice: f64) -> (Fixture, [Value; 3]) {
    let f = film(24, 1).await;
    for (name, sound) in [("song.wav", tone(12, 220.0, 0.25)), ("voice.wav", tone(2, 1000.0, voice)), ("hit.wav", tone(1, 3000.0, 0.3))] {
        std::fs::write(f.workspace.path().join(name), sound).unwrap();
    }
    let (v1, a1) = (f.track("V1").await, f.track("A1").await);
    let (card, song) = (matte(&f).await, import(&f, "song.wav").await);
    for start in [0.0, 4.0, 8.0] {
        place(&f, &card, &v1, start, 4.0, 0.0).await;
    }
    let (voice, hit) = (import(&f, "voice.wav").await, import(&f, "hit.wav").await);
    let voice = place(&f, &voice, &a1, 4.0, 2.0, 0.0).await;
    let hit = place(&f, &hit, &a1, 8.0, 1.0, 0.0).await;
    (f, [song, voice, hit])
}

async fn exported(f: &Fixture) -> kition_media_source::SharedSource {
    f.ok("export", json!({ "to": "mix.wav" })).await;
    let mix = f.workspace.path().join("mix.wav");
    let bytes = std::fs::read(&mix).unwrap();
    std::fs::remove_file(mix).unwrap();
    kition_media_source::open_bytes("mix.wav", bytes.into(), &[]).unwrap()
}

/// The exported sound itself: 15 dB less music while someone speaks, and as much as before elsewhere.
#[tokio::test(flavor = "multi_thread")]
async fn the_music_is_quieter_under_the_voice_in_the_exported_sound() {
    for marked in [false, true] {
        let (f, [song, voice, hit]) = spoken_film(0.3).await;
        let sequence = f.read().await.0["sequences"][0]["id"].clone();
        if marked {
            // A person marked the voice in the editor: what is not marked is not a voice.
            let id: u64 = voice.as_str().unwrap().strip_prefix("clip:").unwrap().parse().unwrap();
            as_person(&f, "audioMixing.setType", json!({ "clips": [id], "kind": "dialogue" })).await;
        }
        let bed = step(&f, "audio.bed", json!({ "sequence": sequence, "item": song, "level": -6, "duck": { "against": "dialogue" } })).await;
        let mix = exported(&f).await;
        let open = loudness(&mix, 220.0, 1.5, 2.5);
        assert!((open - 20.0 * 0.25_f64.log10() + 6.0).abs() < 0.3, "the level asked for: {open} dB");
        let under = |from: f64, to: f64| loudness(&mix, 220.0, from, to) - open;
        assert!((under(4.5, 5.5) + 15.0).abs() < 0.3, "under the voice: {} dB, {bed}", under(4.5, 5.5));
        assert!((under(8.3, 8.7) - if marked { 0.0 } else { -15.0 }).abs() < 0.3, "under the other sound: {} dB, {bed}", under(8.3, 8.7));
        assert!(loudness(&mix, 1000.0, 4.5, 5.5) > -12.0, "the voice is as it was");
        // The answer says so.
        let ducking = &bed["ducking"];
        assert_eq!(ducking["under"], if marked { json!([voice]) } else { json!([voice, hit]) }, "{bed}");
        let times: Vec<(f64, f64)> =
            ducking["times"].as_array().unwrap().iter().map(|t| (t["start"].as_f64().unwrap(), t["duration"].as_f64().unwrap())).collect();
        let expected = &[(4.0, 2.0), (8.0, 1.0)][..if marked { 1 } else { 2 }];
        assert_eq!(times.len(), expected.len(), "{bed}");
        for ((start, duration), (from, length)) in times.iter().zip(expected) {
            assert!((start - from).abs() < 0.1 && (duration - length).abs() < 0.1, "{bed}");
        }
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn music_with_nothing_to_duck_under_is_refused_with_the_reason() {
    let (f, [song, voice, hit]) = spoken_film(0.0005).await;
    let sequence = f.read().await.0["sequences"][0]["id"].clone();
    let bed = |duck: Value| json!({ "sequence": sequence, "item": song, "duck": duck });
    step(&f, "edit.delete", json!({ "ids": [hit] })).await;
    let said = refused(&f, "audio.bed", bed(json!({ "against": "dialogue" }))).await;
    assert!(said.contains("nothing to duck under") && said.contains("sensitivity"), "a voice nobody hears: {said}");
    for against in ["sfx", "dialogue"] {
        let said = refused(&f, "audio.bed", bed(json!({ "against": against }))).await;
        assert!(said.contains("nothing to duck under") && said.contains("Place the voice first") == (against == "sfx"), "{against}: {said}");
    }
    step(&f, "edit.delete", json!({ "ids": [voice] })).await;
    let said = refused(&f, "audio.bed", bed(json!({}))).await;
    assert!(said.contains("Place the voice first"), "no voice: {said}");
    // Without `duck` the music is laid all the same, and nothing is said of a dip.
    let laid = step(&f, "audio.bed", json!({ "sequence": sequence, "item": song })).await;
    assert!(laid["ids"].as_array().is_some_and(|ids| ids.len() == 1) && laid.get("ducking").is_none(), "{laid}");
    f.shutdown().await;
}

// What nothing here can decode.

/// A WebM of ten pictures, 64 x 36 at 25 fps, whose track says it is `codec`; the pictures are no
/// pictures.
fn webm(codec: &str) -> Vec<u8> {
    fn element(id: &[u8], content: &[u8]) -> Vec<u8> {
        let mut size = (content.len() as u64).to_be_bytes();
        size[0] = 1;
        [id, &size, content].concat()
    }
    let head = element(&[0x1a, 0x45, 0xdf, 0xa3], &element(&[0x42, 0x82], b"webm"));
    let info = element(
        &[0x15, 0x49, 0xa9, 0x66],
        &[element(&[0x2a, 0xd7, 0xb1], &1_000_000u32.to_be_bytes()), element(&[0x44, 0x89], &400.0f64.to_be_bytes())].concat(),
    );
    let picture = element(&[0xe0], &[element(&[0xb0], &[64]), element(&[0xba], &[36])].concat());
    let track = [
        element(&[0xd7], &[1]),
        element(&[0x73, 0xc5], &[1]),
        element(&[0x83], &[1]),
        element(&[0x86], codec.as_bytes()),
        element(&[0x23, 0xe3, 0x83], &40_000_000u32.to_be_bytes()),
        picture,
    ];
    let tracks = element(&[0x16, 0x54, 0xae, 0x6b], &element(&[0xae], &track.concat()));
    let blocks = (0u16..10).flat_map(|n| element(&[0xa3], &[&[0x81][..], &(n * 40).to_be_bytes(), &[0x80, 1, 2, 3]].concat()));
    let cluster = element(&[0x1f, 0x43, 0xb6, 0x75], &[element(&[0xe7], &[0]), blocks.collect()].concat());
    [head, element(&[0x18, 0x53, 0x80, 0x67], &[info, tracks, cluster].concat())].concat()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_video_nothing_here_decodes_is_not_imported_as_black() {
    let f = film(24, 1).await;
    for (name, codec) in [("vp8.webm", "V_VP8"), ("vp9.webm", "V_VP9")] {
        std::fs::write(f.workspace.path().join(name), webm(codec)).unwrap();
    }
    let said = refused(&f, "file.import", json!({ "path": "vp8.webm" })).await;
    assert!(said.contains("vp8.webm") && said.contains("its VP8 video cannot be decoded here") && said.contains("H.264"), "{said}");
    // The same file but for the codec it names is taken.
    let item = import(&f, "vp9.webm").await;
    assert!(f.read().await.0["items"].as_array().unwrap().iter().any(|read| read["id"] == item));
    f.shutdown().await;
}

// Effects.

#[tokio::test(flavor = "multi_thread")]
async fn an_effect_is_listed_by_its_id_and_an_unknown_one_is_refused() {
    let f = film(24, 1).await;
    for (asked, id) in
        [("gaussianBlur", "gaussianBlur"), ("parametricEq", "parametricEq"), ("crossDissolve", "crossDissolve"), ("Gaussian Blur", "gaussianBlur")]
    {
        let answer = step(&f, "effect.list", json!({ "effect": asked })).await;
        assert_eq!((answer.as_array().unwrap().len(), &answer[0]["id"]), (1, &json!(id)), "{answer}");
        assert!(answer[0]["paramInfo"].is_array(), "with its parameters: {answer}");
    }
    let said = refused(&f, "effect.list", json!({ "effect": "blurr" })).await;
    for named in ["`effect` \"blurr\"", "gaussianBlur", "parametricEq", "crossDissolve"] {
        assert!(said.contains(named), "{named}: {said}");
    }
    // Of the kind asked for alone.
    let said = refused(&f, "effect.list", json!({ "effect": "blurr", "kind": "audio" })).await;
    assert!(said.contains("parametricEq") && !said.contains("gaussianBlur"), "{said}");
    let said = refused(&f, "effect.list", json!({ "effect": "gaussianBlur", "kind": "audio" })).await;
    assert!(said.contains("is of kind video,"), "{said}");
    f.shutdown().await;
}
