//! [`FilmSession`]: one project's KDM state and its [`FilmModel`] view, for the engine's command
//! bridge.
//!
//! It is [`kition_kit::session::KitSession<FilmModel>`]'s flow (transactions, per-actor undo, the
//! change exchange, the post-merge repair through [`KitModel::validate`], the view patched
//! through [`KitModel::apply`]) with two things [`KitSession`] does not do on its own: a
//! diff-bridged `record` (the engine already holds the project it wants written; this writes only
//! what changed since the view, the same way [`crate::write::write_changes`] is meant to be used)
//! and counting how many of a `record`'s transactions landed inside an open undo group, so the
//! engine's own per-command history can tell the caller how many KDM state undo steps one of its
//! own entries is worth.
//!
//! Media are referenced by path, never embedded; the only blobs are the text of the project's
//! LUTs (`Lut.data`). The session keeps them in a [`MemoryBlobs`]: every project it writes puts
//! its LUTs' text there first, and a peer's arrive through [`FilmSession::add_blobs`] (a host
//! hands them over before the changes that reference them, [`FilmSession::blobs`] on the other
//! side).

use std::collections::BTreeSet;
use std::sync::Arc;

use kition_film_project::{BinEntry, ItemKind, Marker, Project};
use kition_kit::kdm::comment::{COMMENT_THREAD_TYPE, COMMENT_TYPE};
use kition_kit::kdm::{ActorId, DocId, FieldKind, KdmState, ObjectId, Origin, UndoOutcome, UndoScope, Version};
use kition_kit::session::{BlobSink, Damage, KitError, KitModel, KitSession, MemoryBlobs, State, write_state};

use crate::{FilmModel, Ids, Nodes, Result, normalize, objects, read_document, replace_document, write_changes, write_document};

/// One open project as a KDM state and the engine's view of it. See the module docs.
pub struct FilmSession {
    inner: KitSession<FilmModel>,
    /// An undo group is open, and whether a transaction in it already made it an undo step
    /// (so only the first transaction of a coalescing gesture counts as one).
    group: Option<bool>,
}

impl std::fmt::Debug for FilmSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FilmSession")
            .field("doc", &self.inner.kdm_state().doc_id())
            .field("actor", &self.inner.kdm_state().actor())
            .finish_non_exhaustive()
    }
}

/// The first id [`kition_film_project::Project::alloc_id`] may hand out on behalf of `actor`: a
/// per-actor slot of the id space, so two actors that each mint an id-as-data (a marker, a clip
/// link or group, a caption or caption track, a `lutN` LUT id, a search bin — anything
/// `alloc_id` hands out that never becomes its own KDM object, see [`kition_film_project::Project::minimum_next_id`])
/// without exchanging first never collide: unlike a `Bin`/`Item`/`Track`/`Clip`/`Transition`,
/// such an id has no object identity of its own for a merge to keep both of. A clip link or group
/// is only a number shared by clips: a draft and the document that each linked two clips under
/// one id would leave the four linked once the draft merges, and no repair could tell them apart.
///
/// The line of changes has one writer at a time; what mints beside the document is a draft, a
/// KDM state forked from it (`@kition/base/editor` opens the draft's engine exactly as a reopened
/// document, from the document's bytes and its KDM state, so neither can tell it is the other).
/// Each opened KDM state takes a fresh actor, so the draft mints in another slot than the document
/// while both edit, and its objects and ids-as-data merge in beside the document's.
///
/// The slot is the session's, never the file's: `.kfilm` holds no id counter (a project opens with
/// the first id past every id its content holds, `crate::file::open_file`), so opening a project,
/// with or without its stored KDM state, writes nothing of the actor into what it saves.
///
/// `(((actor as u64) % (2^20 − 1)) + 1) << 32`: 2^20 − 1 slots (two actors share one only by a
/// one-in-a-million chance), each a contiguous 2^32-id range above the ids a file starts with
/// (those stay with the KDM state that imported it: no actor mints below 2^32). The largest slot
/// ends at 2^52, inside the ±2^53 a KDM integer (and a JSON number anywhere in a KDM state) holds.
pub fn slot_base(actor: ActorId) -> u64 {
    ((actor.get() % ((1u64 << 20) - 1)) + 1) << 32
}

/// How many ids one actor's slot ([`slot_base`]) holds.
pub(crate) const SLOT_SIZE: u64 = 1 << 32;

