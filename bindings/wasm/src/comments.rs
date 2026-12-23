//! Comment navigation and the thread commands (KitCommon CM-C, `kition_film_engine::comments`): `comment.list`,
//! `comment.add`, `comment.reply`, `comment.edit`, `comment.resolve`, `comment.move` and
//! `comment.delete`, run by the binding beside the engine's command table, written as their caller
//! at the time of the page's clock unless `created` says otherwise.

use kition_film_engine::Origin;
use kition_film_engine::comments::{COMMANDS, Caller};
use kition_kit::KitCommand;
use kition_kit::kdm::ObjectId;
use serde_json::{Value, json};

use crate::FilmDocument;

/// Whether `command` is a comment command.
pub fn is_comment(command: &str) -> bool {
    COMMANDS.contains(&command) || kition_kit::comments::NAVIGATION.contains(&command)
}

/// The schema of `mentions` (`kdm.CommentMentions`, KitCommon CM-C13), as the SDK's shared
/// comment commands declare it.
fn mentions_schema() -> Value {
    json!({ "type": "array", "x-khp-type": "kdm.CommentMentions", "description": "The people `body` mentions, in the order they appear: each one's `person` id (the host's), `name`, and the `@Name` it covers in `body` (`start`, `length`, in UTF-16 code units, inside the body, not overlapping)", "items": { "type": "object", "additionalProperties": false, "properties": {
        "person": { "type": "string", "required": true },
        "name": { "type": "string", "required": true },
        "start": { "type": "integer", "required": true },
        "length": { "type": "integer", "required": true },
    } } })
}

/// The anchor's schema: on a clip, or at a time of a sequence.
fn anchor_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "description": "Where the thread is: on clips of one sequence `{ids: [\"clip:<clip id>\", ...], point?: {x: seconds into the clip}}`, or at a time of a sequence `{page: \"sequence:<item id>\", point: {x: seconds on the sequence}}`. The KDM state's object ids work too.",
        "properties": {
            "ids": { "type": "array", "items": { "type": "string" }, "description": "The clips, one or more of one sequence: `clip:<clip id>`." },
            "page": { "type": "string", "description": "The sequence: `sequence:<item id>`; filled in from the clips." },
            "point": { "type": "object", "additionalProperties": false, "properties": { "x": { "type": "number", "minimum": 0 }, "y": { "type": "number" } }, "description": "`x`: seconds into the clip, or on the sequence." },
            "label": { "type": "string", "description": "A short name of the place." }
        }
    })
}

fn command(id: &str, title: &str, mutates: bool, params: &str, description: &str, schema: Value) -> KitCommand {
    KitCommand {
        id: id.to_owned(),
        title: title.to_owned(),
        params: Some(params.to_owned()),
        mutates,
        enabled: true,
        description: description.to_owned(),
        schema: Some(schema),
        ..Default::default()
    }
}

