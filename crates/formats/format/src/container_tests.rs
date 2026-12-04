use super::*;

fn sample() -> Container {
    Container {
        meta: Meta { kit: "kit.film".into(), kdm: 1, schema_version: 1, doc_id: "doc-1".into(), ..Default::default() },
        content: b"content bytes".to_vec(),
        extra: vec![("later/thing.json".into(), b"{}".to_vec())],
    }
}

#[test]
fn round_trips_every_part_with_mimetype_first_and_stored() {
    let bytes = write(&sample()).unwrap();
    assert!(is_container(&bytes));
    assert_eq!(&bytes[30..38], b"mimetype");
    assert_eq!(&bytes[38..38 + MIME.len()], MIME.as_bytes());
    let back = read(&bytes).unwrap();
    assert_eq!(back.content, b"content bytes");
    assert_eq!(back.meta.format, FORMAT);
    assert_eq!(back.meta.format_version, FORMAT_VERSION);
    assert_eq!(back.extra, sample().extra, "an unknown entry survives");
    assert_eq!(write(&back).unwrap(), bytes, "writing what was read gives the same bytes");
    assert_eq!(write(&sample()).unwrap(), bytes, "the same parts give the same bytes: no entry carries a time");
}

/// `content.json` is deflated, at a fixed level, after `meta.json`, and nothing else the kit writes
/// follows (no media bytes: media are references to workspace files); the old entry
/// `content.bin` is not read (no reader for the old format).
#[test]
fn the_content_is_content_json_deflated_and_content_bin_is_not_read() {
    let bytes = write(&sample()).unwrap();
    let mut zip = zip::ZipArchive::new(Cursor::new(&bytes)).unwrap();
    let names: Vec<String> = (0..zip.len()).map(|i| zip.by_index(i).unwrap().name().to_owned()).collect();
    assert_eq!(names, ["mimetype", "meta.json", "content.json", "later/thing.json"]);
    assert_eq!(zip.by_name("content.json").unwrap().compression(), zip::CompressionMethod::Deflated);
    let meta = serde_json::to_vec(
        &serde_json::json!({ "format": FORMAT, "formatVersion": 1, "kit": "kit.film", "kdm": 1, "schemaVersion": 1, "docId": "d" }),
    )
    .unwrap();
    let old = zip_of(&[("mimetype", MIME.as_bytes(), false), ("meta.json", &meta, true), ("content.bin", b"s", false)]);
    assert!(matches!(read(&old), Err(ContainerError::Damaged(_))), "a file with content.bin and no content.json is damaged");
}

/// `meta.json` holds what identifies and describes the content, and nothing a save changes.
#[test]
fn meta_json_names_the_document_and_nothing_a_save_changes() {
    let back = read(&write(&sample()).unwrap()).unwrap();
    let json = serde_json::to_value(&back.meta).unwrap();
    let mut keys: Vec<&str> = json.as_object().unwrap().keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(keys, ["docId", "format", "formatVersion", "kdm", "kit", "schemaVersion"]);
}

/// A ZIP built entry by entry, for damaged files.
fn zip_of(entries: &[(&str, &[u8], bool)]) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    {
        let mut zip = zip::ZipWriter::new(&mut out);
        for (name, bytes, deflate) in entries {
            let method = if *deflate { zip::CompressionMethod::Deflated } else { zip::CompressionMethod::Stored };
            zip.start_file(*name, zip::write::SimpleFileOptions::default().compression_method(method)).unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap();
    }
    out.into_inner()
}

fn meta_json() -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({ "format": FORMAT, "formatVersion": 1, "kit": "kit.film", "kdm": 1, "schemaVersion": 2, "docId": "d" }))
        .unwrap()
}

