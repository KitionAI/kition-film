//! A project file opens: the edit in `tests/fixtures/edit.kfilm` (the `.kfilm` container, schema
//! version 1). Every project file the repository commits (conformance, case inputs, the editor's
//! sample) is exactly what the writer writes.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, clippy::unreachable)]

use kdm_model::file::{decode, encode, open_file, save_file};
use kition_film_project::{ClipId, ItemId, ItemKind, Project};
use kition_media_time::Tick;

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name)).unwrap()
}

#[test]
fn the_fixture_loads() {
    let l = decode(&fixture("edit.kfilm")).unwrap();
    assert_eq!(l.schema_version, 1);
    let p = &l.project;
    assert_eq!(p.name, "Legacy Edit");
    // The container keeps no counter: it is the first id past every id the project holds (a
    // marker is 800000). Owner approved 2026-12-03 (was the stored 48 of the JSON layout).
    assert_eq!(p.next_id, 800_001);
    let media = p.item(ItemId(5)).unwrap();
    assert_eq!(media.name, "Ocean_Sunset.mp4");
    assert!(media.metadata.is_empty());
    let seq = p.sequence(ItemId(21)).unwrap();
    assert_eq!(seq.video_tracks.len(), 1);
    assert_eq!(seq.audio_tracks.len(), 1);
    assert_eq!(seq.markers.len(), 1);
    let clip = &seq.video_tracks[0].items[0];
    assert_eq!(clip.id, ClipId(29));
    assert_eq!(clip.source_in, Tick(243_675_432_000));
    assert!(!clip.reverse && clip.link.is_none() && clip.gain == 0.0 && !clip.scale_to_frame);
    assert_eq!(clip.effects.len(), 3);
    assert!(seq.audio_tracks[0].effects.is_empty());
    seq.check().unwrap();
    // resaved, losslessly
    let again = decode(&encode(p)).unwrap();
    assert_eq!(&again.project, p);
}

/// A media file's audio streams (`audioStreams`, a list) and an audio clip's stream (`audioStream`)
/// read as stored and save back unchanged. (A single `audio` stream is refused:
/// [`earlier_stored_forms_are_refused`].)
#[test]
fn media_audio_streams_and_a_clips_stream_read_back() {
    let p = decode(&fixture("edit.kfilm")).unwrap().project;
    let media = p.item(ItemId(5)).unwrap().as_media().unwrap();
    assert_eq!(media.info.audio_streams.len(), 1);
    assert!(media.info.has_audio());
    let clip = &p.sequence(ItemId(21)).unwrap().audio_tracks[0].items[0];
    assert_eq!(clip.audio_stream, 0);
    let again = decode(&encode(&p)).unwrap();
    assert_eq!(again.project.item(ItemId(5)).unwrap().as_media().unwrap().info.audio_streams, media.info.audio_streams);
}

/// Out-of-range audio stream data is repaired on load, never a reason to refuse the project.
#[test]
fn hostile_audio_stream_counts_and_indices_are_repaired_not_rejected() {
    let mut p = decode(&fixture("edit.kfilm")).unwrap().project;
    let seq = ItemId(21);
    for bad in [kition_media_source::MAX_AUDIO_STREAMS, usize::MAX] {
        p.sequence_mut(seq).unwrap().audio_tracks[0].items[0].audio_stream = bad;
        let loaded = decode(&encode(&p)).unwrap().project;
        assert_eq!(loaded.sequence(seq).unwrap().audio_tracks[0].items[0].audio_stream, 0);
    }
    p.sequence_mut(seq).unwrap().audio_tracks[0].items[0].audio_stream = kition_media_source::MAX_AUDIO_STREAMS - 1;
    let loaded = decode(&encode(&p)).unwrap().project;
    assert_eq!(loaded.sequence(seq).unwrap().audio_tracks[0].items[0].audio_stream, kition_media_source::MAX_AUDIO_STREAMS - 1, "in range: kept");
    let media = p.item_mut(ItemId(5)).unwrap().as_media_mut().unwrap();
    let stream = media.info.audio_streams[0].clone();
    media.info.audio_streams.resize(kition_media_source::MAX_AUDIO_STREAMS + 1, stream);
    let loaded = decode(&encode(&p)).unwrap().project;
    assert_eq!(loaded.item(ItemId(5)).unwrap().as_media().unwrap().info.audio_streams.len(), kition_media_source::MAX_AUDIO_STREAMS);
}

