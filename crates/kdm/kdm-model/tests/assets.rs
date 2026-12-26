//! The text of a LUT is an asset the host keeps: the KDM state names it `kition-asset:<sha256>`, a
//! change carries the reference and never the bytes, a KDM state without the bytes wants them and
//! takes them from the host; the `.kfilm` file holds no bytes, and a package carries them.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use kdm_model::FilmSession;
use kition_film_project::{Project, ProjectLut};
use kition_kit::kdm::{Origin, Version};
use kition_kit::session::{MemoryBlobs, sha256_hex};

const TEXT: &str = "TITLE \"Warm\"\nLUT_1D_SIZE 2\n0 0 0\n1 0.9 0.8\n";

fn holds(bytes: &[u8], needle: &str) -> bool {
    bytes.windows(needle.len()).any(|window| window == needle.as_bytes())
}

fn with_lut(mut project: Project) -> Project {
    project.luts.push(ProjectLut {
        id: "lut1".into(),
        name: "Warm".into(),
        source_path: Some("luts/warm.cube".into()),
        format: "cube".into(),
        text: TEXT.into(),
    });
    project
}

#[test]
fn a_lut_is_a_reference_and_its_change_carries_no_bytes() {
    let hash = sha256_hex(TEXT.as_bytes());
    let mut session = FilmSession::create(&Project::new("Grade")).unwrap();
    let before = session.version();
    session.record(&Origin::person("person:a"), &with_lut(session.project().clone())).unwrap();
    assert_eq!(session.assets(), vec![hash.clone()]);
    assert!(session.wanted_assets().is_empty(), "the session that imported it holds the bytes");
    let changes = session.export_changes(&before).unwrap();
    assert!(holds(&changes, &format!("kition-asset:{hash}")), "the change names the asset");
    assert!(!holds(&changes, "LUT_1D_SIZE"), "and carries none of its text");
    assert!(!holds(&session.snapshot().unwrap(), "LUT_1D_SIZE"), "nor does the KDM state");

    // A KDM state opened without the bytes reads the LUT as empty text and wants it.
    let mut peer = FilmSession::open_snapshot(&session.snapshot().unwrap(), MemoryBlobs::default()).unwrap();
    assert_eq!(peer.wanted_assets(), vec![hash.clone()]);
    assert_eq!(&*peer.project().luts[0].text, "");
    assert!(peer.add_asset(&hash, b"other bytes").is_err(), "bytes that do not hash to the reference are refused");
    assert!(peer.add_asset(&hash, TEXT.as_bytes()).unwrap(), "the view changed");
    assert_eq!(&*peer.project().luts[0].text, TEXT);
    assert!(peer.wanted_assets().is_empty());
    assert!(!peer.add_asset(&hash, TEXT.as_bytes()).unwrap(), "given twice: nothing changes");

    // A rename while the bytes were missing keeps the reference.
    let mut blind = FilmSession::open_snapshot(&session.snapshot().unwrap(), MemoryBlobs::default()).unwrap();
    let mut renamed = blind.project().clone();
    renamed.luts[0].name = "Warmer".into();
    blind.record(&Origin::person("person:b"), &renamed).unwrap();
    assert_eq!(blind.assets(), vec![hash.clone()], "the reference is kept");
    assert!(blind.add_asset(&hash, TEXT.as_bytes()).unwrap());
    assert_eq!((blind.project().luts[0].name.as_str(), &*blind.project().luts[0].text), ("Warmer", TEXT));
}

/// The file names the text by its asset reference and holds no bytes (`KitModel` M25, M30); a
/// package carries them as `assets/<sha256>`, opens whole without the host's store, and a project
/// opened from a package saves as one.
#[test]
fn the_file_holds_no_bytes_and_a_package_carries_the_text_of_its_luts() {
    let hash = sha256_hex(TEXT.as_bytes());
    let session = FilmSession::create(&with_lut(Project::new("Grade"))).unwrap();
    let bytes = kdm_model::file::save_file(&session, None).unwrap();
    let parts = kition_film_format::container::read(&bytes).unwrap();
    assert!(parts.extra.is_empty(), "the file holds no asset bytes");
    let content: serde_json::Value = serde_json::from_slice(&parts.content).unwrap();
    let lut = content["objects"].as_object().unwrap().values().find(|object| object["$type"] == "Lut").unwrap();
    assert_eq!(lut["asset"], serde_json::json!({ "asset": format!("kition-asset:{hash}"), "mime": "text/plain", "size": TEXT.len() }));
    assert!(!holds(&parts.content, "LUT_1D_SIZE"), "the content names it");
    let opened = kdm_model::file::open_file(&bytes).unwrap();
    assert_eq!(opened.session.wanted_assets(), vec![hash.clone()], "a program without the host's store wants the text");

    let package = kdm_model::file::save_package(&session, None).unwrap();
    let parts = kition_film_format::container::read(&package).unwrap();
    assert_eq!(parts.extra.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>(), [format!("assets/{hash}").as_str()]);
    let opened = kdm_model::file::open_file(&package).unwrap();
    assert_eq!(&*opened.project.luts[0].text, TEXT, "a program without the host's store opens a package whole");
    assert!(opened.session.wanted_assets().is_empty());
    assert_eq!(kdm_model::file::save_file(&opened.session, Some(&opened.base)).unwrap(), package, "a package saves as one");
    let _ = Version::empty();
}