/// The comment commands as the kit lists them.
pub fn commands() -> Vec<KitCommand> {
    let text = |description: &str| json!({ "type": "string", "description": description });
    vec![
        command(
            "comment.list",
            "List Comments",
            false,
            "{resolved?: bool, author?: str, sequence?: item id} → {threads}",
            "Lists the comment threads: each with its anchor, whether it is resolved, its comments (id, author, name, body, created, mentions) in order, and where it shows now (`sequence`; `clips`, those of its clips still there, and `clip`, the first; `time` on the sequence, the earliest start of its clips), or `orphaned` when all its clips or its sequence are gone. Changes nothing.",
            json!({ "resolved": { "type": "boolean" }, "author": text("Only threads with a comment by this principal."), "sequence": { "type": "integer", "description": "Only threads on this sequence (its item id)." } }),
        ),
        command(
            "comment.add",
            "New Comment",
            true,
            "{anchor, body: str, name?: str, mentions?} → {thread, comment}",
            "Opens a comment thread with its first comment, on clips or at a time of a sequence (`anchor`). Comments are not markers and change nothing of the edit; written as the caller.",
            json!({ "anchor": anchor_schema(), "body": text("The comment's text."), "name": text("The writer's display name."), "author": text("The page's own person's principal."), "created": text("When, ISO 8601 UTC; now by default."), "mentions": mentions_schema() }),
        ),
        command(
            "comment.reply",
            "Reply",
            true,
            "{id: thread, body: str, name?: str, mentions?} → {thread, comment}",
            "Adds a comment to thread `id`, written as the caller.",
            json!({ "id": text("The thread's id."), "body": text("The comment's text."), "name": text("The writer's display name."), "author": text("The page's own person's principal."), "created": text("When, ISO 8601 UTC; now by default."), "mentions": mentions_schema() }),
        ),
        command(
            "comment.edit",
            "Edit Comment",
            true,
            "{id: thread, comment: id, body: str, mentions?}",
            "Changes the text of one of the caller's own comments; its mentions become `mentions` (none when left out).",
            json!({ "id": text("The thread's id."), "comment": text("The comment's id."), "body": text("The new text."), "author": text("The page's own person's principal."), "mentions": mentions_schema() }),
        ),
        command(
            "comment.resolve",
            "Resolve Comment",
            true,
            "{id: thread, resolved?: bool}",
            "Marks thread `id` resolved (or open again with `resolved: false`).",
            json!({ "id": text("The thread's id."), "resolved": { "type": "boolean" } }),
        ),
        command(
            "comment.move",
            "Move Comment",
            true,
            "{id: thread, anchor}",
            "Puts thread `id` on other clips or at another time. One who may only comment moves only a thread whose every comment is theirs.",
            json!({ "id": text("The thread's id."), "anchor": anchor_schema(), "author": text("The page's own person's principal.") }),
        ),
        command(
            "comment.delete",
            "Delete Comment",
            true,
            "{id: thread, comment?: id}",
            "Deletes thread `id`, or only one comment of it (`comment`). One who may edit deletes any; one who may only comment deletes only their own comments, and a thread only when its every comment is theirs.",
            json!({ "id": text("The thread's id."), "comment": text("One comment of the thread."), "author": text("The page's own person's principal.") }),
        ),
    ]
    .into_iter()
    .map(|mut command| {
        if command.id == "comment.list" {
            command.output_schema = Some(list_output());
            // `sequence` names a sequence by its project item.
            command.objects = &["sequence"];
            command.object_types = &[("sequence", &["Item"])];
        }
        command.with_kit_schema()
    })
    .collect()
}

/// What `comment.list` answers.
fn list_output() -> Value {
    json!({
        "type": "object",
        "additionalProperties": true,
        "properties": { "threads": { "type": "array", "items": { "type": "json" } } }
    })
}

/// The parameters an agent's call of a comment command has to give: the command has no default for
/// them, and is refused without them. [`offer`] marks them.
const REQUIRED: &[(&str, &[&str])] = &[
    ("comment.add", &["anchor", "body"]),
    ("comment.reply", &["id", "body"]),
    ("comment.edit", &["id", "comment", "body"]),
    ("comment.resolve", &["id"]),
];

/// Lists the comment commands as an agent runs them ([`FilmDocument::comment_for_agent`]): what a
/// call has to give is marked, a clip and a sequence are named by the ids `film_inspect` reads, and
/// the time a thread shows at is declared as one, so an agent reads it in seconds.
pub(crate) fn offer(commands: &mut [KitCommand]) {
    for command in commands {
        let required = REQUIRED.iter().filter(|(id, _)| *id == command.id).flat_map(|(_, names)| *names);
        if let Some(schema) = command.schema.as_mut() {
            for name in required {
                if let Some(node) = schema.get_mut(*name).and_then(Value::as_object_mut) {
                    node.insert("required".into(), json!(true));
                }
            }
        }
        match command.id.as_str() {
            "comment.add" => {
                if let Some(anchor) = command.schema.as_mut().and_then(|schema| schema.get_mut("anchor")).and_then(Value::as_object_mut) {
                    anchor.insert("description".into(), json!(AGENT_ANCHOR));
                }
            }
            "comment.list" => {
                command.params = Some("{resolved?: bool, author?: str, sequence?: sequence:<n>} → {threads}".to_owned());
                command.description = AGENT_LIST.to_owned();
                if let Some(schema) = command.schema.as_mut().and_then(Value::as_object_mut) {
                    schema.insert("sequence".into(), crate::agent::run::id_of("sequence", false, "Only threads on this sequence."));
                }
                command.objects = &[];
                command.object_types = &[];
                command.output_schema = Some(json!({ "type": "object", "additionalProperties": true, "properties": {
                    "threads": { "type": "array", "items": { "type": "object", "additionalProperties": true, "properties": {
                        "time": { "type": "integer", "unit": "tick" },
                    } } },
                } }));
            }
            _ => {}
        }
    }
}

