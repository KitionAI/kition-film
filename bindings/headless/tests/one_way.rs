//! One way per thing: what an agent is offered is exactly what the kit takes, through the kits'
//! MCP server's tools on the `kition-film` executable, as an agent calls them.
//!
//! - The guide's start section stays within 3,500 characters, and every example in the guide runs
//!   as written, on a new project and media files made here.
//! - Written forms: each member a command lists is taken; an unlisted one is refused, and the old
//!   spellings (ticks, `{seconds}`, `V1`, bare numbers for ids, `fps`) are refused.
//! - Each command `kit.json` keeps for a person (`agent.editorOnly`) is refused, naming the kept way,
//!   and is not listed.
//! - Read and write use one name: a clip, a title's layers, a key list and a frame rate read and
//!   written back are what they were.
//! - Times are exact: a time read on a timeline past 74 minutes, written back, is the same tick.
//! - On the kit's corpus (`conformance/*.kfilm`), two runs of two steps each with `basis` are not
//!   refused, and a project another program saved keeps its ids after an agent's write.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use kition_kits::tools::{self, CallOptions, KitToolError, KitToolOutput};
use kition_kits::{KitDefinition, KitManager};
use serde_json::{Value, json};

const GUIDE: &str = include_str!("../../../agent/guide.md");
const MANIFEST: &str = include_str!("../../../kit.json");
const AGENT: &str = "agent-one-way";

/// The commands an agent is offered besides the SDK's own.
const OFFERED: &[&str] = &[
    "file.import",
    "item.newColorMatte",
    "sequence.new",
    "sequence.settings",
    "sequence.addTracks",
    "timeline.setTrack",
    "timeline.place",
    "timeline.move",
    "timeline.trim",
    "timeline.razor",
    "clip.set",
    "edit.delete",
    "transition.add",
    "transition.set",
    "effect.apply",
    "effect.setParam",
    "effect.remove",
    "graphics.add",
    "graphics.set",
    "caption.newTrack",
    "caption.add",
    "caption.set",
    "marker.add",
    "marker.edit",
    "audio.bed",
    "audio.detectBeats",
    "sound.phrase",
    "transition.beatCut",
    "timeline.placeMany",
    "edit.undo",
    "edit.redo",
    "file.properties",
    "effect.list",
    "font.list",
    "comment.list",
    "comment.add",
    "comment.reply",
    "comment.edit",
    "comment.resolve",
    "comment.move",
    "comment.delete",
];

fn kit() -> &'static KitDefinition {
    KitDefinition::from_manifest_text(MANIFEST).unwrap()
}

/// `agent.editorOnly`: each command with what an agent uses instead. A family key
/// (`multicam.*`) stands for each of the editor's commands in its namespace that has no key of its
/// own (an exact `false` keeps one open).
fn closed() -> Vec<(String, String)> {
    let manifest: Value = serde_json::from_str(MANIFEST).unwrap();
    let entries = manifest["agent"]["editorOnly"].as_object().unwrap().clone();
    let page = <kition_film_kit::FilmDocument as kition_kit::KitDocument>::create("p.kfilm", 64, 36).unwrap();
    let editor: Vec<String> = kition_kit::KitDocument::commands(&page).into_iter().map(|command| command.id).collect();
    let mut out = Vec::new();
    for (key, instead) in entries.iter().filter(|(key, _)| !key.contains('#')) {
        let Some(instead) = instead.as_str() else { continue };
        match key.strip_suffix('*') {
            Some(family) => out.extend(
                editor.iter().filter(|id| id.starts_with(family) && !entries.contains_key(id.as_str())).map(|id| (id.clone(), instead.to_owned())),
            ),
            None => out.push((key.clone(), instead.to_owned())),
        }
    }
    out
}

/// A 64 x 36 still, the picture the guide's example places.
fn card_png() -> Vec<u8> {
    let image = image::RgbaImage::from_fn(64, 36, |x, y| image::Rgba([(x * 4) as u8, (y * 7) as u8, 160, 255]));
    let mut bytes = Vec::new();
    image::DynamicImage::ImageRgba8(image).write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png).unwrap();
    bytes
}

/// Four seconds of a 440 Hz tone, 16-bit stereo at 48 kHz: the music of the guide's example.
fn music_wav() -> Vec<u8> {
    let (rate, seconds) = (48_000u32, 4u32);
    let frames = rate * seconds;
    let data = frames * 4;
    let mut out = Vec::new();
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 4).to_le_bytes());
    out.extend_from_slice(&4u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data.to_le_bytes());
    for n in 0..frames {
        let sample = ((n as f64 / rate as f64 * 440.0 * std::f64::consts::TAU).sin() * 8000.0) as i16;
        out.extend_from_slice(&sample.to_le_bytes());
        out.extend_from_slice(&sample.to_le_bytes());
    }
    out
}

