//! Tests of [`crate::beats`]: a file that says the music it was written with answers its own beats
//! and sections, exactly; any other sound is analysed.

use std::sync::Arc;

use kition_film_project::ClipId;
use kition_kdm::music_map::MusicMap;
use kition_media_audio_dsp::remix as dsp;
use kition_media_source::music::MusicTag;
use kition_media_time::Tick;
use serde_json::{Value, json};

use crate::Session;

const SR: u32 = 48_000;
const SECOND: i64 = 254_016_000_000;
/// A quarter note at 90 and at 120 beats a minute.
const AT_90: i64 = SECOND / 90 * 60;
const AT_120: i64 = SECOND / 2;

/// 90 beats a minute for 8 quarter notes, then 120.
fn beat(n: i64) -> i64 {
    if n <= 8 { n * AT_90 } else { 8 * AT_90 + (n - 8) * AT_120 }
}

/// `seconds` of silence written as that music, with an intro of 4 beats and a verse of 12.
fn song(seconds: usize) -> Vec<u8> {
    let quarter = 10_080;
    let map = MusicMap::from_value(&json!({
        "tempos": [{ "start": 0, "bpm": 90 }, { "start": 8 * quarter, "bpm": 120 }],
        "meters": [{ "start": 0, "numerator": 4, "denominator": 4 }],
        "sections": [{ "name": "Intro", "start": 0, "duration": 4 * quarter }, { "name": "Verse", "start": 4 * quarter, "duration": 12 * quarter }],
    }))
    .unwrap();
    let silence = crate::previews::write_wav_f32(&vec![0.0; seconds * SR as usize * 2], SR);
    MusicTag { map, origin: Default::default() }.write_into(silence, SR).unwrap()
}

fn session(file: Vec<u8>) -> (Session, u64) {
    let mut s = Session::default();
    s.execute("sequence.new", json!({"name": "beats", "audio": 2, "video": 1})).unwrap();
    let bytes: Arc<[u8]> = file.into();
    let item = crate::commands::import_bytes(&mut s, "/song.wav", bytes, None).unwrap();
    (s, item.0)
}

/// Places `[from, from + dur)` of the item at `at` (ticks), then plays it at `speed`.
fn place(s: &mut Session, item: u64, track: &str, at: i64, from: i64, dur: i64, speed: f64) -> ClipId {
    let placed = s.execute("timeline.place", json!({"item": item, "audioTrack": track, "time": at, "sourceIn": from, "duration": dur})).unwrap();
    let clip = placed["clips"][0].as_u64().unwrap();
    if speed != 1.0 {
        s.execute("clip.speedDuration", json!({"clips": [clip], "speed": speed, "ripple": false})).unwrap();
    }
    ClipId(clip)
}

fn beats(answer: &Value) -> Vec<i64> {
    answer["beats"].as_array().unwrap().iter().map(|t| t.as_i64().unwrap()).collect()
}

#[test]
fn a_written_file_answers_its_own_beats_and_sections() {
    let (mut s, item) = session(song(12));
    let answer = s.execute("audio.detectBeats", json!({"id": item})).unwrap();
    let expected: Vec<i64> = (0..).map(beat).take_while(|t| *t < 12 * SECOND).collect();
    assert_eq!(beats(&answer), expected, "every beat, to the tick, in a file with no sound to analyse");
    assert_eq!((answer["bpm"].as_f64(), answer["confidence"].as_f64()), (Some(90.0), Some(1.0)));
    assert_eq!(
        answer["sections"],
        json!([{ "name": "Intro", "start": 0, "duration": beat(4) }, { "name": "Verse", "start": beat(4), "duration": beat(16) - beat(4) }])
    );
}

