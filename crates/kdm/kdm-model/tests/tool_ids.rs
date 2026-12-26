//! Tool ids (KitObjectModel OM9): every bin, item, track, clip and transition
//! holds the id the engine gave it (the `.kfilm` file's id) in a read-only field, a KDM state reads
//! each object with that id, and the repair after an import numbers an object that has none (one
//! a batch or a collaborator created) or shares one with another, the same on every KDM state.

mod common;

use common::{add_clip, demo_project, first, peer, person, record, sequence_id, sync};
use kition_film_project::{BinEntry, Project};
use kition_kit::kdm::ObjectId;
use kition_media_time::Tick;
use serde_json::{Value, json};

fn clip_ids(project: &Project) -> Vec<u64> {
    let sequence = sequence_id(project);
    project.sequence(sequence).unwrap_or_else(|| panic!("sequence")).video_tracks[0].items.iter().map(|clip| clip.id.0).collect()
}

/// Every id the project holds: bins, items, tracks, clips, transitions.
fn every_id(project: &Project) -> Vec<u64> {
    fn bins(bin: &kition_film_project::Bin, out: &mut Vec<u64>) {
        out.push(bin.id.0);
        for entry in &bin.children {
            if let BinEntry::Bin(child) = entry {
                bins(child, out);
            }
        }
    }
    let mut out = Vec::new();
    bins(&project.root, &mut out);
    for item in project.items.values() {
        out.push(item.id.0);
        if let Some(sequence) = project.sequence(item.id) {
            for track in sequence.all_tracks() {
                out.push(track.id.0);
                out.extend(track.items.iter().map(|clip| clip.id.0));
                out.extend(track.transitions.iter().map(|transition| transition.id.0));
            }
        }
    }
    out
}

/// A KDM state made from a project stores each object's id, and reading it gives the project's own
/// ids back: none is minted on a read.
#[test]
fn a_kdm_state_reads_every_object_with_the_id_its_project_gave_it() {
    let (mut project, media, sequence) = demo_project();
    let rate = project.sequence(sequence).unwrap_or_else(|| panic!("sequence")).settings.frame_rate;
    add_clip(&mut project, sequence, media, Tick::ZERO, rate.tick_of(10));
    add_clip(&mut project, sequence, media, rate.tick_of(10), rate.tick_of(10));
    let session = first(&project);
    let mut wanted = every_id(&project);
    let mut read = every_id(&session.model().project);
    wanted.sort_unstable();
    read.sort_unstable();
    assert_eq!(read, wanted);
    let (read_again, _, _) = kdm_model::read_document(session.kdm_state(), session.blobs()).unwrap_or_else(|error| panic!("read: {error}"));
    assert_eq!(clip_ids(&read_again), clip_ids(&project));
}

/// A clip a collaborator's KDM state created without an id (as a batch creates one: the field is
/// read-only) is given one past every id the project holds, written in the KDM state, and read with
/// it on both KDM states.
#[test]
fn a_clip_created_without_an_id_is_numbered_past_every_other() {
    let (mut project, media, sequence) = demo_project();
    let rate = project.sequence(sequence).unwrap_or_else(|| panic!("sequence")).settings.frame_rate;
    add_clip(&mut project, sequence, media, Tick::ZERO, rate.tick_of(10));
    let mut a = first(&project);
    let mut b = peer(&a, 2);
    let highest = every_id(&a.model().project).into_iter().max().unwrap_or(0);
    let clip = a.kdm_state().objects_of_type("Clip").into_iter().next().unwrap_or_else(|| panic!("a clip"));
    let track = a
        .kdm_state()
        .objects_of_type("Track")
        .into_iter()
        .find(|track| a.kdm_state().list(track, "clips").is_ok_and(|clips| !clips.is_empty()))
        .unwrap_or_else(|| panic!("V1"));
    let mut values = serde_json::Map::new();
    for field in ["item", "duration", "sourceIn", "speed", "reverse", "props"] {
        values.insert(field.to_owned(), a.kdm_state().get(&clip, field).unwrap_or(Value::Null));
    }
    values.insert("start".to_owned(), json!(rate.tick_of(20).0));
    b.record(&person("b"), |tx| {
        let made = tx.create("Clip", values.clone())?;
        tx.list_insert(&track, "clips", 1, &made)?;
        Ok(())
    })
    .unwrap_or_else(|error| panic!("b's clip: {error}"));
    sync(&mut a, &mut b);
    let made: Vec<ObjectId> = a.kdm_state().objects_of_type("Clip").into_iter().filter(|object| object != &clip).collect();
    let [made] = made.as_slice() else { panic!("one new clip: {made:?}") };
    let stored = a.kdm_state().get(made, "clipId").unwrap_or(Value::Null).as_u64().unwrap_or_else(|| panic!("the new clip is numbered"));
    assert!(stored > highest, "{stored} is past {highest}");
    assert_eq!(b.kdm_state().get(made, "clipId").unwrap_or(Value::Null), json!(stored), "both KDM states write the same id");
    assert!(clip_ids(&a.model().project).contains(&stored), "{:?}", clip_ids(&a.model().project));
    assert!(clip_ids(&b.model().project).contains(&stored), "{:?}", clip_ids(&b.model().project));
}

