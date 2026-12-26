//! The editor's own path of writes closed to agents (decision 2026-12-11): what nested placement,
//! New Sequence from an item or from clips, an offline file of explicit size and a session preset
//! after a file reread rest on and leave in the document, run as the person; and the editor state a
//! preference reset rests on.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
use kition_film_engine::project::{AudioChannelMap, AudioChannels, ItemId, Project};
use kition_film_kit::FilmDocument;
use kition_kit::{EditorState, KitDocument, kdm::Origin};
use serde_json::json;

const FILE: &str = "Edit.kfilm";
const SECOND: i64 = 254_016_000_000;

/// A 320 x 180 project whose sequence holds `clips` one-second colour mattes end to end on V1.
fn project(clips: usize) -> FilmDocument {
    let mut doc = FilmDocument::create(FILE, 320, 180).unwrap();
    for n in 0..clips {
        let color = format!("#{:02x}{:02x}{:02x}", (n * 37) % 256, (n * 91) % 256, (n * 53) % 256);
        let matte = doc.execute("item.newColorMatte", json!({ "color": {"rgb": color}, "duration": 254016000000_i64 })).unwrap();
        doc.execute("timeline.place", json!({ "item": matte["item"], "track": "V1", "time": n as i64 * 254_016_000_000 })).unwrap();
    }
    doc
}

fn saved(doc: &FilmDocument) -> Project {
    kdm_model::file::decode(&doc.save(None).unwrap()).unwrap().project
}

/// Another program's change of the saved file, reopened by the editor.
fn reopened(doc: &FilmDocument, change: impl FnOnce(&mut Project)) -> FilmDocument {
    let opened = kdm_model::file::open_file(&doc.save(None).unwrap()).unwrap();
    let mut project = opened.project.clone();
    change(&mut project);
    let mut session = opened.session;
    session.record(&Origin::person("person:outside"), &project).unwrap();
    FilmDocument::open(FILE, &kdm_model::file::save_file(&session, Some(&opened.base)).unwrap()).unwrap()
}

#[test]
fn nested_placement_rests_on_the_source_name_and_its_implicit_length_but_not_metadata_or_inner_clip_names() {
    for explicit in [false, true] {
        let mut doc = project(4);
        let destination = doc.inspect().unwrap()["sequence"]["id"].clone();
        let media = doc.inspect().unwrap()["sequence"]["video"][0]["items"][0]["item"].clone();
        let source = doc.execute("sequence.new", json!({"name":"Nested source","video":1,"audio":0})).unwrap()["sequence"].as_u64().unwrap();
        let inner = doc.execute("timeline.place", json!({"item":media,"track":"V1","time":0})).unwrap()["clips"][0].clone();
        let source_duration = doc.inspect().unwrap()["sequence"]["duration"].clone();
        doc.execute("sequence.open", json!({"id":destination})).unwrap();
        let mut params = json!({"item":source,"track":"V2","time":0});
        if explicit {
            params["duration"] = source_duration;
        }
        let under = doc.under("timeline.place", &params).unwrap().expect("a placement rests on its source");
        let held: Vec<String> = under
            .premises
            .iter()
            .filter(|premise| premise.id == json!(source))
            .flat_map(|premise| premise.fields.clone().unwrap_or_default())
            .collect();
        assert!(held.iter().any(|field| field == "name"), "explicit={explicit}: the copied source name: {held:?}");
        assert_eq!(held.iter().any(|field| field == "sequence.duration"), !explicit, "explicit={explicit}: the implicit length: {held:?}");
        assert!(!held.iter().any(|field| field.starts_with("metadata")), "explicit={explicit}: no metadata: {held:?}");
        // An inner clip's name is not copied: no premise names the inner clip with all its
        // fields (`fields` None) or with its `name`.
        assert!(
            under
                .premises
                .iter()
                .filter(|premise| premise.id == inner)
                .all(|premise| premise.fields.as_ref().is_some_and(|fields| !fields.iter().any(|field| field == "name"))),
            "explicit={explicit}: {under:?}"
        );
    }
}