/// What `anchor` is for an agent, by the ids it reads.
const AGENT_ANCHOR: &str = "Where the thread is: on clips of one sequence `{ids: [\"clip:<n>\", ...], point?: {x: seconds into the clip}}`, or at a time of a sequence `{page: \"sequence:<n>\", point: {x: seconds on the sequence}}`.";

/// What `comment.list` answers an agent.
const AGENT_LIST: &str = "Lists the comment threads: each with its anchor as comment.add takes it (`ids`, those of its clips still there; `page`, its sequence; `point`), whether it is resolved, its comments (id, author, name, body, created, mentions) in order, and where it shows now (`sequence`, and `time` on it, the earliest start of its clips; `clips` and `clip`, the first, are the numbers of the ids in `anchor`), or `orphaned` when all its clips or its sequence are gone. Changes nothing.";

impl FilmDocument {
    /// Runs an agent's comment command: a sequence is named by its id (`sequence:<n>`), and the
    /// answer names clips and sequences the same way ([`Self::name_places`]).
    fn comment_for_agent(&mut self, command: &str, mut params: Value, origin: &Origin) -> Result<Value, String> {
        if command == "comment.list"
            && let Some(sequence) = params.get_mut("sequence").filter(|named| !named.is_null())
        {
            let item = crate::agent::sequence(&self.session, command, sequence, "sequence").map_err(crate::command_failure)?;
            *sequence = json!(item.0);
        }
        let mut answer = self.run_comment(command, &params, origin)?;
        match command {
            "comment.list" => self.name_places(&mut answer),
            "comment.resolve" => answer = json!({}),
            _ => {}
        }
        Ok(answer)
    }

    /// The places of the threads `comment.list` answered, by the ids an agent reads and writes: the
    /// anchor's clips still there and its sequence, which are stored by the KDM state's object ids, and
    /// the sequence the thread shows on. A clip or a sequence that is gone has no id to give.
    fn name_places(&self, answer: &mut Value) {
        let Some(kdm) = self.session.kdm() else { return };
        let ids = kdm.model().ids();
        for thread in answer.get_mut("threads").and_then(Value::as_array_mut).into_iter().flatten() {
            let present: Vec<Value> = (thread.get("clips").and_then(Value::as_array).into_iter().flatten())
                .filter_map(|clip| Some(crate::agent::typed("clip", clip.as_u64()?)))
                .collect();
            if let Some(sequence) = thread.get_mut("sequence")
                && let Some(item) = sequence.as_u64()
            {
                *sequence = crate::agent::typed("sequence", item);
            }
            let Some(anchor) = thread.get_mut("anchor").and_then(Value::as_object_mut) else { continue };
            if let Some(clips) = anchor.get_mut("ids") {
                *clips = Value::Array(present);
            }
            let page = anchor.get("page").and_then(Value::as_str).and_then(|page| ids.items.local(&ObjectId::from_string(page)));
            match page.filter(|item| self.session.project.sequence(*item).is_some()) {
                Some(item) => anchor.insert("page".into(), crate::agent::typed("sequence", item.0)),
                None => anchor.remove("page"),
            };
        }
    }

    /// Runs comment command `command` as `origin`: an agent's by the ids an agent reads
    /// ([`Self::comment_for_agent`]), any other's as the editor calls it.
    pub(crate) fn comment(&mut self, command: &str, params: &Value, origin: &Origin) -> Result<Value, String> {
        if crate::agent::is_agent(origin) {
            return self.comment_for_agent(command, params.clone(), origin);
        }
        self.run_comment(command, params, origin)
    }

    /// Runs comment command `command` written by `origin`, places by the project's own numbers.
    fn run_comment(&mut self, command: &str, params: &Value, origin: &Origin) -> Result<Value, String> {
        if kition_kit::comments::NAVIGATION.contains(&command) {
            let listed = self.run_comment("comment.list", &json!({}), origin)?;
            return kition_kit::comments::navigate(command, params, &listed).map_err(|error| error.to_string());
        }
        let now = kition_film_engine::comments::now();
        let local = *origin == kition_film_engine::kdm_bridge::local_person();
        // The person's name goes on their comments and on those of a step the editor runs for them
        // (an `ai/run` origin); any other agent keeps its own name (`Caller::serving`).
        let served = self.comment_name.as_deref().filter(|_| local || origin.kind == kition_kit::kdm::OriginKind::Agent);
        let name = kition_kit::comments::Caller::serving(origin, self.comment_role, served).name;
        let caller = Caller { principal: &origin.principal, local, now: &now, role: self.comment_role, name: name.as_deref() };
        let value = self.session.comment(command, params, origin, &caller).map_err(crate::command_failure)?;
        if command != "comment.list" {
            self.settle();
        }
        Ok(value)
    }
}

