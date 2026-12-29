//! The command bridge to the project's KDM state: every mutating
//! command replicates as one transaction, a second session that imports it reproduces the
//! project, undo after a remote edit keeps the remote edit and reverts only the local one, a
//! coalesced drag is one undo step, playhead and selection changes write nothing, two sessions
//! that take turns editing one line of changes hold the same project, an undo the KDM state passes
//! over keeps the history in step with it, and a KDM state the write depth limit refuses is left (a
//! visible reset) and rebuilt by the next edit that fits.

use kdm_model::kition_kit::kdm::live_port::LiveRequest;
use kition_film_engine::comments::Caller;
use kition_film_engine::{Event, Origin, Session, UndoScope, Version};
use kition_film_project::ClipId;
use kition_media_time::Tick;
use serde_json::{Value, json};

fn new_session() -> Session {
    let mut s = Session::default();
    s.execute("file.openDemoProject", json!({})).unwrap();
    s
}

/// A second session holding a KDM state of `a`'s active project, open on the same sequence
/// (`open_snapshot` resets per-person state, including which sequence is active, to its usual
/// defaults: this picks one so the peer can run sequence-targeted commands too).
fn peer(a: &mut Session) -> Session {
    let mut b = Session::default();
    b.open_snapshot(&a.snapshot().unwrap()).unwrap();
    let seq = b.project.sequences().next().map(|i| i.id);
    b.state.active_sequence = seq;
    b.state.open_sequences = seq.into_iter().collect();
    b
}

/// Sends `from`'s changes that `to` lacks to `to`.
fn send(from: &mut Session, to: &mut Session) {
    let since = to.version().unwrap();
    let bytes = from.export_changes(&since).unwrap();
    to.import_changes(&bytes).unwrap();
}

/// Exchanges changes both ways until the two hold the same version (or panics after a generous
/// number of rounds): the side that wrote since the last exchange hands its changes over.
fn sync(a: &mut Session, b: &mut Session) {
    for _ in 0..8 {
        send(a, b);
        send(b, a);
        if a.version().unwrap() == b.version().unwrap() {
            return;
        }
    }
    panic!("the KDM states did not converge");
}

/// `a` and `b` hold the same replicated state and the same project content (ids aside).
fn assert_same(a: &mut Session, b: &mut Session, what: &str) {
    assert_eq!(a.state_hash().unwrap(), b.state_hash().unwrap(), "{what}: KDM states differ");
    let left = serde_json::to_value(kdm_model::normalize(&a.project)).unwrap();
    let right = serde_json::to_value(kdm_model::normalize(&b.project)).unwrap();
    assert_eq!(left, right, "{what}: projects differ");
}

fn first_video_clip(s: &Session) -> ClipId {
    s.active_sequence().unwrap().video_tracks[0].items.first().unwrap().id
}

fn scale_of(s: &Session, clip: u64) -> f64 {
    s.active_sequence().unwrap().find_item(ClipId(clip)).unwrap().1.effect("motion").unwrap().param("scale").unwrap().value.as_f64().unwrap()
}

#[test]
fn one_command_one_transaction_reproduces_in_a_peer() {
    let cases: Vec<(&str, fn(&mut Session))> = vec![
        ("timeline.trim", |s| {
            let c = first_video_clip(s).0;
            s.execute("timeline.trim", json!({"clip": c, "edge": "in", "mode": "regular", "delta": s.sequence_rate().tick_of(3).0})).unwrap();
        }),
        ("edit.rippleDelete", |s| {
            // Ripple shifts every sync-locked track; unlock the others first so it is not
            // refused by a clip the ripple would have to overlap elsewhere.
            for name in ["V2", "V3", "A1", "A2", "A3"] {
                let _ = s.execute("timeline.setTrack", json!({"track": name, "syncLock": false}));
            }
            let c = s.active_sequence().unwrap().video_tracks[0].items[1].id.0;
            s.execute("edit.rippleDelete", json!({"clips": [c]})).unwrap();
        }),
        ("sequence.addEditAllTracks (split)", |s| {
            let item = s.active_sequence().unwrap().find_item(first_video_clip(s)).unwrap().1.clone();
            s.set_playhead(kition_media_time::Tick(item.start.0 + item.duration.0 / 2));
            s.execute("sequence.addEditAllTracks", json!({})).unwrap();
        }),
        ("timeline.move", |s| {
            let c = first_video_clip(s).0;
            let end = s.active_sequence().unwrap().duration();
            s.execute("timeline.move", json!({"moves": [{"clip": c, "track": "V1", "time": end.0}], "linked": false})).unwrap();
        }),
        ("effect.setParam", |s| {
            let c = first_video_clip(s).0;
            s.execute("effect.setParam", json!({"clip": c, "effect": "motion", "param": "scale", "value": 0.5})).unwrap();
        }),
        ("sequence.addTracks", |s| {
            s.execute("sequence.addTracks", json!({})).unwrap();
        }),
    ];
    for (name, run) in cases {
        let mut a = new_session();
        let mut b = peer(&mut a);
        let version = a.version().unwrap();
        run(&mut a);
        assert_ne!(a.version().unwrap(), version, "{name}: wrote a change");
        assert_eq!(a.history.undo.last().unwrap().2, 1, "{name}: exactly one KDM state undo step");
        send(&mut a, &mut b);
        assert_same(&mut a, &mut b, name);
    }
}

#[test]
fn undo_after_a_remote_edit_keeps_it_and_reverts_only_the_local_one() {
    let mut a = new_session();
    let mut b = peer(&mut a);
    // `a` and `b` are two views of the same replicated content, but each minted its own local
    // ids for it (a peer's `open_snapshot` does not know `a`'s): find "the second clip on V1" on
    // each side separately rather than assuming the same `ClipId` names it on both.
    let shared = first_video_clip(&a).0;
    let other_on_a = a.active_sequence().unwrap().video_tracks[0].items[1].id.0;
    let other_on_b = b.active_sequence().unwrap().video_tracks[0].items[1].id.0;
    let scale_before = scale_of(&a, shared);
    // The demo project's first clip is not cut in at its source's zero (see `demo.rs`'s
    // `cuts`): compare the trim's undo against this clip's own actual starting point, not 0.
    let source_in_before = a.active_sequence().unwrap().find_item(ClipId(shared)).unwrap().1.source_in;

    // One line of changes: the local trim reaches `b`, then `b`'s edit reaches `a`.
    a.execute("timeline.trim", json!({"clip": shared, "edge": "in", "mode": "regular", "delta": a.sequence_rate().tick_of(3).0})).unwrap();
    sync(&mut a, &mut b);
    b.execute("effect.setParam", json!({"clip": other_on_b, "effect": "motion", "param": "scale", "value": 0.42})).unwrap();
    sync(&mut a, &mut b);
    assert_same(&mut a, &mut b, "exchanged");
    assert_eq!(scale_of(&a, other_on_a), 0.42, "the remote change arrived");

    assert!(a.undo().is_some(), "the local trim undoes");
    assert_eq!(a.active_sequence().unwrap().find_item(ClipId(shared)).unwrap().1.source_in, source_in_before, "the local trim is gone");
    assert_eq!(scale_of(&a, other_on_a), 0.42, "the remote change survives the local undo");
    assert_eq!(scale_of(&a, shared), scale_before);

    sync(&mut a, &mut b);
    assert_same(&mut a, &mut b, "after the undo");
}

#[test]
fn a_coalesced_drag_is_one_undo_step() {
    let mut s = new_session();
    let c = first_video_clip(&s).0;
    let before = scale_of(&s, c);
    let past = s.history.undo.len();
    for v in [0.9, 0.7, 0.5, 0.3] {
        s.execute("effect.setParam", json!({"clip": c, "effect": "motion", "param": "scale", "value": v, "merge": true})).unwrap();
    }
    assert_eq!(s.history.undo.len(), past + 1, "one history step");
    assert_eq!(s.history.undo.last().unwrap().2, 1, "one KDM state undo step for the whole drag");
    assert!(s.undo().is_some());
    assert_eq!(scale_of(&s, c), before, "one undo takes the whole drag back");
    assert!(s.redo().is_some());
    assert_eq!(scale_of(&s, c), 0.3);
}

#[test]
fn playhead_and_selection_changes_write_nothing() {
    let mut a = new_session();
    let mut b = peer(&mut a);
    let version = a.version().unwrap();
    let hash = a.state_hash().unwrap();
    a.execute("playhead.set", json!({"time": 508032000000_i64})).unwrap();
    let c = first_video_clip(&a).0;
    a.execute("timeline.select", json!({"clips": [c]})).unwrap();
    assert_eq!(a.version().unwrap(), version, "no transaction");
    assert_eq!(a.state_hash().unwrap(), hash);
    assert!(!a.state.selection.is_empty());
    assert!(b.state.selection.is_empty(), "the peer's own state is untouched");
    send(&mut a, &mut b);
    assert_same(&mut a, &mut b, "after exporting (nothing to export)");
}

/// Kition platform KitModel 1.1 M12a: on one KDM state, the person's undo and an agent's undo each
/// take back only their own steps and keep the other's.
#[test]
fn agent_edits_record_their_origin_and_undo_in_their_own_scope() {
    let mut s = new_session();
    let agent = Origin::agent("test");
    let c = first_video_clip(&s).0;
    let before = scale_of(&s, c);
    s.execute_as("effect.setParam", json!({"clip": c, "effect": "motion", "param": "scale", "value": 0.55}), &agent).unwrap();
    assert_eq!(s.origin(), kition_film_engine::kdm_bridge::local_person(), "the origin is restored after the call");
    assert_eq!(scale_of(&s, c), 0.55);
    assert!(s.undo().is_none(), "the person has no step of their own to undo");
    assert_eq!(scale_of(&s, c), 0.55, "and the person's undo keeps the agent's edit");
    s.execute_as("edit.undo", json!({}), &agent).unwrap();
    assert_eq!(scale_of(&s, c), before, "the agent's undo takes it back");
    assert_same_as_kdm_state(&mut s);
}

/// M12a: an agent's undo of a step under the person's later edit (of another clip: a later write
/// to the same register keeps what it wrote) keeps the person's edit, and `edit.undo`'s `scope`
/// (engine rule E14a) names whose step to undo.
#[test]
fn an_agent_undo_under_the_persons_later_step_keeps_the_persons_edit() {
    let mut s = new_session();
    let agent = Origin::agent("test");
    let items = &s.active_sequence().unwrap().video_tracks[0].items;
    let (c, d) = (items[0].id.0, items[1].id.0);
    let before = scale_of(&s, c);
    s.execute_as("effect.setParam", json!({"clip": c, "effect": "motion", "param": "scale", "value": 0.55}), &agent).unwrap();
    s.execute("effect.setParam", json!({"clip": d, "effect": "motion", "param": "rotation", "value": 30.0})).unwrap();
    s.execute("edit.undo", json!({"scope": "agent"})).unwrap();
    assert_eq!(scale_of(&s, c), before, "the agent's step is undone");
    assert_eq!(rotation_of(&s, d), 30.0, "the person's later edit stays");
    s.execute_as("edit.redo", json!({}), &agent).unwrap();
    assert_eq!(scale_of(&s, c), 0.55, "the agent's redo brings its step back");
    assert_eq!(rotation_of(&s, d), 30.0);
    assert!(s.execute("edit.undo", json!({"scope": "other"})).is_err(), "an unknown scope is refused");
    assert_same_as_kdm_state(&mut s);
}

/// Sets a Motion parameter of `clip` as `origin`, `drag` a move of the person's fader.
fn set_motion(s: &mut Session, clip: u64, param: &str, value: f64, drag: bool, origin: &Origin) {
    s.execute_as("effect.setParam", json!({"clip": clip, "effect": "motion", "param": param, "value": value, "merge": drag}), origin).unwrap();
}

