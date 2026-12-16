//! Writes the projects the repository keeps besides the conformance fixtures (`checks.rs`) and the
//! editor's sample (`web/scripts/sample.mjs`), each made with the kit's own commands or, for the
//! model's fixture, on the project model and encoded by the kit's own format code:
//!
//! - `cases/film.agent.act/trim-frames/input/edit.kfilm` and
//!   `cases/film.agent.draft/red-matte/input/edit.kfilm`: the conformance project `basic.kfilm`
//!   (one 2 s colour matte on Video 1, 640x360);
//! - `cases/film.agent.observe/gap-in-out/input/cut.kfilm` and
//!   `cases/film.agent.recover/close-gap/input/cut.kfilm`: `check-gap.kfilm` (two 2 s mattes with
//!   a gap between them);
//! - `cases/film.agent.context/two-sequences-one-run/input/edit.kfilm`: two 24 fps sequences,
//!   "Other" (item 14: a green matte 0-3 s on V1) and "Main" (item 23: a red matte 0-2 s and a blue
//!   one 2-4 s on V1);
//! - `crates/kdm/kdm-model/tests/fixtures/edit.kfilm`: "Legacy Edit", a sequence "Assembly"
//!   (item 21) cutting the demo footage `Ocean_Sunset.mp4` (item 5, in the bin "Footage") from
//!   0.959 s for 4.963 s on V1 (clip 29) and A1 (clip 30, its volume at -8 dB), with the comment
//!   marker "Open" (id 800000).
//!
//! `bindings/wasm/tests/inputs.rs` checks that the committed files are these projects.
//!
//! `cargo run -p kition-film-kit --example inputs -- .` (from the repository root)

use kition_film_engine::demo::add_generator;
use kition_film_engine::project::{
    BinEntry, ClipId, ItemId, Label, Marker, MarkerId, MarkerKind, ParamValue, Project, SequenceSettings, TrackId, TrackKind,
};
use kition_film_engine::time::{Tick, TimeRange};
use kition_film_kit::FilmDocument;
use kition_kit::KitDocument;
use serde_json::{Value, json};

fn run(doc: &mut FilmDocument, command: &str, params: Value) -> Result<Value, String> {
    doc.execute(command, params).map_err(|error| format!("{command}: {error}"))
}

/// A colour matte of `seconds`, placed on V1 at `at` seconds.
fn matte(doc: &mut FilmDocument, color: &str, seconds: f64, at: f64) -> Result<(), String> {
    let item = run(doc, "item.newColorMatte", json!({ "color": { "rgb": color }, "duration": Tick::from_seconds_f64(seconds).0 }))?;
    run(doc, "timeline.place", json!({ "item": item["item"], "track": "V1", "time": Tick::from_seconds_f64(at).0 }))?;
    Ok(())
}

/// `basic.kfilm` of the conformance fixtures: one matte on Video 1.
pub fn basic() -> Result<FilmDocument, String> {
    let mut doc = FilmDocument::create("film.kfilm", 640, 360)?;
    matte(&mut doc, "#1f4e8c", 2.0, 0.0)?;
    Ok(doc)
}

/// `check-gap.kfilm` of the conformance fixtures: two mattes with a gap between them.
pub fn gap() -> Result<FilmDocument, String> {
    let mut doc = FilmDocument::create("film.kfilm", 640, 360)?;
    matte(&mut doc, "#1f4e8c", 2.0, 0.0)?;
    matte(&mut doc, "#c0392b", 2.0, 3.0)?;
    Ok(doc)
}

/// Two 24 fps sequences, "Other" (a green matte 0-3 s) and "Main" (a red matte 0-2 s, a blue one
/// 2-4 s), as `film.agent.context/two-sequences-one-run` names them (items 14 and 23).
pub fn two_sequences() -> Result<FilmDocument, String> {
    let mut doc = FilmDocument::create("edit.kfilm", 320, 180)?;
    run(&mut doc, "sequence.new", json!({ "name": "Other", "width": 320, "height": 180, "fps": 24 }))?;
    matte(&mut doc, "#00ff00", 3.0, 0.0)?;
    run(&mut doc, "sequence.new", json!({ "name": "Main", "width": 320, "height": 180, "fps": 24 }))?;
    matte(&mut doc, "#ff0000", 2.0, 0.0)?;
    matte(&mut doc, "#0000ff", 2.0, 2.0)?;
    Ok(doc)
}