#[test]
fn the_beats_of_a_trimmed_clip_follow_its_speed() {
    for speed in [0.5, 1.0, 2.0] {
        let (mut s, item) = session(song(12));
        let (at, from, dur) = (5 * SECOND, 2 * SECOND, 8 * SECOND);
        let clip = place(&mut s, item, "A1", at, from, dur, speed);
        let placed = s.active_sequence().unwrap().find_item(clip).unwrap().1.clone();
        let (from, start) = (placed.source_in.0, placed.start.0);
        let end = from + (placed.duration.0 as f64 * speed).round() as i64;
        let on = |t: i64| start + ((t - from) as f64 / speed).round() as i64;
        let answer = s.execute("audio.detectBeats", json!({"clip": clip.0})).unwrap();
        let expected: Vec<i64> = (0..40).map(beat).filter(|t| (from..end).contains(t)).map(on).collect();
        assert!(expected.len() > 8, "the clip has beats at both tempos");
        assert_eq!(beats(&answer), expected, "at speed {speed}");
        assert_eq!(answer["bpm"].as_f64(), Some(90.0 * speed), "twice the speed is twice the tempo");
        let sections = answer["sections"].as_array().unwrap();
        assert_eq!(sections[0]["name"], "Intro");
        assert_eq!(sections[0]["start"], start, "a section the clip starts in starts with the clip");
        assert_eq!(sections[1]["start"], on(beat(4)));
        let last = &sections[1];
        assert_eq!(last["start"].as_i64().unwrap() + last["duration"].as_i64().unwrap(), on(beat(16).min(end)));
    }
}

#[test]
fn a_clip_longer_than_its_file_has_no_beats_in_the_silence() {
    for speed in [1.0, 2.0] {
        let (mut s, item) = session(song(12));
        let clip = place(&mut s, item, "A1", 0, 0, 12 * SECOND, speed);
        let short = crate::commands::import_bytes(&mut s, "/short.wav", song(7).into(), None).unwrap().0;
        s.execute("clip.replaceFromBin", json!({"clips": [clip.0], "item": short, "keepSourceIn": true})).unwrap();
        let on = |t: i64| (t as f64 / speed).round() as i64;
        let answer = s.execute("audio.detectBeats", json!({"clip": clip.0})).unwrap();
        let expected: Vec<i64> = (0..40).map(beat).take_while(|t| *t < 7 * SECOND).map(on).collect();
        assert_eq!(beats(&answer), expected, "the file ends after 7 of the 12 seconds");
        let verse = &answer["sections"][1];
        assert_eq!(verse["start"].as_i64().unwrap() + verse["duration"].as_i64().unwrap(), on(7 * SECOND), "a section ends with the file");
        assert_eq!(super::sequence_beats(&s).iter().map(|t| t.0).collect::<Vec<_>>(), expected, "and nothing snaps to what is not there");
    }
}

#[test]
fn a_subclip_of_a_file_that_got_shorter_has_no_beats_after_its_end() {
    let (mut s, item) = session(song(12));
    let subclip = s.execute("clip.makeSubclip", json!({"id": item, "start": 0, "end": 12 * SECOND})).unwrap()["item"].as_u64().unwrap();
    let clip = place(&mut s, subclip, "A1", 0, 0, 12 * SECOND, 1.0);
    // As its replacement by a shorter file leaves it: the subclip keeps its range.
    s.edit("Shorter", |project, _| {
        project.item_mut(kition_film_project::ItemId(item)).unwrap().as_media_mut().unwrap().info.duration = Tick(7 * SECOND);
        Ok(())
    })
    .unwrap();
    let expected: Vec<i64> = (0..40).map(beat).take_while(|t| *t < 7 * SECOND).collect();
    for of in [json!({"id": subclip}), json!({"clip": clip.0})] {
        let answer = s.execute("audio.detectBeats", of).unwrap();
        assert_eq!(beats(&answer), expected);
        let verse = &answer["sections"][1];
        assert_eq!(verse["start"].as_i64().unwrap() + verse["duration"].as_i64().unwrap(), 7 * SECOND);
    }
    assert_eq!(super::sequence_beats(&s).iter().map(|t| t.0).collect::<Vec<_>>(), expected);
}