/// M12a: what a host changes (`system`) is no step. The person's steps, done and undone, are the
/// ones they were, and undoing and redoing them keeps the host's change, as undoing an agent's does.
// regressions/issue-host-change-in-persons-undo
#[test]
fn what_a_host_changes_is_no_step_of_the_persons_undo() {
    let mut s = new_session();
    let (person, agent, host) = (Origin::person("person:local"), Origin::agent("test"), Origin::system("sync"));
    let items = &s.active_sequence().unwrap().video_tracks[0].items;
    let (c, d) = (items[0].id.0, items[1].id.0);
    let (scale, rotation) = (scale_of(&s, c), rotation_of(&s, c));
    set_motion(&mut s, c, "scale", 0.5, false, &person);
    set_motion(&mut s, c, "rotation", 30.0, false, &person);
    assert!(s.undo().is_some());
    let steps = (s.history.undo.len(), s.history.redo.len());

    set_motion(&mut s, d, "scale", 0.25, false, &host);
    s.execute_as("effect.setParam", json!({"clip": d, "effect": "motion", "param": "nothing", "value": 1.0}), &host).unwrap_err();
    assert_eq!((s.history.undo.len(), s.history.redo.len()), steps, "the person's steps, done and undone");
    assert_same_as_kdm_state(&mut s);

    assert!(s.redo().is_some(), "the step undone before the host's change comes back");
    assert_eq!((rotation_of(&s, c), scale_of(&s, d)), (30.0, 0.25));
    assert_same_as_kdm_state(&mut s);
    assert!(s.undo().is_some() && s.undo().is_some() && s.undo().is_none(), "the person's two steps and no more");
    assert_eq!((scale_of(&s, c), rotation_of(&s, c)), (scale, rotation));
    let _ = s.execute_as("edit.undo", json!({}), &agent);
    assert_eq!(scale_of(&s, d), 0.25, "the host's change stays");
    assert_same_as_kdm_state(&mut s);
    assert_eq!(s.kdm_resets(), 0);
}

/// A host's change in the middle of what the person is doing: a fader drag goes on as a step of its
/// own, and a trim being played becomes the person's step first.
// regressions/issue-host-change-in-persons-undo
#[test]
fn what_a_host_changes_stays_out_of_the_persons_gesture() {
    let mut s = new_session();
    let (person, host) = (Origin::person("person:local"), Origin::system("sync"));
    let items = &s.active_sequence().unwrap().video_tracks[0].items;
    let (c, d) = (items[0].id.0, items[1].id.0);
    let (scale, end) = (scale_of(&s, c), items[0].end());
    set_motion(&mut s, c, "scale", 0.9, true, &person);
    set_motion(&mut s, c, "scale", 0.7, true, &person);
    set_motion(&mut s, d, "scale", 0.25, true, &host);
    set_motion(&mut s, c, "scale", 0.5, true, &person);
    set_motion(&mut s, c, "scale", 0.3, true, &person);
    assert_eq!(s.history.undo.len(), 2, "the drag before the host's change, and after it");
    assert!(s.undo().is_some());
    assert_eq!((scale_of(&s, c), scale_of(&s, d)), (0.7, 0.25));
    assert!(s.undo().is_some());
    assert_eq!((scale_of(&s, c), scale_of(&s, d)), (scale, 0.25));
    assert_same_as_kdm_state(&mut s);

    let cut = |s: &Session| s.active_sequence().unwrap().video_tracks[0].items[0].end();
    s.execute("trim.selectEditPoint", json!({"clip": c, "edge": "out", "kind": "roll"})).unwrap();
    s.execute("trim.shuttle", json!({"direction": "forward", "clock": 10000})).unwrap();
    s.execute("trim.tick", json!({"clock": 10500})).unwrap();
    let rolled = cut(&s);
    assert_ne!(rolled, end);
    set_motion(&mut s, d, "rotation", 45.0, false, &host);
    assert_eq!((cut(&s), s.history.undo.len()), (rolled, 1), "the trim is the person's step");
    assert!(s.undo().is_some());
    assert_eq!((cut(&s), rotation_of(&s, d)), (end, 45.0), "undone without the host's change");
    assert_same_as_kdm_state(&mut s);
    assert_eq!(s.kdm_resets(), 0);
}

/// An agent's call in the middle of the person's fader drag, a read, one that is refused or an edit,
/// leaves the drag the one step it is, in a project edited live too: one Undo takes all of it back and
/// keeps what the agent did.
// regressions/issue-agent-call-in-persons-drag
#[test]
fn what_an_agent_calls_leaves_the_persons_drag_one_step() {
    for live in [false, true] {
        let mut s = new_session();
        let (person, agent) = (Origin::person("person:local"), Origin::agent("test"));
        let items = &s.active_sequence().unwrap().video_tracks[0].items;
        let (c, d) = (items[0].id.0, items[1].id.0);
        let (scale, rotation) = (scale_of(&s, c), rotation_of(&s, d));
        if live {
            LiveRequest::Start(0).through(|ticket| s.import_changes(ticket).map_err(|e| e.to_string()), str::to_owned).unwrap();
        }
        set_motion(&mut s, d, "rotation", 10.0, false, &person);
        let steps = s.history.undo.len();
        set_motion(&mut s, c, "scale", 0.9, true, &person);
        s.execute_as("effect.list", json!({}), &agent).unwrap();
        set_motion(&mut s, c, "scale", 0.8, true, &person);
        s.execute_as("effect.setParam", json!({"clip": d, "effect": "motion", "param": "nothing", "value": 1.0}), &agent).unwrap_err();
        set_motion(&mut s, c, "scale", 0.7, true, &person);
        // More moves than the KDM state keeps steps, with an agent's call after each: reads, refusals, and
        // one that edits.
        for step in 1..=130 {
            set_motion(&mut s, c, "scale", 0.7 - f64::from(step) * 0.004, true, &person);
            match step {
                65 => set_motion(&mut s, d, "scale", 0.25, false, &agent),
                _ if step % 10 == 0 => {
                    let nothing = json!({"clip": d, "effect": "motion", "param": "nothing", "value": 1.0});
                    s.execute_as("effect.setParam", nothing, &agent).unwrap_err();
                }
                _ => {
                    s.execute_as("effect.list", json!({}), &agent).unwrap();
                }
            }
        }
        let end = scale_of(&s, c);
        assert_eq!(s.history.undo.len(), steps + 1, "the drag is one step, live: {live}");
        assert_same_as_kdm_state(&mut s);
        assert!(s.undo().is_some());
        assert_eq!((scale_of(&s, c), scale_of(&s, d)), (scale, 0.25), "live: {live}");
        assert_same_as_kdm_state(&mut s);
        assert!(s.redo().is_some());
        assert_eq!((scale_of(&s, c), scale_of(&s, d)), (end, 0.25), "live: {live}");
        assert!(s.undo().is_some() && s.undo().is_some());
        assert_eq!((scale_of(&s, c), rotation_of(&s, d)), (scale, rotation), "the step under it is still its own");
        s.execute_as("edit.undo", json!({}), &agent).unwrap();
        assert_ne!(scale_of(&s, d), 0.25, "and so is the agent's");
        assert_same_as_kdm_state(&mut s);
        assert_eq!(s.kdm_resets(), 0);
    }
}

/// A colleague's change that arrives between two moves of the person's drag leaves the drag the one
/// step it is: Undo takes all of it back, and nothing of the colleague's.
// regressions/issue-agent-call-in-persons-drag
#[test]
fn a_colleagues_change_leaves_the_persons_drag_one_step() {
    let mut s = new_session();
    let person = Origin::person("person:local");
    let items = &s.active_sequence().unwrap().video_tracks[0].items;
    let (c, d) = (items[0].id.0, items[1].id.0);
    let scale = scale_of(&s, c);
    let mut colleague = peer(&mut s);
    let theirs = colleague.active_sequence().unwrap().video_tracks[0].items[1].id.0;
    set_motion(&mut s, d, "rotation", 10.0, false, &person);
    let steps = s.history.undo.len();
    set_motion(&mut s, c, "scale", 0.9, true, &person);
    set_motion(&mut s, c, "scale", 0.8, true, &person);
    sync(&mut s, &mut colleague);
    set_motion(&mut colleague, theirs, "scale", 0.25, false, &person);
    sync(&mut s, &mut colleague);
    assert_eq!(scale_of(&s, d), 0.25);
    set_motion(&mut s, c, "scale", 0.7, true, &person);
    set_motion(&mut s, c, "scale", 0.6, true, &person);
    assert_eq!(s.history.undo.len(), steps + 1, "the drag is one step");
    assert_same_as_kdm_state(&mut s);
    assert!(s.undo().is_some());
    assert_eq!((scale_of(&s, c), scale_of(&s, d), rotation_of(&s, d)), (scale, 0.25, 10.0));
    assert!(s.redo().is_some());
    assert_eq!((scale_of(&s, c), scale_of(&s, d)), (0.6, 0.25));
    sync(&mut s, &mut colleague);
    assert_same(&mut s, &mut colleague, "after the drag");
    assert_eq!(s.kdm_resets(), 0);
}

/// The KDM state keeps fewer steps than the history. Past them a step from before the host's change has
/// only its own snapshot to go back to, which lacks that change: there is then nothing more to undo,
/// rather than the host's change undone with it. The person's steps and an agent's alike.
// regressions/issue-host-change-in-persons-undo
#[test]
fn what_a_host_changes_outlasts_the_steps_the_kdm_state_keeps() {
    let host = Origin::system("sync");
    for origin in [Origin::person("person:local"), Origin::agent("test")] {
        let scope = UndoScope::of(origin.kind);
        let mut s = new_session();
        for edit in 0..=100 {
            s.execute_as("timeline.setTrack", json!({"track": "V1", "name": format!("Edit {edit}")}), &origin).unwrap();
        }
        s.execute_as("timeline.setTrack", json!({"track": "V2", "name": "Host"}), &host).unwrap();
        for _ in 0..100 {
            assert!(s.undo_in(scope).is_some());
        }
        assert_eq!(s.undo_in(scope), None, "the first step is out of reach");
        let names = |s: &Session| (track_name(&s.project, 0), track_name(&s.project, 1));
        assert_eq!(names(&s), (Some("Edit 0".into()), Some("Host".into())));
        for _ in 0..100 {
            assert!(s.redo_in(scope).is_some());
        }
        assert_eq!(names(&s), (Some("Edit 100".into()), Some("Host".into())));
        assert_eq!(s.kdm_resets(), 0);
        assert_same_as_kdm_state(&mut s);
    }
}

/// A host's move of an item in its bin stays when the person undoes something else: the items are in
/// the KDM state's order, in the editor as in the file, and the bin among them is where it was.
// regressions/issue-host-change-in-persons-undo
#[test]
fn what_a_host_changes_in_a_bins_order_stays() {
    let mut s = new_session();
    let duration = 508_032_000_000_i64;
    let matte = s.execute("item.newColorMatte", json!({"color": {"rgb": "#FF0000"}, "duration": duration})).unwrap()["item"].clone();
    let bars = s.execute("item.newBarsAndTone", json!({"duration": duration})).unwrap()["item"].clone();
    let bin = s.execute("bin.add", json!({"name": "Picks"})).unwrap()["bin"].clone();
    s.execute("project.moveToBin", json!({"items": [matte], "bin": bin})).unwrap();
    s.execute("bin.add", json!({"name": "Inner", "parent": bin})).unwrap();
    s.execute("project.moveToBin", json!({"items": [bars], "bin": bin})).unwrap();
    // What "Picks" lists, in order.
    let listed = |p: &kition_film_project::Project| -> Vec<String> {
        use kition_film_project::BinEntry;
        let picks = p.root.children.iter().find_map(|entry| match entry {
            BinEntry::Bin(bin) if bin.name == "Picks" => Some(bin.clone()),
            _ => None,
        });
        let name = |entry: &BinEntry| match entry {
            BinEntry::Item(id) => p.item(*id).unwrap().name.clone(),
            BinEntry::Bin(bin) => bin.name.clone(),
        };
        picks.unwrap().children.iter().map(name).collect()
    };
    let before = listed(&s.project);
    assert_eq!(before[1], "Inner", "between the two items: {before:?}");
    s.execute("timeline.setTrack", json!({"track": "V1", "name": "Mine"})).unwrap();
    s.execute_as("project.moveToBin", json!({"items": [matte], "bin": bin}), &Origin::system("sync")).unwrap();

    let (matte, bars) = (before[0].as_str(), before[2].as_str());
    for (step, shown) in [("undone", ["Inner", bars, matte]), ("redone", ["Inner", bars, matte])] {
        assert!(if step == "undone" { s.undo() } else { s.redo() }.is_some());
        assert_eq!(listed(&s.project), shown, "{step}");
        assert_eq!(canonical(&s.project), canonical(&kdm_state_project(&mut s)), "{step}: as the KDM state has it");
        let mut saved = listed(&kdm_model::file::decode(&s.file_bytes().unwrap()).unwrap().project);
        saved.retain(|name| name != "Inner");
        assert_eq!(saved, [bars, matte], "{step}: and the file");
    }
    assert_eq!(s.kdm_resets(), 0);
}

