//! Explicit call context: the editor state a call reads besides its
//! parameters, set for one call and put back after it, so nothing an agent does depends on or
//! leaves behind the editor's open sequence, playheads, Source monitor, track targets or
//! selections (kition-sdk's `KitDocument::editor_state`, `set_context`, `restore_editor_state`;
//! Kit Process Protocol section 7a).
//!
//! None of this is an edit: the project, its revision, its dirty state and the undo history stay
//! as they are. In and Out points are not editor state here: they are the sequence's, saved with
//! it and undone like any edit.

use std::collections::{BTreeMap, BTreeSet};

use kition_film_project::{ClipId, EffectInstance, ItemId, Project, graphic_preset::layer_uid};
use kition_media_time::{FrameRate, Tick};
use serde::{Deserialize, Serialize};

use crate::masks::MaskSel;
use crate::{EngineError, Result, Session, Targeting};

/// The editor state a call may read and must not leave behind: which sequence is open (and the
/// open timeline tabs), each sequence's playhead, the Source monitor's item and playhead, the
/// timeline, caption and Project panel selections, the selected edit points and their trim
/// counters, graphic layers and mask, track targets, timeline/marker switches and multicamera
/// view modes.
/// Opaque to hosts.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CallState {
    active_sequence: Option<ItemId>,
    open_sequences: Vec<ItemId>,
    playheads: BTreeMap<ItemId, Tick>,
    source_item: Option<ItemId>,
    source_playhead: Tick,
    selection: Vec<ClipId>,
    caption_selection: Vec<ClipId>,
    project_selection: Vec<ItemId>,
    edit_points: Vec<crate::trim::EditPoint>,
    trim_shift: Option<crate::trim::TrimShift>,
    graphic_layers: Vec<usize>,
    graphic_clip: Option<ClipId>,
    graphic_layer_uids: Option<Vec<u64>>,
    graphic_layer_fingerprints: Option<Vec<String>>,
    selected_mask: Option<MaskSel>,
    mask_owner: Option<MaskOwner>,
    targeting: BTreeMap<ItemId, Targeting>,
    snapping: bool,
    linked_selection: bool,
    sequences_as_clips: bool,
    selection_follows_playhead: bool,
    show_through_edits: bool,
    ripple_sequence_markers: bool,
    copy_paste_sequence_markers: bool,
    hidden_marker_colors: Vec<kition_film_project::Label>,
    multicam_audio_follows_video: bool,
    multicam_view: crate::multicam::MulticamView,
    default_video_transition: String,
    default_audio_transition: String,
    clip_mixer_modes: BTreeMap<u64, kition_film_project::AutomationMode>,
}

/// The playhead for `seconds` from a sequence's start at `rate`: the nearest tick, then the start
/// of the frame showing it (the frame that time falls in, as the playhead always is), so
/// 3.5 s at 23.976 fps is frame 83, which starts at 3.4618 s. The one conversion of a call's
/// `at.time`.
pub fn playhead_at(seconds: f64, rate: FrameRate) -> Tick {
    rate.snap(Tick::from_seconds_f64(seconds))
}

/// A sequence as an error names it: `7 ("Sequence 01")`.
fn named(s: &Session, id: ItemId) -> String {
    format!("{} ({:?})", id.0, s.project.item(id).map(|item| item.name.as_str()).unwrap_or(""))
}

/// The project's sequences, as an error lists them.
fn sequences(s: &Session) -> String {
    let all: Vec<String> = s.project.sequences().map(|item| named(s, item.id)).collect();
    if all.is_empty() { "it has none".into() } else { format!("its sequences are {}", all.join(", ")) }
}

/// Where one id of a call's `on` is: what it selects.
enum Selected {
    Clip(ClipId),
    Caption(ClipId),
    Item(ItemId),
}

/// A selected slot may still exist after its owner was removed or reordered.
/// Without a stable ID, require evidence of a sibling taking its place. A
/// parameter change or a renamed mask alone does not change the selection.
fn replaced<T: PartialEq>(before: &[T], after: &[T], index: usize) -> bool {
    let (Some(old), Some(new)) = (before.get(index), after.get(index)) else { return true };
    if old == new {
        return false;
    }
    if before.len() != after.len() {
        return before.contains(new);
    }
    // Unchanged duplicates are not evidence of a reorder. The incoming value
    // must have left another slot and the outgoing value appeared elsewhere.
    let mut changed = before.iter().zip(after).filter(|(a, b)| a != b);
    changed.clone().any(|(a, _)| a == new) && changed.any(|(_, b)| b == old)
}

