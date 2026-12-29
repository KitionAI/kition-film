//! What an agent's write rests on (`context.under`'s premises) when it names its objects by
//! typed id (`clip:9`, `track:4`, `sequence:7`, `item:5`, `transition:30`, `marker:12`,
//! `caption:3`).
//!
//! An agent's command is a small function over the editor's engine commands ([`super::run`]). Its
//! premises are the editor's own premises of each engine command it runs
//! ([`crate::FilmDocument::editor_under`], the declarations `declarations_independent` asserts),
//! asked on a scratch copy of the session just before that command runs there: the linked sound a
//! move carries, the transitions a delete removes, the captions an insert ripples. The kit's code
//! names them by their stored numbers; [`crate::FilmDocument`]'s `under` types every answer with
//! the model's tool-id prefix (`clip:9`, [`super::tool_ids`]) for the guard. A call that runs no engine command (it edits the project directly: a title's
//! layers, an effect's values) rests on the objects it names, each with every field and
//! position; a marker or a caption, which has no tool id, on its sequence's markers or captions.

use std::cell::RefCell;
use std::collections::HashMap;

use kition_film_engine::{EngineError, Session};
use kition_kit::{Premise, Under};
use serde_json::{Value, json};

use crate::FilmDocument;

thread_local! {
    /// While an agent's call's premises are being found: the editor's answers for each engine
    /// command it ran, and the first refusal among them.
    static RECORDING: RefCell<Option<Recorded>> = const { RefCell::new(None) };
}

#[derive(Default)]
struct Recorded {
    unders: Vec<Under>,
    /// What the call read itself ([`hold_clip`]): it rests on this when it is refused too.
    read: Vec<Under>,
    ran: usize,
    refused: Option<String>,
}

/// Runs the engine command `command` on `s` for an agent's command ([`super::run`]); while the
/// call's premises are being found ([`under`]), first records what the editor's form of that
/// command rests on in the session as it is now.
pub(crate) fn inner(s: &mut Session, command: &str, params: Value) -> Result<Value, EngineError> {
    if RECORDING.with(|recording| recording.borrow().is_some()) {
        let copy = FilmDocument::scratch_for_premises(s);
        record(copy.editor_under(command, &params));
    }
    s.execute(command, params)
}

/// For an agent's command that edits the project directly with the effect of an editor's command
/// (`clip.rename`, `clip.enable`, `edit.label`, `effect.setParam`): while the call's premises are
/// being found, records what that editor command rests on, with `selection` as the selected clips
/// for an editor command that acts on the selection. Such a command changes the clips it names alone, so
/// it does not rest on the ones linked to them. Runs nothing.
pub(crate) fn as_editor(s: &Session, command: &str, params: Value, selection: &[kition_film_engine::project::ClipId]) {
    if !RECORDING.with(|recording| recording.borrow().is_some()) {
        return;
    }
    let mut copy = FilmDocument::scratch_for_premises(s);
    copy.session.state.linked_selection = false;
    if !selection.is_empty() {
        copy.session.state.selection = selection.to_vec();
    }
    let answer = copy.editor_under(command, &params);
    record(answer);
}

/// While the call's premises are being found, records that it rests on the objects `params`
/// names, each with every field and position ([`named`]).
pub(crate) fn hold_named(s: &Session, command: &str, params: &Value) {
    if RECORDING.with(|recording| recording.borrow().is_some()) {
        record(Ok(Some(named(s, command, params))));
    }
}

/// While the call's premises are being found, records that it rests on `fields` of `clip`, which it
/// read itself beside what an engine command it runs reads.
pub(crate) fn hold_clip(clip: kition_film_engine::project::ClipId, fields: impl IntoIterator<Item = String>) {
    hold(clip.0, fields);
}

/// [`hold_clip`] of the source graphic `item` is, and of the clips that show it.
pub(crate) fn hold_source_graphic(item: kition_film_engine::project::ItemId) {
    hold(item.0, ["~sourceGraphic".to_owned()]);
}

/// [`hold_clip`] of whether `track` is locked.
pub(crate) fn hold_lock(track: kition_film_engine::project::TrackId) {
    hold(track.0, ["props.locked".to_owned()]);
}