/// A host's call that changes nothing, a read or one that is refused, leaves the trim the person plays
/// as it was: it can still be given up, and what was undone before it redone. So does an agent's read.
// regressions/issue-host-change-in-persons-undo
#[test]
fn what_a_host_reads_or_is_refused_leaves_the_persons_trim_playing() {
    let mut s = new_session();
    let (agent, host) = (Origin::agent("test"), Origin::system("sync"));
    let items = &s.active_sequence().unwrap().video_tracks[0].items;
    let (c, end) = (items[0].id.0, items[0].end());
    let scale = scale_of(&s, c);
    set_motion(&mut s, c, "scale", 0.5, false, &Origin::person("person:local"));
    assert!(s.undo().is_some());
    let cut = |s: &Session| s.active_sequence().unwrap().video_tracks[0].items[0].end();
    s.execute("trim.selectEditPoint", json!({"clip": c, "edge": "out", "kind": "roll"})).unwrap();
    s.execute("trim.shuttle", json!({"direction": "forward", "clock": 10000})).unwrap();
    s.execute("trim.tick", json!({"clock": 10500})).unwrap();
    let rolled = cut(&s);
    assert_ne!(rolled, end);
    let version = s.kdm().unwrap().version();

    let list = |s: &mut Session| s.execute("effect.list", json!({}));
    let refused = |s: &mut Session| -> Result<Value, kition_film_engine::EngineError> {
        s.execute("timeline.setTrack", json!({"track": "V1", "name": "Host"}))?;
        s.execute("timeline.setTrack", json!({"track": 987654, "name": "Nobody"}))
    };
    let nothing = json!({"clip": c, "effect": "motion", "param": "nothing", "value": 1.0});
    let nowhere = json!({"clip": 987654, "edge": "out", "kind": "roll"});
    let calls: [(&str, &dyn Fn(&mut Session) -> bool); 6] = [
        ("a host's read of its own form", &|s| s.execute_grouped_as("effect.list", &host, list).is_ok()),
        ("a host's read", &|s| s.execute_as("effect.list", json!({}), &host).is_ok()),
        ("a host's call refused half way", &|s| s.execute_grouped_as("timeline.setTrack", &host, refused).is_err()),
        ("a host's refused call", &|s| s.execute_as("effect.setParam", nothing.clone(), &host).is_err()),
        ("a host's refused trim command", &|s| s.execute_as("trim.selectEditPoint", nowhere.clone(), &host).is_err()),
        ("an agent's read", &|s| s.execute_grouped_as("effect.list", &agent, list).is_ok()),
    ];
    for (call, run) in calls {
        assert!(run(&mut s), "{call}");
        assert!(s.trim_play.dynamic.is_some(), "{call} ended the trim");
        assert_eq!((s.history.undo.len(), s.history.redo.len()), (0, 1), "{call}: the steps done and undone");
        assert_eq!(cut(&s), rolled, "{call}");
        assert_ne!(track_name(&s.project, 0).as_deref(), Some("Host"), "{call}");
        assert_eq!(s.kdm().unwrap().version(), version, "{call} wrote the trim");
    }
    s.execute("trim.tick", json!({"clock": 11000})).unwrap();
    assert_ne!(cut(&s), rolled, "it plays on");
    s.execute("trim.cancelDynamic", json!({})).unwrap();
    assert_eq!((cut(&s), scale_of(&s, c)), (end, scale));
    assert!(s.redo().is_some(), "what was undone before the trim is still there");
    assert_eq!(scale_of(&s, c), 0.5);

    s.execute("trim.playAround", json!({"clock": 12000})).unwrap();
    s.execute_grouped_as("effect.list", &host, list).unwrap();
    assert!(s.trim_play.around.is_some(), "the loop goes on");

    // One that chooses another edit point ends the trim, which is then the person's step.
    let steps = s.history.undo.len();
    s.execute("trim.shuttle", json!({"direction": "forward", "clock": 13000})).unwrap();
    s.execute("trim.tick", json!({"clock": 13500})).unwrap();
    s.execute_as("trim.selectEditPoint", json!({"clip": c, "edge": "in", "kind": "trim"}), &host).unwrap();
    assert!(s.trim_play.dynamic.is_none());
    assert_eq!((cut(&s), s.history.undo.len()), (rolled, steps + 1));
    assert!(s.undo().is_some());
    assert_eq!(cut(&s), end);
    assert_same_as_kdm_state(&mut s);
    assert_eq!(s.kdm_resets(), 0);
}

/// Undoing a step that has nothing to do with a bin leaves it as it is by then, its sub-bins among its
/// items too, when somebody else moved things in it since; a step that moved something in it takes it
/// back to what it was.
// regressions/issue-undo-keeps-sub-bin-place
#[test]
fn an_undo_leaves_the_sub_bins_of_a_bin_it_does_not_touch() {
    use kition_film_project::BinEntry;
    let mut s = new_session();
    let duration = 508_032_000_000_i64;
    let red = s.execute("item.newColorMatte", json!({"name": "Red", "color": {"rgb": "#FF0000"}, "duration": duration})).unwrap()["item"].clone();
    let blue = s.execute("item.newColorMatte", json!({"name": "Blue", "color": {"rgb": "#0000FF"}, "duration": duration})).unwrap()["item"].clone();
    let bin = s.execute("bin.add", json!({"name": "Picks"})).unwrap()["bin"].clone();
    s.execute("project.moveToBin", json!({"items": [red], "bin": bin})).unwrap();
    s.execute("bin.add", json!({"name": "Inner", "parent": bin})).unwrap();
    s.execute("project.moveToBin", json!({"items": [blue], "bin": bin})).unwrap();
    // What "Picks" lists, in order: an item by its id, "Inner" by nothing.
    let listed = |s: &Session| -> Vec<Value> {
        let picks = s.project.root.children.iter().find_map(|entry| match entry {
            BinEntry::Bin(bin) if bin.name == "Picks" => Some(bin.clone()),
            _ => None,
        });
        let entry = |entry: &BinEntry| if let BinEntry::Item(id) = entry { json!(id.0) } else { Value::Null };
        picks.unwrap().children.iter().map(entry).collect()
    };
    assert_eq!(listed(&s), [red.clone(), Value::Null, blue.clone()]);
    let agent = Origin::agent("test");
    let name = |name: &str| json!({"track": "V1", "name": name});

    s.execute("timeline.setTrack", name("Mine")).unwrap();
    s.execute_as("project.moveToBin", json!({"items": [red], "bin": bin}), &agent).unwrap();
    let moved = [Value::Null, blue.clone(), red.clone()];
    assert_eq!(listed(&s), moved);
    assert!(s.undo().is_some());
    assert_eq!(listed(&s), moved, "undone");
    assert!(s.redo().is_some());
    assert_eq!(listed(&s), moved, "done again");

    s.execute("project.moveToBin", json!({"items": [blue], "bin": bin})).unwrap();
    s.execute_as("timeline.setTrack", name("Theirs"), &agent).unwrap();
    assert_eq!(listed(&s), [Value::Null, red.clone(), blue.clone()]);
    assert!(s.undo().is_some());
    assert_eq!(listed(&s), moved, "the move in it is undone");
    assert_eq!(canonical(&s.project), canonical(&kdm_state_project(&mut s)));
    assert_eq!(s.kdm_resets(), 0);
}

/// A move of the person's in a bin is undone and done again as it was made, an item past a sub-bin too,
/// whatever an agent did elsewhere since; and a step that has nothing to do with the bin leaves it as
/// the agent's own move has it, however many steps are undone.
// regressions/issue-undo-keeps-sub-bin-place
#[test]
fn a_move_past_a_sub_bin_is_undone_as_it_was_made() {
    use kition_film_project::BinEntry;
    // What a bin at the top lists: the names of its sub-bins and the ids of its items.
    let listed = |s: &Session| -> Vec<Value> {
        let picks = s.project.root.children.iter().find_map(|entry| match entry {
            BinEntry::Bin(bin) if bin.name == "Picks" => Some(&bin.children),
            _ => None,
        });
        let entry = |entry: &BinEntry| match entry {
            BinEntry::Item(id) => json!(id.0),
            BinEntry::Bin(bin) => json!(bin.name),
        };
        picks.unwrap().iter().map(entry).collect()
    };
    let agent = Origin::agent("test");
    let mut s = new_session();
    let matte = |s: &mut Session, name: &str| {
        let color = json!({"name": name, "color": {"rgb": "#FF0000"}, "duration": 508_032_000_000_i64});
        s.execute("item.newColorMatte", color).unwrap()["item"].clone()
    };
    // The person names one track, the agent another.
    let mine = |s: &mut Session, name: &str| s.execute("timeline.setTrack", json!({"track": "V1", "name": name})).unwrap();
    let theirs = |s: &mut Session, name: &str| s.execute_as("timeline.setTrack", json!({"track": "V2", "name": name}), &agent).unwrap();
    let (red, blue) = (matte(&mut s, "Red"), matte(&mut s, "Blue"));
    let bin = s.execute("bin.add", json!({"name": "Picks"})).unwrap()["bin"].clone();
    s.execute("project.moveToBin", json!({"items": [red], "bin": bin})).unwrap();
    s.execute("bin.add", json!({"name": "Inner", "parent": bin})).unwrap();
    let (before, after) = ([red.clone(), json!("Inner")], [json!("Inner"), red.clone()]);
    assert_eq!(listed(&s), before);

    s.execute("project.moveToBin", json!({"items": [red], "bin": bin})).unwrap();
    assert_eq!(listed(&s), after);
    theirs(&mut s, "One");
    assert!(s.undo().is_some());
    assert_eq!(listed(&s), before, "undone");
    theirs(&mut s, "Two");
    assert!(s.redo().is_some());
    assert_eq!(listed(&s), after, "done again");

    s.execute("project.moveToBin", json!({"items": [blue], "bin": bin})).unwrap();
    mine(&mut s, "One");
    s.execute_as("project.moveToBin", json!({"items": [red], "bin": bin}), &agent).unwrap();
    mine(&mut s, "Two");
    theirs(&mut s, "Three");
    for step in ["the second name", "the first name"] {
        assert!(s.undo().is_some());
        assert_eq!(listed(&s), [json!("Inner"), blue.clone(), red.clone()], "{step} undone");
    }
    assert_eq!(canonical(&s.project), canonical(&kdm_state_project(&mut s)));
    assert_eq!(s.kdm_resets(), 0);
}

/// The person plays a trim of the end of the first clip of V1: where it is by then.
fn playing_a_trim(s: &mut Session, clip: u64) -> Tick {
    let start = cut_of(s);
    s.execute("trim.selectEditPoint", json!({"clip": clip, "edge": "out", "kind": "roll"})).unwrap();
    s.execute("trim.shuttle", json!({"direction": "forward", "clock": 10000})).unwrap();
    s.execute("trim.tick", json!({"clock": 10500})).unwrap();
    assert_ne!(cut_of(s), start);
    cut_of(s)
}

/// The end of the first clip of V1.
fn cut_of(s: &Session) -> Tick {
    s.active_sequence().unwrap().video_tracks[0].items[0].end()
}

// regressions/issue-trim-across-reread
#[test]
fn playing_trim_on_reread_stays_one_step_with_the_files_other_edits() {
    for saved_during_playback in [false, true] {
        let mut s = new_session();
        let (clip, end) = (first_video_clip(&s).0, cut_of(&s));
        let (snapshot, before) = (s.snapshot().unwrap(), s.file_bytes().unwrap());
        let steps = s.history.undo.len();
        let rolled = playing_a_trim(&mut s, clip);
        let bytes = if saved_during_playback { s.file_bytes().unwrap() } else { before };
        let mut fresh = Session::default();
        fresh.open_with_kdm_state(&bytes, &snapshot).unwrap();
        fresh.execute("timeline.setTrack", json!({"track": "V3", "name": "Outside"})).unwrap();

        assert!(s.reconcile_file(&fresh).unwrap());
        assert_eq!(cut_of(&s), rolled);
        assert!(s.trim_play.dynamic.is_some());
        assert_eq!(s.is_dirty(), !saved_during_playback);
        assert_eq!(s.history.undo.len(), steps);
        s.execute("trim.tick", json!({"clock": 11000})).unwrap();
        s.execute("trim.shuttleStop", json!({})).unwrap();
        let final_cut = cut_of(&s);
        assert!(final_cut > rolled);
        assert_eq!(s.history.undo.len(), steps + 1);
        assert!(s.undo().is_some());
        assert_eq!(cut_of(&s), end);
        assert_eq!(track_name(&s.project, 2).as_deref(), Some("Outside"));
        assert!(s.redo().is_some());
        assert_eq!(cut_of(&s), final_cut);
        assert_same_as_kdm_state(&mut s);
    }
}