#[test]
fn new_sequence_from_media_or_a_subclip_holds_the_source_on_v1_and_a1() {
    for subclip in [false, true] {
        let mut doc = project(4);
        let parent =
            doc.execute("item.newOfflineFile", json!({"name":"Parent","duration":254016000000_i64,"audio":true})).unwrap()["item"].as_u64().unwrap();
        let source = if subclip {
            doc.execute("clip.makeSubclip", json!({"id":parent,"name":"Subclip","start":0,"end":SECOND/2})).unwrap()["item"].as_u64().unwrap()
        } else {
            parent
        };
        let id = doc.execute("sequence.new", json!({"name":"New","fromItem":source})).unwrap()["sequence"].as_u64().unwrap();
        let project = saved(&doc);
        let q = project.sequence(ItemId(id)).unwrap();
        assert_eq!(q.video_tracks[0].items[0].item.0, source, "subclip={subclip}");
        assert_eq!(q.audio_tracks[0].items[0].item.0, source, "subclip={subclip}");
    }
}

#[test]
fn new_sequence_from_a_sequence_holds_one_v1_clip_of_the_media_or_the_nested_source_and_no_audio() {
    for flatten in [false, true] {
        let mut doc = project(4);
        let media = doc.inspect().unwrap()["sequence"]["video"][0]["items"][0]["item"].as_u64().unwrap();
        let source = doc.execute("sequence.new", json!({"name":"Source","video":2,"audio":0})).unwrap()["sequence"].as_u64().unwrap();
        doc.execute("timeline.place", json!({"item":media,"track":"V1","time":0})).unwrap();
        doc.execute("sequence.nestSequences", json!({"on":!flatten})).unwrap();
        let id = doc.execute("sequence.new", json!({"name":"New","fromItem":source})).unwrap()["sequence"].as_u64().unwrap();
        let project = saved(&doc);
        let q = project.sequence(ItemId(id)).unwrap();
        assert_eq!(q.video_tracks[0].items.len(), 1, "flatten={flatten}");
        assert_eq!(q.video_tracks[0].items[0].item.0, if flatten { media } else { source }, "flatten={flatten}");
        assert_eq!(q.audio_tracks.iter().map(|track| track.items.len()).sum::<usize>(), 0, "flatten={flatten}");
    }
}

#[test]
fn new_sequence_from_media_with_an_unused_channel_format_places_a1_without_a_channel_map() {
    let mut doc = project(4);
    let source =
        doc.execute("item.newOfflineFile", json!({"name":"Source","duration":254016000000_i64,"audio":true})).unwrap()["item"].as_u64().unwrap();
    let mut doc = reopened(&doc, |project| {
        project.item_mut(ItemId(source)).unwrap().as_media_mut().unwrap().interpret.audio_channels =
            Some(AudioChannelMap { format: AudioChannels::Mono, clips: Vec::new() });
    });
    let id = doc.execute("sequence.new", json!({"name":"New","fromItem":source})).unwrap()["sequence"].as_u64().unwrap();
    let project = saved(&doc);
    let q = project.sequence(ItemId(id)).unwrap();
    assert_eq!(q.audio_tracks[0].items.len(), 1);
    assert!(q.audio_tracks[0].items[0].source_channels.is_empty());
}

#[test]
fn sequence_from_clips_takes_the_size_of_the_first_source_and_the_active_frame_rate() {
    for first in [true, false] {
        let mut doc = project(4);
        let leading = doc.inspect().unwrap()["sequence"]["video"][0]["items"][0]["item"].clone();
        let active = doc.inspect().unwrap()["sequence"]["id"].as_u64().unwrap();
        let expected_rate = saved(&doc).sequence(ItemId(active)).unwrap().settings.frame_rate;
        let parent =
            doc.execute("item.newOfflineFile", json!({"name":"Parent","duration":254016000000_i64,"audio":false})).unwrap()["item"].as_u64().unwrap();
        let source =
            doc.execute("clip.makeSubclip", json!({"id":parent,"name":"Subclip","start":0,"end":SECOND/2})).unwrap()["item"].as_u64().unwrap();
        let items = if first { json!([source]) } else { json!([leading, source]) };
        let id = doc.execute("sequence.newFromClip", json!({"items":items})).unwrap()["sequence"].as_u64().unwrap();
        let project = saved(&doc);
        let q = project.sequence(ItemId(id)).unwrap();
        assert_eq!(q.settings.width, 320, "first={first}");
        assert_eq!(q.settings.frame_rate, expected_rate, "first={first}");
        assert_eq!(q.video_tracks[0].items.len(), if first { 1 } else { 2 }, "first={first}");
        assert_eq!(q.video_tracks[0].items.last().unwrap().item.0, source, "first={first}");
    }
}

