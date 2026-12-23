//! A film cut to its music, through the kits' MCP server's tools on the `kition-film` executable, as
//! an agent cuts it: what is written to touch in seconds touches in frames, closing a gap of a frame
//! or two leaves every later cut on its beat, an insert names what it cut on the other tracks, a roll
//! leaves the linked sound as its description says, a refused ripple says what an agent can do, and
//! `effect.list` refuses an effect there is none of.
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
    let sequence = project.sequences().next().unwrap().as_sequence().unwrap().clone();
    sequence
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
        let ran = f.ok("run", json!({ "steps": steps })).await;
        // What a place answers is what it did, neither longer nor shorter.
        let answers: Vec<&Value> = ran["completed"].as_array().unwrap().iter().map(|step| &step["result"]).collect();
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

    // The person's check has the same fix, in the editor's words.
    let mut doc = FilmDocument::open(FILE, &person).unwrap();
    while let Some(found) = doc.check().into_iter().find(|found| found.code == "film.gap") {
        let fix = found.fix.unwrap();
        assert_eq!(fix.command, "timeline.trim", "{}", found.message);
        doc.execute(&fix.command, fix.params.unwrap()).unwrap();
    }
    std::fs::write(f.file(), doc.save(None).unwrap()).unwrap();
    assert_eq!(spans(&sequence(&f).video_tracks[0]), spans(&q.video_tracks[0]));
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

// Inserts.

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