#[test]
fn playing_trim_on_reread_can_be_cancelled_without_losing_the_other_edit() {
    let mut s = new_session();
    let (clip, end) = (first_video_clip(&s).0, cut_of(&s));
    let mut fresh = Session::default();
    fresh.open_with_kdm_state(&s.file_bytes().unwrap(), &s.snapshot().unwrap()).unwrap();
    set_motion(&mut fresh, clip, "scale", 0.25, false, &Origin::person("person:other"));
    let rolled = playing_a_trim(&mut s, clip);
    let steps = s.history.undo.len();
    assert!(s.reconcile_file(&fresh).unwrap());
    assert_eq!((cut_of(&s), scale_of(&s, clip)), (rolled, 0.25));
    s.execute("trim.cancelDynamic", json!({})).unwrap();
    assert_eq!((cut_of(&s), scale_of(&s, clip)), (end, 0.25));
    assert_eq!(s.history.undo.len(), steps);
    assert_same_as_kdm_state(&mut s);
}

#[test]
fn playing_trim_on_reread_refuses_to_apply_the_same_cut_twice() {
    let mut s = new_session();
    let clip = first_video_clip(&s).0;
    let rolled = playing_a_trim(&mut s, clip);
    let mut fresh = Session::default();
    fresh.open_with_kdm_state(&s.file_bytes().unwrap(), &s.snapshot().unwrap()).unwrap();
    set_motion(&mut fresh, clip, "scale", 0.25, false, &Origin::person("person:other"));
    let before = s.version().unwrap();
    assert!(s.reconcile_file(&fresh).is_err());
    assert_eq!(s.version().unwrap(), before);
    assert_eq!(cut_of(&s), rolled);
    assert!(s.trim_play.dynamic.is_some());
    assert_eq!(scale_of(&fresh, clip), 0.25);
}

#[test]
fn playing_trim_on_sequence_switch_ends_in_the_original_tab() {
    for grouped in [false, true] {
        let mut s = new_session();
        let first = s.state.active_sequence.unwrap();
        let second = s.execute("sequence.new", json!({"name": "Second"})).unwrap()["sequence"].clone();
        s.execute("sequence.open", json!({"id": first.0})).unwrap();
        let (clip, end) = (first_video_clip(&s).0, cut_of(&s));
        let rolled = playing_a_trim(&mut s, clip);
        let open = |s: &mut Session| s.execute("sequence.open", json!({"id": second}));
        if grouped {
            let person = Origin::person("person:local");
            let refused = s.execute_grouped_as("Open tabs", &person, |s| {
                open(s)?;
                s.execute("sequence.open", json!({"id": 0}))
            });
            assert!(refused.is_err());
            assert_eq!(s.state.active_sequence, Some(first));
            assert!(s.trim_play.dynamic.is_some());
            assert_eq!(cut_of(&s), rolled);
            s.execute_grouped_as("Open tab", &person, open).unwrap();
        } else {
            open(&mut s).unwrap();
        }
        assert!(!s.trim_play.active());
        assert_eq!(s.state.active_sequence.unwrap().0, second);
        assert_eq!(s.project.sequence(first).unwrap().video_tracks[0].items[0].end(), rolled);
        assert!(s.undo().is_some());
        assert_eq!(s.project.sequence(first).unwrap().video_tracks[0].items[0].end(), end);
        // The new sequence lies after the bins here. The KDM state keeps a bin's items before its bins.
        assert_eq!(s.kdm_resets(), 0);
        assert!(s.kdm().unwrap().holds(&s.project).unwrap(), "the project is the KDM state's");
    }
}

/// Two edit points, one of which has reached the clip after it: both are where they were after the
/// file is read again, and one undo takes both back.
#[test]
fn playing_trim_on_reread_keeps_an_edit_point_that_reached_its_limit() {
    // the edit point at the limit is the last one selected, and the first one
    for held_first in [false, true] {
        let mut s = new_session();
        s.execute("sequence.new", json!({"name": "Two"})).unwrap();
        let frames = |s: &Session, n: i64| s.sequence_rate().tick_of(n).0;
        let long = frames(&s, 100);
        let matte = s.execute("item.newColorMatte", json!({"color": {"rgb": "#FF0000"}, "duration": long})).unwrap()["item"].clone();
        let place = |s: &mut Session, track: &str, time: i64| {
            s.execute("timeline.place", json!({"item": matte, "track": track, "time": time})).unwrap()["clips"][0].as_u64().unwrap()
        };
        let (free, held) = (place(&mut s, "V1", 0), place(&mut s, "V2", 0));
        for clip in [free, held] {
            let shorter = -frames(&s, 50);
            s.execute("timeline.trim", json!({"clip": clip, "edge": "out", "mode": "regular", "delta": shorter})).unwrap();
        }
        // right behind the held one when that is the first: it cannot move at all
        let after = frames(&s, if held_first { 50 } else { 53 });
        place(&mut s, "V2", after);
        let ends = |s: &Session| [free, held].map(|clip| s.active_sequence().unwrap().find_item(ClipId(clip)).unwrap().1.end().0);
        let before = ends(&s);
        assert_eq!(before, [frames(&s, 50); 2]);
        let (snapshot, bytes) = (s.snapshot().unwrap(), s.file_bytes().unwrap());

        let points = if held_first { [held, free] } else { [free, held] };
        for (n, clip) in points.into_iter().enumerate() {
            s.execute("trim.selectEditPoint", json!({"clip": clip, "edge": "out", "kind": "trim", "add": n > 0})).unwrap();
        }
        s.execute("trim.shuttle", json!({"direction": "forward", "clock": 10000})).unwrap();
        s.execute("trim.tick", json!({"clock": 10500})).unwrap();
        let rolled = ends(&s);
        assert_eq!(rolled[1], after, "the clip after it is the limit");
        assert!(rolled[0] > frames(&s, 53));

        let mut fresh = Session::default();
        fresh.open_with_kdm_state(&bytes, &snapshot).unwrap();
        fresh.execute("timeline.setTrack", json!({"track": "V3", "name": "Outside"})).unwrap();
        assert!(s.reconcile_file(&fresh).unwrap());
        assert_eq!(ends(&s), rolled);
        let trim = s.trim_play.dynamic.as_ref().unwrap();
        assert!(!trim.at_limit, "it goes on");
        assert_eq!(trim.offset.0, rolled[0] - before[0], "the trim went as far as its furthest edit point");
        s.execute("trim.tick", json!({"clock": 10500})).unwrap();
        assert_eq!(ends(&s), rolled, "the same moment again moves nothing");
        s.execute("trim.shuttleStop", json!({})).unwrap();
        assert_eq!(ends(&s), rolled);
        assert_eq!(s.kdm_resets(), 0);
        assert!(s.kdm().unwrap().holds(&s.project).unwrap(), "the state and the project say the same");
        assert!(s.undo().is_some());
        assert_eq!(ends(&s), before);
    }
}

/// A call of several commands makes the trim a step before the first of them, so none of them can
/// stop or cancel it: it is refused, and the trim plays on.
#[test]
fn playing_trim_on_a_call_that_steers_it_plays_on() {
    let origins = [Origin::person("person:local"), Origin::agent("test"), Origin::system("host")];
    let commands = ["trim.cancelDynamic", "trim.shuttleStop", "trim.shuttle", "trim.playAround", "trim.tick"];
    for (origin, command) in origins.iter().flat_map(|origin| commands.map(|command| (origin, command))) {
        let mut s = new_session();
        let clip = first_video_clip(&s).0;
        let rolled = playing_a_trim(&mut s, clip);
        let steps = s.history.undo.len();
        let refused = s.execute_grouped_as("Steer", origin, |s| s.execute(command, json!({"clock": 10500})));
        assert!(refused.is_err(), "{command} of {origin:?}");
        assert!(s.trim_play.dynamic.is_some(), "{command} of {origin:?}");
        assert_eq!((cut_of(&s), s.history.undo.len()), (rolled, steps), "{command} of {origin:?}");
        s.execute("trim.shuttleStop", json!({})).unwrap();
        assert_eq!((cut_of(&s), s.history.undo.len()), (rolled, steps + 1), "{command} of {origin:?}");
        assert_same_as_kdm_state(&mut s);
    }
}

#[test]
fn playing_trim_on_reread_stops_looping_when_the_tab_is_gone() {
    let mut s = new_session();
    let first = s.state.active_sequence;
    let second = s.execute("sequence.new", json!({"name": "Second"})).unwrap()["sequence"].clone();
    let mut fresh = Session::default();
    fresh.open_with_kdm_state(&s.file_bytes().unwrap(), &s.snapshot().unwrap()).unwrap();
    fresh.execute("project.delete", json!({"items": [second]})).unwrap();
    s.execute("trim.playAround", json!({"clock": 10000})).unwrap();
    assert!(s.trim_play.around.is_some());
    assert!(s.reconcile_file(&fresh).unwrap());
    assert_eq!(s.state.active_sequence, first);
    assert!(!s.trim_play.active());
}

#[test]
fn playing_trim_on_snapshot_open_cannot_run_in_the_new_sequence() {
    let mut s = new_session();
    let clip = first_video_clip(&s).0;
    playing_a_trim(&mut s, clip);
    let mut other = Session::default();
    other.execute("sequence.new", json!({"name": "Other"})).unwrap();
    s.open_snapshot(&other.snapshot().unwrap()).unwrap();
    s.open_first_sequence();
    assert!(!s.trim_play.active());
    assert!(!s.history.can_undo());
    assert_same_as_kdm_state(&mut s);
}

/// The transport commands a host sends to end the trim the person plays leave it the person's step, as
/// their own do.
// regressions/issue-host-and-persons-trim
#[test]
fn a_host_that_ends_the_persons_trim_leaves_it_their_step() {
    let host = Origin::system("sync");
    for command in ["trim.shuttleStop", "trim.playAround"] {
        let mut s = new_session();
        let (c, end) = (first_video_clip(&s).0, cut_of(&s));
        let steps = s.history.undo.len();
        let rolled = playing_a_trim(&mut s, c);
        s.execute_as(command, json!({"clock": 10500}), &host).unwrap();
        assert!(s.trim_play.dynamic.is_none(), "{command}");
        assert_eq!((cut_of(&s), s.history.undo.len()), (rolled, steps + 1), "{command}: the trim is a step");
        assert_same_as_kdm_state(&mut s);
        assert!(s.undo().is_some());
        assert_eq!(cut_of(&s), end, "{command}: undone");
        assert!(s.redo().is_some());
        assert_eq!(cut_of(&s), rolled, "{command}: done again");
        assert_same_as_kdm_state(&mut s);
    }
}

/// A host that reads the project's stored state while the person plays a trim finds the one from before
/// it: the trim is written once, as the one step it is, when it ends, and Undo takes all of it back.
// regressions/issue-host-and-persons-trim
#[test]
fn what_a_host_reads_of_the_state_leaves_the_playing_trim_unwritten() {
    let mut s = new_session();
    let (person, c, end) = (Origin::person("person:local"), first_video_clip(&s).0, cut_of(&s));
    set_motion(&mut s, c, "scale", 0.5, false, &person);
    let steps = s.history.undo.len();
    let (version, state) = (s.version().unwrap(), s.state_hash().unwrap());
    playing_a_trim(&mut s, c);
    assert_eq!(s.version().unwrap(), version);
    assert_eq!(s.state_hash().unwrap(), state);
    assert!(!s.snapshot().unwrap().is_empty());
    assert!(!s.export_changes(&Version::empty()).unwrap().is_empty());
    let caller = Caller::at(&person, "2026-12-26T00:00:00Z");
    s.comment("comment.list", &json!({}), &person, &caller).unwrap();
    assert_eq!(s.kdm().unwrap().version(), version, "the trim is not written before it ends");

    s.execute("trim.tick", json!({"clock": 11000})).unwrap();
    s.execute("trim.shuttleStop", json!({"clock": 11000})).unwrap();
    assert_eq!(s.history.undo.len(), steps + 1);
    assert_same_as_kdm_state(&mut s);
    assert!(s.undo().is_some());
    assert_eq!((cut_of(&s), scale_of(&s, c)), (end, 0.5), "one Undo takes the whole trim back, and only it");
    assert_same_as_kdm_state(&mut s);
    assert_eq!(s.kdm_resets(), 0);
}