/// Build a project with `n` clips (half video, half linked audio) on 4+4 tracks.
pub fn big_project(n: usize) -> Project {
    let mut p = decode(&fixture("edit.kfilm")).unwrap().project;
    let seq_id = ItemId(21);
    let mut next = 1_000_000u64;
    let seq = match &mut p.items.get_mut(&seq_id).unwrap().kind {
        ItemKind::Sequence(s) => s,
        _ => unreachable!(),
    };
    let v0 = seq.video_tracks[0].items[0].clone();
    let a0 = seq.audio_tracks[0].items[0].clone();
    for t in seq.video_tracks.iter_mut().chain(seq.audio_tracks.iter_mut()) {
        t.items.clear();
    }
    let mut vt = seq.video_tracks[0].clone();
    let mut at = seq.audio_tracks[0].clone();
    for k in 1..4 {
        vt.id = kition_film_project::TrackId(500 + k);
        vt.name = format!("Video {}", k + 1);
        seq.video_tracks.push(vt.clone());
        at.id = kition_film_project::TrackId(600 + k);
        at.name = format!("Audio {}", k + 1);
        seq.audio_tracks.push(at.clone());
    }
    let dur = Tick(254_016_000_000); // 1 s each
    for i in 0..n / 2 {
        let track = i % 4;
        let slot = (i / 4) as i64;
        let mut v = v0.clone();
        v.id = ClipId(next);
        v.start = Tick(dur.0 * slot);
        v.duration = dur;
        v.link = Some(next);
        let mut a = a0.clone();
        a.id = ClipId(next + 1);
        a.start = v.start;
        a.duration = dur;
        a.link = Some(next);
        next += 2;
        seq.video_tracks[track].items.push(v);
        seq.audio_tracks[track].items.push(a);
    }
    p.next_id = next;
    p
}

#[test]
fn large_project_roundtrip_and_timing() {
    let p = big_project(2000);
    let clips: usize = p.sequence(ItemId(21)).unwrap().all_tracks().map(|t| t.items.len()).sum();
    assert_eq!(clips, 2000);
    let reps = 5;
    let t0 = std::time::Instant::now();
    let mut compact = Vec::new();
    for _ in 0..reps {
        compact = encode(&p);
    }
    let compact_ms = t0.elapsed().as_secs_f64() * 1000.0 / reps as f64;
    let t0 = std::time::Instant::now();
    let back = decode(&compact).unwrap();
    let decode_ms = t0.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(back.project, p);
    let t0 = std::time::Instant::now();
    let dir = std::env::temp_dir().join(format!("kition-film-big-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    kition_film_format::atomic_write(&dir.join("big.kfilm"), &compact).unwrap();
    let write_ms = t0.elapsed().as_secs_f64() * 1000.0;
    std::fs::remove_dir_all(&dir).unwrap();
    println!(
        "2000-clip project: {:.1} KB in {compact_ms:.2} ms, decode {decode_ms:.2} ms, atomic write+fsync {write_ms:.2} ms",
        compact.len() as f64 / 1024.0
    );
}

/// A transcript is kept in the file.
#[test]
fn transcripts_round_trip() {
    let mut p = decode(&fixture("edit.kfilm")).unwrap().project;
    let mut t = kition_film_project::Transcript { language: "en".into(), source: "manual".into(), ..Default::default() };
    t.words.push(kition_film_project::Word::new("Hello", Tick(0), Tick(1000)));
    t.words[0].speaker = Some(0);
    t.normalize();
    p.transcripts.insert(ItemId(5), std::sync::Arc::new(t));
    let again = decode(&encode(&p)).unwrap();
    assert_eq!(again.project, p);
    assert_eq!(again.project.transcripts[&ItemId(5)].speakers[0].name, "Speaker 1");
}

/// The `.kfilm` files under `dir` (and its sub-folders, to a bounded depth).
fn project_files(dir: &std::path::Path, depth: usize, out: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() && depth > 0 {
            project_files(&path, depth - 1, out);
        } else if path.extension().is_some_and(|e| e == "kfilm") {
            out.push(path);
        }
    }
}

/// Every committed project file (conformance, case inputs, the editor's sample) reads and is
/// written back as the same bytes: the `.kfilm` container (`mimetype`, `meta.json`, `content.json`,
/// no writer name, no view), as the writer makes it.
#[test]
fn every_committed_project_file_is_what_the_writer_writes() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let mut files = Vec::new();
    project_files(&root.join("conformance"), 0, &mut files);
    project_files(&root.join("cases"), 4, &mut files);
    project_files(&root.join("web/public/sample/films"), 0, &mut files);
    assert!(files.len() >= 16, "the committed project files: {files:?}");
    let mut differ = Vec::new();
    for path in files {
        let bytes = std::fs::read(&path).unwrap();
        assert!(kition_film_format::container::is_container(&bytes), "{}", path.display());
        let parts = kition_film_format::container::read(&bytes).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert!(parts.extra.iter().all(|(name, _)| name.starts_with("assets/")), "{}: only the known entries", path.display());
        let opened = open_file(&bytes).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let written = save_file(&opened.session, Some(&opened.base)).unwrap();
        if written != bytes {
            differ.push(format!("{}: written back, the bytes differ", path.display()));
        }
    }
    assert!(differ.is_empty(), "{}", differ.join("\n"));
}