/// A workspace served by the kits' MCP server's tools, with the `kition-film` executable.
struct Workspace {
    kits: KitManager,
    dir: PathBuf,
}

impl Workspace {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("kition-film-one-way-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dir = std::fs::canonicalize(dir).unwrap();
        std::fs::write(dir.join("card.png"), card_png()).unwrap();
        std::fs::write(dir.join("music.wav"), music_wav()).unwrap();
        let kits = KitManager::new(Some(dir.clone()), vec![(kit(), Some(PathBuf::from(env!("CARGO_BIN_EXE_kition-film"))))]);
        Self { kits, dir }
    }

    fn put(&self, name: &str, bytes: &[u8]) {
        std::fs::write(self.dir.join(name), bytes).unwrap();
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    async fn call(&self, tool: &str, input: &Value) -> Result<KitToolOutput, KitToolError> {
        tools::call_as(&self.kits, tool, input, CallOptions::default(), AGENT).await.unwrap_or_else(|| panic!("{tool} is no tool"))
    }

    async fn ok(&self, tool: &str, input: Value) -> Value {
        self.call(tool, &input).await.map(|output| output.output).unwrap_or_else(|error| panic!("{tool} {input}: {}", error.structured()))
    }

    async fn refused(&self, tool: &str, input: Value) -> String {
        match self.call(tool, &input).await {
            Ok(output) => panic!("{tool} {input} ran: {}", output.output),
            Err(error) => error.structured()["error"]["message"].as_str().map_or_else(|| error.structured().to_string(), str::to_owned),
        }
    }

    /// One `film_run` of one step: the step's answer.
    async fn step(&self, path: &str, command: &str, params: Value) -> Value {
        let ran = self.ok("film_run", json!({ "path": path, "steps": [{ "command": command, "params": params }] })).await;
        ran["completed"][0]["result"].clone()
    }

    /// One `film_run` of one step that must be refused: the refusal.
    async fn refused_step(&self, path: &str, command: &str, params: Value) -> String {
        self.refused("film_run", json!({ "path": path, "steps": [{ "command": command, "params": params }] })).await
    }

    async fn read(&self, path: &str) -> Value {
        self.ok("film_inspect", json!({ "path": path })).await["details"].clone()
    }

    async fn close(self) {
        self.kits.shutdown().await;
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The first sequence of a read, and its track labelled `label`.
fn track<'a>(details: &'a Value, label: &str) -> &'a Value {
    details["sequences"][0]["tracks"].as_array().unwrap().iter().find(|t| t["label"] == label).unwrap_or_else(|| panic!("no {label} in {details}"))
}

fn first_clip<'a>(details: &'a Value, label: &str) -> &'a Value {
    &track(details, label)["clips"][0]
}

// The guide.

fn start() -> &'static str {
    let from = GUIDE.find("<!-- agent-start -->").unwrap() + "<!-- agent-start -->".len();
    let to = GUIDE.find("<!-- /agent-start -->").unwrap();
    GUIDE[from..to].trim()
}

/// Each call of each `json` block of the guide, in order: `<tool> <input>`.
fn examples() -> Vec<(String, Value)> {
    let mut calls = Vec::new();
    for block in GUIDE.split("```json").skip(1) {
        let block = block.split("```").next().unwrap();
        let mut text = String::new();
        let mut finish = |text: &mut String| {
            let call = std::mem::take(text);
            if call.trim().is_empty() {
                return;
            }
            let (tool, input) = call.trim().split_once(' ').unwrap_or_else(|| panic!("a call is `<tool> <input>`: {call}"));
            let input: Value = serde_json::from_str(input).unwrap_or_else(|error| panic!("{tool}'s input is JSON ({error}): {input}"));
            calls.push((tool.to_owned(), input));
        };
        for line in block.lines() {
            if line.starts_with("film_") {
                finish(&mut text);
                text = line.to_owned();
            } else {
                text.push('\n');
                text.push_str(line);
            }
        }
        finish(&mut text);
    }
    calls
}

#[test]
fn the_start_section_stays_within_its_budget() {
    let length = start().chars().count();
    assert!(length <= 3_500, "the start section is {length} characters");
    for said in ["film_inspect", "seconds", "`as`", "film_export", "target: {id, time}"] {
        assert!(start().contains(said), "the start section says `{said}`");
    }
    for gone in ["film_batch", "can't use an earlier", "cannot use an earlier", "{ \"seconds\"", "mediaTime", "\"V1\","] {
        assert!(!GUIDE.contains(gone), "the guide no longer says `{gone}`");
    }
}