/// An agent's edit while the person plays a trim comes after it: the trim is the person's step and
/// the edit the agent's, each undone alone. Its Undo then takes nothing of the trim.
// regressions/issue-agent-edit-in-persons-trim
#[test]
fn an_agents_edit_comes_after_the_trim_the_person_plays() {
    let agent = Origin::agent("test");
    let mut s = new_session();
    let (c, d, end) = (first_video_clip(&s).0, s.active_sequence().unwrap().video_tracks[0].items[1].id.0, cut_of(&s));
    let (scale, steps) = (scale_of(&s, d), s.history.undo.len());
    let param = |value: f64| json!({"clip": d, "effect": "motion", "param": "scale", "value": value});
    let edit = |s: &mut Session, value: f64| s.execute_grouped_as("clip.setMotion", &agent, |s| s.execute("effect.setParam", param(value)));

    let rolled = playing_a_trim(&mut s, c);
    edit(&mut s, 0.25).unwrap();
    assert!(s.trim_play.dynamic.is_none());
    assert_eq!((cut_of(&s), scale_of(&s, d), s.history.undo.len()), (rolled, 0.25, steps + 1), "the trim is the person's step");
    assert_same_as_kdm_state(&mut s);
    assert!(s.undo().is_some());
    assert_eq!((cut_of(&s), scale_of(&s, d)), (end, 0.25), "the person's Undo takes the trim");
    assert!(s.redo().is_some());
    s.execute_as("edit.undo", json!({}), &agent).unwrap();
    assert_eq!((cut_of(&s), scale_of(&s, d)), (rolled, scale), "the agent's takes its edit");
    assert_same_as_kdm_state(&mut s);

    assert!(s.undo().is_some());
    edit(&mut s, 0.5).unwrap();
    let rolled = playing_a_trim(&mut s, c);
    s.execute_as("edit.undo", json!({}), &agent).unwrap();
    assert_eq!((cut_of(&s), scale_of(&s, d)), (rolled, scale), "the agent's Undo leaves the trim");
    assert_eq!(s.history.undo.len(), steps + 1);
    assert!(s.undo().is_some());
    assert_eq!(cut_of(&s), end);
    assert_same_as_kdm_state(&mut s);
    assert_eq!(s.kdm_resets(), 0);
}

/// A colleague's change that arrives while the person plays a trim follows the state without it, also
/// on the clip that is trimmed: the trim goes on upon the change, is one step in the end, and Undo
/// takes back all of it and nothing of the colleague's.
// regressions/issue-host-and-persons-trim
#[test]
fn a_colleagues_change_leaves_the_playing_trim_one_step() {
    let mut s = new_session();
    let (person, c, end) = (Origin::person("person:local"), first_video_clip(&s).0, cut_of(&s));
    let mut colleague = peer(&mut s);
    let steps = s.history.undo.len();
    let rolled = playing_a_trim(&mut s, c);
    let theirs = first_video_clip(&colleague).0;
    set_motion(&mut colleague, theirs, "scale", 0.25, false, &person);
    send(&mut colleague, &mut s);
    assert_eq!((cut_of(&s), scale_of(&s, c)), (rolled, 0.25), "the trim is where it was, on the change");
    assert_eq!(s.version().unwrap(), colleague.version().unwrap(), "nothing of the trim is written");
    s.execute("trim.tick", json!({"clock": 11000})).unwrap();
    s.execute("trim.shuttleStop", json!({"clock": 11000})).unwrap();
    assert!(cut_of(&s) > rolled, "it went on");
    assert_eq!(s.history.undo.len(), steps + 1);
    assert_same_as_kdm_state(&mut s);
    assert!(s.undo().is_some());
    assert_eq!((cut_of(&s), scale_of(&s, c)), (end, 0.25), "one Undo takes the whole trim back, and only it");
    assert_same_as_kdm_state(&mut s);
    assert_eq!(s.kdm_resets(), 0);
}

/// What an agent only asks, and what is refused to it, leaves the trim the person plays as it is,
/// whichever way the host runs it: playing, unwritten, and with the steps that can be done again.
// regressions/issue-agent-edit-in-persons-trim
#[test]
fn what_an_agent_asks_leaves_the_persons_trim_playing() {
    let agent = Origin::agent("test");
    let mut s = new_session();
    let (person, c, end) = (Origin::person("person:local"), first_video_clip(&s).0, cut_of(&s));
    set_motion(&mut s, c, "scale", 0.5, false, &person);
    assert!(s.undo().is_some());
    let version = s.version().unwrap();
    let rolled = playing_a_trim(&mut s, c);
    for (command, params, works) in [
        ("font.list", json!({"system": false}), true),
        ("file.properties", json!({}), true),
        ("effect.list", json!({}), true),
        ("effect.setParam", json!({"clip": c, "effect": "motion", "param": "nothing", "value": 1.0}), false),
        ("no.suchCommand", json!({}), false),
    ] {
        assert_eq!(s.execute_as(command, params, &agent).is_ok(), works, "{command}");
        assert!(s.trim_play.dynamic.is_some(), "{command} leaves the trim playing");
        assert_eq!(cut_of(&s), rolled, "{command}");
        assert_eq!(s.kdm().unwrap().version(), version, "{command}: the trim is not written");
        assert_eq!(s.history.redo.len(), 1, "{command}: what was undone can be done again");
    }
    s.execute("trim.cancelDynamic", json!({})).unwrap();
    assert_eq!(cut_of(&s), end);
    assert!(s.redo().is_some());
    assert_eq!(scale_of(&s, c), 0.5);
    assert_same_as_kdm_state(&mut s);
}

/// An agent's Undo or Redo with no step of the agent's to take leaves the trim the person plays as it is, with
/// the steps that can be done again; so does a scope there is none of. With a step it comes after the trim.
// regressions/issue-clips-on-a-locked-track
#[test]
fn an_agents_undo_without_a_step_leaves_the_persons_trim_playing() {
    let (person, agent) = (Origin::person("person:local"), Origin::agent("test"));
    let mut s = new_session();
    let (c, d) = (first_video_clip(&s).0, s.active_sequence().unwrap().video_tracks[0].items[1].id.0);
    set_motion(&mut s, c, "scale", 0.5, false, &person);
    assert!(s.undo().is_some());
    let (version, undo) = (s.version().unwrap(), s.history.undo.len());
    let rolled = playing_a_trim(&mut s, c);
    let calls = [
        ("edit.redo", json!({}), &agent),
        ("edit.undo", json!({}), &agent),
        ("edit.undo", json!({"scope": "agent"}), &person),
        ("edit.redo", json!({"scope": "agent"}), &person),
        ("edit.redo", json!({"scope": "person"}), &agent),
        ("edit.redo", json!({}), &person),
        ("edit.redo", json!({"scope": "other"}), &agent),
    ];
    for (command, params, origin) in calls {
        s.execute_as(command, params.clone(), origin).expect_err(command);
        assert!(s.trim_play.dynamic.is_some(), "{command} {params} leaves the trim playing");
        assert_eq!((cut_of(&s), s.kdm().unwrap().version()), (rolled, version.clone()), "{command} {params}");
        assert_eq!((s.history.undo.len(), s.history.redo.len()), (undo, 1), "{command} {params}");
    }
    assert!(s.step_in(None, false).unwrap().is_none() && s.trim_play.dynamic.is_some(), "a host that asks for the step");
    s.execute("trim.cancelDynamic", json!({})).unwrap();
    assert!(s.redo().is_some());
    assert_eq!(scale_of(&s, c), 0.5);

    let scale = scale_of(&s, d);
    set_motion(&mut s, d, "scale", 0.25, false, &agent);
    s.execute_as("edit.undo", json!({}), &agent).unwrap();
    let rolled = playing_a_trim(&mut s, c);
    s.execute_as("edit.redo", json!({}), &agent).unwrap();
    assert_eq!((cut_of(&s), scale_of(&s, d)), (rolled, 0.25), "the agent's step comes after the trim");
    assert!(s.trim_play.dynamic.is_none());
    s.execute_as("edit.undo", json!({}), &agent).unwrap();
    assert_eq!((cut_of(&s), scale_of(&s, d)), (rolled, scale));
    assert_same_as_kdm_state(&mut s);
}

/// What the host's own calls write or step while the person plays a trim: a step undone is the trim
/// alone, not the one before it with it, and what the host is refused leaves the trim playing.
// regressions/issue-host-and-persons-trim
#[test]
fn a_hosts_own_call_leaves_the_playing_trim_one_step() {
    let (person, host) = (Origin::person("person:local"), Origin::system("sync"));
    let mut s = new_session();
    let (c, end) = (first_video_clip(&s).0, cut_of(&s));
    set_motion(&mut s, c, "scale", 0.5, false, &person);
    let steps = s.history.undo.len();
    let version = s.version().unwrap();
    playing_a_trim(&mut s, c);
    s.add_asset("no such hash", b"bytes").unwrap_err();
    s.merge_draft(b"no changes", &host).unwrap_err();
    s.restore_version(b"no snapshot", &host).unwrap_err();
    assert!(s.trim_play.dynamic.is_some());
    assert_eq!(s.kdm().unwrap().version(), version, "the trim is not written before it ends");

    assert!(s.step_in(None, true).unwrap().is_some());
    assert!(s.trim_play.dynamic.is_none());
    assert_eq!((cut_of(&s), scale_of(&s, c), s.history.undo.len()), (end, 0.5, steps), "the trim alone is undone");
    assert_same_as_kdm_state(&mut s);
    assert!(s.step_in(None, false).unwrap().is_some());
    assert_ne!(cut_of(&s), end);
    assert_same_as_kdm_state(&mut s);
    assert_eq!(s.kdm_resets(), 0);
}

/// A trim played after a drag is no part of the drag's step, also when it is stopped where it is.
// regressions/issue-host-and-persons-trim
#[test]
fn a_trim_after_a_drag_is_a_step_of_its_own() {
    for stop in [Origin::person("person:local"), Origin::system("sync")] {
        let mut s = new_session();
        let (person, c, end) = (Origin::person("person:local"), first_video_clip(&s).0, cut_of(&s));
        let scale = scale_of(&s, c);
        set_motion(&mut s, c, "scale", 0.9, true, &person);
        set_motion(&mut s, c, "scale", 0.8, true, &person);
        let steps = s.history.undo.len();
        let rolled = playing_a_trim(&mut s, c);
        s.execute_as("trim.shuttleStop", json!({"clock": 10500}), &stop).unwrap();
        assert_eq!((cut_of(&s), s.history.undo.len()), (rolled, steps + 1));
        assert_same_as_kdm_state(&mut s);
        assert!(s.undo().is_some());
        assert_eq!((cut_of(&s), scale_of(&s, c)), (end, 0.8), "Undo takes the trim back");
        assert_same_as_kdm_state(&mut s);
        assert!(s.undo().is_some());
        assert_eq!(scale_of(&s, c), scale, "then the drag");
        assert_same_as_kdm_state(&mut s);
        assert_eq!(s.kdm_resets(), 0);
    }
}

/// The errors the editor was told of since it was last asked.
fn errors_of(s: &mut Session) -> Vec<String> {
    let error = |event| if let Event::Toast { message, error: true } = event { Some(message) } else { None };
    s.drain_events().into_iter().filter_map(error).collect()
}

/// A colleague removes a clip at the edit the person is trimming: the trim ends and trims no clip that
/// came into its place, and the person is told how far they had moved it.
// regressions/issue-host-and-persons-trim
#[test]
fn a_trim_ends_when_a_colleague_takes_its_clip_away() {
    let mut s = new_session();
    let (person, c) = (Origin::person("person:local"), first_video_clip(&s).0);
    let end = cut_of(&s);
    let mut colleague = peer(&mut s);
    let ends = |s: &Session| -> Vec<Tick> { s.active_sequence().unwrap().video_tracks[0].items.iter().map(|item| item.end()).collect() };
    let theirs = colleague.active_sequence().unwrap().video_tracks[0].items[1].id;
    let steps = s.history.undo.len();
    playing_a_trim(&mut s, c);
    errors_of(&mut s);
    // A ripple shifts every sync-locked track: only this one is to move.
    for name in ["V2", "V3", "A1", "A2", "A3"] {
        let _ = colleague.execute("timeline.setTrack", json!({"track": name, "syncLock": false}));
    }
    colleague.execute_as("edit.rippleDelete", json!({"clips": [theirs.0]}), &person).unwrap();
    send(&mut colleague, &mut s);
    assert!(s.trim_play.dynamic.is_none());
    assert_eq!(cut_of(&s), end);
    assert_eq!(ends(&s), ends(&colleague), "no other clip is trimmed");
    let told = errors_of(&mut s);
    assert!(matches!(&told[..], [one] if one.contains("trim ended") && one.contains("frame")), "{told:?}");
    assert_eq!(s.history.undo.len(), steps);
    assert_same_as_kdm_state(&mut s);
}

