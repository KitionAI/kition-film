//! Tests of the File / Edit / Clip commands (`project_tools`).

use kition_film_project::{ItemId, ItemKind};
use kition_media_source::DemoScene;
use kition_media_time::Tick;
use serde_json::json;

use crate::Session;
use crate::media_test_util::{make_movie, session_with, tmp_dir};

fn demo() -> Session {
    let mut s = Session::default();
    s.execute("file.openDemoProject", json!({})).unwrap();
    s
}

fn item_named(s: &Session, name: &str) -> ItemId {
    s.project.items.values().find(|i| i.name == name).map(|i| i.id).unwrap_or_else(|| panic!("no item {name}"))
}

fn menu_ids(path: &[&str]) -> Vec<&'static str> {
    crate::commands::command_specs().iter().filter(|c| c.menu == path).map(|c| c.id).collect()
}

fn pos(ids: &[&str], id: &str) -> usize {
    ids.iter().position(|x| *x == id).unwrap_or_else(|| panic!("{id} not in {ids:?}"))
}

fn assert_order(ids: &[&str], order: &[&str]) {
    for w in order.windows(2) {
        assert!(pos(ids, w[0]) < pos(ids, w[1]), "{} before {}: {ids:?}", w[0], w[1]);
    }
}

#[test]
fn file_edit_clip_menu_order_and_shortcuts() {
    assert_order(&menu_ids(&["File", "New"]), &["bin.add", "bin.addFromSelection", "bin.addSearch", "item.newOfflineFile"]);
    assert_order(
        &menu_ids(&["File"]),
        &[
            "file.open",
            "file.close",
            "file.closeProject",
            "file.closeAllProjects",
            "file.closeAllOtherProjects",
            "file.save",
            "file.saveCopy",
            "file.saveAll",
            "file.revert",
            "media.makeOffline",
            "file.importFromMediaBrowser",
            "file.import",
            "file.projectManager",
        ],
    );
    assert_order(&menu_ids(&["File", "Export"]), &["file.export", "file.exportSelectionProject"]);
    assert_eq!(menu_ids(&["File", "Get Media File Properties for"]), vec!["file.mediaPropertiesFile", "file.mediaProperties"]);
    assert_eq!(
        menu_ids(&["File", "Project Settings"]),
        vec!["file.projectSettings.general", "file.projectSettings.scratchDisks", "project.ingestSettings"]
    );
    assert_order(&menu_ids(&["Edit"]), &["edit.deselectAll", "project.find", "project.findNext", "edit.consolidateDuplicates", "edit.editOriginal"]);
    let clip: Vec<&str> = crate::commands::command_specs().iter().filter(|c| c.menu.first() == Some(&"Clip")).map(|c| c.id).collect();
    assert_order(
        &clip,
        &[
            "clip.editSubclip",
            "clip.editOffline",
            "clip.sourceSettings",
            "clip.speedDuration",
            "clip.sceneEditDetection",
            "clip.replaceFromBin",
            "clip.restoreCaptionsFromSource",
            "clip.updateMetadata",
            "clip.generateAudioWaveform",
            "clip.automateToSequence",
        ],
    );
    for (id, label, sc) in [
        ("file.close", "Close", Some("Cmd+W")),
        ("file.importFromMediaBrowser", "Import from Media Browser", Some("Cmd+Alt+I")),
        ("file.mediaProperties", "Selection…", Some("Cmd+Shift+H")),
        ("file.exportSelectionProject", "Selection as Kition Film Project…", None),
        ("file.export", "Export…", None),
        ("project.find", "Find…", Some("Cmd+F")),
        ("edit.editOriginal", "Edit Original", Some("Cmd+E")),
        ("clip.sceneEditDetection", "Scene Edit Detection…", None),
        ("clip.automateToSequence", "Automate to Sequence…", None),
    ] {
        let c = crate::commands::find(id).unwrap();
        assert_eq!((c.label, c.shortcut), (label, sc), "{id}");
    }
    // the default shortcut set binds them (no conflicts with existing keys)
    let s = Session::default();
    assert_eq!(s.shortcuts.primary("project.find").as_deref(), Some("Cmd+F"));
    assert_eq!(s.shortcuts.primary("edit.editOriginal").as_deref(), Some("Cmd+E"));
}