#[test]
fn an_offline_file_of_explicit_integral_float_size_keeps_it_in_a_resized_sequence() {
    for floating in [false, true] {
        let mut doc = project(1);
        doc.execute("sequence.settings", json!({"width":800})).unwrap();
        let params = if floating {
            json!({"name":"Explicit","width":640.0,"height":360.0,"fps":25,"duration":254016000000_i64,"audio":false})
        } else {
            json!({"name":"Explicit","width":640,"height":360,"fps":25,"duration":254016000000_i64,"audio":false})
        };
        doc.execute("item.newOfflineFile", params).unwrap();
        let project = saved(&doc);
        let video = project.items.values().find(|item| item.name == "Explicit").unwrap().as_media().unwrap().info.video.as_ref().unwrap();
        assert_eq!((video.width, video.height), (640, 360), "floating={floating}");
    }
}

/// The preset applied to the matte's clip: Gaussian Blur twice (the clip's own and the user
/// preset's), never the built-in Fade In.
fn blurs(doc: &FilmDocument, sequence: ItemId, clip: u64) -> usize {
    let project = saved(doc);
    let (_, it) = project.sequence(sequence).unwrap().find_item(kition_film_engine::project::ClipId(clip)).unwrap();
    it.effects.iter().filter(|effect| effect.effect == "gaussianBlur").count()
}

#[test]
fn a_session_user_preset_survives_a_file_reread_and_wins_over_the_built_in_of_its_name() {
    for outside in [false, true] {
        let mut live = project(1);
        let q = live.inspect().unwrap()["sequence"].clone();
        let sequence = ItemId(q["id"].as_u64().unwrap());
        let clip = q["video"][0]["items"][0]["clip"].as_u64().unwrap();
        let source = ItemId(q["video"][0]["items"][0]["item"].as_u64().unwrap());
        live.execute("effect.apply", json!({"clips":[clip],"effect":"gaussianBlur"})).unwrap();
        let preset = live.execute("preset.save", json!({"clip":clip,"effects":[0],"name":"Fade In","keyframes":"scale"})).unwrap();
        assert_eq!(preset["effects"], json!(["Gaussian Blur"]));
        live.mark_saved();
        // The SDK's reread (kition-headless `preserve_reread`): the fresh read takes the session's
        // objects and editor state; a file another program changed is reconciled into the live one.
        let mut fresh = if outside {
            reopened(&live, |project| {
                project.item_mut(source).unwrap().metadata.insert("description".into(), "Colleague".into());
            })
        } else {
            FilmDocument::open(FILE, &live.save(None).unwrap()).unwrap()
        };
        fresh.carry_kdm_state_objects(&live).unwrap();
        fresh.restore_editor_state(&live.editor_state()).unwrap();
        let mut kept = if outside {
            assert!(live.reconcile_reread(&fresh).unwrap());
            live
        } else {
            fresh
        };
        kept.execute("preset.apply", json!({"clips":[clip],"preset":"Fade In"})).unwrap();
        assert_eq!(blurs(&kept, sequence, clip), 2, "outside={outside}");
        if outside {
            assert_eq!(saved(&kept).item(source).unwrap().metadata["description"], "Colleague");
        }
    }
}

/// A preference reset rests on no document object (`under` is None): it reads the editor's mode
/// (`reads` [`EditorState::Mode`]), and the mode holds the preferences, so a preference the person
/// assigned after a basis changes the state the reset rests on (the SDK guard's `$state.mode`).
#[test]
fn preference_reset_rests_on_the_editor_mode_which_holds_assigned_preferences() {
    for category in [None, Some("graphics")] {
        let mut doc = project(1);
        let reset = doc.commands().into_iter().find(|spec| spec.id == "prefs.reset").unwrap();
        assert_eq!(reset.reads, [EditorState::Mode]);
        let params = category.map_or_else(|| json!({}), |category| json!({"category":category}));
        assert_eq!(doc.under("prefs.reset", &params).unwrap(), None, "{params}");
        let before = doc.editor_state()["mode"].clone();
        doc.execute("prefs.set", json!({"key":"graphics.defaultFont","value":"Assigned font"})).unwrap();
        let after = doc.editor_state()["mode"].clone();
        assert_ne!(after["prefs"], before["prefs"], "{params}");
        assert!(after["prefs"].to_string().contains("Assigned font"), "{after}");
    }
}