/// "Legacy Edit", the model's fixture, on the project model with the ids its tests name.
pub fn legacy_edit() -> Result<Project, String> {
    let pool = kition_film_engine::MediaPool::default();
    let mut p = Project::new("Legacy Edit");
    let footage = p.add_bin("Footage", None);
    p.next_id = 5;
    let source = kition_media_source::generators::GeneratorSource::demo(kition_media_source::DemoScene::OceanSunset);
    let media = add_generator(&mut p, &pool, source, "Ocean_Sunset.mp4", Label::Iris, Some(footage));
    let settings = SequenceSettings::default();
    let rate = settings.frame_rate;
    let made = p.new_sequence("Assembly", settings, 1, 1, None);
    // The sequence is item 21, its tracks 15 and 18, its clips 29 and 30.
    let mut item = p.items.remove(&made).ok_or("no sequence")?;
    item.id = ItemId(21);
    for entry in &mut p.root.children {
        if matches!(entry, BinEntry::Item(id) if *id == made) {
            *entry = BinEntry::Item(ItemId(21));
        }
    }
    p.items.insert(ItemId(21), item);
    let source = TimeRange { start: Tick(243_675_432_000), duration: Tick(1_260_755_496_000) };
    let mut video = p.make_track_item(media, TrackKind::Video, Tick::ZERO, source, rate).ok_or("no video clip")?;
    video.id = ClipId(29);
    // The Motion points the file holds as numbers: the frame's and the footage's centre.
    for effect in &mut video.effects {
        kition_film_engine::project::resolve_auto_points(effect, (1920, 1080), (1920, 1080));
    }
    let mut audio = p.make_track_item(media, TrackKind::Audio, Tick::ZERO, source, rate).ok_or("no audio clip")?;
    audio.id = ClipId(30);
    if let Some(level) = audio.effects.iter_mut().find(|effect| effect.effect == "volume").and_then(|effect| effect.params.get_mut("level")) {
        level.value = ParamValue::Float(-8.0);
    }
    let q = p.sequence_mut(ItemId(21)).ok_or("no sequence")?;
    q.video_tracks[0].id = TrackId(15);
    q.audio_tracks[0].id = TrackId(18);
    q.video_tracks[0].items.push(video);
    q.audio_tracks[0].items.push(audio);
    q.markers.push(Marker {
        id: MarkerId(800_000),
        start: Tick::ZERO,
        duration: Tick::ZERO,
        name: "Open".into(),
        comment: String::new(),
        kind: MarkerKind::Comment,
        color: Label::Green,
    });
    p.next_id = 800_001;
    Ok(p)
}

/// Every file this example writes, by path from the repository root.
pub fn files() -> Result<Vec<(&'static str, Vec<u8>)>, String> {
    let basic = basic()?.save(None)?;
    let gap = gap()?.save(None)?;
    Ok(vec![
        ("cases/film.agent.act/trim-frames/input/edit.kfilm", basic.clone()),
        ("cases/film.agent.draft/red-matte/input/edit.kfilm", basic),
        ("cases/film.agent.observe/gap-in-out/input/cut.kfilm", gap.clone()),
        ("cases/film.agent.recover/close-gap/input/cut.kfilm", gap),
        ("cases/film.agent.context/two-sequences-one-run/input/edit.kfilm", two_sequences()?.save(None)?),
        ("crates/kdm/kdm-model/tests/fixtures/edit.kfilm", kdm_model::file::encode(&legacy_edit()?)),
    ])
}

#[allow(dead_code)]
fn main() -> Result<(), String> {
    let root = std::path::PathBuf::from(std::env::args().nth(1).ok_or("usage: inputs <repository root>")?);
    for (path, bytes) in files()? {
        if bytes.is_empty() {
            return Err(format!("{path}: the project does not encode"));
        }
        std::fs::write(root.join(path), bytes).map_err(|error| format!("{path}: {error}"))?;
        println!("wrote {path}");
    }
    Ok(())
}