#[test]
fn search_bins_update_live() {
    let mut s = demo();
    let r = s.execute("bin.addSearch", json!({"column": "name", "operator": "contains", "text": "ocean"})).unwrap();
    let bin = r["bin"].as_u64().unwrap();
    assert_eq!(r["name"], "ocean");
    let ocean = item_named(&s, "Ocean_Sunset.mp4");
    assert_eq!(r["items"], json!([ocean.0]));
    // renaming another item to match adds it to the bin
    let dunes = item_named(&s, "Desert_Dunes.mp4");
    s.execute("clip.rename", json!({"id": dunes.0, "name": "Ocean Dunes"})).unwrap();
    let r = s.execute("project.searchBinItems", json!({"bin": bin})).unwrap();
    assert_eq!(r["items"].as_array().unwrap().len(), 2);
    // edit the query, rename, delete; all undoable
    s.execute("project.editSearchBin", json!({"bin": bin, "name": "Movies", "column": "mediaType", "operator": "matches", "text": "movie"})).unwrap();
    let r = s.execute("project.searchBinItems", json!({"bin": bin})).unwrap();
    assert_eq!(r["name"], "Movies");
    assert_eq!(r["items"].as_array().unwrap().len(), 6, "the six demo scenes: {r}");
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(s.project.search_bins[0].query.rows[0].text, "ocean");
    s.execute("project.deleteSearchBin", json!({"bin": bin})).unwrap();
    assert!(s.project.search_bins.is_empty());
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(s.project.search_bins.len(), 1);
    // saved with the project
    let back = kdm_model::file::decode(&kdm_model::file::encode(&s.project)).unwrap().project;
    assert_eq!(back.search_bins, s.project.search_bins);
    assert!(s.execute("bin.addSearch", json!({"text": ""})).is_err());
    // project.searchBins lists the search bins with their live contents, for the Project panel;
    // inspect() does not evaluate them (it runs on every revision, the preview's too)
    assert!(crate::commands::inspect_project(&s).get("searchBins").is_none());
    let n_undo = s.history.undo.len();
    let shown = s.execute("project.searchBins", json!({})).unwrap();
    assert_eq!(s.history.undo.len(), n_undo, "a query");
    let movies = s.project.search_bins[0].query.find(&s.project).iter().map(|i| i.0).collect::<Vec<_>>();
    assert_eq!(shown, json!([{"bin": bin, "name": s.project.search_bins[0].name, "items": movies}]));
    assert_eq!(movies.len(), 2, "the undone edit's query: the two ocean items");
    assert!(s.execute("bin.addSearch", json!({"text": "x", "operator": "near"})).is_err());
}