/// A colleague shortens the clip the person's trim goes into: the trim holds as far as it still goes,
/// and the person is told of the difference.
// regressions/issue-host-and-persons-trim
#[test]
fn a_trim_holds_where_a_colleagues_change_leaves_it_no_room() {
    let mut s = new_session();
    let (person, c, end) = (Origin::person("person:local"), first_video_clip(&s).0, cut_of(&s));
    let mut colleague = peer(&mut s);
    let next = colleague.active_sequence().unwrap().video_tracks[0].items[1].clone();
    let shorter = colleague.sequence_rate().tick_of(5) - next.duration;
    let rolled = playing_a_trim(&mut s, c);
    errors_of(&mut s);
    colleague.execute_as("timeline.trim", json!({"clip": next.id.0, "edge": "out", "mode": "regular", "delta": shorter.0}), &person).unwrap();
    send(&mut colleague, &mut s);
    let holds = cut_of(&s);
    assert!(holds < rolled, "{holds:?} {rolled:?}");
    assert!(s.trim_play.dynamic.as_ref().is_some_and(|trim| trim.at_limit), "it is still the trim being played");
    let told = errors_of(&mut s);
    assert!(matches!(&told[..], [one] if one.contains("trim holds") && one.contains("frame")), "{told:?}");
    s.execute("trim.tick", json!({"clock": 20000})).unwrap();
    assert_eq!(cut_of(&s), holds, "it does not run on");
    s.execute("trim.cancelDynamic", json!({})).unwrap();
    assert_eq!(cut_of(&s), end);
    assert_same_as_kdm_state(&mut s);
}

/// The Motion parameters of `clip`, as JSON (an automatic point is `null`).
fn motion_params(s: &Session, clip: u64) -> Value {
    serde_json::to_value(&s.active_sequence().unwrap().find_item(ClipId(clip)).unwrap().1.effect("motion").unwrap().params).unwrap()
}

/// A drag that changes two Motion parameters (the anchor point, automatic until then, and the
/// position, merged by the drag's key as the Program monitor sends them) is one undo step: one
/// undo puts both back, on the project and on its KDM state, and one redo brings the drag's end back.
#[test]
fn a_merged_drag_of_two_parameters_undoes_as_one_step() {
    let mut s = new_session();
    let c = first_video_clip(&s).0;
    s.execute("timeline.setTrack", json!({"track": "V3", "name": "Before"})).unwrap();
    let before = motion_params(&s, c);
    let past = s.history.undo.len();
    for (i, step) in [1.0, 2.0, 3.0, 4.0].into_iter().enumerate() {
        for (k, param) in ["origin", "position"].into_iter().enumerate() {
            let value = json!([100.0 + step, 50.0 + step]);
            s.execute(
                "effect.setParam",
                json!({"clip": c, "effect": "motion", "param": param, "value": value, "merge": "drag", "begin": i == 0 && k == 0}),
            )
            .unwrap();
        }
    }
    let after = motion_params(&s, c);
    assert_ne!(after, before);
    assert_eq!(s.history.undo.len(), past + 1, "one history step");
    assert_eq!(s.history.undo.last().unwrap().2, 1, "one KDM state undo step");
    assert_same_as_kdm_state(&mut s);
    assert!(s.undo().is_some());
    assert_eq!(motion_params(&s, c), before, "one undo puts both parameters back");
    assert_same_as_kdm_state(&mut s);
    assert!(s.redo().is_some());
    assert_eq!(motion_params(&s, c), after, "one redo brings the drag's end back");
    assert_same_as_kdm_state(&mut s);
    assert_eq!(s.kdm_resets(), 0);
}

/// The effects of `clip`, in order.
fn effect_order(s: &Session, clip: u64) -> Vec<String> {
    s.active_sequence().unwrap().find_item(ClipId(clip)).unwrap().1.effects.iter().map(|effect| effect.effect.clone()).collect()
}

/// A standard effect moved before another (Effect Controls' drag) undoes to its place among the
/// fixed effects, on the project and on its KDM state.
#[test]
fn an_effect_moved_among_the_standard_ones_undoes_to_its_place() {
    let mut s = new_session();
    let c = first_video_clip(&s).0;
    for effect in ["gaussianBlur", "invert"] {
        s.execute("effect.apply", json!({"clips": [c], "effect": effect})).unwrap();
    }
    let before = effect_order(&s, c);
    let at = |name: &str| before.iter().position(|effect| effect == name).unwrap();
    let (blur, invert) = (at("gaussianBlur"), at("invert"));
    assert!(blur < invert, "{before:?}");
    s.execute("effect.move", json!({"clip": c, "index": invert, "to": blur})).unwrap();
    let moved = effect_order(&s, c);
    assert_eq!(moved.iter().position(|effect| effect == "invert"), Some(blur), "{moved:?}");
    assert_same_as_kdm_state(&mut s);
    assert!(s.undo().is_some());
    assert_eq!(effect_order(&s, c), before, "one undo puts the effect back where it was");
    assert_same_as_kdm_state(&mut s);
    assert!(s.redo().is_some());
    assert_eq!(effect_order(&s, c), moved);
    assert_same_as_kdm_state(&mut s);
    assert_eq!(s.kdm_resets(), 0);
}

/// The name of the active sequence's first video track.
fn first_track_name(s: &Session) -> String {
    s.active_sequence().unwrap().video_tracks[0].name.clone()
}

/// The person renames V1, adds a track and renames it; an agent deletes that track. The KDM state
/// has nothing left of the person's last two steps (their track is gone) and passes over them,
/// taking back the step below: the engine's history takes the entries the KDM state took with it,
/// so undoing to the end and redoing to the end never asks the KDM state for a step it no longer
/// holds (which left the KDM state, a reset) and the project is what the KDM state holds throughout.
#[test]
fn undos_the_kdm_state_passes_over_keep_the_history_in_step_with_it() {
    let mut s = new_session();
    let original = first_track_name(&s);
    let tracks = s.active_sequence().unwrap().video_tracks.len();
    s.execute("timeline.setTrack", json!({"track": "V1", "name": "Base"})).unwrap();
    s.execute("sequence.addTracks", json!({"video": 1, "audio": 0})).unwrap();
    let added = format!("V{}", tracks + 1);
    s.execute("timeline.setTrack", json!({"track": added, "name": "Mine"})).unwrap();
    let doc = s.kdm().unwrap().kdm_state().doc_id();
    s.execute_as("sequence.deleteTrack", json!({"track": added}), &Origin::agent("test")).unwrap();
    assert_eq!(s.active_sequence().unwrap().video_tracks.len(), tracks, "the agent deleted the added track");
    let mut undos = 0;
    while s.undo().is_some() {
        undos += 1;
        assert_eq!(s.kdm_resets(), 0, "undo {undos}: the KDM state stays");
        assert_same_as_kdm_state(&mut s);
        assert!(undos <= 3, "at most the person's three steps undo");
    }
    assert!(undos < 3, "the KDM state took the passed-over steps with another: {undos} undos");
    assert_eq!(first_track_name(&s), original, "every step of the person's is taken back");
    assert!(!s.kdm().unwrap().can_undo_in(UndoScope::Person), "as in the KDM state's own history");
    assert_eq!(s.kdm().unwrap().kdm_state().doc_id(), doc, "the same document");
    assert_eq!(s.active_sequence().unwrap().video_tracks.len(), tracks, "the deleted track stays deleted");
    let mut redos = 0;
    while s.redo().is_some() {
        redos += 1;
        assert_eq!(s.kdm_resets(), 0, "redo {redos}: the KDM state stays");
        assert_same_as_kdm_state(&mut s);
        assert!(redos <= undos, "no more redos than undos");
    }
    assert_eq!(first_track_name(&s), "Base", "the person's rename is back");
    s.execute("timeline.setTrack", json!({"track": "V2", "name": "After"})).unwrap();
    assert_eq!(s.kdm_resets(), 0);
    assert_same_as_kdm_state(&mut s);
}

fn rotation_of(s: &Session, clip: u64) -> f64 {
    s.active_sequence().unwrap().find_item(ClipId(clip)).unwrap().1.effect("motion").unwrap().param("rotation").unwrap().value.as_f64().unwrap()
}

/// The session's project is the KDM state's: no undo detached it (a refused KDM state step resets it
/// and leaves the engine's snapshot instead).
fn assert_same_as_kdm_state(s: &mut Session) {
    let kdm_state = kdm_state_project(s);
    let differ = || {
        let json = |project| serde_json::to_value(kdm_model::normalize(project)).unwrap();
        differences(&json(&s.project), &json(&kdm_state))
    };
    assert!(same_content(&s.project, &kdm_state), "the project is the KDM state's: {:?}", differ());
}

/// A tiny deterministic generator (no extra dependency).
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
}

#[test]
fn a_write_the_kdm_state_refuses_resets_it_and_the_next_edit_rebuilds_it() {
    let mut s = new_session();
    s.execute("sequence.addTracks", json!({})).unwrap();
    assert!(s.kdm().is_some());
    assert_eq!(s.kdm_resets(), 0);

    // Bins nested past the KDM state's depth limit: the write is refused and the project leaves
    // its KDM state (a reset hosts see), keeping the edits and their undo.
    let mut parent: Option<u64> = None;
    for i in 0..70 {
        let r = s.execute("bin.add", json!({"name": format!("G{i}"), "parent": parent})).unwrap();
        parent = r["bin"].as_u64();
    }
    assert!(s.kdm().is_none(), "the project left its KDM state");
    assert_eq!(s.kdm_resets(), 1);

    // Undo still works, from the engine's own history snapshots.
    for _ in 0..70 {
        assert!(s.undo().is_some(), "undo works without a KDM state");
    }
    assert!(s.kdm().is_none(), "still no KDM state: nothing has written to one since the reset");

    // An edit that fits again makes a fresh KDM state (a new KDM document).
    s.execute("sequence.addTracks", json!({})).unwrap();
    assert!(s.kdm().is_some(), "a fresh KDM state");
    assert_eq!(s.kdm_resets(), 1, "exactly one reset, not one per refused write");
    let mut peer_of_fresh = peer(&mut s);
    assert_same(&mut s, &mut peer_of_fresh, "a peer joins the fresh KDM state");
}

/// The project as read back fresh from the session's KDM state (not the session's own view of it),
/// as it is: without flushing anything the session has not written yet (`ensure_kdm` would).
fn kdm_state_project(s: &mut Session) -> kition_film_project::Project {
    let kdm = s.kdm().expect("an edit made the KDM state");
    kdm_model::read_document(kdm.kdm_state(), &kdm.blobs()).unwrap().0
}

fn same_content(a: &kition_film_project::Project, b: &kition_film_project::Project) -> bool {
    serde_json::to_value(kdm_model::normalize(a)).unwrap() == serde_json::to_value(kdm_model::normalize(b)).unwrap()
}

fn clip_count(p: &kition_film_project::Project) -> usize {
    p.sequences()
        .filter_map(|i| if let kition_film_project::ItemKind::Sequence(q) = &i.kind { Some(q) } else { None })
        .map(|q| q.video_tracks.iter().chain(q.audio_tracks.iter()).map(|t| t.items.len()).sum::<usize>())
        .sum()
}

/// A clip moved to another track and back is still in the KDM state (it used to be deleted from
/// it by the move back), so it survives an unrelated edit's undo (which reloads the project from
/// the KDM state) and reaches a peer.
#[test]
fn a_clip_moved_across_tracks_and_back_stays_in_the_kdm_state() {
    let mut s = new_session();
    let q = s.active_sequence().unwrap().clone();
    let c = q.video_tracks[0].items[0].id.0;
    let end = q.duration();
    let clips = clip_count(&s.project);
    for track in ["V2", "V1", "V2", "V1"] {
        s.execute("timeline.move", json!({"moves": [{"clip": c, "track": track, "time": end.0}], "linked": false})).unwrap();
        let r = kdm_state_project(&mut s);
        assert_eq!(clip_count(&r), clips, "moved to {track}: the KDM state keeps every clip");
        assert!(same_content(&s.project, &r), "moved to {track}: the KDM state holds the project");
    }
    s.execute("timeline.setTrack", json!({"track": "V3", "name": "Zed"})).unwrap();
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(clip_count(&s.project), clips, "the undo of an unrelated edit keeps the moved clip");
    assert!(s.active_sequence().unwrap().find_item(ClipId(c)).is_some(), "under its own id");
    let mut b = peer(&mut s);
    assert_same(&mut s, &mut b, "a peer gets the moved clip");
}

/// How many items the bin tree files (an item in no bin is invisible in the Project panel).
fn items_in_tree(p: &kition_film_project::Project) -> usize {
    fn walk(b: &kition_film_project::Bin, n: &mut usize) {
        for e in &b.children {
            match e {
                kition_film_project::BinEntry::Item(_) => *n += 1,
                kition_film_project::BinEntry::Bin(c) => walk(c, n),
            }
        }
    }
    let mut n = 0;
    walk(&p.root, &mut n);
    n
}

