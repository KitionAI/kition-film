//! An AAF document may carry its sounds. In the kit they become files the host writes beside the
//! project before the document is imported, so the clips still sound once the project is open
//! again; a document whose sounds nobody wrote is not imported.

use kition_film_kit::FilmDocument;
use kition_kit::KitDocument;
use serde_json::json;

/// One second of a tone: 16-bit mono at 48 kHz.
fn tone_wav() -> Vec<u8> {
    let rate = 48_000u32;
    let data: Vec<u8> =
        (0..rate).flat_map(|i| (((i as f32 * 440.0 * std::f32::consts::TAU / rate as f32).sin() * 12_000.0) as i16).to_le_bytes()).collect();
    let mut wav = b"RIFF".to_vec();
    wav.extend((36 + data.len() as u32).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend(1u16.to_le_bytes());
    wav.extend(1u16.to_le_bytes());
    wav.extend(rate.to_le_bytes());
    wav.extend((rate * 2).to_le_bytes());
    wav.extend(2u16.to_le_bytes());
    wav.extend(16u16.to_le_bytes());
    wav.extend(b"data");
    wav.extend((data.len() as u32).to_le_bytes());
    wav.extend(data);
    wav
}

/// The lent folder is the process's, so one test holds the whole story.
#[test]
fn the_sounds_an_aaf_carries_are_files_beside_the_project() {
    let dir = std::env::temp_dir().join(format!("kition-film-carried-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("tone.wav"), tone_wav()).unwrap();
    kition_kit::host::set_root(Some(dir.clone()));

    let mut source = FilmDocument::create("Source.kfilm", 64, 36).unwrap();
    let tone = source.execute("file.import", json!({ "paths": ["tone.wav"] })).unwrap();
    source.execute("timeline.place", json!({ "item": tone["items"][0], "track": "A1", "time": 0 })).unwrap();
    let written = source.execute("file.export", json!({ "format": "aaf", "audioMedia": "embedded" })).unwrap();
    std::fs::write(dir.join("Cut.aaf"), source.take_output(written["outputs"][0]["id"].as_str().unwrap(), None).unwrap()).unwrap();

    // Nobody wrote the sounds: nothing of the document is imported.
    let mut doc = FilmDocument::create("Edit.kfilm", 64, 36).unwrap();
    let before = doc.inspect().unwrap()["project"].clone();
    let refused = doc.execute("file.import", json!({ "paths": ["Cut.aaf"] })).expect_err("its sounds are no files yet");
    assert!(refused.contains("sound file(s) it carries were not written beside the project"), "{refused}");
    assert_eq!(doc.inspect().unwrap()["project"], before);

    // The host writes them, under names of its own, and the items name those files.
    let sounds = doc.carried_sounds("Cut.aaf").unwrap();
    assert_eq!(sounds.len(), 1, "{sounds:?}");
    assert_eq!((sounds[0].suggested_name.starts_with("Cut "), sounds[0].mime.as_str()), (true, "audio/wav"), "{sounds:?}");
    let file = "Cut tone (2).wav";
    std::fs::write(dir.join(file), doc.take_output(&sounds[0].id, None).unwrap()).unwrap();
    doc.sounds_written("Cut.aaf", vec![file.to_owned()]);
    let answer = doc.execute("file.import", json!({ "paths": ["Cut.aaf"] })).unwrap();
    assert_eq!(answer["documents"][0]["linkedMedia"], 1, "{answer}");
    assert_eq!(answer["documents"][0]["offlineMedia"], json!([]), "{answer}");
    assert!(doc.links_of().to_string().contains(file), "{}", doc.links_of());

    // Saved and opened again, the clip is heard.
    let saved = doc.save(None).unwrap();
    let mut again = FilmDocument::open("Edit.kfilm", &saved).unwrap();
    let sequence = answer["sequences"][0].clone();
    again.execute("sequence.open", json!({ "id": sequence })).unwrap();
    let heard = again.audio(0.25, 4_800).unwrap();
    assert!(heard.iter().any(|sample| sample.abs() > 0.05), "the sound the document carried");

    // The names are used once, and any other file carries none.
    assert!(doc.execute("file.import", json!({ "paths": ["Cut.aaf"] })).is_err());
    assert!(doc.carried_sounds("tone.wav").unwrap().is_empty());
    kition_kit::host::set_root(None);
    let _ = std::fs::remove_dir_all(dir);
}
