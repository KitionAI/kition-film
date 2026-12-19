//! Comment navigation and the thread commands (KitCommon CM-C, `kition_film_engine::comments`): `comment.list`,
//! `comment.add`, `comment.reply`, `comment.edit`, `comment.resolve`, `comment.move` and
//! `comment.delete`, run by the binding beside the engine's command table, written as their caller
//! at the time of the page's clock unless `created` says otherwise.

use kition_film_engine::Origin;
use kition_film_engine::comments::{COMMANDS, Caller};
use kition_kit::KitCommand;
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

impl FilmDocument {
    /// Runs comment command `command` as `origin`.
    pub(crate) fn comment(&mut self, command: &str, params: &Value, origin: &Origin) -> Result<Value, String> {
        if kition_kit::comments::NAVIGATION.contains(&command) {
            let listed = self.comment("comment.list", &json!({}), origin)?;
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