fn clip_effects(project: &Project, clip: ClipId) -> &[EffectInstance] {
    project.sequences().find_map(|item| Some(item.as_sequence()?.find_item(clip)?.1.effects.as_slice())).unwrap_or_default()
}

fn graphic_layers(project: &Project, clip: ClipId) -> Vec<&EffectInstance> {
    clip_effects(project, clip).iter().filter(|effect| kition_film_project::graphic::is_layer(effect)).collect()
}

fn fingerprint(value: &impl Serialize) -> String {
    use std::hash::{DefaultHasher, Hash, Hasher};

    let mut hash = DefaultHasher::new();
    serde_json::to_vec(value).unwrap_or_default().hash(&mut hash);
    format!("{:016x}", hash.finish())
}

// Compare the ordered stack only when a selected layer lacks an ID. Borrow the
// fields directly: serializing EffectInstance clones it into its file representation.
fn layer_fingerprints(layers: &[&EffectInstance]) -> Vec<String> {
    layers
        .iter()
        .map(|e| {
            // Pinning a sibling assigns IDs to the entire stack. An ID alone adds
            // no style or pin, so it cannot change the identity of an unpinned layer.
            let extra = e.layer.as_deref().filter(|l| !l.runs.is_empty() || l.pin.is_some()).map(|l| (&l.runs, &l.pin));
            fingerprint(&(&e.effect, e.enabled, &e.params, extra, &e.masks))
        })
        .collect()
}

/// Neither an effect instance nor its masks have stable IDs. Keep the mask
/// fingerprints of effects of the selected kind, in stack order. Two blurs
/// can both have a mask zero, and another effect can move either blur.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct MaskOwner {
    effect: String,
    instance: usize,
    masks: Vec<Vec<String>>,
    // Optional in snapshots saved before effects with matching masks were distinguished.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    variants: Vec<String>,
}

impl MaskOwner {
    fn fingerprints(effects: &[EffectInstance], kind: &str) -> (Vec<Vec<String>>, Vec<String>) {
        effects
            .iter()
            .filter(|effect| effect.effect == kind)
            .map(|effect| {
                let masks: Vec<_> = effect.masks.iter().map(fingerprint).collect();
                let variant = fingerprint(&(&masks, effect.enabled, &effect.params));
                (masks, variant)
            })
            .unzip()
    }

    fn of(effects: &[EffectInstance], selection: MaskSel) -> Option<Self> {
        let effect = effects.get(selection.effect)?.effect.clone();
        let instance = effects.iter().take(selection.effect).filter(|e| e.effect == effect).count();
        let (masks, variants) = Self::fingerprints(effects, &effect);
        Some(Self { effect, instance, masks, variants })
    }

    fn resolve(&self, effects: &[EffectInstance], selection: MaskSel) -> Option<MaskSel> {
        let (current, variants) = Self::fingerprints(effects, &self.effect);
        let masks = self.masks.get(self.instance)?;
        // Identical masks may sit on two different blurs. Use the settings only to
        // break a tie after a stack change. Editing a blur to match its neighbour
        // is not a swap: the neighbour did not give up its place.
        let tied = |lists: &[Vec<String>]| lists.iter().filter(|list| *list == masks).nth(1).is_some();
        let instance = if (tied(&self.masks) || tied(&current))
            && self.variants.len() == self.masks.len()
            && slot_displaced(&self.variants, &variants, self.instance)
        {
            // A sibling that took this slot can have an identical mask. If
            // the old settings disappeared, do not fall back to that mask.
            unique_position(&self.variants, &variants, self.instance)?
        } else {
            surviving_position(&self.masks, &current, self.instance)?
        };
        let mask = surviving_position(masks, current.get(instance)?, selection.mask)?;
        let (effect, _) = effects.iter().enumerate().filter(|(_, e)| e.effect == self.effect).nth(instance)?;
        Some(MaskSel { effect, mask, ..selection })
    }
}