#[test]
fn find_and_find_next_in_the_project_and_timeline() {
    let mut s = demo();
    assert!(!s.is_enabled("project.findNext"));
    let r = s.execute("project.find", json!({"column": "name", "operator": "endsWith", "text": ".mp4"})).unwrap();
    let n = r["matches"].as_u64().unwrap();
    assert_eq!(n, 5, "{r}");
    let first = r["item"].as_u64().unwrap();
    assert_eq!(s.state.project_selection, vec![ItemId(first)]);
    let r2 = s.execute("project.findNext", json!({})).unwrap();
    assert_ne!(r2["item"], r["item"]);
    for _ in 0..(n - 1) {
        s.execute("project.findNext", json!({})).unwrap();
    }
    assert_eq!(s.state.project_selection, vec![ItemId(first)], "Find Next wraps around");
    // two rows, match any
    let r = s
        .execute(
            "project.find",
            json!({"rows": [{"column": "name", "operator": "beginsWith", "text": "Neon"}, {"column": "label", "operator": "matches", "text": "Caribbean"}], "matchAll": false}),
        )
        .unwrap();
    assert_eq!(r["matches"], 2);
    assert!(s.execute("project.find", json!({"text": "zzz"})).is_err());
    // timeline: clip names, then markers
    let r = s.execute("project.find", json!({"scope": "timeline", "text": "city"})).unwrap();
    let c = kition_film_project::ClipId(r["clip"].as_u64().unwrap());
    assert_eq!(s.state.selection, vec![c]);
    assert_eq!(s.playhead(), s.active_sequence().unwrap().find_item(c).unwrap().1.start);
    assert_eq!(r["matches"], 2, "video and audio clip: {r}");
    // every hit is listed, so the editor highlights all of them, not only the one selected
    let hits = r["clips"].as_array().expect("the timeline hits' clips");
    assert_eq!(hits.len(), 2, "{r}");
    assert_eq!(hits[0], r["clip"], "the first hit is the one selected: {r}");
    assert_eq!(r["markers"], json!([]), "{r}");
    s.execute("marker.add", json!({"time": 762048000000_i64, "name": "Pickup line"})).unwrap();
    let r = s.execute("project.find", json!({"scope": "timeline", "text": "pickup", "in": "markers"})).unwrap();
    assert!(r.get("marker").is_some());
    assert_eq!(r["markers"], json!([r["marker"].clone()]), "{r}");
    assert_eq!(r["clips"], json!([]), "markers only: {r}");
    assert_eq!(s.playhead(), s.sequence_rate().snap(Tick::from_seconds_f64(3.0)));
}

#[test]
fn close_commands() {
    let mut s = demo();
    let seq = s.state.active_sequence.unwrap();
    s.execute("file.close", json!({})).unwrap();
    assert!(!s.state.open_sequences.contains(&seq));
    assert!(!s.is_enabled("file.closeAllOtherProjects"));
    assert!(s.execute("file.closeAllOtherProjects", json!({})).is_err());
    s.execute("bin.add", json!({"name": "Unsaved"})).unwrap();
    assert!(s.execute("file.closeAllProjects", json!({})).is_err(), "dirty: needs force");
    s.execute("file.closeAllProjects", json!({"force": true})).unwrap();
    assert!(s.project.items.is_empty());
}

#[test]
fn export_selection_project_and_ale() {
    let mut s = demo();
    let main = s.state.active_sequence.unwrap();
    s.execute("project.select", json!({"items": [main.0]})).unwrap();
    let dir = tmp_dir("export-sel");
    let path = dir.join("Main Only.kfilm").to_string_lossy().to_string();
    let r = s.execute("file.exportSelectionProject", json!({"path": path})).unwrap();
    let p = kdm_model::file::decode(&std::fs::read(&path).unwrap()).unwrap().project;
    assert_eq!(p.name, "Main Only");
    assert!(p.item(main).is_some());
    // the six scenes used by Main Edit come along; Rough Cut, the score, bars and leader don't
    for n in ["Ocean_Sunset.mp4", "Neon_Loop.mov", "Misty_Forest.mp4"] {
        assert!(p.items.values().any(|i| i.name == n), "{n}");
    }
    for n in ["Rough Cut", "Bars and Tone", "Color Matte"] {
        assert!(!p.items.values().any(|i| i.name == n), "{n}");
    }
    assert_eq!(r["items"].as_array().unwrap().len(), p.items.len());
    // every bin left has something in it, and every kept item is still in a bin
    let mut listed = Vec::new();
    p.root.all_items(&mut listed);
    assert!(p.items.keys().all(|k| listed.contains(k) || matches!(p.item(*k).unwrap().kind, ItemKind::Graphic { .. })));
    // ALE of the selection, or of the whole project
    let ale = dir.join("log.ale").to_string_lossy().to_string();
    s.execute("project.select", json!({"items": []})).unwrap();
    let r = s.execute("file.export", json!({"format": "ale", "path": ale})).unwrap();
    let doc = kition_film_interchange::ale::parse(&std::fs::read_to_string(&ale).unwrap()).unwrap();
    assert_eq!(r["clips"].as_u64().unwrap() as usize, doc.rows.len());
    assert!(doc.rows.len() >= 9, "{}", doc.rows.len());
    assert_eq!(doc.heading("FPS"), Some("23.976"));
    assert!(doc.rows.iter().any(|r| r[0] == "Ambient_Score.wav" && r[1] == "A1A2"));
}

