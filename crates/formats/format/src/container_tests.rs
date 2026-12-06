use std::io::{Cursor, Read, Write};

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
    let not = |bytes: &[u8]| matches!(read(bytes), Err(ContainerError::NotOurs { code: "not-a-film", .. }));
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
        Err(ContainerError::TooNew { code: "newer-version", product: "Kition Film", version: 9 })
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

/// The writer this crate had before the project's file moved to kition-sdk's `kition-container`,
/// kept here only as the reference of the bytes a `.kfilm` held: the same entries, in the same
/// order, with the same compression and no time.
fn write_as_before(container: &Container) -> Vec<u8> {
    let mut meta = container.meta.clone();
    meta.format = FORMAT.to_owned();
    meta.format_version = FORMAT_VERSION;
    let mut out = Cursor::new(Vec::new());
    {
        let mut zip = zip::ZipWriter::new(&mut out);
        let stored = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        let deflate = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        zip.start_file("mimetype", stored).unwrap();
        zip.write_all(MIME.as_bytes()).unwrap();
        zip.start_file("meta.json", deflate).unwrap();
        zip.write_all(&serde_json::to_vec_pretty(&meta).unwrap()).unwrap();
        zip.start_file("content.json", deflate.compression_level(Some(6))).unwrap();
        zip.write_all(&container.content).unwrap();
        for (name, bytes) in &container.extra {
            zip.start_file(name.as_str(), deflate).unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap();
    }
    out.into_inner()
}

/// A `.kfilm` written by the writer the kit had and one written through the shared container are
/// the same bytes.
#[test]
fn the_shared_container_writes_the_bytes_the_kit_wrote() {
    assert_eq!(write(&sample()).unwrap(), write_as_before(&sample()));
}

/// Every entry of a ZIP: its name, compression method and uncompressed bytes, in order.
fn entries(bytes: &[u8]) -> Vec<(String, zip::CompressionMethod, Vec<u8>)> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    (0..zip.len())
        .map(|index| {
            let mut file = zip.by_index(index).unwrap();
            let mut data = Vec::new();
            file.read_to_end(&mut data).unwrap();
            (file.name().to_owned(), file.compression(), data)
        })
        .collect()
}

/// Every `.kfilm` the repository holds, by path relative to its root.
fn committed_files() -> Vec<std::path::PathBuf> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let mut found = Vec::new();
    let mut dirs = vec![root.join("conformance"), root.join("cases"), root.join("crates"), root.join("web/public")];
    while let Some(dir) = dirs.pop() {
        let Ok(read) = std::fs::read_dir(&dir) else { continue };
        for entry in read.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if !path.ends_with("target") && !path.ends_with("node_modules") {
                    dirs.push(path);
                }
            } else if path.extension().is_some_and(|extension| extension == "kfilm") {
                found.push(path);
            }
        }
    }
    found.sort();
    found
}

/// Every committed `.kfilm` reads through the shared container and writes back with the same
/// entries, in the same order, with the same compression methods and the same uncompressed bytes,
/// and to the same whole-file bytes.
#[test]
fn committed_files_read_and_write_back_through_the_shared_container() {
    let files = committed_files();
    assert!(files.len() >= 17, "the conformance files, the case inputs, the sample and the fixture: {files:?}");
    for path in files {
        let bytes = std::fs::read(&path).unwrap();
        let parts = read(&bytes).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        let again = write(&parts).unwrap();
        assert_eq!(entries(&again), entries(&bytes), "{}", path.display());
        assert_eq!(again, bytes, "{}: the same bytes", path.display());
    }
}