// At the same count a move plus an edit may leave only one side of a swap
// identifiable. A sibling either took the slot or received its old contents.
// An unchanged neighbour matching an ordinary edit is neither.
fn slot_displaced<T: PartialEq>(before: &[T], after: &[T], index: usize) -> bool {
    let (Some(selected), Some(current)) = (before.get(index), after.get(index)) else { return true };
    before.len() != after.len()
        || (selected != current && before.iter().zip(after).any(|(old, new)| old != new && (old == current || new == selected)))
}

fn surviving_position<T: PartialEq>(before: &[T], after: &[T], index: usize) -> Option<usize> {
    if slot_displaced(before, after, index) { unique_position(before, after, index) } else { Some(index) }
}

// Follow a survivor only when the old and new positions are both unique.
fn unique_position<T: PartialEq>(before: &[T], after: &[T], index: usize) -> Option<usize> {
    let selected = before.get(index)?;
    if before.iter().filter(|item| *item == selected).count() != 1 {
        return None;
    }
    let mut matches = after.iter().enumerate().filter(|(_, item)| *item == selected);
    let (position, _) = matches.next()?;
    matches.next().is_none().then_some(position)
}

impl Session {
    /// Rereads must preserve the owner of a selected index as well as its range.
    pub fn validate_reread(&self, saved: &CallState, previous: &Project) -> Result<()> {
        self.validate_call_state(saved)?;
        if let Some(mask) = saved.selected_mask {
            let target =
                MaskOwner::of(clip_effects(previous, mask.clip), mask).and_then(|owner| owner.resolve(clip_effects(&self.project, mask.clip), mask));
            if target != Some(mask) {
                return Err(EngineError::Other(format!("selected mask changed position on clip {}", mask.clip.0)));
            }
        }
        if let Some(clip) = saved.graphic_clip {
            let old = graphic_layers(previous, clip);
            let new = graphic_layers(&self.project, clip);
            let uid = |layer: &&EffectInstance| layer_uid(layer);
            for &index in &saved.graphic_layers {
                let owner = old.get(index).map_or(0, uid);
                let changed = if owner == 0 { replaced(&old, &new, index) } else { new.get(index).map(uid) != Some(owner) };
                if changed {
                    return Err(EngineError::Other(format!("selected layer changed position on clip {}", clip.0)));
                }
            }
        }
        Ok(())
    }

    /// Outside rereads must not silently redirect an unresolved active or selected identity.
    pub fn validate_call_state(&self, saved: &CallState) -> Result<()> {
        let missing = |kind: &str, id: u64| EngineError::Other(format!("deleted {kind} {id}"));
        for id in saved.active_sequence.iter().chain(&saved.open_sequences) {
            if self.project.sequence(*id).is_none() {
                return Err(missing("active sequence", id.0));
            }
        }
        for id in saved.source_item.iter().chain(&saved.project_selection) {
            if self.project.item(*id).is_none() && self.project.root.find_bin(kition_film_project::BinId(id.0)).is_none() {
                return Err(missing("active target", id.0));
            }
        }
        // An explicit clip.set can still address a clip moved into a different
        // sequence. Validate IDs across the file first. restore_call_state then
        // keeps only the selections that belong to the restored Timeline.
        let sequences = || self.project.sequences().filter_map(|item| item.as_sequence());
        for id in saved.selection.iter().chain(saved.edit_points.iter().map(|point| &point.clip)) {
            if !sequences().any(|q| q.find_item(*id).is_some()) {
                return Err(missing("selected target", id.0));
            }
        }
        for id in &saved.caption_selection {
            if !sequences().any(|q| q.find_caption(*id).is_some()) {
                return Err(missing("selected target", id.0));
            }
        }
        if let Some(mask) = saved.selected_mask
            && !sequences().any(|q| Self::has_mask(Some(q), mask))
        {
            return Err(missing("selected mask on clip", mask.clip.0));
        }
        Ok(())
    }

    // Layer indices are local to one graphic. Losing a different selected clip
    // must not reset the layers, and a new graphic under the playhead must not inherit them.
    pub(crate) fn graphic_layer_owner(&self) -> Option<ClipId> {
        if self.state.graphic_layers.is_empty() {
            return None;
        }
        crate::graphics::target_clip(self, &serde_json::Value::Null)
    }

    pub(crate) fn retain_graphic_layers(&mut self, previous: Option<ClipId>) {
        if previous != self.graphic_layer_owner() {
            self.state.graphic_layers.clear();
        }
    }

