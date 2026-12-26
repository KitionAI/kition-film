//! `.kfilm` save/open through the command interface: the versioned container, Save a Copy,
//! Revert.

use super::*;
use serde_json::json;

fn demo() -> Session {
    let mut s = Session::default();
    s.execute("file.openDemoProject", json!({})).unwrap();
    s
}

fn temp_dir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("fc-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn saved_file_is_versioned_and_save_copy_keeps_state() {
    let d = temp_dir("schema");
    let path = d.join("p.kfilm").to_string_lossy().to_string();
    let mut s = demo();
    s.execute("file.saveAs", json!({"path": path})).unwrap();
    let parts = kition_film_format::container::read(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!((parts.meta.format.as_str(), parts.meta.format_version), ("kition.film", kition_film_format::container::FORMAT_VERSION));
    assert_eq!((parts.meta.kit.as_str(), parts.meta.schema_version), ("kit.film", 1));
    assert_eq!(
        Some(parts.meta.doc_id.as_str()),
        s.kdm().map(|kdm| kdm.kdm_state().doc_id().to_string()).as_deref(),
        "the file names the project's document"
    );
    s.execute("sequence.addEdit", json!({"time": 254016000000_i64})).unwrap();
    assert!(s.is_dirty());
    let copy = d.join("copy.kfilm").to_string_lossy().to_string();
    s.execute("file.saveCopy", json!({"path": copy})).unwrap();
    assert!(s.is_dirty(), "Save a Copy leaves the project unsaved");
    assert_eq!(s.path.as_deref(), Some(path.as_str()));
    let mut t = Session::default();
    t.execute("file.open", json!({"path": copy})).unwrap();
    // The copy holds the whole project and its id counter as the file states it, the first id
    // past every id the project holds (`kdm_model::file::open_file`); the session's own counter (which may run
    // ahead, or in its KDM state's id range) is the session's and not saved.
    let content = crate::file_tests::as_saved(&s.project);
    assert!(s.project.next_id >= content.next_id, "the session never hands out an id the copy holds");
    assert_eq!(*t.project, content);
    // Revert discards the edit.
    s.execute("file.revert", json!({})).unwrap();
    assert!(!s.is_dirty());
    assert_ne!(*t.project, *s.project);
    assert!(!Session::default().is_enabled("file.revert"), "nothing to revert to before a save");
    // No temp files left next to the project.
    let stray: Vec<_> = std::fs::read_dir(&d).unwrap().filter_map(|e| e.ok()).filter(|e| e.file_name().to_string_lossy().ends_with(".tmp")).collect();
    assert!(stray.is_empty());
    let _ = std::fs::remove_dir_all(&d);
}

/// A saved project file opens; a project in the earlier JSON layout, of any version, is refused as
/// damaged, and no backup or upgrade is made.
#[test]
fn project_file_opens_and_other_versions_are_refused() {
    let d = temp_dir("versions");
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../kdm/kdm-model/tests/fixtures/edit.kfilm");
    let path = d.join("edit.kfilm");
    std::fs::copy(&fixture, &path).unwrap();
    let p = path.to_string_lossy().to_string();
    let mut s = Session::default();
    let r = s.execute("file.open", json!({"path": p})).unwrap();
    assert_eq!(r["schemaVersion"], 1);
    assert_eq!(s.project.name, "Legacy Edit");
    let r = s.execute("file.save", json!({})).unwrap();
    assert!(r.get("backup").is_none(), "{r}");
    let saved = std::fs::read(&path).unwrap();
    assert!(kition_film_format::container::is_container(&saved), "the file is the container");
    for version in [1, 2, 13] {
        let v = json!({"format": "kition-film.project", "schema_version": version, "project": {"name": "Legacy Edit"}});
        std::fs::write(&path, serde_json::to_vec(&v).unwrap()).unwrap();
        let e = Session::default().execute("file.open", json!({"path": p})).unwrap_err().to_string();
        assert!(e.contains("damaged") && e.contains("JSON layout"), "{e}");
    }
    assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1, "no backup next to the file");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn project_is_named_after_its_file() {
    let d = temp_dir("name");
    let mut s = demo();
    let a = d.join("Apollo 11 - Tranquility.kfilm").to_string_lossy().to_string();
    s.execute("file.saveAs", json!({"path": a})).unwrap();
    assert_eq!(s.project.name, "Apollo 11 - Tranquility");
    assert_eq!(s.project.root.name, "Apollo 11 - Tranquility");
    assert!(!s.is_dirty(), "renaming on Save As is not an edit");
    // Save a Copy keeps the current name.
    let c = d.join("Backup copy.kfilm").to_string_lossy().to_string();
    s.execute("file.saveCopy", json!({"path": c})).unwrap();
    assert_eq!(s.project.name, "Apollo 11 - Tranquility");
    s.execute("file.open", json!({"path": c})).unwrap();
    assert_eq!(s.project.name, "Apollo 11 - Tranquility");
    let _ = std::fs::remove_dir_all(&d);
}

/// `project` as its file holds it (`kdm_model::file::open_file`): its id counter is the first
/// id past every id it holds, not the session's own (which may run ahead, or in its KDM state's id
/// range). What a project saved and opened again equals. (Here, not in `lib.rs`, whose source the
/// declarations' comparisons pin.)
pub(crate) fn as_saved(project: &kition_film_project::Project) -> kition_film_project::Project {
    let mut content = project.clone();
    if let Some(counter) = content.minimum_next_id(true) {
        content.next_id = counter;
    }
    content
}
