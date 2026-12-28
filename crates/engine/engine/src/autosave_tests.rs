//! Preferences, auto-save ring and crash recovery through the command interface.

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

fn wait_for(what: &str, mut f: impl FnMut() -> bool) {
    let t0 = std::time::Instant::now();
    while !f() {
        assert!(t0.elapsed() < std::time::Duration::from_secs(10), "timed out waiting for {what}");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

fn start(s: &mut Session, data: &std::path::Path) {
    let mut cfg = autosave::AutosaveConfig::new(data);
    cfg.journal_debounce = std::time::Duration::from_millis(20);
    s.start_autosave(cfg).unwrap();
}

fn journaled(s: &mut Session) -> u64 {
    s.poll_persistence();
    s.persistence.as_ref().unwrap().status.journaled_revision
}

#[test]
fn preferences_get_set_and_persist() {
    let d = temp_dir("prefs");
    let mut s = Session::default();
    start(&mut s, &d);
    assert_eq!(s.execute("prefs.get", json!({"key": "autoSave.interval"})).unwrap(), json!(300_000));
    assert_eq!(s.execute("prefs.get", json!({"key": "autoSave.maxVersions"})).unwrap(), json!(20));
    s.execute("prefs.set", json!({"key": "autoSave.interval", "value": 720_000.0})).unwrap();
    s.execute("prefs.set", json!({"values": {"autoSave.maxVersions": 5000, "autoSave.saveCurrentProject": true}})).unwrap();
    assert_eq!(s.prefs.auto_save.interval, 720_000);
    assert_eq!(s.prefs.auto_save.max_versions, 1000, "clamped");
    assert!(s.execute("prefs.set", json!({"key": "autoSave.nope", "value": 1})).is_err());
    assert!(s.execute("prefs.set", json!({"key": "autoSave.enabled", "value": "yes"})).is_err());
    let keys = s.execute("prefs.get", json!({})).unwrap()["keys"].clone();
    assert!(keys.as_array().unwrap().iter().any(|k| k == "autoSave.recoveryJournal"));
    s.shutdown();
    let mut t = Session::default();
    start(&mut t, &d);
    assert_eq!(t.prefs.auto_save.interval, 720_000);
    assert!(t.prefs.auto_save.save_current_project);
    t.shutdown();
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn crash_recovery_end_to_end() {
    let d = temp_dir("recover");
    let proj = d.join("film.kfilm").to_string_lossy().to_string();
    // Session A: saved project, then unsaved edits, then a crash.
    let mut a = demo();
    start(&mut a, &d);
    a.execute("file.saveAs", json!({"path": proj})).unwrap();
    a.execute("sequence.addEdit", json!({"time": 381024000000_i64})).unwrap();
    a.execute("sequence.addEdit", json!({"time": 635040000000_i64})).unwrap();
    let rev = a.revision;
    wait_for("journal", || journaled(&mut a) == rev);
    let st = a.execute("file.autoSaveStatus", json!({})).unwrap();
    assert!(st["status"]["lastBytes"].as_u64().unwrap() > 1000, "{st}");
    let edited = (*a.project).clone();
    // Session B starts while A is alive: A's journal is not stale.
    let mut b = Session::default();
    start(&mut b, &d);
    assert!(b.recovery_candidates().is_empty(), "a live session's journal is never offered");
    b.shutdown();
    a.persistence.take().unwrap().simulate_crash();

    // Session C: next launch.
    let mut c = Session::default();
    start(&mut c, &d);
    assert_eq!(c.recovery_candidates().len(), 1);
    let list = c.execute("file.recoveryList", json!({})).unwrap();
    assert_eq!(list[0]["projectName"], "film", "named after the file it was saved as");
    assert_eq!(list[0]["projectPath"], proj.as_str());
    assert_eq!(list[0]["cleanExit"], false);
    assert_eq!(list[0]["savedAt"].as_str().unwrap().len(), 19);
    c.execute("file.recover", json!({})).unwrap();
    assert_eq!(*c.project, edited);
    assert!(c.is_dirty(), "recovered changes are unsaved");
    assert_eq!(c.path.as_deref(), Some(proj.as_str()));
    assert!(c.recovery_candidates().is_empty());
    assert!(!c.is_enabled("file.recover"));
    // The recovered state is already in C's own journal (a crash now loses nothing).
    assert_eq!(journaled(&mut c), c.revision);
    c.execute("file.save", json!({})).unwrap();
    wait_for("journal cleared", || {
        c.poll_persistence();
        !c.persistence.as_ref().unwrap().session_dir.join("snapshot.kfilm").exists()
    });
    let session_dir = c.persistence.as_ref().unwrap().session_dir.clone();
    c.shutdown();
    assert!(!session_dir.exists(), "clean exit with nothing unsaved removes the journal");
    let mut e = Session::default();
    start(&mut e, &d);
    assert!(e.recovery_candidates().is_empty());
    e.shutdown();
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn quitting_with_unsaved_changes_keeps_them_for_next_launch() {
    let d = temp_dir("quitdirty");
    let mut a = demo();
    start(&mut a, &d);
    a.execute("sequence.addEdit", json!({"time": 254016000000_i64})).unwrap();
    a.shutdown();
    let mut b = Session::default();
    start(&mut b, &d);
    let list = b.execute("file.recoveryList", json!({})).unwrap();
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["cleanExit"], true);
    b.execute("file.discardRecovery", json!({})).unwrap();
    assert!(b.recovery_candidates().is_empty());
    b.shutdown();
    let mut c = Session::default();
    start(&mut c, &d);
    assert!(c.recovery_candidates().is_empty(), "discarded for good");
    c.shutdown();
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn auto_save_ring_rotates_and_can_save_the_project() {
    let d = temp_dir("ring");
    let proj = d.join("ring.kfilm").to_string_lossy().to_string();
    let mut s = demo();
    start(&mut s, &d);
    s.execute("prefs.set", json!({"values": {"autoSave.maxVersions": 2}})).unwrap();
    s.execute("file.saveAs", json!({"path": proj})).unwrap();
    // Nothing unsaved: no auto-save.
    assert!(s.execute("file.autoSaveNow", json!({})).unwrap()["path"].is_null());
    let mut written = Vec::new();
    for i in 0..3 {
        s.execute("sequence.addEdit", json!({"time": kition_media_time::Tick::from_seconds_f64(1.0 + i as f64).0})).unwrap();
        let r = s.execute("file.autoSaveNow", json!({})).unwrap();
        written.push(r["path"].as_str().unwrap().to_string());
        // File names have one-second resolution.
        std::thread::sleep(std::time::Duration::from_millis(1100));
    }
    let sep = std::path::MAIN_SEPARATOR;
    assert!(written[0].contains(&format!("{sep}Auto-Save{sep}ring-")), "{}", written[0]);
    let list = s.execute("file.listAutoSaves", json!({})).unwrap();
    let files: Vec<String> = list["files"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
    assert_eq!(files, vec![written[2].clone(), written[1].clone()], "newest first, oldest pruned");
    let mut t = Session::default();
    t.execute("file.open", json!({"path": written[2]})).unwrap();
    assert_eq!(
        *t.project,
        crate::file_tests::as_saved(&s.project),
        "an auto-save holds the content, its id counter the first id past every id it holds"
    );
    assert!(s.is_dirty(), "auto-save does not save the project itself by default");
    s.execute("prefs.set", json!({"key": "autoSave.saveCurrentProject", "value": true})).unwrap();
    s.execute("sequence.addEdit", json!({"time": 1270080000000_i64})).unwrap();
    s.execute("file.autoSaveNow", json!({})).unwrap();
    wait_for("project saved", || {
        s.poll_persistence();
        !s.is_dirty()
    });
    let mut t = Session::default();
    t.execute("file.open", json!({"path": proj})).unwrap();
    assert_eq!(*t.project, crate::file_tests::as_saved(&s.project));
    s.shutdown();
    let _ = std::fs::remove_dir_all(&d);
}

/// A comment is in the project's file but not in the project: an auto-save, the recovery journal and
/// the project file auto-save writes over all keep the comments, on the clips they are on.
#[test]
fn what_auto_save_writes_has_the_comments() {
    let d = temp_dir("comments");
    let proj = d.join("notes.kfilm").to_string_lossy().to_string();
    let mut s = demo();
    start(&mut s, &d);
    s.execute("file.saveAs", json!({"path": proj})).unwrap();
    let clip = s.active_sequence().unwrap().video_tracks[0].items[0].id.0;
    comments::say(&mut s, clip, "Trim this");
    let holds = |path: &str| {
        let mut t = Session::default();
        t.execute("file.open", json!({"path": path})).unwrap();
        let threads = t.listed_comments(&json!({})).unwrap()["threads"].clone();
        assert_eq!(threads.as_array().unwrap().len(), 1, "{path}: {threads}");
        assert_eq!((&threads[0]["comments"][0]["body"], &threads[0]["clips"]), (&json!("Trim this"), &json!([clip])), "{path}");
    };
    let rev = s.revision;
    wait_for("journal", || journaled(&mut s) == rev);
    holds(&s.persistence.as_ref().unwrap().session_dir.join("snapshot.kfilm").to_string_lossy());
    let saved = s.execute("file.autoSaveNow", json!({})).unwrap();
    holds(saved["path"].as_str().unwrap());
    s.execute("prefs.set", json!({"key": "autoSave.saveCurrentProject", "value": true})).unwrap();
    s.execute("timeline.setTrack", json!({"track": "V1", "name": "Picture"})).unwrap();
    s.execute("file.autoSaveNow", json!({})).unwrap();
    wait_for("project saved", || {
        s.poll_persistence();
        !s.is_dirty()
    });
    holds(&proj);
    s.shutdown();
    let _ = std::fs::remove_dir_all(&d);
}

/// What this version does not know in a file is in no project either: an auto-save, the recovery journal
/// and the project file auto-save writes over all keep it.
#[test]
fn what_auto_save_writes_has_the_unknown_entries_of_the_file() {
    use kition_film_format::container;
    let d = temp_dir("unknown");
    let proj = d.join("later.kfilm").to_string_lossy().to_string();
    let entry = ("later/notes.bin".to_owned(), b"made by a later version".to_vec());
    let mut made = demo();
    made.execute("file.saveAs", json!({"path": proj})).unwrap();
    let mut parts = container::read(&std::fs::read(&proj).unwrap()).unwrap();
    parts.extra.push(entry.clone());
    std::fs::write(&proj, container::write(&parts).unwrap()).unwrap();

    let mut s = Session::default();
    start(&mut s, &d);
    s.execute("file.open", json!({"path": proj})).unwrap();
    s.execute("timeline.setTrack", json!({"track": "V1", "name": "Picture"})).unwrap();
    let holds = |path: &str| {
        let parts = container::read(&std::fs::read(path).unwrap()).unwrap();
        assert!(parts.extra.contains(&entry), "{path}");
    };
    let rev = s.revision;
    wait_for("journal", || journaled(&mut s) == rev);
    holds(&s.persistence.as_ref().unwrap().session_dir.join("snapshot.kfilm").to_string_lossy());
    s.execute("prefs.set", json!({"key": "autoSave.saveCurrentProject", "value": true})).unwrap();
    let saved = s.execute("file.autoSaveNow", json!({})).unwrap();
    holds(saved["path"].as_str().unwrap());
    wait_for("project saved", || {
        s.poll_persistence();
        !s.is_dirty()
    });
    holds(&proj);
    s.shutdown();
    let _ = std::fs::remove_dir_all(&d);
}

/// A state whose comments cannot be read is not written without them: the last whole one stays, the
/// editor is told, once, and the next change tries again.
#[test]
fn a_state_whose_comments_cannot_be_read_waits() {
    let d = temp_dir("comments-unread");
    let mut s = demo();
    start(&mut s, &d);
    let clip = s.active_sequence().unwrap().video_tracks[0].items[0].id.0;
    comments::say(&mut s, clip, "Trim this");
    let whole = s.revision;
    wait_for("journal", || journaled(&mut s) == whole);
    let snapshot = s.persistence.as_ref().unwrap().session_dir.join("snapshot.kfilm").to_string_lossy().to_string();
    let told = |s: &mut Session| {
        let events = s.drain_events();
        events.iter().filter(|event| matches!(event, Event::Toast { message, error: true } if message.contains("comments cannot be read"))).count()
    };
    assert_eq!(told(&mut s), 0);

    s.unreadable_comments = true;
    for name in ["One", "Two"] {
        s.execute("timeline.setTrack", json!({"track": "V1", "name": name})).unwrap();
        s.poll_persistence();
    }
    assert_eq!(told(&mut s), 1);
    assert!(s.execute("file.autoSaveNow", json!({})).unwrap_err().to_string().contains("comments cannot be read"));
    s.persistence.as_ref().unwrap().flush();
    assert_eq!(journaled(&mut s), whole, "the last state with its comments stays");
    assert_eq!(comments::said_in(&snapshot), ["Trim this"]);
    assert!(s.is_dirty());

    s.unreadable_comments = false;
    s.execute("timeline.setTrack", json!({"track": "V1", "name": "Three"})).unwrap();
    let rev = s.revision;
    wait_for("journal", || journaled(&mut s) == rev);
    assert_eq!(comments::said_in(&snapshot), ["Trim this"]);
    assert!(s.execute("file.autoSaveNow", json!({})).unwrap()["path"].is_string());
    assert_eq!(told(&mut s), 0);
    s.shutdown();
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn portable_marker_keeps_data_next_to_the_executable() {
    // A portable install must not write to %APPDATA%.
    let d = temp_dir("portable");
    assert_eq!(autosave::portable_data_dir(&d), None);
    std::fs::create_dir_all(d.join(autosave::PORTABLE_MARKER)).unwrap();
    assert_eq!(autosave::portable_data_dir(&d), None, "a directory is not the marker");
    std::fs::remove_dir_all(d.join(autosave::PORTABLE_MARKER)).unwrap();
    std::fs::write(d.join(autosave::PORTABLE_MARKER), "").unwrap();
    assert_eq!(autosave::portable_data_dir(&d), Some(d.join("data")));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn journal_costs_the_ui_thread_only_a_handoff() {
    // Per change the UI thread pays an Arc clone and a channel send; encoding happens on the worker.
    let d = temp_dir("cost");
    let mut s = demo();
    start(&mut s, &d);
    let t0 = std::time::Instant::now();
    for i in 0..50 {
        s.execute("playhead.set", json!({"time": kition_media_time::Tick::from_seconds_f64(i as f64 * 0.1).0})).unwrap();
        let _ = s.execute("sequence.addEdit", json!({}));
    }
    let per_cmd = t0.elapsed() / 100;
    let rev = s.revision;
    wait_for("journal", || journaled(&mut s) == rev);
    assert!(per_cmd < std::time::Duration::from_millis(50), "{per_cmd:?}");
    s.shutdown();
    let _ = std::fs::remove_dir_all(&d);
}