    fn mask_effects(&self, selection: MaskSel) -> Option<&[EffectInstance]> {
        Some(&self.active_sequence()?.find_item(selection.clip)?.1.effects)
    }

    /// Follow the selected mask after an effect edit without changing other selections.
    pub fn restore_mask_selection(&mut self, saved: &CallState) {
        self.state.selected_mask = saved.selected_mask.filter(|_| self.state.active_sequence == saved.active_sequence).and_then(|selection| {
            let effects = self.mask_effects(selection)?;
            if let Some(owner) = &saved.mask_owner {
                return owner.resolve(effects, selection);
            }
            // Older snapshots only name an index.
            effects.get(selection.effect)?.masks.get(selection.mask).map(|_| selection)
        });
    }

    /// The editor state ([`CallState`]) as it is now.
    pub fn call_state(&self) -> CallState {
        let st = &self.state;
        let graphic_clip = self.graphic_layer_owner();
        let mut graphic_layer_fingerprints = None;
        let graphic_layer_uids = graphic_clip.map(|clip| {
            let layers = graphic_layers(&self.project, clip);
            let uids: Vec<_> = st.graphic_layers.iter().map(|&index| layers.get(index).map_or(0, |layer| layer_uid(layer))).collect();
            if uids.contains(&0) {
                graphic_layer_fingerprints = Some(layer_fingerprints(&layers));
            }
            uids
        });
        CallState {
            active_sequence: st.active_sequence,
            open_sequences: st.open_sequences.clone(),
            playheads: st.playheads.clone(),
            source_item: st.source_item,
            source_playhead: st.source_playhead,
            selection: st.selection.clone(),
            caption_selection: st.caption_selection.clone(),
            project_selection: st.project_selection.clone(),
            edit_points: st.edit_points.clone(),
            trim_shift: st.edit_points.first().map(|_| st.trim_shift),
            graphic_layers: st.graphic_layers.clone(),
            graphic_clip,
            graphic_layer_uids,
            graphic_layer_fingerprints,
            selected_mask: st.selected_mask,
            mask_owner: st.selected_mask.and_then(|m| MaskOwner::of(self.mask_effects(m)?, m)),
            targeting: st.targeting.clone(),
            snapping: st.snapping,
            linked_selection: st.linked_selection,
            sequences_as_clips: st.sequences_as_clips,
            selection_follows_playhead: st.selection_follows_playhead,
            show_through_edits: st.show_through_edits,
            ripple_sequence_markers: st.ripple_sequence_markers,
            copy_paste_sequence_markers: st.copy_paste_sequence_markers,
            hidden_marker_colors: st.hidden_marker_colors.clone(),
            multicam_audio_follows_video: st.multicam_audio_follows_video,
            multicam_view: st.multicam_view.clone(),
            default_video_transition: st.default_video_transition.clone(),
            default_audio_transition: st.default_audio_transition.clone(),
            clip_mixer_modes: st.clip_mixer_modes.clone(),
        }
    }