fn hold(object: u64, fields: impl IntoIterator<Item = String>) {
    RECORDING.with(|recording| {
        if let Some(recorded) = recording.borrow_mut().as_mut() {
            let premise = Premise::on(json!(object)).fields(fields).positions(Vec::<String>::new());
            recorded.read.push(Under { premises: vec![premise], ..Default::default() });
        }
    });
}

fn record(answer: Result<Option<Under>, String>) {
    RECORDING.with(|recording| {
        if let Some(recorded) = recording.borrow_mut().as_mut() {
            recorded.ran += 1;
            match answer {
                Ok(Some(under)) => recorded.unders.push(under),
                Ok(None) => {}
                Err(refused) => {
                    recorded.refused.get_or_insert(refused);
                }
            }
        }
    });
}

/// The premises of `command` with `params` when it is a call of the agent's set in the agent's
/// form (its parameters are the agent's); `None` for the editor's form of a command (the editor's
/// own premises answer it). `Some(Err)` when the editor refuses what the call would run.
pub(crate) fn under(doc: &FilmDocument, command: &str, params: &Value) -> Option<Result<Under, String>> {
    let spec = super::find(command)?;
    if super::unknown_members(spec, params).is_err() {
        // Not the agent's form. In a process serving agents, a call the editor's form does not
        // take either is refused when it runs: it rests on nothing, so the refusal is what the
        // agent reads (not a conflict over what the editor's form would have read).
        if crate::serving_agents() && doc.refuse_unknown(command, params).is_err() {
            return Some(Ok(Under::default()));
        }
        return None;
    }
    // The agent's form names its objects by typed id; the editor's form of a command with the same
    // members (`timeline.move {moves, insert}`) names none, and the editor's premises answer it.
    let mut named_ids = Vec::new();
    typed_ids(params, &mut named_ids);
    if named_ids.is_empty() {
        return None;
    }
    let mut scratch = doc.session.scratch();
    RECORDING.with(|recording| *recording.borrow_mut() = Some(Recorded::default()));
    let ran = super::run_linked(spec, &mut scratch, params);
    let recorded = RECORDING.with(|recording| recording.borrow_mut().take()).unwrap_or_default();
    if let Some(refused) = recorded.refused {
        return Some(Err(refused));
    }
    if ran.is_ok() && recorded.ran > 0 {
        return Some(Ok(merged(recorded.unders.into_iter().chain(recorded.read))));
    }
    // A call that runs no engine command (it edits the project directly): the objects it names.
    // One that fails on the copy (an object it names is gone, or what it needs around it moved
    // away): those objects, the tracks their clips are on and what the call read itself, so
    // another's change there is a conflict rather than a refusal of the agent's call.
    let mut under = named(&doc.session, command, params);
    if ran.is_err() {
        let mut ids = Vec::new();
        typed_ids(params, &mut ids);
        for (kind, n) in ids {
            if kind == "clip"
                && let Some((_, track, _, _)) = super::clip_by_id(&doc.session, kition_film_engine::project::ClipId(n))
            {
                let premise = Premise::on(json!(track.0));
                if !under.premises.contains(&premise) {
                    under.premises.push(premise);
                }
            }
        }
    }
    Some(Ok(merged(std::iter::once(under).chain(recorded.read))))
}

/// One answer holding what each of `unders` holds. A premise two of them state alike is there once, where it
/// was first: looked up by its object, since an insert before a long timeline states one for every clip.
fn merged(unders: impl IntoIterator<Item = Under>) -> Under {
    let mut out = Under::default();
    let mut of: HashMap<Value, Vec<usize>> = HashMap::new();
    for under in unders {
        out.objects.extend(under.objects);
        out.within.extend(under.within);
        out.orders.extend(under.orders);
        for premise in under.premises {
            let stated = of.entry(premise.id.clone()).or_default();
            if !stated.iter().any(|index| out.premises.get(*index) == Some(&premise)) {
                stated.push(out.premises.len());
                out.premises.push(premise);
            }
        }
        // A world point (`covers`) is asked back with the call's own parameters, which are the
        // agent's here: an engine command an agent's call runs names its objects by id or time.
        out.content.extend(under.content);
        out.inputs.extend(under.inputs);
    }
    out
}