#[test]
fn a_clip_between_two_beats_still_has_a_tempo_and_a_section() {
    for (from, bpm, section) in [(SECOND / 10, 90.0, "Intro"), (SECOND * 54 / 10, 120.0, "Verse")] {
        let (mut s, item) = session(song(12));
        let clip = place(&mut s, item, "A1", 0, from, SECOND / 4, 1.0);
        let answer = s.execute("audio.detectBeats", json!({"clip": clip.0})).unwrap();
        assert_eq!((beats(&answer), answer["bpm"].as_f64()), (vec![], Some(bpm)));
        assert_eq!((answer["sections"].as_array().unwrap().len(), &answer["sections"][0]["name"]), (1, &json!(section)));
        assert!(super::sequence_beats(&s).is_empty());
    }
}

#[test]
fn no_beats_write_no_markers_and_leave_what_was_undone() {
    let (mut s, item) = session(song(12));
    let clip = place(&mut s, item, "A1", 0, SECOND / 10, SECOND / 4, 1.0);
    let kept = s.execute("audio.detectBeats", json!({"id": item, "markers": true})).unwrap()["markers"].as_array().unwrap().len();
    s.execute("edit.undo", json!({})).unwrap();
    let answer = s.execute("audio.detectBeats", json!({"clip": clip.0, "markers": true})).unwrap();
    assert_eq!(answer["markers"], json!([]));
    s.execute("edit.redo", json!({})).unwrap();
    assert_eq!(s.active_sequence().unwrap().markers.len(), kept);
}

#[test]
fn edits_snap_to_the_beats_of_every_clip() {
    let (mut s, item) = session(song(12));
    place(&mut s, item, "A1", 0, 0, 3 * SECOND, 1.0);
    place(&mut s, item, "A2", 10 * SECOND, 0, 3 * SECOND, 1.0);
    let found: Vec<i64> = super::sequence_beats(&s).iter().map(|t| t.0).collect();
    let of = |at: i64| (0..40).map(beat).take_while(|t| *t < 3 * SECOND).map(move |t| at + t);
    assert_eq!(found, of(0).chain(of(10 * SECOND)).collect::<Vec<_>>());
}

#[test]
fn a_file_that_says_no_music_is_analysed() {
    let (sound, _) = dsp::test_music(SR, 120.0, 8, 3);
    let interleaved: Vec<f32> = (0..sound[0].len()).flat_map(|i| [sound[0][i], sound[1][i]]).collect();
    let (mut s, item) = session(crate::previews::write_wav_f32(&interleaved, SR));
    let answer = s.execute("audio.detectBeats", json!({"id": item})).unwrap();
    assert_eq!(answer.get("sections"), None);
    assert!(answer["confidence"].as_f64().unwrap() < 1.0);
    let bpm = answer["bpm"].as_f64().unwrap();
    assert!((bpm - 120.0).abs() < 1.0, "{bpm}");
    let clip = place(&mut s, item, "A1", 0, 0, 16 * SECOND, 2.0);
    let fast = s.execute("audio.detectBeats", json!({"clip": clip.0})).unwrap();
    let bpm = fast["bpm"].as_f64().unwrap();
    assert!((bpm - 240.0).abs() < 2.0, "twice the speed is twice the tempo: {bpm}");
    let gaps: Vec<i64> = beats(&fast).windows(2).map(|pair| pair[1] - pair[0]).collect();
    let mean = gaps.iter().sum::<i64>() / gaps.len() as i64;
    assert!(Tick(mean - SECOND / 4).abs() < Tick(SECOND / 100), "the beats are as close as the tempo says");

    let (mut quiet, item) = session(crate::previews::write_wav_f32(&vec![0.0; 4 * SR as usize * 2], SR));
    assert!(quiet.execute("audio.detectBeats", json!({"id": item})).unwrap_err().to_string().contains("no beat"));
}