/// Every call of the guide's examples runs as written, in order, on a new project and the media
/// files the examples name.
#[tokio::test(flavor = "multi_thread")]
async fn every_example_of_the_guide_runs_as_written() {
    let w = Workspace::new("guide");
    let calls = examples();
    {
        let probe = Workspace::new("guide-ids");
        probe.ok("film_create", json!({ "path": "promo.kfilm" })).await;
        let read = probe.read("promo.kfilm").await;
        let ids: Vec<String> = read["sequences"][0]["tracks"].as_array().unwrap().iter().map(|t| format!("{} {}", t["label"], t["id"])).collect();
        println!("a new project: {} {ids:?}", read["sequences"][0]["id"]);
        probe.close().await;
    }
    assert!(calls.len() >= 4, "the guide has its examples: {}", calls.len());
    for (tool, input) in calls {
        let answer = w.ok(&tool, input.clone()).await;
        if tool == "film_inspect" && input.get("preview") == Some(&json!(true)) {
            assert!(answer.to_string().contains("image") || answer.get("preview").is_some() || answer.get("details").is_some(), "{answer}");
        }
    }
    let read = w.read("promo.kfilm").await;
    let v1 = first_clip(&read, "V1");
    assert_eq!(
        (v1["start"].clone(), v1["duration"].clone()),
        (json!(0), json!(4.004)),
        "the guide's 4 s lands on the nearest frame at 24000/1001 fps: {read}"
    );
    assert_eq!(first_clip(&read, "V2")["layers"][0]["text"], "Opening night", "{read}");
    assert_eq!(read["sequences"][0]["markers"][0]["color"], "rose");
    let level = &first_clip(&read, "A1")["effects"][0]["level"]["keys"];
    assert_eq!(level[0]["easing"], json!([0.4, 0, 0.6, 1]), "{read}");
    assert_eq!(level[1]["value"], json!(-6.0), "{read}");
    w.close().await;
}

// Closed commands.

#[tokio::test(flavor = "multi_thread")]
async fn every_command_kept_for_a_person_is_refused_naming_the_kept_way() {
    let w = Workspace::new("closed");
    w.ok("film_create", json!({ "path": "p.kfilm" })).await;
    let listed = w.ok("film_commands", json!({ "path": "p.kfilm", "query": "", "limit": 500 })).await;
    let listed: BTreeSet<String> = listed["commands"].as_array().into_iter().flatten().filter_map(|c| c["id"].as_str().map(str::to_owned)).collect();
    for (command, instead) in closed() {
        assert!(!listed.contains(&command), "{command} is listed to an agent");
        let refused = w.refused_step("p.kfilm", &command, json!({})).await;
        assert!(refused.contains(&instead[..instead.len().min(40)]), "{command}: {refused}");
    }
    for command in OFFERED {
        assert!(closed().iter().all(|(id, _)| id != command), "{command} is offered and closed");
    }
    w.close().await;
}

// Written forms.