/// A project made of a selection has the comments on the sequences it holds, and none of the others'.
#[test]
fn a_project_of_a_selection_has_the_comments_on_its_sequences() {
    let mut s = demo();
    let main = s.state.active_sequence.unwrap();
    let rough = s.project.sequences().find(|item| item.name == "Rough Cut").unwrap().id;
    let clip = s.active_sequence().unwrap().video_tracks[0].items[0].id.0;
    crate::comments::say(&mut s, clip, "On a clip");
    crate::comments::say_on(&mut s, &json!({"page": format!("sequence:{}", main.0), "time": 381_024_000_000_i64}), "At a time");
    crate::comments::say_on(&mut s, &json!({"page": format!("sequence:{}", rough.0), "time": 127_008_000_000_i64}), "Between us");
    let dir = tmp_dir("export-sel-comments");
    let path = dir.join("Selection.kfilm").to_string_lossy().to_string();
    for (items, said) in [
        (vec![main.0], vec!["At a time", "On a clip"]),
        (vec![rough.0], vec!["Between us"]),
        (vec![main.0, rough.0], vec!["At a time", "Between us", "On a clip"]),
    ] {
        s.execute("project.select", json!({"items": items})).unwrap();
        s.execute("file.exportSelectionProject", json!({"path": path})).unwrap();
        assert_eq!(crate::comments::said_in(&path), said, "{items:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn media_properties_settings_and_scratch_disks() {
    let dir = tmp_dir("props");
    let path = dir.join("clip.mp4");
    make_movie(&path, DemoScene::Forest, 64, 36, 12);
    let (mut s, items, _) = session_with(&[&path]);
    s.execute("project.select", json!({"items": [items[0].0]})).unwrap();
    let r = s.execute("file.mediaProperties", json!({})).unwrap();
    let v = &r[0];
    assert_eq!(v["video"]["width"], 64);
    assert_eq!(v["video"]["codec"].as_str().map(|c| c.to_ascii_lowercase().contains("264") || c.contains("avc")), Some(true), "{v}");
    assert_eq!(v["audio"]["sampleRate"], 48000);
    assert_eq!(v["path"], path.to_string_lossy().as_ref());
    let f = s.execute("file.mediaPropertiesFile", json!({"path": path.to_string_lossy()})).unwrap();
    assert_eq!(f["video"]["height"], 36);
    assert!(s.execute("file.mediaPropertiesFile", json!({"path": dir.join("missing.mp4").to_string_lossy()})).is_err());
    // Project Settings ▸ General
    let g = s.execute("file.projectSettings.general", json!({})).unwrap();
    assert_eq!(g["titleSafe"], json!({"horizontal": 0.2, "vertical": 0.2}));
    let n = s.history.undo.len();
    s.execute(
        "file.projectSettings.general",
        json!({"renderer": "software", "videoDisplay": "frames", "audioDisplay": "milliseconds", "titleSafe": {"horizontal": 0.15, "vertical": 0.12}, "captureFormat": "hdv"}),
    )
    .unwrap();
    let st = &s.project.settings;
    assert_eq!(st.renderer, kition_film_project::Renderer::Software);
    assert_eq!(st.video_display, kition_media_time::TimeDisplay::Frames);
    assert!(!st.audio_display_samples);
    assert_eq!((st.title_safe, st.capture_format), ((0.15, 0.12), kition_film_project::CaptureFormat::Hdv));
    assert_eq!(s.history.undo.len(), n + 1);
    assert!(s.execute("file.projectSettings.general", json!({"renderer": "quantum"})).is_err());
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(s.project.settings.renderer, kition_film_project::Renderer::Gpu);
    // Scratch Disks: previews follow the Video Previews folder once the project is saved
    let proj = dir.join("Show.kfilm").to_string_lossy().to_string();
    s.execute("file.saveAs", json!({"path": proj})).unwrap();
    assert_eq!(crate::project_tools::previews_dir(&s).unwrap(), dir.join("Kition Film Previews").join("Show"));
    let scratch = dir.join("scratch").to_string_lossy().to_string();
    let r = s.execute("file.projectSettings.scratchDisks", json!({"videoPreviews": scratch, "autoSave": scratch})).unwrap();
    assert_eq!(crate::project_tools::previews_dir(&s).unwrap(), dir.join("scratch").join("Show"));
    assert_eq!(r["videoPreviews"]["path"], dir.join("scratch").join("Show").to_string_lossy().as_ref());
    assert_eq!(r["autoSave"]["path"], scratch);
    assert_eq!(s.previews.dir(), Some(dir.join("scratch").join("Show")));
    s.execute("file.projectSettings.scratchDisks", json!({"videoPreviews": null})).unwrap();
    assert!(s.project.settings.scratch.video_previews.is_none());
    assert!(s.execute("file.projectSettings.scratchDisks", json!({"captured": 5})).is_err());
}

#[test]
fn edit_original_update_metadata_and_clip_items() {
    let dir = tmp_dir("orig");
    let path = dir.join("take.mp4");
    make_movie(&path, DemoScene::Aurora, 64, 36, 8);
    let (mut s, items, _) = session_with(&[&path]);
    s.execute("project.select", json!({"items": [items[0].0]})).unwrap();
    let r = s.execute("edit.editOriginal", json!({})).unwrap();
    assert_eq!(r["paths"], json!([path.to_string_lossy()]));
    // generator media has no original file
    let mut d = demo();
    let ocean = item_named(&d, "Ocean_Sunset.mp4");
    d.execute("project.select", json!({"items": [ocean.0]})).unwrap();
    assert!(!d.is_enabled("edit.editOriginal"));
    assert!(d.is_enabled("clip.sourceSettings"));
    let ss = d.execute("clip.sourceSettings", json!({})).unwrap();
    assert!(ss["message"].as_str().unwrap().contains("no source settings"));
    assert!(!d.is_enabled("clip.restoreCaptionsFromSource"));
    let w = d.execute("clip.generateAudioWaveform", json!({})).unwrap();
    assert_eq!(w["items"], json!([ocean.0]));
    // Update Metadata writes an XMP sidecar with the log fields
    let mut p = (*s.project).clone();
    let it = p.item_mut(items[0]).unwrap();
    it.metadata.insert("scene".into(), "12A".into());
    it.metadata.insert("logNote".into(), "best <take>".into());
    s.project = std::sync::Arc::new(p);
    let r = s.execute("clip.updateMetadata", json!({})).unwrap();
    let side = dir.join("take.xmp");
    assert_eq!(r["written"][0]["path"], side.to_string_lossy().as_ref());
    let x = std::fs::read_to_string(&side).unwrap();
    assert!(x.contains("<xmpDM:scene>12A</xmpDM:scene>") && x.contains("<xmpDM:logComment>best &lt;take&gt;</xmpDM:logComment>"), "{x}");
    assert!(x.contains("<rdf:li xml:lang=\"x-default\">take.mp4</rdf:li>"));
    // a sidecar from another application is left alone
    std::fs::write(&side, "<x:xmpmeta>someone else's</x:xmpmeta>").unwrap();
    let r = s.execute("clip.updateMetadata", json!({})).unwrap();
    assert!(r["written"].as_array().unwrap().is_empty() && r["skipped"].as_array().unwrap().len() == 1);
    assert!(std::fs::read_to_string(&side).unwrap().contains("someone else"));
}

#[test]
fn edit_offline_sets_the_log_fields() {
    let mut s = demo();
    let r = s.execute("item.newOfflineFile", json!({"name": "Missing Take", "duration": 1016064000000_i64})).unwrap();
    let id = ItemId(r["item"].as_u64().unwrap());
    let ocean = item_named(&s, "Ocean_Sunset.mp4");
    s.execute("project.select", json!({"items": [ocean.0]})).unwrap();
    assert!(!s.is_enabled("clip.editOffline"), "online clip");
    s.execute("project.select", json!({"items": [id.0]})).unwrap();
    assert!(s.is_enabled("clip.editOffline"));
    s.execute(
        "clip.editOffline",
        json!({"mediaName": "Take 7", "tapeName": "A007", "scene": "4", "shot": "2", "logNote": "reshoot", "description": "wide"}),
    )
    .unwrap();
    let it = s.project.item(id).unwrap();
    assert_eq!(it.name, "Take 7");
    assert_eq!(it.metadata.get("tapeName").map(String::as_str), Some("A007"));
    assert_eq!(it.metadata.get("logNote").map(String::as_str), Some("reshoot"));
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(s.project.item(id).unwrap().name, "Missing Take");
}

#[test]
fn automate_to_sequence_places_clips_with_overlap_and_transitions() {
    let mut s = demo();
    s.execute("sequence.new", json!({"name": "Auto", "fps": 23.976})).unwrap();
    let rate = s.sequence_rate();
    let names = ["Misty_Forest.mp4", "Ocean_Sunset.mp4", "Aurora_Timelapse.mp4"];
    let ids: Vec<ItemId> = names.iter().map(|n| item_named(&s, n)).collect();
    // short In/Out ranges: 3 s each
    for id in &ids {
        s.execute("project.setMarks", json!({"id": id.0, "markIn": 0, "markOut": rate.tick_of(71).0})).unwrap();
    }
    s.execute("project.select", json!({"items": ids.iter().map(|i| i.0).collect::<Vec<_>>()})).unwrap();
    assert!(s.is_enabled("clip.automateToSequence"));
    let n_undo = s.history.undo.len();
    let r = s
        .execute("clip.automateToSequence", json!({"ordering": "selection", "method": "overwrite", "overlap": s.sequence_rate().tick_of(12).0}))
        .unwrap();
    assert_eq!(s.history.undo.len(), n_undo + 1, "one undo step");
    assert_eq!(r["placed"], 3);
    let q = s.active_sequence().unwrap();
    let v1 = &q.video_tracks[0].items;
    assert_eq!(v1.len(), 3);
    // selection order; each clip starts 12 frames before the previous one ends
    assert_eq!(v1.iter().map(|i| i.item).collect::<Vec<_>>(), ids);
    assert_eq!(v1[0].start, Tick::ZERO);
    assert_eq!(v1[1].start, rate.tick_of(72 - 12));
    assert_eq!(v1[2].start, rate.tick_of(2 * (72 - 12)));
    assert_eq!(r["transitions"], 4, "a video and an audio transition at each of the two cuts: {r}");
    assert_eq!(q.video_tracks[0].transitions.len(), 2);
    assert!(q.video_tracks[0].transitions.iter().all(|t| t.duration == rate.tick_of(12)));
    // sort order (bin order): Ocean, Aurora (bin order of the demo), Forest
    s.execute("edit.undo", json!({})).unwrap();
    assert!(s.active_sequence().unwrap().video_tracks[0].items.is_empty());
    s.execute(
        "clip.automateToSequence",
        json!({"ordering": "sort", "overlap": 0, "videoTransition": false, "audioTransition": false, "ignoreAudio": true}),
    )
    .unwrap();
    let q = s.active_sequence().unwrap();
    assert_eq!(q.video_tracks[0].items.iter().map(|i| i.item).collect::<Vec<_>>(), vec![ids[1], ids[2], ids[0]]);
    assert!(q.audio_tracks.iter().all(|t| t.items.is_empty()));
    assert!(q.video_tracks[0].transitions.is_empty());
    // insert at the playhead pushes what is there
    let end = q.video_tracks[0].items[2].end();
    s.set_playhead(Tick::ZERO);
    s.execute("project.select", json!({"items": [ids[0].0]})).unwrap();
    s.execute("clip.automateToSequence", json!({"method": "insert", "ignoreAudio": true})).unwrap();
    let q = s.active_sequence().unwrap();
    assert_eq!(q.video_tracks[0].items.len(), 4);
    assert_eq!(q.video_tracks[0].items[0].item, ids[0]);
    assert_eq!(q.video_tracks[0].items.last().unwrap().end(), end + rate.tick_of(72));
    // at unnumbered markers
    s.execute("sequence.new", json!({"name": "Markers", "fps": 23.976})).unwrap();
    s.execute("marker.add", json!({"time": 2540160000000_i64})).unwrap();
    s.execute("marker.add", json!({"time": 5080320000000_i64})).unwrap();
    s.execute("project.select", json!({"items": ids.iter().map(|i| i.0).collect::<Vec<_>>()})).unwrap();
    let r = s.execute("clip.automateToSequence", json!({"placement": "unnumberedMarkers", "method": "overwrite", "ordering": "selection"})).unwrap();
    assert_eq!(r["placed"], 2, "two markers, two clips");
    let q = s.active_sequence().unwrap();
    let starts: Vec<Tick> = q.video_tracks[0].items.iter().map(|i| i.start).collect();
    assert_eq!(starts, vec![rate.snap(Tick::from_seconds_f64(10.0)), rate.snap(Tick::from_seconds_f64(20.0))]);
    // disabled without a Project panel selection
    s.execute("project.select", json!({"items": []})).unwrap();
    assert!(!s.is_enabled("clip.automateToSequence"));
}

#[test]
fn system_report_lists_the_build() {
    let s = &mut Session::default();
    let r = s.execute("help.systemReport", json!({})).unwrap();
    assert_eq!(r["os"], std::env::consts::OS);
    assert!(r["cpuThreads"].as_u64().unwrap() >= 1);
    assert!(r["decoders"].as_array().unwrap().iter().any(|d| d.as_str().unwrap().contains("H.264")));
    assert_eq!(r["exportFormats"].as_array().unwrap().len(), kition_film_export::Format::ALL.len());
}

#[test]
fn clear_deletes_a_bin_with_everything_in_it() {
    let mut s = demo();
    let before = s.project.items.len();
    let outer = s.execute("bin.add", json!({"name": "Old footage"})).unwrap()["bin"].as_u64().unwrap();
    let inner = s.execute("bin.add", json!({"name": "Inside", "parent": outer})).unwrap()["bin"].as_u64().unwrap();
    let empty = s.execute("bin.add", json!({"name": "Empty"})).unwrap()["bin"].as_u64().unwrap();
    let ocean = item_named(&s, "Ocean_Sunset.mp4");
    s.execute("project.moveToBin", json!({"items": [ocean.0], "bin": inner})).unwrap();
    let dunes = item_named(&s, "Desert_Dunes.mp4");
    let select = |s: &mut Session| s.execute("project.select", json!({"items": [dunes.0]})).unwrap();
    select(&mut s);
    // an empty bin, by its id: gone, nothing else touched
    let r = s.execute("project.delete", json!({"items": [empty]})).unwrap();
    assert_eq!(r, json!({"items": 0, "bins": 1}));
    assert!(s.project.root.find_bin(kition_film_project::BinId(empty)).is_none());
    assert_eq!(s.project.items.len(), before);
    // a bin holding a sub-bin holding a clip: all three go
    select(&mut s);
    let r = s.execute("project.delete", json!({"items": [outer]})).unwrap();
    assert_eq!(r, json!({"items": 1, "bins": 1}));
    assert!(s.project.root.find_bin(kition_film_project::BinId(outer)).is_none());
    assert!(s.project.root.find_bin(kition_film_project::BinId(inner)).is_none());
    assert!(s.project.item(ocean).is_none());
    assert_eq!(s.project.items.len(), before - 1);
    // undo puts the bins and the clip back where they were
    s.execute("edit.undo", json!({})).unwrap();
    assert!(s.project.root.find_bin(kition_film_project::BinId(inner)).is_some());
    assert_eq!(s.project.root.parent_of(ocean), Some(kition_film_project::BinId(inner)));
    // the clip, its bin and the bin around it all named: each counted once
    select(&mut s);
    let r = s.execute("project.delete", json!({"items": [ocean.0, inner, outer]})).unwrap();
    assert_eq!(r, json!({"items": 1, "bins": 1}));
    assert_eq!(s.project.items.len(), before - 1);
    s.execute("edit.undo", json!({})).unwrap();
    // the project's own top bin is never cleared
    let root = s.project.root.id.0;
    select(&mut s);
    s.execute("project.delete", json!({"items": [root]})).unwrap();
    assert_eq!(s.project.items.len(), before);
}

#[test]
fn the_project_epoch_moves_only_when_the_project_is_replaced() {
    // The web editor ends a dialog's preview and closes it when the project is replaced, and only
    // then: it reads `epoch` from inspect()'s project. Edits and saves keep it.
    let mut s = demo();
    let epoch = |s: &Session| crate::commands::inspect_project(s)["epoch"].as_u64().unwrap();
    let start = epoch(&s);
    assert_eq!(s.epoch, start);
    s.execute("bin.add", json!({"name": "Kept"})).unwrap();
    let dir = tmp_dir("epoch");
    let path = dir.join("e.kfilm").to_string_lossy().to_string();
    s.execute("file.saveAs", json!({"path": path})).unwrap();
    s.execute("file.save", json!({})).unwrap();
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(epoch(&s), start, "edits, undo, and saves keep the project");
    let copy = dir.join("T.kfilm").to_string_lossy().to_string();
    s.execute("file.saveCopy", json!({"path": copy})).unwrap();
    assert_eq!(epoch(&s), start, "writing a copy keeps the project");
    let mut steps = vec![];
    s.execute("file.newProject", json!({"name": "N"})).unwrap();
    steps.push(epoch(&s));
    s.execute("file.open", json!({"path": path})).unwrap();
    steps.push(epoch(&s));
    s.execute("file.openDemoProject", json!({})).unwrap();
    steps.push(epoch(&s));
    s.execute("file.open", json!({"path": copy})).unwrap();
    steps.push(epoch(&s));
    s.execute("file.closeProject", json!({"force": true})).unwrap();
    steps.push(epoch(&s));
    assert_eq!(steps, (1..=5).map(|n| start + n).collect::<Vec<_>>(), "each replacement moves it once");
}

/// `inspect()`'s project names the Action and Title Safe Areas (Project Settings ▸ General), which
/// the web editor's Safe Margins draw (and a Project Settings preview shows).
#[test]
fn inspect_names_the_projects_safe_areas() {
    let mut s = Session::default();
    s.execute("file.newProject", json!({"name": "Safe"})).unwrap();
    let shown = crate::commands::inspect_project(&s);
    assert_eq!(shown["safeAreas"], json!({"title": {"horizontal": 0.2, "vertical": 0.2}, "action": {"horizontal": 0.1, "vertical": 0.1}}));
    s.execute("file.projectSettings.general", json!({"actionSafe": {"horizontal": 0.15, "vertical": 0.12}})).unwrap();
    assert_eq!(crate::commands::inspect_project(&s)["safeAreas"]["action"], json!({"horizontal": 0.15, "vertical": 0.12}));
}