/// Two clips given one id on one line of changes: `a` gives a new clip the id 9000, and once it
/// reaches `b`, `b`'s KDM state creates another clip holding that id (as a batch or a collaborator
/// writes it, not through `b`'s own view, which would take it for the first). Once that reaches
/// `a`, the first clip in object-id order keeps the id and the other gets a new one, the same on
/// both, so every id names one object.
#[test]
fn two_clips_given_one_id_are_told_apart_after_an_exchange() {
    let (mut project, media, sequence) = demo_project();
    let rate = project.sequence(sequence).unwrap_or_else(|| panic!("sequence")).settings.frame_rate;
    add_clip(&mut project, sequence, media, Tick::ZERO, rate.tick_of(10));
    let mut a = first(&project);
    let mut b = peer(&a, 2);
    let mut after = a.model().project.clone();
    let sequence = sequence_id(&after);
    let media = after
        .items
        .values()
        .find(|item| matches!(item.kind, kition_film_project::ItemKind::Media(_)))
        .map(|item| item.id)
        .unwrap_or_else(|| panic!("media"));
    add_clip(&mut after, sequence, media, rate.tick_of(20), rate.tick_of(5));
    let made = after.sequence_mut(sequence).unwrap_or_else(|| panic!("sequence")).video_tracks[0].items.last_mut().unwrap_or_else(|| panic!("clip"));
    made.id = kition_film_project::ClipId(9_000);
    record(&mut a, &person("a"), &after);
    sync(&mut a, &mut b);
    let first_9000 = b
        .kdm_state()
        .objects_of_type("Clip")
        .into_iter()
        .find(|clip| b.kdm_state().get(clip, "clipId").is_ok_and(|id| id == json!(9_000)))
        .unwrap_or_else(|| panic!("b holds a's clip 9000"));
    let track = b
        .kdm_state()
        .objects_of_type("Track")
        .into_iter()
        .find(|track| b.kdm_state().list(track, "clips").is_ok_and(|clips| clips.contains(&first_9000)))
        .unwrap_or_else(|| panic!("the track of clip 9000"));
    let mut values = serde_json::Map::new();
    for field in ["item", "duration", "sourceIn", "speed", "reverse", "props"] {
        values.insert(field.to_owned(), b.kdm_state().get(&first_9000, field).unwrap_or(Value::Null));
    }
    values.insert("start".to_owned(), json!(rate.tick_of(40).0));
    values.insert("clipId".to_owned(), json!(9_000));
    let at = b.kdm_state().list(&track, "clips").map(|clips| clips.len()).unwrap_or_else(|error| panic!("clips: {error}"));
    b.record(&person("b"), |tx| {
        let made = tx.create("Clip", values.clone())?;
        tx.list_insert(&track, "clips", at, &made)?;
        Ok(())
    })
    .unwrap_or_else(|error| panic!("b's clip: {error}"));
    sync(&mut b, &mut a);
    let mut ids = clip_ids(&a.model().project);
    ids.sort_unstable();
    let mut unique = ids.clone();
    unique.dedup();
    assert_eq!(ids, unique, "every clip has its own id: {ids:?}");
    assert!(ids.contains(&9_000), "{ids:?}");
    let mut b_ids = clip_ids(&b.model().project);
    b_ids.sort_unstable();
    assert_eq!(ids, b_ids, "both KDM states read the same ids");
}