/// A frame rate is stored as `kdm.FrameRate`, `{"numerator": n, "denominator": d}`: a file whose
/// sequence stores it as `{"num": n, "den": d}` does not open, and the error names the member.
#[test]
fn a_frame_rate_stored_as_num_and_den_is_refused() {
    let mut parts = kition_film_format::container::read(&fixture("edit.kfilm")).unwrap();
    let content = String::from_utf8(parts.content.clone()).unwrap();
    let current = "\"dropFrame\":false,\"frameRate\":{\"denominator\":1001,\"numerator\":24000}";
    assert!(content.contains(current), "the fixture's sequence stores its frame rate in the current form");
    parts.content = content.replacen(current, "\"dropFrame\":false,\"frameRate\":{\"den\":1001,\"num\":24000}", 1).into_bytes();
    let error = open_file(&kition_film_format::container::write(&parts).unwrap()).err().expect("a frame rate {num, den} is refused");
    assert!(error.to_string().contains("numerator"), "{error}");
}

/// `bytes` forked as the editor (`fork_file`) and the headless executable (`file.fork`) fork a
/// `.kfilm`.
fn fork(bytes: &[u8]) -> Result<Vec<u8>, String> {
    kition_kit::session::fork_embedded(
        bytes,
        <kdm_model::FilmModel as kition_kit::session::KitModel>::schema(),
        kdm_model::file::embedded_kdm_state,
        kdm_model::file::replace_kdm_state,
    )
}

/// The fixture with the first `current` text replaced by `earlier`, opened: the error, which it
/// must give. A fork of that file is refused too.
fn refused(current: &str, earlier: &str) -> String {
    let mut parts = kition_film_format::container::read(&fixture("edit.kfilm")).unwrap();
    let content = String::from_utf8(parts.content.clone()).unwrap();
    assert!(content.contains(current), "the fixture holds {current}");
    parts.content = content.replacen(current, earlier, 1).into_bytes();
    let bytes = kition_film_format::container::write(&parts).unwrap();
    assert!(fork(&bytes).is_err(), "a fork of a file holding {earlier} is refused");
    open_file(&bytes).err().unwrap_or_else(|| panic!("{earlier} is refused")).to_string()
}

/// A file in the current form forks; the fork opens.
#[test]
fn the_fixture_forks() {
    let forked = fork(&fixture("edit.kfilm")).unwrap();
    assert_eq!(open_file(&forked).unwrap().project.name, "Legacy Edit");
}

/// Every value is read in the one form the writer writes; a file holding a form an earlier release
/// wrote does not open, and the error names what is wrong.
#[test]
fn earlier_stored_forms_are_refused() {
    // a media item's import order, once `created`
    let e = refused("\"importOrder\":5", "\"created\":5");
    assert!(e.contains("importOrder"), "{e}");
    // a media file's video frame rate and pixel aspect ratio as {num, den}
    let e =
        refused("\"frameRate\":{\"denominator\":1001,\"numerator\":24000},\"hasAlpha\"", "\"frameRate\":{\"den\":1001,\"num\":24000},\"hasAlpha\"");
    assert!(e.contains("numerator"), "{e}");
    let e = refused("\"par\":{\"denominator\":1,\"numerator\":1}", "\"par\":{\"den\":1,\"num\":1}");
    assert!(e.contains("numerator"), "{e}");
    // an interpretation's frame rate as {num, den}
    let e = refused("\"interpret\":{\"ignoreAlpha\":false", "\"interpret\":{\"frameRate\":{\"den\":1,\"num\":25},\"ignoreAlpha\":false");
    assert!(e.contains("numerator"), "{e}");
    // a safe-area margin as a percentage of the frame
    let e = refused("\"titleSafe\":{\"horizontal\":0.2,\"vertical\":0.2}", "\"titleSafe\":{\"horizontal\":20,\"vertical\":20}");
    assert!(e.contains("0.5"), "{e}");
    // a pair or a margin as an array of its values
    let e = refused("\"actionSafe\":{\"horizontal\":0.1,\"vertical\":0.1}", "\"actionSafe\":[0.1,0.1]");
    assert!(e.contains("object"), "{e}");
    // a pixel aspect ratio as an array of its values (a media file's, a sequence's)
    let e = refused("\"par\":{\"denominator\":1,\"numerator\":1},\"pixelFormat\"", "\"par\":[1,1],\"pixelFormat\"");
    assert!(e.contains("numerator"), "{e}");
    let e = refused("\"par\":{\"denominator\":1,\"numerator\":1},\"preset\"", "\"par\":[1,1],\"preset\"");
    assert!(e.contains("object"), "{e}");
    // the audio streams as a single `audio`
    let e = refused("\"info\":{\"audioStreams\":", "\"info\":{\"audio\":");
    assert!(e.contains("audioStreams"), "{e}");
    // the audio stream as a single object, under `audio` or under `audioStreams`
    let streams = "\"info\":{\"audioStreams\":[{\"bitsPerSample\":32,\"channels\":2,\"codec\":\"PCM (synthetic)\",\"sampleRate\":48000}]";
    let stream = "{\"bitsPerSample\":32,\"channels\":2,\"codec\":\"PCM (synthetic)\",\"sampleRate\":48000}";
    let e = refused(streams, &format!("\"info\":{{\"audio\":{stream}"));
    assert!(e.contains("audioStreams"), "{e}");
    let e = refused(streams, &format!("\"info\":{{\"audioStreams\":{stream}"));
    assert!(e.contains("audioStreams"), "{e}");
}