#[tokio::test(flavor = "multi_thread")]
async fn each_listed_member_is_taken_and_the_old_spellings_are_refused() {
    let w = Workspace::new("forms");
    w.ok("film_create", json!({ "path": "p.kfilm" })).await;
    let read = w.read("p.kfilm").await;
    let seq = read["sequences"][0]["id"].clone();
    let v1 = track(&read, "V1")["id"].clone();
    let a1 = track(&read, "A1")["id"].clone();
    let card = w.step("p.kfilm", "file.import", json!({ "path": "card.png" })).await["id"].clone();
    let music = w.step("p.kfilm", "file.import", json!({ "path": "music.wav" })).await["id"].clone();
    // Every member of timeline.place, each taken.
    let placed = w
        .step("p.kfilm", "timeline.place", json!({ "item": card, "track": v1, "start": 1.001, "sourceIn": 0, "duration": 2.002, "insert": false }))
        .await;
    let clip = placed["ids"][0].clone();
    assert_eq!((placed["start"].clone(), placed["duration"].clone()), (json!(1.001), json!(2.002)), "{placed}");
    // The old spellings, each refused.
    for (params, what) in [
        (json!({ "item": card, "track": "V1", "start": 0 }), "a track by position"),
        (json!({ "item": card, "track": v1, "time": 0 }), "`time` for `start`"),
        (json!({ "item": card, "track": v1, "start": 254016000000_i64 }), "{seconds}"),
        (json!({ "item": card, "track": v1, "start": "1.5" }), "a time as text"),
        (json!({ "item": 1, "track": v1, "start": 0 }), "a bare number for an id"),
        (json!({ "item": card, "track": v1, "start": 0, "frame": 3 }), "`frame`"),
    ] {
        let refused = w.refused_step("p.kfilm", "timeline.place", params).await;
        assert!(!refused.is_empty(), "{what}");
    }
    let refused = w.refused_step("p.kfilm", "sequence.new", json!({ "fps": 25 })).await;
    assert!(refused.contains("frameRate"), "{refused}");
    let refused = w.refused_step("p.kfilm", "sequence.new", json!({ "frameRate": 29.97 })).await;
    assert!(refused.contains("30000"), "{refused}");
    w.step(
        "p.kfilm",
        "sequence.new",
        json!({ "name": "Square", "width": 640, "height": 640, "frameRate": { "numerator": 30000, "denominator": 1001 }, "sampleRate": 48000 }),
    )
    .await;
    // A step's `at` and `on` are refused: the command names its objects and times.
    let refused = w
        .refused(
            "film_run",
            json!({ "path": "p.kfilm", "steps": [{ "command": "timeline.razor", "at": { "time": 1.5 }, "params": { "id": clip, "time": 1.5 } }] }),
        )
        .await;
    assert!(refused.contains("takes no"), "{refused}");
    // Every member of the other writes.
    let sound = w.step("p.kfilm", "timeline.place", json!({ "item": music, "track": a1, "start": 0, "duration": 3 })).await["ids"][0].clone();
    w.step(
        "p.kfilm",
        "timeline.setTrack",
        json!({ "ids": [a1], "name": "Music", "locked": false, "enabled": true, "muted": false, "solo": false, "volume": -3, "pan": 0.2 }),
    )
    .await;
    w.step("p.kfilm", "clip.set", json!({ "ids": [clip], "name": "Card", "enabled": true, "label": "rose", "speed": 1, "reverse": false })).await;
    w.step("p.kfilm", "timeline.trim", json!({ "id": clip, "mode": "regular", "edge": "out", "delta": 0.5 })).await;
    w.step("p.kfilm", "timeline.move", json!({ "moves": [{ "id": clip, "track": v1, "start": 2 }], "insert": false })).await;
    let cut = w.step("p.kfilm", "timeline.razor", json!({ "id": clip, "time": 3 })).await;
    let right = cut["ids"][0].clone();
    let added = w
        .step(
            "p.kfilm",
            "transition.add",
            json!({ "from": clip, "to": right, "kind": "crossDissolve", "duration": 0.5, "align": "center", "reverse": false }),
        )
        .await;
    w.step("p.kfilm", "transition.set", json!({ "id": added["id"], "duration": 0.25, "align": "center", "reverse": true })).await;
    let blur = w.step("p.kfilm", "effect.apply", json!({ "id": clip, "effect": { "kind": "gaussianBlur", "enabled": true } })).await;
    w.step("p.kfilm", "effect.setParam", json!({ "id": clip, "effect": blur["effect"], "param": "blurriness", "value": 10 })).await;
    w.step("p.kfilm", "effect.remove", json!({ "id": clip, "effect": blur["effect"] })).await;
    let refused = w.refused_step("p.kfilm", "effect.setParam", json!({ "id": sound, "effect": 0, "param": "level", "keys": [{ "time": 0, "value": -6, "easing": [0.2, 0.3, 0.6, 1] }, { "time": 1, "value": 0 }] })).await;
    assert!(refused.contains("flat handles"), "{refused}");
    let refused = w.refused_step("p.kfilm", "effect.setParam", json!({ "id": sound, "effect": 0, "param": "level", "value": 40 })).await;
    assert!(refused.contains("15"), "an out of range level is refused, not clamped: {refused}");
    let marker = w
        .step(
            "p.kfilm",
            "marker.add",
            json!({ "sequence": seq, "start": 1, "duration": 0.5, "name": "A", "comment": "b", "color": "mango", "kind": "chapter" }),
        )
        .await;
    w.step(
        "p.kfilm",
        "marker.edit",
        json!({ "id": marker["id"], "start": 1.5, "duration": 0, "name": "B", "comment": "c", "color": "yellow", "kind": "comment" }),
    )
    .await;
    let refused = w.refused_step("p.kfilm", "marker.add", json!({ "sequence": seq, "start": 1, "color": "Red" })).await;
    assert!(refused.contains("mango"), "the colour words listed are the ones taken: {refused}");
    let captions = w.step("p.kfilm", "caption.newTrack", json!({ "sequence": seq, "name": "English", "language": "en" })).await;
    let caption = w.step("p.kfilm", "caption.add", json!({ "track": captions["id"], "text": "Hello", "start": 0.5, "duration": 1 })).await;
    w.step("p.kfilm", "caption.set", json!({ "id": caption["id"], "text": "Hi", "speaker": "Ann", "start": 1, "duration": 0.5 })).await;
    let added_track = w.step("p.kfilm", "sequence.addTracks", json!({ "sequence": seq, "kind": "video", "before": v1 })).await;
    w.step("p.kfilm", "edit.delete", json!({ "ids": [added_track["id"], marker["id"], caption["id"]], "ripple": false })).await;
    w.close().await;
}

// Music.

/// `seconds` of silence as a song at `bpm` with an intro of two bars and a verse of six.
fn song_wav(seconds: usize, bpm: u32) -> Vec<u8> {
    use kition_media_source::music::MusicTag;
    let bar = 4 * 10_080;
    let map = kition_kdm::music_map::MusicMap::from_value(&json!({
        "tempos": [{ "start": 0, "bpm": bpm }],
        "meters": [{ "start": 0, "numerator": 4, "denominator": 4 }],
        "sections": [{ "name": "Intro", "start": 0, "duration": 2 * bar }, { "name": "Verse", "start": 2 * bar, "duration": 6 * bar }],
    }))
    .unwrap();
    let silence = kition_media_source::pcm::write_wav_f32(&vec![0.0; seconds * 48_000 * 2], 2, 48_000);
    MusicTag { map, origin: Default::default() }.write_into(silence, 48_000).unwrap()
}