/// New Bin From Selection writes the moved items into the new bin, so they are still filed in
/// the KDM state, after a reload (an unrelated edit's undo) and in a peer.
#[test]
fn new_bin_from_selection_files_its_items_in_the_kdm_state() {
    let mut s = new_session();
    let items: Vec<u64> = s.project.items.values().filter(|i| i.as_media().is_some()).take(2).map(|i| i.id.0).collect();
    s.execute("project.select", json!({"items": items})).unwrap();
    s.execute("bin.addFromSelection", json!({})).unwrap();
    let filed = items_in_tree(&s.project);
    assert_eq!(filed, s.project.items.len(), "every item is filed in the project");
    assert_eq!(items_in_tree(&kdm_state_project(&mut s)), filed, "and in the KDM state");
    s.execute("timeline.setTrack", json!({"track": "V3", "name": "Zed"})).unwrap();
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(items_in_tree(&s.project), filed, "a reload keeps them filed");
    let b = peer(&mut s);
    assert_eq!(items_in_tree(&b.project), filed, "a peer gets them filed");
}

fn track_name(p: &kition_film_project::Project, index: usize) -> Option<String> {
    p.sequences()
        .find_map(|i| if let kition_film_project::ItemKind::Sequence(q) = &i.kind { q.video_tracks.get(index).map(|t| t.name.clone()) } else { None })
}

/// At the history limit a new step drops the oldest one, so the undo stack's length does not
/// change: every command must still replicate as its own step (it used to be taken for a live
/// gesture and deferred, so nothing replicated), and undo must revert exactly the last one.
#[test]
fn every_command_replicates_at_the_history_limit() {
    let mut s = new_session();
    s.history.limit = 3;
    for i in 0..6 {
        s.execute("timeline.setTrack", json!({"track": "V3", "name": format!("N{i}")})).unwrap();
        assert_eq!(track_name(&kdm_state_project(&mut s), 2).as_deref(), Some(format!("N{i}").as_str()), "edit {i} replicated");
        assert_eq!(s.history.undo.last().unwrap().2, 1, "edit {i}: one KDM state undo step");
    }
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(track_name(&s.project, 2).as_deref(), Some("N4"), "undo reverts the last edit only");
    s.execute("timeline.setTrack", json!({"track": "V2", "name": "X"})).unwrap();
    s.execute("edit.undo", json!({})).unwrap();
    let q = s.active_sequence().unwrap();
    assert_eq!(q.video_tracks[2].name, "N4", "undo/edit/undo keeps the earlier undo's result");
    assert_ne!(q.video_tracks[1].name, "X", "and reverts the new edit");
    let r = kdm_state_project(&mut s);
    assert!(same_content(&s.project, &r), "the KDM state holds the project");
}

/// An edit and its undo: the undo reloads the project from the KDM state.
fn reload(s: &mut Session, tag: &str) {
    s.execute("timeline.setTrack", json!({"track": "V3", "name": tag})).unwrap();
    s.execute("edit.undo", json!({})).unwrap();
}

/// Links `clips` (unlinking them first if they already all are), answering their shared link id.
fn link(s: &mut Session, clips: [u64; 2]) -> u64 {
    for _ in 0..2 {
        if s.execute("clip.link", json!({"clips": clips})).unwrap()["linked"] == true {
            break;
        }
    }
    let q = s.active_sequence().unwrap();
    let ids: Vec<Option<u64>> = clips.iter().map(|c| q.find_item(ClipId(*c)).unwrap().1.link).collect();
    assert!(ids[0].is_some() && ids[0] == ids[1], "linked: {ids:?}");
    ids[0].unwrap()
}

/// Ids kept only as data inside the KDM state (a marker's, a link's) are never handed out again
/// after a reload: the KDM state's own `next_id` hint did not count them, and a reload lowered the
/// counter to it, so two markers shared one id and a new link joined an unrelated linked pair.
#[test]
fn ids_kept_as_data_are_not_reused_after_a_reload() {
    let mut s = new_session();
    reload(&mut s, "a");
    s.execute("marker.add", json!({"target": "program", "name": "A", "time": 0})).unwrap();
    reload(&mut s, "b");
    s.execute("marker.add", json!({"target": "program", "name": "B", "time": 25_401_600_000i64})).unwrap();
    let markers: Vec<u64> = s.active_sequence().unwrap().markers.iter().map(|m| m.id.0).collect();
    let distinct: std::collections::BTreeSet<u64> = markers.iter().copied().collect();
    assert_eq!(distinct.len(), markers.len(), "every marker has its own id: {markers:?}");

    let v: Vec<u64> = s.active_sequence().unwrap().video_tracks[0].items.iter().map(|i| i.id.0).collect();
    let first = link(&mut s, [v[0], v[1]]);
    reload(&mut s, "c");
    let second = link(&mut s, [v[2], v[3]]);
    assert_ne!(first, second, "a new link is not an existing one");
    let q = s.active_sequence().unwrap();
    assert_eq!(q.find_item(ClipId(v[0])).unwrap().1.link, Some(first), "the first pair keeps its own link");
}

/// A stored KDM state that does not hold what its `.kfilm` holds (the file was saved past it):
/// the file wins. Its content is recorded onto the KDM state (one `import` transaction, the
/// KDM state's own document identity kept), so the project, its KDM state and a peer that still holds
/// the older KDM state all agree with the file.
#[test]
fn a_file_newer_than_its_stored_kdm_state_wins_on_open() {
    let mut a = new_session();
    a.execute("sequence.addTracks", json!({})).unwrap();
    let snapshot = a.snapshot().unwrap();
    let doc = a.kdm().unwrap().kdm_state().doc_id();
    a.execute("timeline.setTrack", json!({"track": "V3", "name": "Newer"})).unwrap();
    // The file `a` saves: the same document, past the stored KDM state.
    let file = a.file_bytes().unwrap();

    let mut b = Session::default();
    b.open_with_kdm_state(&file, &snapshot).unwrap();
    assert_eq!(track_name(&b.project, 2).as_deref(), Some("Newer"), "the file's content");
    assert!(same_content(&b.project, &a.project), "the whole file");
    assert!(same_content(&kdm_state_project(&mut b), &a.project), "recorded onto the KDM state");
    assert_eq!(b.kdm().unwrap().kdm_state().doc_id(), doc, "the KDM state's own identity");
    assert!(!b.is_dirty(), "the project is the file's");
    let kdm = b.kdm().unwrap();
    assert!(!kdm.can_undo_in(UndoScope::Person) && !kdm.can_undo_in(UndoScope::Agent) && !b.history.can_undo(), "opening is not an undo step");
    assert!(b.state.active_sequence.is_some(), "the project opens on its first sequence");

    let mut c = Session::default();
    c.open_snapshot(&snapshot).unwrap();
    send(&mut b, &mut c);
    assert!(same_content(&c.project, &a.project), "a peer of the older KDM state gets the file's content");
    assert_eq!(c.state_hash().unwrap(), b.state_hash().unwrap());

    // A file its KDM state does hold opens as the KDM state, writing nothing.
    let current = b.snapshot().unwrap();
    let version = b.version().unwrap();
    let mut d = Session::default();
    d.open_with_kdm_state(&file, &current).unwrap();
    assert_eq!(d.version().unwrap(), version, "nothing written");

    // A stored KDM state of another document than the file names is refused (the host opens the
    // file plainly).
    let other = kdm_model::file::encode(&a.project);
    assert!(Session::default().open_with_kdm_state(&other, &current).is_err(), "another document's KDM state");
}

/// A collaborator's changes that the repair after the import refuses (made here by hand, raw on
/// a KDM state of `a`'s: a clip to the last tick with another starting inside it, which the repair
/// cannot move apart, the first with `props` that are not a clip's props, a `json` field the
/// KDM state takes as it is and the reader parses): a collaborator's rename of the
/// project rides along. `listed` puts the bad clip on one of the sequence's own tracks (so the
/// project cannot be read back either), otherwise on a track no sequence lists (the repair still
/// visits it, the reader never does).
fn changes_the_repair_refuses(a: &mut Session, listed: bool) -> Vec<u8> {
    use kdm_model::kition_kit::kdm::{ActorId, KdmState, ObjectId, Origin as KdmOrigin};
    use kdm_model::kition_kit::session::KitModel;
    let mut raw = KdmState::load(kdm_model::FilmModel::schema(), &a.snapshot().unwrap(), ActorId::from_u64(77).unwrap()).unwrap();
    let since = raw.version();
    raw.transact(&KdmOrigin::person("user:collaborator"), |tx| {
        tx.set(&ObjectId::from_string("project"), "name", json!("Collab"))?;
        let item = tx.objects_of_type("Item").into_iter().next().unwrap();
        let track = if listed {
            tx.objects_of_type("Track").into_iter().next().unwrap()
        } else {
            let fields = json!({}).as_object().cloned().unwrap();
            tx.create("Track", fields)?
        };
        // A clip to the last tick and one that starts inside it: the repair would move the second
        // past the last tick a time can hold, and refuses.
        let last = 9_007_199_254_740_992i64;
        let clip = json!({"item": item.as_str(), "start": 1, "duration": last, "sourceIn": 0, "speed": 1.0, "reverse": false, "props": "not a clip's props"});
        let clip = tx.create("Clip", clip.as_object().cloned().unwrap())?;
        tx.list_insert(&track, "clips", 0, &clip)?;
        let inside = json!({"item": item.as_str(), "start": 2, "duration": 1, "sourceIn": 0, "speed": 1.0, "reverse": false});
        let inside = tx.create("Clip", inside.as_object().cloned().unwrap())?;
        tx.list_insert(&track, "clips", 1, &inside)?;
        Ok(())
    })
    .unwrap();
    raw.export_changes(&since).unwrap()
}

/// An import whose repair step fails has still imported the changes, and the project's view
/// was loaded from them: the project follows the KDM state anyway, so the next local edit does not
/// write the collaborator's changes back out of it.
#[test]
fn a_failed_repair_after_an_import_still_follows_the_kdm_state() {
    let mut a = new_session();
    a.execute("sequence.addTracks", json!({})).unwrap();
    let bytes = changes_the_repair_refuses(&mut a, false);
    assert!(a.import_changes(&bytes).is_err(), "the repair fails");
    assert_eq!(a.project.name, "Collab", "the project follows the imported changes");
    a.execute("timeline.setTrack", json!({"track": "V1", "name": "Local"})).unwrap();
    assert_eq!(kdm_state_project(&mut a).name, "Collab", "the next local edit keeps the collaborator's rename");
    assert_eq!(a.kdm_resets(), 0);
}

/// An import the project cannot even be read back from leaves the KDM state (a visible reset)
/// rather than let the next local edit diff against a view the KDM state no longer matches.
#[test]
fn an_import_the_view_cannot_load_leaves_the_kdm_state() {
    let mut a = new_session();
    a.execute("sequence.addTracks", json!({})).unwrap();
    let name = a.project.name.clone();
    let bytes = changes_the_repair_refuses(&mut a, true);
    assert!(a.import_changes(&bytes).is_err());
    assert!(a.kdm().is_none(), "the project left its KDM state");
    assert_eq!(a.kdm_resets(), 1);
    assert_eq!(a.project.name, name, "the project is as it was");
    a.execute("timeline.setTrack", json!({"track": "V1", "name": "Local"})).unwrap();
    assert!(a.kdm().is_some(), "the next edit makes a fresh KDM state");
}

/// `p`'s content, id-blind, in the KDM state reader's own shape: each bin's sub-bins first, then
/// its items (the KDM state does not keep how a person interleaved the two, by design).
fn canonical(p: &kition_film_project::Project) -> Value {
    fn reorder(bin: &mut kition_film_project::Bin) {
        let (mut bins, items): (Vec<_>, Vec<_>) =
            std::mem::take(&mut bin.children).into_iter().partition(|e| matches!(e, kition_film_project::BinEntry::Bin(_)));
        for entry in &mut bins {
            if let kition_film_project::BinEntry::Bin(child) = entry {
                reorder(child);
            }
        }
        bin.children = bins.into_iter().chain(items).collect();
    }
    let mut p = p.clone();
    reorder(&mut p.root);
    serde_json::to_value(kdm_model::normalize(&p)).unwrap()
}