impl FilmDocument {
    /// [`FilmDocument::open_with_kdm_state`] told whether the file is unchanged since the KDM state
    /// was stored (the frame's `fileUnchanged`, the fifth argument of `openWithKdmState`). A
    /// `.kfilm` holds its comments: when the file is not unchanged its comment threads replace
    /// the KDM state's (the file, changed elsewhere, wins), as `open_with_kdm_state` does; when it is,
    /// the KDM state's comments stay, a commenter's among them (they live in the KDM state alone: a
    /// read-only document's file is never written).
    pub fn open_with_kdm_state_keeping(name: &str, bytes: &[u8], snapshot: &[u8], blobs: &[u8], file_unchanged: bool) -> Result<Self, String> {
        use kition_kit::KitDocument;
        if !file_unchanged || bytes.is_empty() {
            return Self::open_with_kdm_state(name, bytes, snapshot, blobs);
        }
        let services = std::sync::Arc::new(crate::KitServices::default());
        let restored = (|| -> Result<kition_film_engine::Session, String> {
            if !blobs.is_empty() {
                return Err("a project's changes carry no blobs (a LUT's text is the host's asset); the bundle must be empty".into());
            }
            let mut session = kition_film_engine::Session::for_host(services.clone());
            session.open_with_kdm_state_keeping(bytes, snapshot, true).map_err(|error| error.to_string())?;
            // The new project is the active one, as after `open`, and is saved to `name`.
            session.path = Some(name.to_owned());
            Ok(session)
        })();
        match restored {
            Ok(session) => {
                let mut doc = Self {
                    session,
                    name: name.to_owned(),
                    services,
                    context_named: Vec::new(),
                    comment_role: Default::default(),
                    comment_name: None,
                };
                doc.settle();
                Ok(doc)
            }
            Err(_) => Self::open(name, bytes),
        }
    }
}

/// The comments as `comment.list {}` gives them, and what a `mirror` comments part gives back to
/// them (`kition_kit::comments::reconcile_own`): a Film comment's id is the KDM state's object id,
/// a token the part keeps as it is.
impl kition_kit::comments::OwnComments for FilmDocument {
    fn comment_list(&self) -> kition_kit::session::Result<Value> {
        self.session.listed_comments(&json!({})).map_err(|error| error.to_string().into())
    }

    fn restore_comments(&mut self, restorations: &[kition_kit::comments::Restoration]) -> kition_kit::session::Result<()> {
        self.session.restore_comments(restorations).map_err(|error| kition_kit::session::KitError::new(error.to_string()))?;
        self.settle();
        Ok(())
    }
}

/// The comment members (`reconcileComments`, `setCommentRole`, `setCommentName`), exported by
/// `kition_kit::export_comment_members!` beside `export_kit_document!`.
impl kition_kit::comments::CommentMembers for FilmDocument {
    /// Gives the comments the user ids the comments part the host stored holds (Kit UI protocol
    /// UI-R8): a `.kfilm` holds its comments, so its part is a mirror. Answers the damage.
    fn reconcile_comments(&mut self, part: &kition_kit::kdm::comments_part::KitionComments) -> Result<Value, String> {
        let changed = kition_kit::comments::reconcile_own(self, part)?;
        let damage = if changed { kition_film_engine::Damage::Full } else { kition_film_engine::Damage::None };
        Ok(serde_json::to_value(damage).unwrap_or(Value::Null))
    }

    /// What the person the editor serves may do with comments (KitCommon CM-C12).
    fn set_comment_role(&mut self, role: kition_kit::comments::Role) {
        self.comment_role = role;
    }

    /// The display name of the person the editor serves: a comment whose author is only that name
    /// is theirs (KitCommon CM-C12, `kition_kit::comments::is_own`).
    fn set_comment_name(&mut self, name: &str) {
        self.comment_name = (!name.trim().is_empty()).then(|| name.to_owned());
    }
}