/// An id counter past every id `project` holds in the slot that starts at `floor`
/// ([`slot_base`]), and never below `floor`: every object's id and every id kept as data (a
/// marker's, a caption's or caption track's, a clip link or group, a `lutN` LUT id, a search
/// bin's). Ids outside that slot are not counted: a file's own ids sit below every slot, and
/// another actor's ids in that actor's slot (counting those would move this actor into the
/// other's slot, where both then mint the same link or group ids).
pub(crate) fn next_id_hint(project: &Project, floor: u64) -> u64 {
    let end = floor.saturating_add(SLOT_SIZE);
    let mut max = None::<u64>;
    let mut bump = |id: u64| {
        if (floor..end).contains(&id) {
            max = Some(max.map_or(id, |max: u64| max.max(id)));
        }
    };
    let mut bins = vec![(&project.root, 0usize)];
    while let Some((bin, depth)) = bins.pop() {
        bump(bin.id.0);
        for entry in &bin.children {
            match entry {
                BinEntry::Item(id) => bump(id.0),
                BinEntry::Bin(child) if depth < 64 => bins.push((child, depth + 1)),
                BinEntry::Bin(_) => {}
            }
        }
    }
    fn markers(markers: &[Marker], bump: &mut dyn FnMut(u64)) {
        for marker in markers {
            bump(marker.id.0);
        }
    }
    for (id, item) in &project.items {
        bump(id.0);
        bump(item.id.0);
        match &item.kind {
            ItemKind::Media(media) => markers(&media.markers, &mut bump),
            ItemKind::Sequence(sequence) => {
                markers(&sequence.markers, &mut bump);
                for track in sequence.all_tracks().chain(sequence.submix_tracks.iter()) {
                    bump(track.id.0);
                    for clip in &track.items {
                        bump(clip.id.0);
                        clip.link.into_iter().chain(clip.group).for_each(&mut bump);
                        markers(&clip.markers, &mut bump);
                    }
                    for transition in &track.transitions {
                        bump(transition.id.0);
                    }
                }
                for track in &sequence.caption_tracks {
                    bump(track.id.0);
                    for caption in &track.captions {
                        bump(caption.id.0);
                    }
                }
            }
            ItemKind::Subclip { .. } | ItemKind::AdjustmentLayer { .. } | ItemKind::Graphic { .. } => {}
        }
    }
    for lut in &project.luts {
        if let Some(id) = lut.id.strip_prefix("lut").and_then(|id| id.parse::<u64>().ok()) {
            bump(id);
        }
    }
    for bin in &project.search_bins {
        bump(bin.id.0);
    }
    max.map_or(floor, |max| max.saturating_add(1).max(floor))
}

/// Puts the text of every LUT of `project` in `blobs`, where a read of the KDM state finds it.
/// A LUT read as empty text (its bytes not given yet) puts nothing.
pub(crate) fn put_luts(project: &Project, blobs: &mut dyn BlobSink) {
    for lut in project.luts.iter().filter(|lut| !lut.text.is_empty()) {
        blobs.put(lut.text.as_bytes(), objects::LUT_MIME);
    }
}

/// Blobs as bytes, for a host to hand to a peer: for each, its hash (64 hex digits), its length
/// (8 bytes, little-endian) and its bytes.
pub fn encode_blobs(blobs: &MemoryBlobs) -> Vec<u8> {
    let mut entries: Vec<(&String, &Arc<[u8]>)> = blobs.0.iter().collect();
    entries.sort_by(|a, b| a.0.cmp(b.0));
    let mut out = Vec::new();
    for (hash, bytes) in entries {
        out.extend_from_slice(hash.as_bytes());
        out.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
        out.extend_from_slice(bytes);
    }
    out
}

/// Reads [`encode_blobs`]'s bytes. Each blob must hash to its name; anything else is an error.
pub fn decode_blobs(mut bytes: &[u8]) -> Result<MemoryBlobs> {
    let mut blobs = MemoryBlobs::default();
    while !bytes.is_empty() {
        let (hash, rest) = bytes.split_at_checked(64).ok_or_else(|| KitError::new("blobs: a truncated hash"))?;
        let hash = std::str::from_utf8(hash).map_err(|_| KitError::new("blobs: a hash that is not text"))?.to_owned();
        let (length, rest) = rest.split_at_checked(8).ok_or_else(|| KitError::new("blobs: a truncated length"))?;
        let mut size = [0u8; 8];
        size.copy_from_slice(length);
        let length = usize::try_from(u64::from_le_bytes(size)).map_err(|_| KitError::new("blobs: a length past this machine's memory"))?;
        let (blob, rest) = rest.split_at_checked(length).ok_or_else(|| KitError::new("blobs: a length past the end"))?;
        if kition_kit::session::sha256_hex(blob) != hash {
            return Err(KitError::new("blobs: a blob does not match its hash"));
        }
        blobs.0.insert(hash, Arc::from(blob));
        bytes = rest;
    }
    Ok(blobs)
}

