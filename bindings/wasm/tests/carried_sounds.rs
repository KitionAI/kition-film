//! An AAF document may carry its sounds. In the kit they become files the host writes beside the
//! project before the document is imported, so the clips still sound once the project is open
//! again; a document whose sounds nobody wrote is not imported.

use kition_film_kit::FilmDocument;
use kition_kit::KitDocument;
use serde_json::json;

/// `seconds` of a tone of `hz`: 16-bit mono at 48 kHz.
fn tone_wav(hz: f32, seconds: u32) -> Vec<u8> {
    let rate = 48_000u32;
    let data: Vec<u8> =
        (0..rate * seconds).flat_map(|i| (((i as f32 * hz * std::f32::consts::TAU / rate as f32).sin() * 12_000.0) as i16).to_le_bytes()).collect();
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

/// An AAF document that carries one second of that tone, played at the start of its sequence.
fn aaf_with_tone(dir: &std::path::Path, hz: f32) -> Vec<u8> {
    aaf_with(dir, &tone_wav(hz, 1))
}

/// An AAF document that carries the sound `wav`, played at the start of its sequence.
fn aaf_with(dir: &std::path::Path, wav: &[u8]) -> Vec<u8> {
    std::fs::write(dir.join("tone.wav"), wav).unwrap();
    let mut source = FilmDocument::create("Source.kfilm", 64, 36).unwrap();
    let tone = source.execute("file.import", json!({ "paths": ["tone.wav"] })).unwrap();
    source.execute("timeline.place", json!({ "item": tone["items"][0], "track": "A1", "time": 0 })).unwrap();
    let written = source.execute("file.export", json!({ "format": "aaf", "audioMedia": "embedded" })).unwrap();
    source.take_output(written["outputs"][0]["id"].as_str().unwrap(), None).unwrap()
}

/// The lent folder is the process's, so one test holds the whole story.
#[test]
fn the_sounds_an_aaf_carries_are_files_beside_the_project() {
    let dir = std::env::temp_dir().join(format!("kition-film-carried-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    kition_kit::host::set_root(Some(dir.clone()));
    std::fs::write(dir.join("Cut.aaf"), aaf_with_tone(&dir, 440.0)).unwrap();

    // Nobody wrote the sounds: nothing of the document is imported, by any command that would.
    let mut doc = FilmDocument::create("Edit.kfilm", 64, 36).unwrap();
    let before = doc.inspect().unwrap()["project"].clone();
    for (command, params) in [
        ("file.import", json!({ "paths": ["Cut.aaf"] })),
        ("file.importAaf", json!({ "path": "Cut.aaf" })),
        ("mediaBrowser.import", json!({ "paths": ["Cut.aaf"] })),
    ] {
        let refused = doc.execute(command, params).expect_err("its sounds are no files yet");
        assert!(refused.contains("sound file(s) it carries were not written beside the project"), "{command}: {refused}");
        assert!(refused.contains("import it with File > Import"), "{command}: {refused}");
    }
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

    // The names are used once.
    assert!(doc.execute("file.import", json!({ "paths": ["Cut.aaf"] })).is_err());

    // Another edit is saved under the same name while the sound of this one is written: its clip
    // would play this one's sound, of the same length, so nothing of it comes in.
    doc.sounds_written("Cut.aaf", vec![file.to_owned()]);
    std::fs::write(dir.join("Cut.aaf"), aaf_with_tone(&dir, 880.0)).unwrap();
    let before = doc.inspect().unwrap()["project"].clone();
    let refused = doc.execute("file.import", json!({ "paths": ["Cut.aaf"] })).expect_err("the sound of another edit");
    assert!(refused.contains("it changed while it was imported"), "{refused}");
    assert_eq!(doc.inspect().unwrap()["project"], before);
    let sounds = doc.carried_sounds("Cut.aaf").unwrap();
    std::fs::write(dir.join("Cut tone (3).wav"), doc.take_output(&sounds[0].id, None).unwrap()).unwrap();
    doc.sounds_written("Cut.aaf", vec!["Cut tone (3).wav".to_owned()]);
    doc.execute("file.import", json!({ "paths": ["Cut.aaf"] })).unwrap();

    // Another edit is saved under that name once the sound of this one is written: what comes in is
    // the edit it was taken out of, so the file was not written for nothing.
    let sounds = doc.carried_sounds("Cut.aaf").unwrap();
    std::fs::write(dir.join("Cut tone (4).wav"), doc.take_output(&sounds[0].id, None).unwrap()).unwrap();
    doc.sounds_written("Cut.aaf", vec!["Cut tone (4).wav".to_owned()]);
    std::fs::write(dir.join("Cut.aaf"), aaf_with_tone(&dir, 440.0)).unwrap();
    let answer = doc.execute("file.import", json!({ "paths": ["Cut.aaf"] })).unwrap();
    assert_eq!(answer["documents"][0]["linkedMedia"], 1, "{answer}");
    assert!(doc.links_of().to_string().contains("Cut tone (4).wav"), "{}", doc.links_of());

    // An import that did not come through is asked again: the sound is written already.
    let sounds = doc.carried_sounds("Cut.aaf").unwrap();
    std::fs::write(dir.join("Cut tone (5).wav"), doc.take_output(&sounds[0].id, None).unwrap()).unwrap();
    doc.sounds_written("Cut.aaf", vec!["Cut tone (5).wav".to_owned()]);
    doc.execute("file.import", json!({ "paths": ["Cut.aaf"], "nowhere": 1 })).expect_err("no such parameter");
    assert!(doc.carried_sounds("Cut.aaf").unwrap().is_empty());
    doc.execute("file.import", json!({ "paths": ["Cut.aaf"] })).unwrap();
    assert!(doc.links_of().to_string().contains("Cut tone (5).wav"), "{}", doc.links_of());
    // Once it did, they are the document's again, and a file that is not its sound is refused.
    let sounds = doc.carried_sounds("Cut.aaf").unwrap();
    assert_eq!(sounds.len(), 1, "{sounds:?}");
    doc.sounds_written("Cut.aaf", vec!["Cut tone (4).wav".to_owned()]);
    doc.execute("file.import", json!({ "paths": ["Cut.aaf"] })).expect_err("the sound of another edit");

    // What was read for an import belongs to that import. The document is gone when it is asked for
    // again, or is another file by then: nothing of the one that was read comes in.
    let begin = |doc: &mut FilmDocument, file: &str| {
        std::fs::write(dir.join("Cut.aaf"), aaf_with_tone(&dir, 440.0)).unwrap();
        let sounds = doc.carried_sounds("Cut.aaf").unwrap();
        std::fs::write(dir.join(file), doc.take_output(&sounds[0].id, None).unwrap()).unwrap();
        doc.sounds_written("Cut.aaf", vec![file.to_owned()]);
    };
    begin(&mut doc, "Cut tone (6).wav");
    let before = doc.inspect().unwrap()["project"].clone();
    std::fs::remove_file(dir.join("Cut.aaf")).unwrap();
    doc.carried_sounds("Cut.aaf").expect_err("no such file");
    doc.execute("file.import", json!({ "paths": ["Cut.aaf"] })).expect_err("no such file");
    begin(&mut doc, "Cut tone (7).wav");
    std::fs::write(dir.join("Cut.aaf"), "a note").unwrap();
    assert!(doc.carried_sounds("Cut.aaf").unwrap().is_empty());
    doc.execute("file.import", json!({ "paths": ["Cut.aaf"] })).expect_err("no document");
    // Nor by a command that is not that import: it reads the file.
    begin(&mut doc, "Cut tone (8).wav");
    std::fs::remove_file(dir.join("Cut.aaf")).unwrap();
    doc.execute("file.importAaf", json!({ "path": "Cut.aaf" })).expect_err("no such file");
    assert_eq!(doc.inspect().unwrap()["project"], before);

    // A take that begins and ends like the document's sound, and differs in between, is another one.
    std::fs::write(dir.join("Cut.aaf"), aaf_with(&dir, &tone_wav(440.0, 30))).unwrap();
    let sounds = doc.carried_sounds("Cut.aaf").unwrap();
    let mut take = doc.take_output(&sounds[0].id, None).unwrap();
    let middle = take.len() / 2;
    assert!(middle > 1 << 20, "past what the ends of a file say of it");
    take[middle] ^= 1;
    std::fs::write(dir.join("Cut tone (9).wav"), &take).unwrap();
    doc.sounds_written("Cut.aaf", vec!["Cut tone (9).wav".to_owned()]);
    let refused = doc.execute("file.import", json!({ "paths": ["Cut.aaf"] })).expect_err("another take");
    assert!(refused.contains("it changed while it was imported"), "{refused}");
    assert_eq!(doc.inspect().unwrap()["project"], before);

    // Any other file carries none.
    assert!(doc.carried_sounds("tone.wav").unwrap().is_empty());
    kition_kit::host::set_root(None);
    let _ = std::fs::remove_dir_all(dir);
}
