//! What the reader of a `.kfilm` file refuses in the place of the file's content (kition-sdk data
//! model 7.4, C10): a host's snapshot, which is the content with the `version` of a line of changes
//! the file does not hold.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use kdm_model::file;
use kition_film_format::container::{self, Container};

#[test]
fn a_file_holding_a_hosts_snapshot_is_refused() {
    let bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../conformance/basic.kfilm")).unwrap();
    let opened = file::open_file(&bytes).unwrap();
    let kdm_state = opened.session.kdm_state();
    let parts = container::read(&bytes).unwrap();
    let holding = |content: Vec<u8>| container::write(&Container { content, ..parts.clone() }).unwrap();
    // The control: the same container with the file's own content opens.
    assert!(file::open_file(&holding(parts.content.clone())).is_ok());

    let snapshot = kdm_state.snapshot().unwrap();
    let mut keys: serde_json::Map<String, serde_json::Value> = serde_json::from_slice(&snapshot).unwrap();
    let version = keys.remove("version").expect("a snapshot holds its version");
    keys.insert("version".into(), version);
    for held in [snapshot.clone(), serde_json::to_vec(&keys).unwrap()] {
        let bytes = holding(held);
        let refusals =
            [file::open_file(&bytes).err().map(|error| error.to_string()), file::embedded_kdm_state(&bytes).err().map(|error| error.to_string())];
        for refusal in refusals {
            let refusal = refusal.expect("a snapshot is not a file's content");
            assert!(refusal.starts_with("damaged: "), "{refusal}");
        }
    }
    // A fork writes the document of a host's snapshot: that one is read as what it is.
    let forked = file::replace_kdm_state(&bytes, &snapshot).unwrap();
    assert!(!container::read(&forked).unwrap().content.windows(9).any(|part| part == b"\"version\""));
    assert!(file::open_file(&forked).is_ok());
}