/// A project with a song on A1, faded and quieter, cut in two; the song's item and its clips.
async fn with_song(w: &Workspace) -> (Value, [Value; 2]) {
    w.put("song.wav", &song_wav(16, 120));
    w.ok("film_create", json!({ "path": "p.kfilm" })).await;
    let a1 = track(&w.read("p.kfilm").await, "A1")["id"].clone();
    let song = w.step("p.kfilm", "file.import", json!({ "path": "song.wav" })).await["id"].clone();
    let placed = w.step("p.kfilm", "timeline.place", json!({ "item": song, "track": a1, "start": 0, "duration": 12.012 })).await["ids"][0].clone();
    let keys = json!([{ "time": 0, "value": -20 }, { "time": 2.002, "value": -6 }]);
    w.step("p.kfilm", "effect.setParam", json!({ "id": placed, "effect": 0, "param": "level", "keys": keys })).await;
    let right = w.step("p.kfilm", "timeline.razor", json!({ "id": placed, "time": 6.006 })).await["ids"][0].clone();
    (song, [placed, right])
}

#[tokio::test(flavor = "multi_thread")]
async fn a_written_song_answers_its_own_beats_and_sections() {
    let w = Workspace::new("written-beats");
    let (_, [clip, _]) = with_song(&w).await;
    let answer = w.step("p.kfilm", "audio.detectBeats", json!({ "id": clip })).await;
    let halves: Vec<Value> = (0..13).map(|n| if n % 2 == 0 { json!(n / 2) } else { json!(f64::from(n) / 2.0) }).collect();
    assert_eq!(answer["times"], json!(halves), "each beat at its written time, not at a frame near it");
    assert_eq!(answer["bpm"].as_f64(), Some(120.0));
    assert_eq!(answer["sections"], json!([{ "name": "Intro", "start": 0, "duration": 4 }, { "name": "Verse", "start": 4, "duration": 2.006 }]));
    w.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_version_of_a_song_takes_the_place_of_the_old_one() {
    let w = Workspace::new("new-version");
    let (_, clips) = with_song(&w).await;
    w.put("song-2.wav", &song_wav(16, 90));
    w.put("song-3.wav", &song_wav(10, 120));
    let second = w.step("p.kfilm", "file.import", json!({ "path": "song-2.wav" })).await["id"].clone();
    let short = w.step("p.kfilm", "file.import", json!({ "path": "song-3.wav" })).await["id"].clone();
    let card = w.step("p.kfilm", "file.import", json!({ "path": "card.png" })).await["id"].clone();
    let before = track(&w.read("p.kfilm").await, "A1")["clips"].clone();

    let answer = w.step("p.kfilm", "clip.set", json!({ "ids": clips, "item": second, "label": "mango" })).await;
    assert_eq!(answer, json!({ "short": [] }));
    let after = track(&w.read("p.kfilm").await, "A1")["clips"].clone();
    for (old, new) in before.as_array().unwrap().iter().zip(after.as_array().unwrap()) {
        let mut expected = old.clone();
        expected["item"] = second.clone();
        expected["name"] = new["name"].clone();
        expected["label"] = json!("mango");
        assert_eq!(*new, expected, "only what the clip plays, its name and the label asked for change");
        assert!(new["name"].as_str().unwrap().starts_with("song-2"), "{new}");
    }
    assert_eq!(after.as_array().unwrap().len(), 2);
    let beats = w.step("p.kfilm", "audio.detectBeats", json!({ "id": clips[0] })).await;
    assert_eq!(beats["bpm"].as_f64(), Some(90.0), "the clip plays the new song");

    // Refused, and nothing changes: no sound to play, one clip of two that is not there.
    let bytes = std::fs::read(w.path("p.kfilm")).unwrap();
    let refused = w.refused_step("p.kfilm", "clip.set", json!({ "ids": clips, "item": card, "speed": 2 })).await;
    assert!(refused.contains("no sound"), "{refused}");
    w.refused_step("p.kfilm", "clip.set", json!({ "ids": [clips[0], "clip:999999"], "item": short })).await;
    assert_eq!(std::fs::read(w.path("p.kfilm")).unwrap(), bytes, "a refused change leaves the file as it was");

    // A shorter song: the clip it does not fill is named, with the length it leaves silent.
    let answer = w.step("p.kfilm", "clip.set", json!({ "ids": clips, "item": short, "name": "Bed" })).await;
    let listed = answer["short"].as_array().unwrap();
    assert_eq!((listed.len(), &listed[0]["id"]), (1, &clips[1]), "{answer}");
    let left = listed[0]["duration"].as_f64().unwrap();
    assert!((2.012..2.1).contains(&left), "12.012 s are played of 10 s: {answer}");
    assert_eq!(first_clip(&w.read("p.kfilm").await, "A1")["name"], "Bed", "a name asked for wins over the item's");
    w.close().await;
}

// Read and write.

#[tokio::test(flavor = "multi_thread")]
async fn what_is_read_is_written_back_unchanged() {
    let w = Workspace::new("same");
    w.ok("film_create", json!({ "path": "p.kfilm" })).await;
    for (tool, input) in examples() {
        if tool != "film_inspect" {
            w.ok(&tool, input).await;
        }
    }
    let before = w.read("promo.kfilm").await;
    let clip = first_clip(&before, "V1").clone();
    let title = first_clip(&before, "V2").clone();
    let sound = first_clip(&before, "A1").clone();
    let seq = before["sequences"][0].clone();
    w.step("promo.kfilm", "timeline.move", json!({ "moves": [{ "id": clip["id"], "start": clip["start"] }] })).await;
    w.step("promo.kfilm", "graphics.set", json!({ "id": title["id"], "layers": title["layers"] })).await;
    w.step(
        "promo.kfilm",
        "effect.setParam",
        json!({ "id": sound["id"], "effect": 0, "param": "level", "keys": sound["effects"][0]["level"]["keys"] }),
    )
    .await;
    w.step(
        "promo.kfilm",
        "sequence.settings",
        json!({ "id": seq["id"], "frameRate": seq["frameRate"], "width": seq["width"], "height": seq["height"] }),
    )
    .await;
    w.step("promo.kfilm", "clip.set", json!({ "ids": [clip["id"]], "name": clip["name"], "label": clip["label"], "enabled": clip["enabled"] })).await;
    let after = w.read("promo.kfilm").await;
    assert_eq!(after["sequences"], before["sequences"], "a read written back changes nothing");
    w.close().await;
}

/// A time read past 74 minutes (where a float multiplication of seconds misses ticks) and written
/// back is the same tick; a time written between frames lands on the nearest frame.
#[tokio::test(flavor = "multi_thread")]
async fn times_past_74_minutes_read_and_write_exactly() {
    let w = Workspace::new("long");
    w.ok("film_create", json!({ "path": "p.kfilm" })).await;
    let made = w.step("p.kfilm", "sequence.new", json!({ "name": "Long", "frameRate": { "numerator": 30000, "denominator": 1001 } })).await;
    let read = w.read("p.kfilm").await;
    let long = read["sequences"].as_array().unwrap().iter().find(|s| s["id"] == made["id"]).unwrap().clone();
    let v1 = long["tracks"].as_array().unwrap().iter().find(|t| t["label"] == "V1").unwrap()["id"].clone();
    let matte = w.step("p.kfilm", "item.newColorMatte", json!({ "color": { "rgb": "#204060" }, "duration": 9000 })).await["id"].clone();
    // Frame 143,856 at 29.97 fps is 4,799.9952 s (80 minutes), 1.219e15 ticks, past 2^50.
    let at = 143_856i64 * 1001 / 30;
    let written = json!(at as f64 / 1000.0);
    let placed = w.step("p.kfilm", "timeline.place", json!({ "item": matte, "track": v1, "start": written, "duration": 2 })).await;
    let start = placed["start"].clone();
    // Written back as read, it is the same start.
    let moved = w.step("p.kfilm", "timeline.move", json!({ "moves": [{ "id": placed["ids"][0], "start": start }] })).await;
    assert_eq!(moved["starts"][0], start, "{moved}");
    let tick = |seconds: &Value| -> i128 {
        let text = seconds.to_string();
        let (whole, fraction) = text.split_once('.').unwrap_or((&text, ""));
        let scale = 10i128.pow(fraction.len() as u32);
        let units: i128 = whole.parse::<i128>().unwrap() * scale + if fraction.is_empty() { 0 } else { fraction.parse::<i128>().unwrap() };
        (units * 254_016_000_000 + scale / 2) / scale
    };
    assert_eq!(tick(&start), 143_856i128 * 254_016_000_000 * 1001 / 30_000, "the start is frame 143,856 exactly: {start}");
    // Between two frames: the nearest one, and the answer says so.
    let between = w.step("p.kfilm", "timeline.move", json!({ "moves": [{ "id": placed["ids"][0], "start": 4800.01 }] })).await;
    assert_eq!(tick(&between["starts"][0]) % (254_016_000_000i128 * 1001 / 30_000), 0, "{between}");
    w.close().await;
}

// The corpus.

/// Each `.kfilm` of `conformance/`.
fn corpus() -> Vec<PathBuf> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance");
    let mut files: Vec<PathBuf> =
        std::fs::read_dir(dir).unwrap().filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|x| x == "kfilm")).collect();
    files.sort();
    files
}