/// The comment threads and comments `session` holds, by object id.
///
/// Only they are read: the state of the whole document
/// ([`state`](kition_kit::session::state)), which holds the same of them, is made of all its clips.
fn comments_of(session: &FilmSession) -> Result<State> {
    let kdm = session.kdm_state();
    let mut objects = State::new();
    for ty in [COMMENT_THREAD_TYPE, COMMENT_TYPE] {
        let fields = &kdm.schema().type_def(ty).map_err(KitError::from)?.fields;
        for id in kdm.objects_of_type(ty) {
            let mut object = State::new();
            object.insert("$type".into(), ty.into());
            for (name, field) in fields {
                let value: serde_json::Value = match field.kind {
                    FieldKind::Text => kdm.text(&id, name).map_err(KitError::from)?.into(),
                    FieldKind::List => {
                        let items = kdm.list(&id, name).map_err(KitError::from)?;
                        items.iter().map(|item| serde_json::Value::from(item.as_str())).collect()
                    }
                    _ => kdm.get(&id, name).map_err(KitError::from)?,
                };
                object.insert(name.clone(), value);
            }
            objects.insert(id.as_str().to_owned(), object.into());
        }
    }
    Ok(objects)
}

/// The names of the clips and the sequence a comment object is on: a thread's `anchor`.
fn anchored(object: &serde_json::Value) -> impl Iterator<Item = &serde_json::Value> {
    let anchor = object.get("anchor");
    let ids = anchor.and_then(|anchor| anchor.get("ids")).and_then(serde_json::Value::as_array);
    ids.into_iter().flatten().chain(anchor.and_then(|anchor| anchor.get("page")))
}

/// `comments` with the clips and the sequence each thread is on, named by `from`'s object ids, named
/// by `to`'s ids of the same clips and sequence. One `to` does not hold keeps its name.
fn placed(mut comments: State, from: &Ids, to: &Ids) -> State {
    let place = |name: &mut serde_json::Value| {
        let Some(object) = name.as_str().map(ObjectId::from_string) else { return };
        let there = match from.clips.local(&object) {
            Some(clip) => to.clips.object(clip),
            None => from.items.local(&object).and_then(|item| to.items.object(item)),
        };
        if let Some(there) = there {
            *name = serde_json::Value::from(there.as_str());
        }
    };
    for (_, object) in comments.iter_mut() {
        let Some(anchor) = object.get_mut("anchor").and_then(serde_json::Value::as_object_mut) else { continue };
        anchor.get_mut("ids").and_then(serde_json::Value::as_array_mut).into_iter().flatten().for_each(place);
        if let Some(page) = anchor.get_mut("page") {
            place(page);
        }
    }
    comments
}

/// A document's comment threads and comments apart from its KDM state, and the object ids of the clips
/// and sequences they are on: what a copy of the project written without that state keeps of them
/// ([`crate::file::encode_as`]).
#[derive(Clone)]
pub struct Comments {
    objects: State,
    ids: Ids,
}

impl Comments {
    /// The ones that go with `part`, a copy of some of `whole`'s sequences: the threads on those
    /// sequences and on the clips in them, with their comments. A copy of every sequence has all of
    /// them, also what is on something `whole` no longer holds.
    pub fn of_part(mut self, whole: &Project, part: &Project) -> Self {
        if whole.sequences().all(|item| part.sequence(item.id).is_some()) {
            return self;
        }
        let is_in = |name: &serde_json::Value| {
            let Some(object) = name.as_str().map(ObjectId::from_string) else { return false };
            if let Some(item) = self.ids.items.local(&object) {
                return part.sequence(item).is_some();
            }
            let clip = self.ids.clips.local(&object);
            clip.is_some_and(|clip| part.sequences().filter_map(|item| item.as_sequence()).any(|sequence| sequence.find_item(clip).is_some()))
        };
        let threads = self.objects.iter().filter(|(_, object)| object.get("anchor").is_some() && anchored(object).any(is_in));
        let mut kept: BTreeSet<String> = BTreeSet::new();
        for (id, thread) in threads {
            kept.insert(id.clone());
            let comments = thread.get("comments").and_then(serde_json::Value::as_array);
            kept.extend(comments.into_iter().flatten().filter_map(serde_json::Value::as_str).map(str::to_owned));
        }
        self.objects.retain(|id, _| kept.contains(id));
        self
    }
}

