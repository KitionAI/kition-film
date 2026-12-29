//! The agent's side of the kit: one way per thing (the agent-interface standard).
//!
//! An agent (a call whose origin is an agent) is offered a small set of commands ([`run::SPECS`]),
//! each naming its objects by typed id (`clip:9`, `track:4`, `sequence:7`, `item:5`,
//! `marker:12`, `transition:30`), every time a JSON number of seconds on the sequence's time
//! ([`time`]), and each value in the one form the read ([`read::project`]) gives it. Every other
//! command is the editor's (`agent.editorOnly` in `kit.json`). The editor's own commands, their
//! parameters and answers are unchanged: a call of this set runs the editor's commands (or edits
//! the project directly where none takes the value whole), as one undo step of the agent, and its
//! answer is turned into the agent's words.

pub(crate) mod keys;
pub(crate) mod premises;
pub(crate) mod read;
pub(crate) mod run;
pub(crate) mod time;
pub(crate) mod tool_ids;

use kition_film_edit::EditError;
use kition_film_engine::project::{ClipId, ItemId, MarkerId, TrackId, TrackKind, TransitionId};
use kition_film_engine::{EngineError, Origin, Session};
use serde_json::{Value, json};

#[cfg(test)]
thread_local! {
    static LOOKED_AT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Called for each object that is passed by to find others by their numbers. The tests count them: what an
/// answer looks at grows with the timeline, not with its square.
#[inline]
pub(crate) fn looked_at() {
    #[cfg(test)]
    LOOKED_AT.with(|count| count.set(count.get() + 1));
}

/// How many objects `run` looked at.
#[cfg(test)]
pub(crate) fn looked_at_by<T>(run: impl FnOnce() -> T) -> (T, usize) {
    LOOKED_AT.with(|count| count.set(0));
    (run(), LOOKED_AT.with(std::cell::Cell::get))
}

/// A command of the agent's set.
pub(crate) struct Spec {
    pub id: &'static str,
    /// What it does, with what its parameters require of each other (R13).
    pub description: &'static str,
    /// Its parameters as a JSON schema (every member it takes, R10).
    pub schema: fn() -> Value,
    pub run: fn(&mut Session, &Value) -> Res,
}

pub(crate) type Res = Result<Value, EngineError>;

/// The command `id` of the agent's set.
pub(crate) fn find(id: &str) -> Option<&'static Spec> {
    run::SPECS.iter().find(|spec| spec.id == id)
}

/// Whether `origin` is an agent's (the side these commands are for).
pub(crate) fn is_agent(origin: &Origin) -> bool {
    origin.kind == kition_kit::kdm::OriginKind::Agent
}

/// A refusal of `command`'s parameters.
pub(crate) fn bad(command: &str, message: impl Into<String>) -> EngineError {
    EngineError::BadParams { cmd: command.into(), msg: message.into() }
}

/// Runs the agent's `command` as one undo step of `origin`: the open sequence, the playheads and
/// the selections are as they were afterwards, and a failed call changes nothing.
pub(crate) fn execute(session: &mut Session, command: &'static Spec, params: &Value, origin: &Origin) -> Result<Value, String> {
    unknown_members(command, params).map_err(crate::command_failure)?;
    let kept = session.call_state();
    let label = command.id;
    let result = session.execute_grouped_as(label, origin, |s| {
        run_linked(command, s, params).map_err(|error| match error {
            // A refusal of a command run inside is the agent's command's.
            EngineError::BadParams { msg, .. } => EngineError::BadParams { cmd: label.into(), msg },
            EngineError::Edit(EditError::SyncLockConflict(name)) => out_of_sync(s, &name),
            other => other,
        })
    });
    session.restore_call_state(&kept);
    result.map_err(crate::command_failure)
}

/// Runs `command` with linked clips following the ones it names, whatever Linked Selection the person has
/// set in the editor: a setting an agent neither reads nor sets decides nothing it does.
pub(crate) fn run_linked(command: &Spec, s: &mut Session, params: &Value) -> Res {
    let kept = std::mem::replace(&mut s.state.linked_selection, true);
    let result = (command.run)(s, params);
    s.state.linked_selection = kept;
    result
}