#[tokio::test(flavor = "multi_thread")]
async fn two_runs_of_two_steps_with_basis_pass_on_the_corpus() {
    for file in corpus() {
        let name = file.file_name().unwrap().to_string_lossy().into_owned();
        let w = Workspace::new(&format!("corpus-{}", name.trim_end_matches(".kfilm")));
        w.put(&name, &std::fs::read(&file).unwrap());
        let seen = w.ok("film_inspect", json!({ "path": name })).await;
        let Some(seq) = seen["details"]["sequences"][0]["id"].as_str().map(str::to_owned) else {
            w.close().await;
            continue;
        };
        let mut basis = seen["revision"].clone();
        for round in 0..2 {
            let ran = w
                .ok(
                    "film_run",
                    json!({ "path": name, "basis": basis, "steps": [
                        { "command": "marker.add", "params": { "sequence": seq, "start": 0, "name": format!("Round {round}") } },
                        { "command": "sequence.settings", "params": { "id": seq, "name": format!("Checked {round}") } }
                    ] }),
                )
                .await;
            basis = ran["revision"].clone();
        }
        w.close().await;
    }
}

/// A project another program saved keeps every id it had after an agent's write, and gains none
/// but the agent's marker.
#[tokio::test(flavor = "multi_thread")]
async fn a_project_saved_elsewhere_keeps_its_ids_after_an_agents_write() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance/basic.kfilm");
    let w = Workspace::new("saved");
    w.put("basic.kfilm", &std::fs::read(&file).unwrap());
    let ids = |details: &Value| -> BTreeSet<String> {
        let mut found = BTreeSet::new();
        fn walk(v: &Value, found: &mut BTreeSet<String>) {
            match v {
                Value::Object(m) => {
                    if let Some(id) = m.get("id").and_then(Value::as_str) {
                        found.insert(id.to_owned());
                    }
                    m.values().for_each(|v| walk(v, found));
                }
                Value::Array(a) => a.iter().for_each(|v| walk(v, found)),
                _ => {}
            }
        }
        walk(details, &mut found);
        found
    };
    let before = w.read("basic.kfilm").await;
    let seq = before["sequences"][0]["id"].clone();
    let made = w.step("basic.kfilm", "marker.add", json!({ "sequence": seq, "start": 0 })).await;
    let after = w.read("basic.kfilm").await;
    let mut expected = ids(&before);
    expected.insert(made["id"].as_str().unwrap().to_owned());
    assert_eq!(ids(&after), expected);
    assert!(w.path("basic.kfilm").exists());
    w.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn host_exports_a_movie_without_changing_the_project() {
    let w = Workspace::new("movie");
    let path = "Edit.kfilm";
    w.ok("film_create", json!({"path":path})).await;
    let project = w.read(path).await;
    let sequence = project["sequences"][0]["id"].clone();
    for (name, label) in [("card.png", "V1"), ("music.wav", "A1")] {
        let item = w.step(path, "file.import", json!({"path":name})).await;
        w.step(path, "timeline.place", json!({"item":item["id"],"track":track(&project,label)["id"],"start":0,"duration":0.25})).await;
    }
    let saved = std::fs::read(w.path(path)).unwrap();
    w.put("Cut.mp4", b"keep");
    w.ok("film_export", json!({"path":path,"to":"Cut.mp4","options":{"sequence":sequence,"width":64,"height":36}})).await;
    assert_eq!(std::fs::read(w.path("Cut.mp4")).unwrap(), b"keep");
    let movie = std::fs::read(w.path("Cut 2.mp4")).unwrap();
    assert_eq!(&movie[4..8], b"ftyp");
    for tag in [b"avc1", b"mp4a", b"mdat"] {
        assert!(movie.windows(4).any(|bytes| bytes == tag));
    }
    w.refused("film_export", json!({"path":path,"to":"Bad.mp4","options":{"sequence":"sequence:999999"}})).await;
    w.refused("film_export", json!({"path":path,"to":"Bad.mp4","options":{"settings":{"path":"Other.mp4"}}})).await;
    w.refused_step(path, "file.export", json!({"format":"mp4","path":"Bad.mp4"})).await;
    assert!(!w.path("Bad.mp4").exists() && !w.path("Other.mp4").exists());
    assert_eq!(std::fs::read(w.path(path)).unwrap(), saved);
    w.close().await;
}