/// The first few paths at which two JSON values differ (for a readable failure).
fn differences(a: &Value, b: &Value) -> Vec<String> {
    fn walk(a: &Value, b: &Value, path: String, out: &mut Vec<String>) {
        if out.len() >= 5 || a == b {
            return;
        }
        match (a, b) {
            (Value::Object(x), Value::Object(y)) => {
                for key in x.keys().chain(y.keys().filter(|k| !x.contains_key(*k))) {
                    walk(x.get(key).unwrap_or(&Value::Null), y.get(key).unwrap_or(&Value::Null), format!("{path}.{key}"), out);
                }
            }
            (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
                for (i, (p, q)) in x.iter().zip(y).enumerate() {
                    walk(p, q, format!("{path}[{i}]"), out);
                }
            }
            _ => out.push(format!("{path}: {} vs {}", short(a), short(b))),
        }
    }
    fn short(v: &Value) -> String {
        let s = v.to_string();
        s.char_indices().nth(300).map(|(end, _)| format!("{}…", &s[..end])).unwrap_or(s)
    }
    let mut out = Vec::new();
    walk(a, b, String::new(), &mut out);
    out
}

#[test]
fn a_long_difference_in_any_script_is_cut_between_letters() {
    let [a, b] = ["\u{5b57}", "\u{6587}"].map(|letter| json!({"name": letter.repeat(400)}));
    let cut = |letter: &str| format!("\"{}…", letter.repeat(299));
    assert_eq!(differences(&a, &b), [format!(".name: {} vs {}", cut("\u{5b57}"), cut("\u{6587}"))]);
    assert_eq!(differences(&json!("a"), &json!("b")), [": \"a\" vs \"b\""]);
}

/// One random command of a wide mix: trims, ripple deletes, clips moved across tracks, New Bin
/// From Selection, renames, markers, links, undo and redo.
fn random_wide_command(s: &mut Session, rng: &mut Rng) -> String {
    let Some(seq) = s.active_sequence() else { return "no sequence".into() };
    let ids: Vec<u64> = seq.video_tracks.iter().chain(seq.audio_tracks.iter()).flat_map(|t| t.items.iter().map(|i| i.id.0)).collect();
    let video: Vec<String> = (1..=seq.video_tracks.len()).map(|n| format!("V{n}")).collect();
    let end = seq.duration().0.max(1);
    let pick = |rng: &mut Rng| ids.get(rng.below(ids.len().max(1) as u64) as usize).copied();
    let (id, params) = match rng.below(14) {
        0 => match pick(rng) {
            Some(c) => (
                "timeline.trim",
                json!({"clip": c, "edge": if rng.below(2) == 0 {"in"} else {"out"}, "mode": "regular", "delta": s.sequence_rate().tick_of(rng.below(20) as i64 - 10).0}),
            ),
            None => return "no clip".into(),
        },
        1 => match pick(rng) {
            Some(c) => ("edit.rippleDelete", json!({"clips": [c]})),
            None => return "no clip".into(),
        },
        2..=4 => match pick(rng) {
            Some(c) => {
                let track = video[rng.below(video.len() as u64) as usize].clone();
                (
                    "timeline.move",
                    json!({"moves": [{"clip": c, "track": track, "time": rng.below(end as u64 + 254_016_000_000)}], "linked": rng.below(2) == 0}),
                )
            }
            None => return "no clip".into(),
        },
        5 => match pick(rng) {
            Some(c) => ("effect.setParam", json!({"clip": c, "effect": "motion", "param": "scale", "value": rng.below(200) as f64 / 100.0})),
            None => return "no clip".into(),
        },
        6 => {
            let media: Vec<u64> = s.project.items.values().filter(|i| i.as_media().is_some()).map(|i| i.id.0).collect();
            let n = rng.below(2) as usize + 1;
            let start = rng.below(media.len().max(1) as u64) as usize;
            let chosen: Vec<u64> = media.iter().cycle().skip(start).take(n.min(media.len())).copied().collect();
            let _ = s.execute("project.select", json!({"items": chosen}));
            ("bin.addFromSelection", json!({}))
        }
        7 => ("timeline.setTrack", json!({"track": video[rng.below(video.len() as u64) as usize], "name": format!("T{}", rng.below(1000))})),
        8 => ("marker.add", json!({"target": "program", "name": format!("M{}", rng.below(1000)), "time": rng.below(end as u64)})),
        9 => match (pick(rng), pick(rng)) {
            (Some(a), Some(b)) if a != b => ("clip.link", json!({"clips": [a, b]})),
            _ => return "no pair".into(),
        },
        10 => ("sequence.addEditAllTracks", json!({})),
        11 => ("edit.redo", json!({})),
        _ => ("edit.undo", json!({})),
    };
    let r = s.execute(id, params.clone());
    format!("{id} {params} -> {}", if r.is_ok() { "ok" } else { "refused" })
}

/// Two sessions run 250 random commands between them (moves across tracks, new bins from the
/// selection, undo and redo with a history limit small enough to wrap), taking turns on one line
/// of changes: five commands of one, then the exchange, then five of the other. After every
/// command the project is exactly what its own KDM state holds; after every exchange both sessions
/// hold the same replicated state and the same project.
#[test]
fn random_wide_commands_keep_project_and_kdm_state_equal_on_one_line() {
    for seed in [3u64, 11, 2026] {
        let mut rng = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        let mut a = new_session();
        a.history.limit = 4;
        a.execute("sequence.addTracks", json!({})).unwrap();
        let mut b = peer(&mut a);
        b.history.limit = 4;
        let mut log: Vec<String> = Vec::new();
        for step in 0..250 {
            let turn = if (step / 5) % 2 == 0 { [("a", &mut a)] } else { [("b", &mut b)] };
            for (name, s) in turn {
                let steps_before: Vec<u32> = s.history.undo.iter().map(|e| e.2).collect();
                let what = random_wide_command(s, &mut rng);
                let what = format!(
                    "{what} [steps {steps_before:?} -> {:?}, pushed {} dropped {} labels {:?}]",
                    s.history.undo.iter().map(|e| e.2).collect::<Vec<_>>(),
                    s.history.pushed,
                    s.history.dropped,
                    s.history.undo.iter().map(|e| e.0.clone()).collect::<Vec<_>>()
                );
                log.push(format!("{name}: {what}"));
                let context = || format!("seed {seed}, step {step}, {name}; last commands:\n{}", log[log.len().saturating_sub(6)..].join("\n"));
                assert_eq!(s.kdm_resets(), 0, "{}", context());
                let Some(kdm) = s.kdm() else { panic!("no KDM state: {}", context()) };
                let kdm_state = kdm_model::read_document(kdm.kdm_state(), &kdm.blobs()).unwrap_or_else(|e| panic!("read: {e}: {}", context())).0;
                let (mine, held) = (canonical(&s.project), canonical(&kdm_state));
                assert!(mine == held, "the project is not what its KDM state holds: {}\n{:#?}", context(), differences(&mine, &held));
                if let Some(q) = s.active_sequence() {
                    q.check().unwrap_or_else(|e| panic!("overlap {e}: {}", context()));
                }
            }
            if step % 5 == 4 {
                sync(&mut a, &mut b);
                assert_eq!(a.state_hash().unwrap(), b.state_hash().unwrap(), "seed {seed}, step {step}: KDM states differ");
                let (left, right) = (canonical(&a.project), canonical(&b.project));
                assert!(left == right, "seed {seed}, step {step}: projects differ: {:#?}", differences(&left, &right));
            }
        }
        sync(&mut a, &mut b);
        assert_eq!(a.state_hash().unwrap(), b.state_hash().unwrap(), "seed {seed}: final KDM states differ");
        assert!(canonical(&a.project) == canonical(&b.project), "seed {seed}: final projects differ");
    }
}

/// A step that changed nothing the KDM state keeps (a rename to the same name) is worth no KDM state
/// undo step. Undoing it after a collaborator's edit arrived keeps that edit: the project is the
/// KDM state's view, not the step's own snapshot (which predates the import, and silently dropped
/// the collaborator's edit from this project while the KDM state kept it).
#[test]
fn undoing_a_step_the_kdm_state_holds_nothing_of_keeps_imported_edits() {
    let mut a = new_session();
    let mut b = peer(&mut a);
    let same = track_name(&b.project, 2).unwrap();
    b.execute("timeline.setTrack", json!({"track": "V3", "name": same})).unwrap();
    assert_eq!(b.history.undo.last().unwrap().2, 0, "nothing replicated changed");
    a.execute("timeline.setTrack", json!({"track": "V1", "name": "Remote"})).unwrap();
    send(&mut a, &mut b);
    assert!(b.undo().is_some());
    assert_eq!(track_name(&b.project, 0).as_deref(), Some("Remote"), "the collaborator's edit survives the undo");
    let held = kdm_state_project(&mut b);
    assert!(same_content(&b.project, &held), "the project is what its KDM state holds");
    assert!(b.redo().is_some());
    assert_eq!(track_name(&b.project, 0).as_deref(), Some("Remote"));
}

/// After a reset, the steps taken before it were the dropped KDM state's: undoing them never steps
/// the fresh KDM state (whose undo steps are its own), so it is neither reset again nor left
/// holding something the project does not.
#[test]
fn steps_from_before_a_reset_never_step_the_fresh_kdm_state() {
    let mut s = new_session();
    s.execute("timeline.setTrack", json!({"track": "V3", "name": "Before"})).unwrap();
    let mut parent: Option<u64> = None;
    for i in 0..70 {
        let r = s.execute("bin.add", json!({"name": format!("G{i}"), "parent": parent})).unwrap();
        parent = r["bin"].as_u64();
    }
    assert_eq!(s.kdm_resets(), 1);
    for _ in 0..70 {
        assert!(s.undo().is_some());
    }
    s.execute("timeline.setTrack", json!({"track": "V2", "name": "After"})).unwrap();
    assert!(s.kdm().is_some(), "a fresh KDM state");
    assert!(s.undo().is_some(), "the fresh KDM state's own step");
    assert!(s.undo().is_some(), "a step from before the reset");
    assert_eq!(s.kdm_resets(), 1, "the fresh KDM state was not stepped for it");
    let held = kdm_state_project(&mut s);
    assert!(same_content(&s.project, &held), "the project is what its KDM state holds");
}

/// An agent's steps past the ones the KDM state keeps, under an edit the person made since: the
/// step's own snapshot lacks the person's edit, so there is nothing more to undo, rather than their
/// edit undone with it.
#[test]
fn an_agents_undo_past_the_kdm_states_steps_never_takes_the_persons_edit() {
    let mut s = new_session();
    let agent = Origin::agent("test");
    for edit in 0..=100 {
        s.execute_as("timeline.setTrack", json!({"track": "V1", "name": format!("Agent {edit}")}), &agent).unwrap();
    }
    s.execute("timeline.setTrack", json!({"track": "V2", "name": "Person"})).unwrap();
    for _ in 0..100 {
        assert!(s.undo_in(Some(UndoScope::Agent)).is_some());
    }
    assert_eq!(s.undo_in(Some(UndoScope::Agent)), None, "its last step is out of reach");
    assert_eq!(track_name(&s.project, 0).as_deref(), Some("Agent 0"));
    assert_eq!(track_name(&s.project, 1).as_deref(), Some("Person"));
    assert_eq!(s.kdm_resets(), 0);
    assert_same_as_kdm_state(&mut s);
    assert!(s.undo().is_some(), "the person's own step still undoes");
    assert_ne!(track_name(&s.project, 1).as_deref(), Some("Person"));
    for _ in 0..100 {
        assert!(s.redo_in(Some(UndoScope::Agent)).is_some());
    }
    assert_eq!(track_name(&s.project, 0).as_deref(), Some("Agent 100"));
    assert_same_as_kdm_state(&mut s);
}

/// Steps that were taken back before somebody else's change are counted, and that count goes with them
/// when a new step ends what there is to redo. It stayed, and past the steps the KDM state keeps, the last
/// of the new steps was taken for one of those before the change: it was dropped, not redone.
#[test]
fn every_new_step_is_redone_after_an_older_redo_was_given_up() {
    let mut s = new_session();
    s.execute("timeline.setTrack", json!({"track": "V1", "name": "Given up"})).unwrap();
    assert!(s.undo().is_some());
    s.execute_as("timeline.setTrack", json!({"track": "V2", "name": "Agent"}), &Origin::agent("test")).unwrap();
    for edit in 0..=100 {
        s.execute("timeline.setTrack", json!({"track": "V1", "name": format!("Person {edit}")})).unwrap();
    }
    for _ in 0..=100 {
        assert!(s.undo().is_some());
    }
    assert_eq!(track_name(&s.project, 1).as_deref(), Some("Agent"));
    for edit in 0..=100 {
        assert!(s.redo().is_some(), "step {edit}");
        assert_eq!(track_name(&s.project, 0), Some(format!("Person {edit}")));
    }
    assert_eq!(track_name(&s.project, 1).as_deref(), Some("Agent"), "the agent's edit stays");
    assert!(s.redo().is_none());
    assert_same_as_kdm_state(&mut s);
}