/// The refusal of a ripple that would move a clip of the track `name` (`A2`), or a caption of `C1`, away
/// from what it goes with, in what an agent can do about it: the editor's own names the track's sync lock,
/// which only a person takes off. It is never a track the call itself takes a clip from: clips deleted
/// together ripple as one.
fn out_of_sync(s: &Session, name: &str) -> EngineError {
    let track = s.active_sequence().and_then(|q| {
        let (mut media, mut captions) = (q.all_tracks().map(|track| track.id), q.caption_tracks.iter().map(|track| track.id));
        let named = |id: &TrackId| kition_film_edit::track_label(q, *id) == name;
        media.find(named).map(|id| (id, "clip")).or_else(|| captions.find(named).map(|id| (id, "caption")))
    });
    let (id, what) = track.map_or((Value::Null, "clip"), |(id, what)| (typed("track", id.0), what));
    EngineError::Other(format!(
        "nothing was changed: {name} ({id}) has a {what} in the time this would close, and it would no longer go with what moves. To close \
         the gap and leave {name} as it is, lock it, run this again and unlock it: timeline.setTrack {{ids: [{id}], locked: true}}. Else run \
         this without rippling (edit.delete without `ripple`, timeline.trim with mode regular), which leaves a gap"
    ))
}

/// Refuses a member `command` does not take, naming the members it takes.
fn unknown_members(command: &Spec, params: &Value) -> Result<(), EngineError> {
    let schema = (command.schema)();
    let known = schema.as_object().cloned().unwrap_or_default();
    let Some(given) = params.as_object() else {
        return if params.is_null() { Ok(()) } else { Err(bad(command.id, "the parameters are an object")) };
    };
    if let Some(member) = given.keys().find(|key| !known.contains_key(key.as_str())) {
        let takes: Vec<&str> = known.keys().map(String::as_str).collect();
        return Err(bad(command.id, format!("`{member}` is not a parameter of {}: it takes {}", command.id, takes.join(", "))));
    }
    for (name, node) in &known {
        if node.get("required") == Some(&json!(true)) && given.get(name).is_none_or(Value::is_null) {
            return Err(bad(command.id, format!("`{name}` is missing: {}", command.description.split(". ").next().unwrap_or_default())));
        }
    }
    Ok(())
}

// ---------- typed ids ----------

/// `kind:n`, an object's id as an agent reads and writes it.
pub(crate) fn typed(kind: &str, n: u64) -> Value {
    json!(format!("{kind}:{n}"))
}

/// The number of a typed id of one of `kinds` given for `member`; the refusal names the form.
pub(crate) fn number_of(command: &str, value: &Value, member: &str, kinds: &[&str]) -> Result<(String, u64), EngineError> {
    let form = kinds.iter().map(|kind| format!("\"{kind}:<n>\"")).collect::<Vec<_>>().join(" or ");
    let refuse = || bad(command, format!("`{member}` is an id as film_inspect reads it, {form} (not {value})"));
    let text = value.as_str().ok_or_else(refuse)?;
    let (kind, number) = text.split_once(':').ok_or_else(refuse)?;
    if !kinds.contains(&kind) {
        return Err(refuse());
    }
    let number = number.parse::<u64>().ok().filter(|_| !number.starts_with('+')).ok_or_else(refuse)?;
    Ok((kind.to_owned(), number))
}

/// A member's value, refused when it is missing.
pub(crate) fn need<'a>(command: &str, params: &'a Value, member: &str) -> Result<&'a Value, EngineError> {
    params.get(member).filter(|value| !value.is_null()).ok_or_else(|| bad(command, format!("`{member}` is missing")))
}

/// A project item named `item:<n>` (media, a generator, a subclip).
pub(crate) fn item(s: &Session, command: &str, value: &Value, member: &str) -> Result<ItemId, EngineError> {
    let (_, n) = number_of(command, value, member, &["item"])?;
    let id = ItemId(n);
    match s.project.item(id) {
        Some(found) if found.as_sequence().is_none() => Ok(id),
        Some(_) => Err(bad(command, format!("`{member}` is {value}, a sequence: a sequence is named `sequence:{n}`"))),
        None => Err(bad(command, format!("`{member}` is {value}: the project has no such item (film_inspect lists them in `items`)"))),
    }
}