#[test]
fn refuses_foreign_files_as_not_a_film() {
    let meta = meta_json();
    let mime = MIME.as_bytes();
    let not = |bytes: &[u8]| matches!(read(bytes), Err(ContainerError::NotAFilm(_)));
    assert!(not(b""));
    assert!(not(b"not a zip"));
    assert!(not(b"{\"format\":\"kition-board\",\"version\":2}"), "another JSON envelope is not a film");
    assert!(not(&zip_of(&[("meta.json", &meta, true), ("mimetype", mime, false)])), "mimetype not first");
    assert!(not(&zip_of(&[("mimetype", mime, true), ("meta.json", &meta, true)])), "mimetype compressed");
    assert!(not(&zip_of(&[("mimetype", b"application/vnd.kition.layout+zip", false)])), "another kit's MIME");
    let other = serde_json::to_vec(&serde_json::json!({ "format": "kition.design", "formatVersion": 1 })).unwrap();
    assert!(not(&zip_of(&[("mimetype", mime, false), ("meta.json", &other, true), ("content.json", b"s", false)])), "another format");
}

#[test]
fn refuses_damaged_files() {
    let meta = meta_json();
    let mime = MIME.as_bytes();
    let bad = |bytes: &[u8]| matches!(read(bytes), Err(ContainerError::Damaged(_)));
    assert!(bad(&zip_of(&[("mimetype", mime, false), ("content.json", b"s", false)])), "no meta.json");
    assert!(bad(&zip_of(&[("mimetype", mime, false), ("meta.json", &meta, true)])), "no content");
    assert!(
        bad(&zip_of(&[("mimetype", mime, false), ("meta.json", &meta, true), ("snapshot.bin", b"s", false), ("changes/000001.bin", b"c", false)])),
        "a file with a snapshot and a change log, and no content, is not read"
    );
    assert!(bad(&zip_of(&[("mimetype", mime, false), ("meta.json", b"{ not json", true), ("content.json", b"s", false)])), "meta.json is not JSON");
    for name in ["../evil", "/abs", "a\\b", "C:/x", "a/../b", "./x"] {
        assert!(bad(&zip_of(&[("mimetype", mime, false), ("meta.json", &meta, true), ("content.json", b"s", false), (name, b"x", false)])), "{name}");
    }
    let bomb = serde_json::to_vec(&serde_json::json!({
        "format": FORMAT, "formatVersion": 1, "kit": "kit.film", "kdm": 1, "schemaVersion": 2, "docId": "d", "pad": " ".repeat(200_000)
    }))
    .unwrap();
    assert!(bad(&zip_of(&[("mimetype", mime, false), ("meta.json", &bomb, true), ("content.json", b"s", false)])), "deflate bomb");
    let no_doc =
        serde_json::to_vec(&serde_json::json!({ "format": FORMAT, "formatVersion": 1, "kit": "kit.film", "kdm": 1, "schemaVersion": 2 })).unwrap();
    assert!(bad(&zip_of(&[("mimetype", mime, false), ("meta.json", &no_doc, true), ("content.json", b"s", false)])), "meta.json without a docId");
    // Truncated archives never panic.
    let whole = write(&sample()).unwrap();
    for cut in [40, 80, whole.len() / 2, whole.len() - 1] {
        assert!(read(&whole[..cut]).is_err(), "cut at {cut}");
    }
}

#[test]
fn refuses_a_newer_format_with_its_version() {
    let mime = MIME.as_bytes();
    let newer = serde_json::to_vec(&serde_json::json!({ "format": FORMAT, "formatVersion": 9 })).unwrap();
    assert_eq!(
        read(&zip_of(&[("mimetype", mime, false), ("meta.json", &newer, true), ("content.json", b"s", false)])),
        Err(ContainerError::TooNew(9))
    );
}

/// A project in the earlier JSON layout (the envelope `format`, `schema_version`, `project`) is
/// refused as damaged, never read or upgraded.
#[test]
fn refuses_the_earlier_json_layout_as_damaged() {
    for old in [
        &br#"{"format":"kition-film.project","schema_version":1,"project":{"name":"x"}}"#[..],
        b"\n  {\"format\": \"kition-film.project\", \"schema_version\": 2, \"project\": {}}",
    ] {
        let error = read(old).unwrap_err();
        assert!(matches!(&error, ContainerError::Damaged(message) if message.contains("JSON layout")), "{error}");
        assert!(error.to_string().starts_with("damaged:"), "{error}");
    }
}