impl FilmSession {
    /// A new KDM state holding `project`, written in its creating transaction (not an undo step).
    /// `project.next_id` is raised to this KDM state's own actor's id slot ([`slot_base`]) if it
    /// was not already past it, so every id minted on this KDM state from here on — including
    /// ones, like a marker, kept only as data — stays inside that actor's own range.
    pub fn create(project: &kition_film_project::Project) -> Result<Self> {
        Self::create_as(project, DocId::new(), ActorId::random())
    }

    /// [`FilmSession::create`] under the document id `doc` and the actor `actor`.
    pub fn create_as(project: &kition_film_project::Project, doc: DocId, actor: ActorId) -> Result<Self> {
        let mut ids = Ids::default();
        let mut nodes = Nodes::default();
        let (kdm_state, ()) = KdmState::create_with(FilmModel::schema(), doc, actor, &Origin::system("create"), |tx| {
            write_document(tx, project, &mut ids, &mut nodes).map(|_| ())
        })
        .map_err(KitError::from)?;
        let mut blobs = MemoryBlobs::default();
        put_luts(project, &mut blobs);
        let mut inner: KitSession<FilmModel> = KitSession::from_kdm_state(kdm_state, Box::new(blobs))?;
        // `from_kdm_state` just loaded the view back with `FilmModel::load` (a fresh read, no
        // continuity: it mints its own local ids from scratch). Put back the exact `project` and
        // the ids `write_document` already minted for it, so the caller's own engine-side ids
        // (`ItemId`, `BinId`…) survive a KDM state's creation unchanged.
        let mut project = project.clone();
        project.next_id = project.next_id.max(slot_base(inner.kdm_state().actor()));
        inner.model_mut().adopt(project, ids, nodes);
        Ok(Self { inner, group: None })
    }

    /// Opens a snapshot (or a full change export) of another KDM state as a new KDM state of a fresh
    /// actor. The view's `next_id` is raised to this fresh actor's own id slot ([`slot_base`]) if
    /// it was not already past it, same as [`FilmSession::create`] (`FilmModel::load`'s own
    /// `read_document_known` already does this for every ordinary reload; this covers the one
    /// moment a session's project does not yet come from that path — right after opening).
    /// `blobs` holds the text of the KDM state's LUTs ([`FilmSession::blobs`] of a peer).
    pub fn open_snapshot(bytes: &[u8], blobs: MemoryBlobs) -> Result<Self> {
        let mut inner: KitSession<FilmModel> = KitSession::open_snapshot(bytes, Box::new(blobs), ActorId::random())?;
        let floor = slot_base(inner.kdm_state().actor());
        if inner.model().project.next_id < floor {
            let mut project = inner.model().project.clone();
            project.next_id = floor;
            let ids = inner.model().ids().clone();
            let nodes = inner.model().nodes().clone();
            inner.model_mut().adopt(project, ids, nodes);
        }
        Ok(Self { inner, group: None })
    }

    /// The document this KDM state holds on a new line of changes, holding `project`: for a project
    /// that left this KDM state. It is the same document with the same comment threads, and an object
    /// both hold keeps its id (a thread stays on its clips); its undo history starts empty. When this
    /// KDM state no longer reads back, the project is written whole, its objects under new ids.
    pub fn continued(&self, project: &kition_film_project::Project) -> Result<Self> {
        let go_on = || -> Result<Self> {
            let mut session = Self::open_snapshot(&self.inner.kdm_state().content_snapshot()?, self.blobs())?;
            let (mut view, ids, nodes) =
                crate::read::read_document_known(session.inner.kdm_state(), self.inner.model().known(), session.inner.blobs())
                    .map_err(KitError::from)?;
            view.next_id = view.next_id.max(session.project().next_id);
            session.inner.model_mut().adopt(view, ids, nodes);
            session.record(&Origin::system("restart"), project)?;
            Ok(session)
        };
        go_on().or_else(|_| {
            let mut session = Self::create_as(project, self.inner.kdm_state().doc_id(), ActorId::random())?;
            session.take_comments(self)?;
            Ok(session)
        })
    }