/// A sequence named `sequence:<n>`.
pub(crate) fn sequence(s: &Session, command: &str, value: &Value, member: &str) -> Result<ItemId, EngineError> {
    let (_, n) = number_of(command, value, member, &["sequence"])?;
    let id = ItemId(n);
    s.project.sequence(id).map(|_| id).ok_or_else(|| bad(command, format!("`{member}` is {value}: the project has no such sequence")))
}

/// Where a track is: its sequence, and whether it holds pictures, sound or captions.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum TrackOf {
    Media(TrackKind),
    Captions,
}

/// The track named `track:<n>`, with its sequence.
pub(crate) fn track(s: &Session, command: &str, value: &Value, member: &str) -> Result<(ItemId, TrackId, TrackOf), EngineError> {
    let (_, n) = number_of(command, value, member, &["track"])?;
    let id = TrackId(n);
    for item in s.project.sequences() {
        let Some(q) = item.as_sequence() else { continue };
        if let Some(found) = q.video_tracks.iter().chain(&q.audio_tracks).find(|t| t.id == id) {
            return Ok((item.id, id, TrackOf::Media(found.kind)));
        }
        if q.caption_tracks.iter().any(|t| t.id == id) {
            return Ok((item.id, id, TrackOf::Captions));
        }
    }
    Err(bad(command, format!("`{member}` is {value}: no sequence has such a track")))
}

/// The clip named `clip:<n>`: its sequence, track and the kind of the track.
pub(crate) fn clip(s: &Session, command: &str, value: &Value, member: &str) -> Result<(ItemId, TrackId, ClipId, TrackKind), EngineError> {
    let (_, n) = number_of(command, value, member, &["clip"])?;
    clip_by_id(s, ClipId(n)).ok_or_else(|| bad(command, format!("`{member}` is {value}: no sequence has such a clip")))
}

pub(crate) fn clip_by_id(s: &Session, id: ClipId) -> Option<(ItemId, TrackId, ClipId, TrackKind)> {
    s.project.sequences().find_map(|item| {
        let q = item.as_sequence()?;
        let track = q.video_tracks.iter().chain(&q.audio_tracks).find(|t| t.items.iter().any(|i| i.id == id))?;
        Some((item.id, track.id, id, track.kind))
    })
}

/// The marker named `marker:<n>` of a sequence.
pub(crate) fn marker(s: &Session, command: &str, value: &Value, member: &str) -> Result<(ItemId, MarkerId), EngineError> {
    let (_, n) = number_of(command, value, member, &["marker"])?;
    let id = MarkerId(n);
    s.project
        .sequences()
        .find_map(|item| item.as_sequence()?.markers.iter().any(|m| m.id == id).then_some((item.id, id)))
        .ok_or_else(|| bad(command, format!("`{member}` is {value}: no sequence has such a marker")))
}

/// The caption named `caption:<n>`.
pub(crate) fn caption(s: &Session, command: &str, value: &Value, member: &str) -> Result<(ItemId, ClipId), EngineError> {
    let (_, n) = number_of(command, value, member, &["caption"])?;
    let id = ClipId(n);
    s.project
        .sequences()
        .find_map(|item| item.as_sequence()?.find_caption(id).map(|_| (item.id, id)))
        .ok_or_else(|| bad(command, format!("`{member}` is {value}: no sequence has such a caption")))
}

/// The transition named `transition:<n>`, with its sequence and track.
pub(crate) fn transition(s: &Session, command: &str, value: &Value, member: &str) -> Result<(ItemId, TrackId, TransitionId), EngineError> {
    let (_, n) = number_of(command, value, member, &["transition"])?;
    let id = TransitionId(n);
    s.project
        .sequences()
        .find_map(|item| {
            let q = item.as_sequence()?;
            let track = q.video_tracks.iter().chain(&q.audio_tracks).find(|t| t.transitions.iter().any(|x| x.id == id))?;
            Some((item.id, track.id, id))
        })
        .ok_or_else(|| bad(command, format!("`{member}` is {value}: no sequence has such a transition")))
}