// Comments.

/// What `comment.list` answers names a thread's place the way every other command takes it: the clips and
/// the sequence by their typed ids, the time in seconds. Its anchor is one `comment.add` takes as it is read.
/// It gave the project's stored object ids and bare numbers, which no command takes, and ticks.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_names_its_clips_and_its_sequence_by_the_ids_every_command_takes() {
    let w = Workspace::new("comments");
    w.ok("film_create", json!({ "path": "p.kfilm" })).await;
    let read = w.read("p.kfilm").await;
    let (sequence, v1) = (read["sequences"][0]["id"].clone(), track(&read, "V1")["id"].clone());
    let red = w.step("p.kfilm", "item.newColorMatte", json!({ "color": { "rgb": "#FF0000" } })).await["id"].clone();
    let (mut clips, mut starts) = (Vec::new(), Vec::new());
    for start in [1, 5] {
        let placed = w.step("p.kfilm", "timeline.place", json!({ "item": red, "track": v1, "start": start, "duration": 2 })).await;
        clips.push(placed["ids"][0].clone());
        starts.push(placed["start"].as_f64().unwrap());
    }
    let at = |thread: &Value, seconds: f64| thread["time"].as_f64().is_some_and(|time| (time - seconds).abs() < 1e-6);
    let on_clips = json!({ "ids": clips });
    let at_time = json!({ "page": sequence, "time": 4 });
    w.step("p.kfilm", "comment.add", json!({ "anchor": on_clips, "body": "Both too dark?" })).await;
    w.step("p.kfilm", "comment.add", json!({ "anchor": at_time, "body": "A beat here" })).await;

    let listed = w.step("p.kfilm", "comment.list", json!({ "sequence": sequence })).await["threads"].clone();
    let said = |text: &str| listed.as_array().unwrap().iter().find(|thread| thread["comments"][0]["body"] == text).unwrap().clone();
    let (both, beat) = (said("Both too dark?"), said("A beat here"));
    assert_eq!((&both["anchor"]["ids"], &both["anchor"]["page"]), (&json!(clips), &sequence), "{both}");
    assert!(both["sequence"] == sequence && at(&both, starts[0]), "{both}");
    assert_eq!((&both["clips"], &both["clip"]), (&json!(clips), &clips[0]), "{both}");
    assert_eq!((&beat["anchor"]["page"], &beat["sequence"]), (&sequence, &sequence), "{beat}");
    assert!(at(&beat, 4.0), "{beat}");
    assert!(beat["anchor"].get("ids").is_none_or(|ids| ids == &json!([])), "{beat}");
    // Read, then written as it was read.
    for thread in [&both, &beat] {
        w.step("p.kfilm", "comment.add", json!({ "anchor": thread["anchor"], "body": "Again" })).await;
    }

    // A clip that is gone has no id to give; the thread stays on the other, then loses its place.
    w.step("p.kfilm", "edit.delete", json!({ "ids": [clips[0]] })).await;
    let thread = |listed: Value| listed["threads"].as_array().unwrap().iter().find(|thread| thread["id"] == both["id"]).unwrap().clone();
    let one = thread(w.step("p.kfilm", "comment.list", json!({})).await);
    assert!(one["anchor"]["ids"] == json!([clips[1]]) && at(&one, starts[1]), "{one}");
    w.step("p.kfilm", "edit.delete", json!({ "ids": [clips[1]] })).await;
    let gone = thread(w.step("p.kfilm", "comment.list", json!({})).await);
    assert_eq!((&gone["orphaned"], &gone["anchor"]["ids"], &gone["anchor"]["page"]), (&json!(true), &json!([]), &sequence), "{gone}");

    assert_eq!(w.step("p.kfilm", "comment.resolve", json!({ "id": both["id"] })).await, json!({}));
    let refused = w.refused_step("p.kfilm", "comment.list", json!({ "sequence": 1 })).await;
    assert!(refused.contains("sequence"), "{refused}");
    w.close().await;
}