    /// Puts back what [`Session::call_state`] answered, as far as the project still has it: a
    /// sequence, item or clip the call deleted is left out (an open sequence that is gone leaves
    /// the one open now; with none saved, the one open now stays, so a sequence the call made is
    /// not closed into a project with no open sequence). No edit.
    pub fn restore_call_state(&mut self, saved: &CallState) {
        let before = (self.epoch, self.state.active_sequence);
        let project = self.project.clone();
        let is_sequence = |id: &ItemId| project.sequence(*id).is_some();
        let item_exists = |id: &ItemId| {
            project.item(*id).is_some()
                || (kition_film_project::BinId(id.0) != project.root.id && project.root.find_bin(kition_film_project::BinId(id.0)).is_some())
        };
        let st = &mut self.state;
        if let Some(active) = saved.active_sequence.filter(is_sequence) {
            st.active_sequence = Some(active);
        }
        st.open_sequences = saved.open_sequences.iter().copied().filter(is_sequence).collect();
        if let Some(active) = st.active_sequence
            && !st.open_sequences.contains(&active)
        {
            st.open_sequences.push(active);
        }
        st.playheads = saved.playheads.iter().filter(|(id, _)| is_sequence(id)).map(|(id, t)| (*id, *t)).collect();
        st.source_item = saved.source_item.filter(item_exists);
        st.source_playhead = saved.source_playhead;
        st.selection.clone_from(&saved.selection);
        st.caption_selection.clone_from(&saved.caption_selection);
        st.project_selection = saved.project_selection.iter().copied().filter(item_exists).collect();
        st.edit_points.clone_from(&saved.edit_points);
        st.trim_shift = saved.trim_shift.unwrap_or_default();
        st.targeting = saved.targeting.iter().filter(|(id, _)| is_sequence(id)).map(|(id, t)| (*id, t.clone())).collect();
        st.snapping = saved.snapping;
        st.linked_selection = saved.linked_selection;
        st.sequences_as_clips = saved.sequences_as_clips;
        st.selection_follows_playhead = saved.selection_follows_playhead;
        st.show_through_edits = saved.show_through_edits;
        st.ripple_sequence_markers = saved.ripple_sequence_markers;
        st.copy_paste_sequence_markers = saved.copy_paste_sequence_markers;
        st.hidden_marker_colors.clone_from(&saved.hidden_marker_colors);
        st.multicam_audio_follows_video = saved.multicam_audio_follows_video;
        st.multicam_view.clone_from(&saved.multicam_view);
        st.default_video_transition.clone_from(&saved.default_video_transition);
        st.default_audio_transition.clone_from(&saved.default_audio_transition);
        st.clip_mixer_modes = saved
            .clip_mixer_modes
            .iter()
            .filter(|(track, _)| {
                project
                    .sequences()
                    .filter_map(|item| project.sequence(item.id))
                    .any(|sequence| sequence.audio_tracks.iter().any(|audio| audio.id.0 == **track))
            })
            .map(|(track, mode)| (*track, *mode))
            .collect();
        // Keep only targets still in the restored tab. If the primary cut disappeared,
        // its counters must not follow a different cut.
        self.retain_timeline_selection(saved.active_sequence);
        self.restore_layer_and_mask_selection(saved);
        if before != (self.epoch, self.state.active_sequence) {
            self.left_editing_context();
        }
    }

    /// After a history step only the current layer and mask selections follow their targets.
    /// Leave the Timeline, playheads and other selections as the step settled them.
    pub fn restore_layer_and_mask_selection(&mut self, saved: &CallState) {
        self.restore_mask_selection(saved);
        let Some(clip) = saved.graphic_clip.filter(|&clip| {
            saved.active_sequence == self.state.active_sequence && crate::graphics::target_clip(self, &serde_json::Value::Null) == Some(clip)
        }) else {
            self.state.graphic_layers.clear();
            return;
        };
        // A temporary command or history step can reorder or delete layers on the same clip.
        // Without an ID, follow a unique survivor after a move. Older snapshots
        // without stack information can name only a position that still exists.
        let layers = graphic_layers(&self.project, clip);
        let uids = saved.graphic_layer_uids.as_deref().unwrap_or_default();
        let before = saved.graphic_layer_fingerprints.as_deref().unwrap_or_default();
        let after = (!before.is_empty()).then(|| layer_fingerprints(&layers));
        let mut seen = BTreeSet::new();
        self.state.graphic_layers = saved
            .graphic_layers
            .iter()
            .enumerate()
            .filter_map(|(n, &index)| match uids.get(n).copied().unwrap_or(0) {
                0 => {
                    let at = match &after {
                        Some(current) => surviving_position(before, current, index)?,
                        None => index,
                    };
                    // A positional fallback must not take a known layer's place
                    // in the selection, even if that layer was selected later.
                    let uid = layer_uid(layers.get(at)?);
                    (uid == 0 || !uids.contains(&uid)).then_some(at)
                }
                uid => layers.iter().position(|layer| layer_uid(layer) == uid),
            })
            .filter(|&index| seen.insert(index))
            .collect();
    }