/// Makes `sequence` the one the editor's commands act on, for the rest of the call (the call
/// puts the open sequence back afterwards).
pub(crate) fn focus(s: &mut Session, sequence: ItemId) {
    s.state.active_sequence = Some(sequence);
}

/// The editor's commands an agent also runs, in the editor's own form: undo and redo (in the
/// agent's own history), the file's properties, the font catalogue, the picture of a
/// time (`file.render`) and the comments. With [`run::SPECS`] this is everything an agent may
/// call: any other id is refused before its parameters are read, so a command the editor gains
/// later is the editor's until it is added here or to the agent's set.
pub(crate) const AGENT_SHARED: &[&str] = &[
    "edit.undo",
    "edit.redo",
    "file.properties",
    "font.list",
    "file.render",
    "comment.list",
    "comment.add",
    "comment.reply",
    "comment.edit",
    "comment.resolve",
    "comment.move",
    "comment.delete",
];

/// Whether the call of `command` by `origin` is in the form `film_commands` lists where that is not
/// the editor's: a command of the agent's set or a comment, called by an agent or by a host through
/// the tools (`origin: "system"`), on a closed project and on an open one. The other
/// [`AGENT_SHARED`] commands have one form for all, and the rest have the editor's alone.
pub(crate) fn listed(command: &str, origin: &Origin) -> bool {
    (find(command).is_some() || crate::comments::is_comment(command) && AGENT_SHARED.contains(&command))
        && kition_kit::dispatch::takes_listed_form(origin.kind)
}

/// Refuses an agent's call of `command` that is neither of the agent's set nor [`AGENT_SHARED`]
/// (naming what to use instead when the editor keeps it, `agent.editorOnly`), and an undo or redo
/// whose `scope` reaches past the agent's own history.
pub(crate) fn refuse_outside(command: &str, params: &Value) -> Result<(), String> {
    use kition_kit::failure::{CommandFailure, failure};
    if find(command).is_none() && !AGENT_SHARED.contains(&command) {
        return Err(match closed(command) {
            Some(instead) => {
                failure(CommandFailure::NotFound, format!("`{command}` is the editor's, not an agent's command (agent.editorOnly): use {instead}"))
            }
            None => failure(CommandFailure::NotFound, format!("unknown command `{command}`: film_commands lists the commands an agent runs")),
        });
    }
    if matches!(command, "edit.undo" | "edit.redo") {
        match params.get("scope") {
            None | Some(Value::Null) => {}
            Some(Value::String(scope)) if scope == "agent" => {}
            Some(other) => {
                return Err(failure(
                    CommandFailure::InvalidParams,
                    format!("`{command}` takes back the agent's own steps: `scope` is \"agent\" or absent, not {other}"),
                ));
            }
        }
    }
    Ok(())
}

/// What an agent uses instead of `command`, when the command is the editor's
/// (`agent.editorOnly` in `kit.json`); `None` for a command an agent may run. An exact key wins
/// (an exact `false` keeps a command open), else the longest family key `<namespace>.*` whose
/// namespace the id starts with.
pub(crate) fn closed(command: &str) -> Option<&'static str> {
    static CLOSED: std::sync::OnceLock<Vec<(String, Option<String>)>> = std::sync::OnceLock::new();
    let closed = CLOSED.get_or_init(|| {
        let manifest: Value = serde_json::from_str(include_str!("../../../../kit.json")).unwrap_or_default();
        manifest["agent"]["editorOnly"]
            .as_object()
            .into_iter()
            .flatten()
            .filter(|(key, _)| !key.contains('#'))
            .map(|(key, instead)| (key.clone(), instead.as_str().map(str::to_owned)))
            .collect()
    });
    if let Some((_, instead)) = closed.iter().find(|(id, _)| id == command) {
        return instead.as_deref();
    }
    closed
        .iter()
        .filter_map(|(id, instead)| Some((id.strip_suffix('*')?, instead)))
        .filter(|(family, _)| family.ends_with('.') && command.starts_with(family))
        .max_by_key(|(family, _)| family.len())
        .and_then(|(_, instead)| instead.as_deref())
}