/// The objects `params` names by typed id, each with every field and position; a marker or a
/// caption by its sequence's markers or captions.
fn named(s: &Session, command: &str, params: &Value) -> Under {
    let mut ids = Vec::new();
    typed_ids(params, &mut ids);
    let mut premises: Vec<Premise> = Vec::new();
    for (kind, n) in ids {
        let premise = match kind.as_str() {
            "clip" | "track" | "item" | "sequence" | "transition" => Premise::on(json!(n)),
            // A marker or a caption has no tool id: its sequence's list holds it. One that is gone
            // now is held by every sequence's list (it was in one of them).
            "marker" => match super::marker(s, command, &json!(format!("marker:{n}")), "marker") {
                Ok((sequence, _)) => Premise::on(json!(sequence.0)).fields(["sequence.markers"]),
                Err(_) => {
                    every_sequence(s, &["sequence.markers"], &mut premises);
                    continue;
                }
            },
            "caption" => match super::caption(s, command, &json!(format!("caption:{n}")), "caption") {
                Ok((sequence, _)) => Premise::on(json!(sequence.0)).fields(["sequence.captionTracks", "sequence.captions"]),
                Err(_) => {
                    every_sequence(s, &["sequence.captionTracks", "sequence.captions"], &mut premises);
                    continue;
                }
            },
            _ => continue,
        };
        if !premises.contains(&premise) {
            premises.push(premise);
        }
    }
    Under { premises, ..Default::default() }
}

/// A premise on `fields` of every sequence of the project.
fn every_sequence(s: &Session, fields: &[&str], premises: &mut Vec<Premise>) {
    for item in s.project.sequences() {
        let premise = Premise::on(json!(item.id.0)).fields(fields.iter().map(|field| (*field).to_owned()).collect::<Vec<_>>());
        if !premises.contains(&premise) {
            premises.push(premise);
        }
    }
}

/// The typed ids `params` names (`clip:9` as `("clip", 9)`), in order: the kinds
/// [`super::tool_ids::typed_under`] gives an object the call names that is gone since.
pub(crate) fn named_ids(params: &Value) -> Vec<(String, u64)> {
    let mut ids = Vec::new();
    typed_ids(params, &mut ids);
    ids
}

/// The kinds a typed id may name.
const KINDS: &[&str] = &["clip", "track", "item", "sequence", "transition", "marker", "caption"];