    /// How many undo (`undo`) or redo steps of `scope` this KDM state holds. It keeps fewer than the
    /// engine's history does: the oldest go.
    pub fn steps_held(&self, scope: UndoScope, undo: bool) -> usize {
        if undo { self.inner.undo_depth(scope) } else { self.inner.redo_depth(scope) }
    }

    /// The view: the project as of the last record, undo, redo or import.
    pub fn project(&self) -> &kition_film_project::Project {
        &self.inner.model().project
    }

    pub fn model(&self) -> &FilmModel {
        self.inner.model()
    }

    /// Writes what differs between the view and `after` as one transaction of `origin`, then
    /// makes `after` the view. Answers how many undo steps that made (0 when nothing replicated
    /// changed, or when the transaction joined an undo group that is already a step). On failure
    /// nothing is written and the view is unchanged, so the next record writes the change again.
    pub fn record(&mut self, origin: &Origin, after: &kition_film_project::Project) -> Result<u32> {
        let mut ids = self.inner.model().ids().clone();
        let mut nodes = self.inner.model().nodes().clone();
        let before = self.inner.model().project.clone();
        let version_before = self.inner.version();
        put_luts(after, self.inner.blobs_mut());
        let result = self.inner.record(origin, |tx| write_changes(tx, &before, after, &mut ids, &mut nodes).map(|_| ()).map_err(KitError::from));
        result?;
        self.inner.model_mut().adopt(after.clone(), ids, nodes);
        let wrote = self.inner.version() != version_before;
        let steps = match &mut self.group {
            _ if !wrote => 0,
            None => 1,
            Some(counted) if !*counted => {
                *counted = true;
                1
            }
            Some(_) => 0,
        };
        Ok(steps)
    }

    /// Import only the difference to a file read again, retaining both undo histories and object
    /// identities: `after` is its project, `file` its KDM state, whose comment threads replace this
    /// one's in the same change ([`FilmSession::take_comments`]).
    pub fn reread(&mut self, after: &kition_film_project::Project, file: &FilmSession) -> Result<()> {
        let mut ids = self.inner.model().ids().clone();
        let mut nodes = self.inner.model().nodes().clone();
        let mine = comments_of(self)?;
        let theirs = comments_of(file)?;
        put_luts(after, self.inner.blobs_mut());
        self.inner.reread(|model, tx| {
            write_changes(tx, &model.project, after, &mut ids, &mut nodes).map_err(KitError::from)?;
            write_state(tx, &FilmModel::schema(), &mine, &placed(theirs, file.model().ids(), &ids))
        })?;
        self.inner.model_mut().adopt(after.clone(), ids, nodes);
        Ok(())
    }

    /// Whether the KDM state holds `project`'s content, compared as `read_document` reads both back
    /// (ids normalized, and in the reader's own canonical shape, so a difference only in what the
    /// KDM state does not keep — the interleaving of a bin's sub-bins and items — is no
    /// difference). Errs if `project` cannot be written to a KDM state at all.
    pub fn holds(&self, project: &kition_film_project::Project) -> Result<bool> {
        let mut ids = Ids::default();
        let mut nodes = Nodes::default();
        let (scratch, ()) = KdmState::create_with(FilmModel::schema(), DocId::new(), ActorId::random(), &Origin::system("create"), |tx| {
            write_document(tx, project, &mut ids, &mut nodes).map(|_| ())
        })
        .map_err(KitError::from)?;
        let mut blobs = MemoryBlobs::default();
        put_luts(project, &mut blobs);
        let (theirs, _, _) = read_document(&scratch, &blobs).map_err(KitError::from)?;
        let (mine, _, _) = read_document(self.inner.kdm_state(), self.inner.blobs()).map_err(KitError::from)?;
        let value = |p: &kition_film_project::Project| serde_json::to_value(normalize(p)).map_err(|error| KitError::new(error.to_string()));
        Ok(value(&theirs)? == value(&mine)?)
    }