/// The comment commands mark what a call has to give, and a call without it is refused by its name.
#[tokio::test(flavor = "multi_thread")]
async fn the_comment_commands_mark_what_a_call_has_to_give() {
    let w = Workspace::new("comments-required");
    w.ok("film_create", json!({ "path": "p.kfilm" })).await;
    for (command, needs) in [
        ("comment.add", &["anchor", "body"][..]),
        ("comment.reply", &["id", "body"][..]),
        ("comment.edit", &["id", "body"][..]),
        ("comment.resolve", &["id"][..]),
        ("comment.move", &["id", "anchor"][..]),
        ("comment.delete", &["id"][..]),
        ("comment.list", &[][..]),
    ] {
        let listed = w.ok("film_commands", json!({ "path": "p.kfilm", "query": command, "detail": true })).await;
        let entry =
            listed["commands"].as_array().unwrap().iter().find(|entry| entry["id"] == command).unwrap_or_else(|| panic!("{command}: {listed}"));
        let marked: BTreeSet<&str> = entry["params"]["required"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        assert_eq!(marked, needs.iter().copied().collect(), "{command}: {entry}");
        if let Some(first) = needs.first() {
            let refused = w.refused_step("p.kfilm", command, json!({})).await;
            assert!(needs.iter().any(|name| refused.contains(name)), "{command} without `{first}`: {refused}");
        }
    }
    w.close().await;
}