/// Every `kind:n` string in `value`, in order.
fn typed_ids(value: &Value, out: &mut Vec<(String, u64)>) {
    match value {
        Value::String(text) => {
            if let Some((kind, number)) = text.split_once(':')
                && KINDS.contains(&kind)
                && !number.starts_with('+')
                && let Ok(n) = number.parse::<u64>()
            {
                out.push((kind.to_owned(), n));
            }
        }
        Value::Array(values) => values.iter().for_each(|value| typed_ids(value, out)),
        Value::Object(members) => members.values().for_each(|value| typed_ids(value, out)),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The typed ids a call names, read as kind and number (typed again for the guard by
    /// `tool_ids::typed_under`).
    #[test]
    fn the_typed_ids_a_call_names_are_read_as_kind_and_number() {
        let mut ids = Vec::new();
        typed_ids(&json!({"clip": "clip:9", "to": {"track": "track:4"}, "label": "clip:x", "n": 3}), &mut ids);
        assert_eq!(ids, vec![("clip".to_owned(), 9), ("track".to_owned(), 4)]);
    }

    /// What the engine commands of one call rest on comes together in one pass: a premise they state alike
    /// is there once, where it was first, and one that differs on the same object stays beside it.
    #[test]
    fn premises_stated_alike_are_there_once_whatever_their_number() {
        const OBJECTS: u64 = 200_000;
        let on = |id: u64, field: &str| Premise::on(json!(id)).fields([field]).positions(Vec::<String>::new());
        let under = |premises: Vec<Premise>| Under { premises, ..Default::default() };
        let first: Vec<_> = (0..OBJECTS).map(|id| on(id, "start")).collect();
        let mut more = first.clone();
        more.extend([on(7, "name"), on(7, "name"), Premise::on(json!("project"))]);
        let began = std::time::Instant::now();
        let merged = merged([under(first.clone()), under(more)]).premises;
        assert!(began.elapsed() < std::time::Duration::from_secs(5), "{:?} for {OBJECTS} objects", began.elapsed());
        let (all, rest) = merged.split_at(first.len());
        assert!(all == first, "each once, in the order they were first stated");
        assert_eq!(rest, [on(7, "name"), Premise::on(json!("project"))]);
    }

    /// The whole of a call: what an agent's insert before a long timeline of pictures with their linked sounds
    /// rests on, every clip it moves once by its tool id, comes in a few seconds, and in a few passes over the
    /// clips whoever searches them: the kit, the editor or the project.
    #[test]
    fn an_insert_before_very_many_clips_says_what_it_rests_on_at_once() {
        const CLIPS: usize = 20_000;
        const PAIRS: usize = CLIPS / 2;
        const SECOND: i64 = kition_film_engine::time::TICKS_PER_SECOND;
        use kition_film_engine::project::{ClipId, passed};
        use kition_kit::KitDocument;
        let mut doc = FilmDocument::create("Long.kfilm", 320, 180).unwrap();
        doc.execute("sequence.new", json!({"width": 320, "height": 180, "fps": 24, "video": 1, "audio": 1})).unwrap();
        let bars = doc.execute("item.newBarsAndTone", json!({"duration": SECOND})).unwrap()["item"].clone();
        let placed = doc.execute("timeline.place", json!({"item": bars, "track": "V1", "audioTrack": "A1", "time": SECOND})).unwrap();
        assert_eq!(placed["clips"].as_array().unwrap().len(), 2, "a picture and its sound: {placed}");
        let sequence = doc.session.state.active_sequence.unwrap();
        let project = std::sync::Arc::make_mut(&mut doc.session.project);
        // three numbers for each pair: the picture, the sound and what links them
        let next = project.next_id;
        project.next_id += 3 * PAIRS as u64;
        let q = project.sequence_mut(sequence).unwrap();
        let track = q.video_tracks[0].id.0;
        for (at, track) in q.video_tracks.iter_mut().chain(&mut q.audio_tracks).enumerate() {
            let [model] = track.items.as_slice() else { panic!("one clip on {}", track.name) };
            let model = model.clone();
            assert!(model.link.is_some());
            track.items.extend((1..PAIRS as u64).map(|n| {
                let mut item = model.clone();
                item.id = ClipId(next + 3 * n + at as u64);
                item.link = Some(next + 3 * n + 2);
                item.start.0 += n as i64 * SECOND;
                item
            }));
        }
        let clips: Vec<_> = q.all_tracks().flat_map(|track| &track.items).map(|item| json!(format!("clip:{}", item.id.0))).collect();
        assert_eq!(clips.len(), CLIPS);
        let params = json!({"item": format!("item:{bars}"), "track": format!("track:{track}"), "start": 0, "duration": SECOND, "insert": true});
        let began = std::time::Instant::now();
        let (under, looked) = passed::by(|| doc.as_agent(|doc| doc.under("timeline.place", &params)));
        let under = under.unwrap().unwrap();
        assert!(began.elapsed() < std::time::Duration::from_secs(20), "{:?} for {CLIPS} clips", began.elapsed());
        let moved = |need: &&Premise| need.fields.as_ref().is_some_and(|fields| fields.iter().any(|field| field == "start"));
        let held: Vec<_> = under.premises.iter().filter(moved).map(|need| need.id.clone()).collect();
        assert!(held == clips, "{} of {CLIPS} clips are held, each once, in their order", held.len());
        // The tables of the clips before and after the insert and of the kinds, and the few searches by id beside
        // them. One search for each clip would pass by thousands of times as many.
        assert!((2 * CLIPS..100 * CLIPS).contains(&looked), "{looked} passed by for {CLIPS} clips");
        let stated: std::collections::HashSet<_> = under.premises.iter().map(|need| serde_json::to_string(need).unwrap()).collect();
        assert_eq!(stated.len(), under.premises.len(), "nothing is stated twice");
    }
}