    /// Records `project` over the whole KDM state as one transaction of `origin` (see
    /// [`crate::replace_document`]: the KDM state keeps its document identity), then makes it the
    /// view. For a file that must win over a stored KDM state that does not hold it. The objects are
    /// new ones; the comment threads stay on what they were on.
    pub fn replace(&mut self, origin: &Origin, project: &kition_film_project::Project) -> Result<()> {
        self.end_undo_group();
        let mut ids = Ids::default();
        let mut nodes = self.inner.model().nodes().clone();
        let was = self.inner.model().ids().clone();
        let comments = comments_of(self)?;
        put_luts(project, self.inner.blobs_mut());
        self.inner.record(origin, |tx| {
            replace_document(tx, project, &mut ids, &mut nodes).map_err(KitError::from)?;
            write_state(tx, &FilmModel::schema(), &comments, &placed(comments.clone(), &was, &ids))
        })?;
        self.inner.model_mut().adopt(project.clone(), ids, nodes);
        Ok(())
    }

    /// Makes this KDM state's comment threads and comments those of `file` (a `.kfilm` file's
    /// KDM state, of the same document): the threads `file` lacks are deleted, its own are written,
    /// as one `system` transaction labelled `import` that is no undo step. The project is
    /// untouched. What a host's reopen does when the file changed since the KDM state was stored: a
    /// `.kfilm` holds its comments, and the file wins (data model 7.3). A thread's clips and
    /// sequence are the ones this KDM state holds under the same tool ids: an object the two made
    /// apart from each other has another object id here than in the file. Answers whether anything
    /// changed.
    pub fn take_comments(&mut self, file: &FilmSession) -> Result<bool> {
        self.put_comments(comments_of(file)?, file.model().ids())
    }

    /// The comments this KDM state holds; `None` when it holds no thread.
    pub fn comments(&self) -> Result<Option<Comments>> {
        let objects = comments_of(self)?;
        if objects.is_empty() {
            return Ok(None);
        }
        let (all, mut ids) = (self.model().ids(), Ids::default());
        for name in objects.values().flat_map(anchored) {
            let Some(object) = name.as_str().map(ObjectId::from_string) else { continue };
            if let Some(clip) = all.clips.local(&object) {
                ids.clips.insert(object, clip);
            } else if let Some(item) = all.items.local(&object) {
                ids.items.insert(object, item);
            }
        }
        Ok(Some(Comments { objects, ids }))
    }

    /// [`FilmSession::take_comments`] of comments kept apart ([`FilmSession::comments`]).
    pub fn take_kept_comments(&mut self, comments: &Comments) -> Result<bool> {
        self.put_comments(comments.objects.clone(), &comments.ids)
    }

    /// Makes this KDM state's comments `comments`, on what `ids` names there.
    fn put_comments(&mut self, comments: State, ids: &Ids) -> Result<bool> {
        let before = comments_of(self)?;
        let after = placed(comments, ids, self.model().ids());
        if before == after {
            return Ok(false);
        }
        self.write(&Origin::system("import"), |tx| write_state(tx, &FilmModel::schema(), &before, &after))?;
        Ok(true)
    }