    /// Sets the editor state one call reads: `sequence` (an item id) becomes the open sequence,
    /// `seconds` from its start its playhead ([`playhead_at`]), and `on` (ids as `inspect` lists
    /// them) the selection: clips and captions of that sequence select on the timeline, project
    /// items and bins in the Project panel, and every selection is exactly what `on` names. With
    /// no `sequence`, the open one is meant. Everything is checked before anything changes: a
    /// sequence, clip or item the project lacks, a time outside the sequence, or a time or clips
    /// with no sequence open is an error that says what is valid, and nothing changes. No edit.
    pub fn set_call_context(&mut self, sequence: Option<u64>, seconds: Option<f64>, on: &[u64]) -> Result<()> {
        let error = |message: String| Err(EngineError::Other(message));
        if let Some(id) = sequence
            && self.project.sequence(ItemId(id)).is_none()
        {
            return error(format!("`at.part.sequence` is {id}, which is no sequence of this project: {}", sequences(self)));
        }
        let target = sequence.map(ItemId).or(self.state.active_sequence);
        let needs_sequence = seconds.is_some() || on.iter().any(|id| self.project.item(ItemId(*id)).is_none());
        let q = match target.and_then(|id| self.project.sequence(id)) {
            Some(q) => Some(q),
            None if needs_sequence => {
                return error(format!(
                    "no sequence is open to set a time or clips in: name one in `at.part` ({{\"sequence\": id}}); {}",
                    sequences(self)
                ));
            }
            None => None,
        };
        let playhead = match (seconds, q, target) {
            (Some(seconds), Some(q), Some(id)) => {
                let end = q.duration().seconds();
                if !(seconds.is_finite() && (0.0..=end).contains(&seconds)) {
                    return error(format!(
                        "`at.time` is {seconds} s, outside sequence {}: it runs from 0 to {} s (its end); give a time in seconds in that range",
                        named(self, id),
                        (end * 1000.0).round() / 1000.0
                    ));
                }
                Some(playhead_at(seconds, q.settings.frame_rate))
            }
            _ => None,
        };
        let mut selected = Vec::with_capacity(on.len());
        for &id in on {
            let in_sequence = q.and_then(|q| {
                if q.find_item(ClipId(id)).is_some() {
                    Some(Selected::Clip(ClipId(id)))
                } else if q.caption_tracks.iter().any(|track| track.captions.iter().any(|caption| caption.id == ClipId(id))) {
                    Some(Selected::Caption(ClipId(id)))
                } else {
                    None
                }
            });
            let item = ItemId(id);
            let bin = kition_film_project::BinId(id);
            let found = in_sequence.or_else(|| {
                (self.project.item(item).is_some() || (bin != self.project.root.id && self.project.root.find_bin(bin).is_some()))
                    .then_some(Selected::Item(item))
            });
            match found {
                Some(found) => selected.push(found),
                None => {
                    let elsewhere =
                        self.project.sequences().find(|other| self.project.sequence(other.id).is_some_and(|q| q.find_item(ClipId(id)).is_some()));
                    let message = match (elsewhere, target) {
                        (Some(other), Some(target)) => format!(
                            "`on` names clip {id}, which is in sequence {}, not in sequence {} the call acts in: name its sequence in `at.part` ({{\"sequence\": {}}})",
                            named(self, other.id),
                            named(self, target),
                            other.id.0
                        ),
                        _ => format!(
                            "`on` names {id}, which is no clip of {} and no project item: give clip ids as film_inspect lists them (`clip` in details.sequence) or item ids (`item` in details.project)",
                            target.map_or_else(|| "the open sequence".to_owned(), |target| format!("sequence {}", named(self, target)))
                        ),
                    };
                    return error(message);
                }
            }
        }
        // Both the playhead and the first selected graphic can change within a tab.
        // Compare the target only after applying the entire temporary context.
        let graphic = self.graphic_layer_owner();
        if let Some(id) = sequence.map(ItemId)
            && self.state.active_sequence != Some(id)
        {
            let previous = self.state.active_sequence.replace(id);
            if !self.state.open_sequences.contains(&id) {
                self.state.open_sequences.push(id);
            }
            self.retain_timeline_selection(previous);
            self.left_editing_context();
        }
        if let Some(playhead) = playhead {
            self.set_playhead(playhead);
        }
        if !selected.is_empty() {
            let st = &mut self.state;
            st.selection = selected.iter().filter_map(|found| if let Selected::Clip(id) = found { Some(*id) } else { None }).collect();
            st.caption_selection = selected.iter().filter_map(|found| if let Selected::Caption(id) = found { Some(*id) } else { None }).collect();
            st.project_selection = selected.iter().filter_map(|found| if let Selected::Item(id) = found { Some(*id) } else { None }).collect();
        }
        self.retain_graphic_layers(graphic);
        Ok(())
    }
}