    /// Writes `f` as one transaction of `origin` that leaves the project as it is (a comment
    /// thread, beside the content), ending any open undo group first. Answers `f`'s value and the
    /// undo steps it made (1 when it wrote and `origin` is a person or an agent, else 0).
    pub fn write<R>(&mut self, origin: &Origin, f: impl FnOnce(&mut kition_kit::kdm::Tx<'_>) -> Result<R>) -> Result<(R, u32)> {
        self.end_undo_group();
        let before = self.inner.version();
        let value = self.inner.record(origin, f)?;
        let wrote = self.inner.version() != before;
        Ok((value, u32::from(wrote && UndoScope::of(origin.kind).is_some())))
    }

    /// Starts an undo group (ending any open one first): the transactions until
    /// [`FilmSession::end_undo_group`] undo as one step.
    pub fn begin_undo_group(&mut self) -> Result<()> {
        self.end_undo_group();
        self.inner.begin_undo_group()?;
        self.group = Some(false);
        Ok(())
    }

    pub fn end_undo_group(&mut self) {
        self.inner.end_undo_group();
        self.group = None;
    }

    /// Whether an undo group is currently open ([`FilmSession::begin_undo_group`] ran more
    /// recently than [`FilmSession::end_undo_group`]): a `record` now joins it rather than
    /// starting a transaction of its own.
    pub fn group_open(&self) -> bool {
        self.group.is_some()
    }

    /// Undoes this KDM state's last undo step in `scope` (never imports or repairs, and never the
    /// other scope's steps, Kition platform KitModel 1.1 M12a), repairs the result and patches the
    /// view. Answers which steps the undo took off the stack ([`UndoOutcome`]: a step with nothing
    /// left to change, its objects gone since, is passed over and the one below it taken back),
    /// and the damage. An empty stack answers an empty outcome.
    pub fn undo_in(&mut self, scope: UndoScope) -> Result<(UndoOutcome, Damage)> {
        self.group = None;
        if !self.inner.can_undo_in(scope) {
            return Ok((UndoOutcome::default(), Damage::None));
        }
        self.inner.undo_in_outcome(scope)
    }

    /// Redoes this KDM state's last undone step in `scope`, answering as [`FilmSession::undo_in`].
    pub fn redo_in(&mut self, scope: UndoScope) -> Result<(UndoOutcome, Damage)> {
        self.group = None;
        if !self.inner.can_redo_in(scope) {
            return Ok((UndoOutcome::default(), Damage::None));
        }
        self.inner.redo_in_outcome(scope)
    }

    /// Takes a draft's changes (made on a KDM state forked from this one) in as one transaction of
    /// `origin` (`KitSession::merge_changes`): one undo step of the person unless `origin` is a
    /// `system` or `import` one, even when an agent made the draft, the model's repair inside the
    /// same step. Answers the scope the step went to and the damage. The draft's writes of a
    /// sequence's length are left out ([`crate::draft_changes`]): the length follows from the
    /// clips, and the repair sets it from the merged ones. Add the draft's blobs first
    /// ([`FilmSession::add_blobs`]). A refused merge changes nothing.
    pub fn merge_changes(&mut self, bytes: &[u8], origin: &Origin) -> Result<(Option<UndoScope>, Damage)> {
        self.end_undo_group();
        let bytes = crate::draft_changes(self.inner.kdm_state(), bytes)?;
        self.inner.merge_changes(&bytes, origin)
    }

    /// The state merging a draft's changes would give, nothing changed (`compareChanges`): as
    /// [`FilmSession::merge_changes`] takes them in, the model's repair included
    /// (`KitSession::merged_state`, the merge and the repair on a copy), so a draft's preview is
    /// what accepting it gives (a sequence's length set from the merged clips).
    pub fn merged_state(&self, bytes: &[u8]) -> Result<serde_json::Value> {
        let bytes = crate::draft_changes(self.inner.kdm_state(), bytes)?;
        self.inner.merged_state(&bytes)
    }

    /// Writes the state `snapshot` holds (a snapshot or content of this document, as a host's
    /// checkpoint keeps it) over the KDM state as one transaction of `origin`, keyed by object id,
    /// so every object the two share keeps its id: one undo step of `origin`'s scope unless it is a
    /// `system` or `import` one. Nothing changes when the states are equal; another document's
    /// snapshot is refused. Add the blobs it references first.
    pub fn restore_state(&mut self, snapshot: &[u8], origin: &Origin) -> Result<Damage> {
        self.end_undo_group();
        self.inner.restore_state(snapshot, origin)
    }

    pub fn can_undo_in(&self, scope: UndoScope) -> bool {
        self.inner.can_undo_in(scope)
    }

    pub fn can_redo_in(&self, scope: UndoScope) -> bool {
        self.inner.can_redo_in(scope)
    }

    /// Imports remote or stored changes (ending any open undo group first, so it stays one
    /// step), repairs the merged state and patches the view.
    pub fn import_changes(&mut self, bytes: &[u8]) -> Result<Damage> {
        self.end_undo_group();
        self.inner.import_changes(bytes)
    }

    /// Whether the view can be (and so, after any import, undo or redo, was) loaded from the
    /// KDM state as it is now. An import whose repair step fails has still imported its changes
    /// and loaded the view from them; one whose view could not be loaded leaves the view behind
    /// the KDM state (`KitSession` keeps the old one): a caller that keeps its own copy of the
    /// project tells the two apart with this.
    pub fn view_loaded(&self) -> bool {
        read_document(self.inner.kdm_state(), self.inner.blobs()).is_ok()
    }

    /// The text of every LUT the KDM state references, for a peer ([`FilmSession::add_blobs`]); a
    /// LUT whose text this session does not hold is left out.
    pub fn blobs(&self) -> MemoryBlobs {
        let mut out = MemoryBlobs::default();
        for hash in objects::lut_hashes(self.inner.kdm_state()) {
            if let Some(bytes) = self.inner.blobs().get(&hash) {
                out.0.insert(hash, bytes);
            }
        }
        out
    }

    /// The hashes of the assets the KDM state names (the text of its LUTs), sorted.
    pub fn assets(&self) -> Vec<String> {
        objects::lut_hashes(self.inner.kdm_state())
    }

    /// The hashes of the assets the KDM state names whose bytes this session was not given (a LUT a
    /// collaborator imported, a project opened from its KDM state): its view reads them as empty
    /// text until [`FilmSession::add_asset`].
    pub fn wanted_assets(&self) -> Vec<String> {
        self.assets().into_iter().filter(|hash| self.inner.blobs().get(hash).is_none()).collect()
    }

    /// Gives the session an asset's bytes (read from the host's store); not an edit. Bytes that do
    /// not hash to `hash` are refused. Answers whether the view changed (it was waiting for them):
    /// then the view is read again from the KDM state, each object keeping its local id.
    pub fn add_asset(&mut self, hash: &str, bytes: &[u8]) -> Result<bool> {
        if kition_kit::session::sha256_hex(bytes) != hash {
            return Err(KitError::new(format!("invalid-params: the bytes do not hash to {hash}")));
        }
        let wanted = self.wanted_assets().iter().any(|wanted| wanted == hash);
        self.inner.blobs_mut().put(bytes, objects::LUT_MIME);
        if !wanted {
            return Ok(false);
        }
        let (mut project, ids, nodes) =
            crate::read::read_document_known(self.inner.kdm_state(), self.inner.model().known(), self.inner.blobs()).map_err(KitError::from)?;
        project.next_id = project.next_id.max(self.inner.model().project.next_id);
        self.inner.model_mut().adopt(project, ids, nodes);
        Ok(true)
    }

    /// Keeps a peer's blobs ([`FilmSession::blobs`]), for the changes that reference them.
    pub fn add_blobs(&mut self, blobs: &MemoryBlobs) {
        for bytes in blobs.0.values() {
            self.inner.blobs_mut().put(bytes, "application/octet-stream");
        }
    }

    pub fn export_changes(&self, since: &Version) -> Result<Vec<u8>> {
        self.inner.export_changes(since)
    }

    pub fn version(&self) -> Version {
        self.inner.version()
    }

    pub fn snapshot(&self) -> Result<Vec<u8>> {
        self.inner.snapshot()
    }

    pub fn state_hash(&self) -> Result<String> {
        self.inner.state_hash()
    }

    pub fn kdm_state(&self) -> &KdmState {
        self.inner.kdm_state()
    }

    /// The bytes the session keeps (the text of the project's LUTs), by hash.
    pub fn blob_source(&self) -> &dyn kition_kit::session::BlobSource {
        self.inner.blobs()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use kition_kit::kdm::comment::{self, CommentAnchor, NewComment};

    use super::*;

    /// The comments are read without the rest of the document, as the state of the whole of it has them:
    /// every field of a thread and of a comment, the ones left out too.
    // regressions/issue-backup-keeps-comments
    #[test]
    fn comments_are_read_as_the_whole_state_has_them() {
        let mut session = FilmSession::create(&Project::new("Notes")).unwrap();
        let person = Origin::person("person:local");
        let said = |body: &str, name: Option<&str>| NewComment {
            author: "person:local".into(),
            name: name.map(str::to_owned),
            body: body.into(),
            created: Some("2026-12-26T10:00:00Z".into()),
        };
        let place = CommentAnchor { page: Some("project".into()), ..CommentAnchor::default() };
        session
            .write(&person, |tx| {
                let (thread, _) = comment::add_thread(tx, &place, &said("Trim this", Some("Ann")))?;
                comment::reply(tx, &thread, &said("Done", None))?;
                comment::set_resolved(tx, &thread, true)?;
                comment::add_thread(tx, &place, &said("", None))?;
                Ok(())
            })
            .unwrap();
        let mut whole = kition_kit::session::state(session.kdm_state()).unwrap();
        assert!(whole.len() > 5);
        whole.retain(|_, object| object.get("$type").and_then(serde_json::Value::as_str).is_some_and(comment::is_comment_type));
        assert_eq!(whole.len(), 5);
        assert_eq!(comments_of(&session).unwrap(), whole);
    }
}
