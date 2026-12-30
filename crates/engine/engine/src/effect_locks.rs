//! [`Session::execute`] refuses to delete a locked track with clips on it or to change its clips: their
//! effects, a title's layers, gain, speed, length, frame hold, name, label and the rest. Each command's
//! clips are found here by the function that finds them for its edit.
//! Only the locks that stop the command are premises. An effect follows its clip if it moves.
//!
//! The edits that place, move, cut and delete clips ask the tracks they write themselves
//! (`kition_film_edit`), and a pass of the Clip Mixer leaves out the tracks that are locked.

use kition_film_project::audio_mixing::Section;
use kition_film_project::{ClipId, EffectKind, Track, TrackId, TrackItem, TrackKind};
use serde_json::Value;

use crate::commands::{bad, bool_p, clip_p, clips_p, resolve_effect_name, str_p, time_p, track_p, with_links};
use crate::{EngineError, Session};

/// Families of `graphics.*` commands that write the layers of a title: alignments of layers and of text,
/// sizes, order.
const LAYER_COMMANDS: [&str; 7] =
    ["graphics.align", "graphics.bring", "graphics.distribute", "graphics.fontSize", "graphics.leading", "graphics.preset.set", "graphics.send"];

impl Session {
    /// Locked tracks that the command would delete or whose clips it would change.
    pub fn clip_locks(&self, command: &str, params: &Value) -> Vec<TrackId> {
        // asked of the clips the command changes: what is selected, for one that takes no parameter
        let params = if crate::commands::takes_the_selection(command) { &Value::Null } else { params };
        match command {
            "sequence.deleteTrack" | "sequence.deleteTracks" => return self.locked_deletions(command, params),
            "file.replaceFonts" => return crate::graphic_presets::locked_font_uses(self, params),
            _ => {}
        }
        let Some(q) = self.active_sequence() else { return Vec::new() };
        if matches!(command, "caption.setStyle" | "caption.deleteTrack") {
            // the style of a caption track is how each of its captions looks; a track that goes takes them along
            let track = crate::captions::track_param(self, params).and_then(|track| q.caption_track(track));
            let kept = |track: &&kition_film_project::CaptionTrack| track.locked && (command == "caption.setStyle" || !track.captions.is_empty());
            return track.filter(kept).map(|track| track.id).into_iter().collect();
        }
        if command == "sequence.settings" {
            // only `scaleMotion` changes clips
            let size = crate::commands::settings_size(q, params).ok().filter(|_| bool_p(params, "scaleMotion") == Some(true));
            let old = (q.settings.width, q.settings.height);
            return size.map(|new| kition_film_edit::frame_size::locked_motion(q, old, new)).unwrap_or_default();
        }
        if command == "clipMixer.touch" {
            // what is touched is written when the control is released or the pass ends
            let touched = crate::mixer::clip_track(q, params, command).ok();
            let kept = |track: &&Track| track.locked && !track.items.is_empty() && Some(track.id) == touched;
            return q.audio_tracks.iter().filter(kept).map(|track| track.id).collect();
        }
        let title = self.title_written(command, params);
        let shared = title.and_then(|clip| q.find_item(clip)).map(|(_, it)| it.item).filter(|item| self.project.source_graphics.contains_key(item));
        if let Some(item) = shared {
            // every title that shows this source graphic, in any sequence, takes its layers
            let tracks = self.project.sequences().filter_map(|found| self.project.sequence(found.id)).flat_map(|q| &q.video_tracks);
            return tracks.filter(|track| track.locked && track.items.iter().any(|it| it.item == item)).map(|track| track.id).collect();
        }
        let targets = title.map_or_else(|| self.clip_targets(command, params), |clip| vec![clip]);
        if targets.is_empty() {
            return Vec::new();
        }
        q.all_tracks().filter(|track| track.locked && targets.iter().any(|clip| track.item(*clip).is_some())).map(|track| track.id).collect()
    }

    /// The refusal of `command` for the locked tracks `locks`. A command that goes over whole sequences or a
    /// caption track names them, as it was given none of their clips.
    pub(crate) fn locked_error(&self, command: &str, locks: &[TrackId]) -> EngineError {
        if !matches!(command, "sequence.settings" | "file.replaceFonts" | "caption.setStyle" | "caption.deleteTrack") {
            return kition_film_edit::EditError::Locked.into();
        }
        let name = |id: &TrackId| {
            let mut sequences = self.project.sequences().filter_map(|item| Some((item, self.project.sequence(item.id)?)));
            let (item, q) = sequences.find(|(_, q)| q.track(*id).is_some() || q.caption_track(*id).is_some())?;
            let label = kition_film_edit::track_label(q, *id);
            Some(if Some(item.id) == self.state.active_sequence { label } else { format!("{label} of {}", item.name) })
        };
        let names: Vec<String> = locks.iter().filter_map(name).collect();
        bad(command, format!("would change what is on locked tracks: {}; unlock them first", names.join(", ")))
    }

    /// The title whose layers `command` writes with `params`, found as the command finds it.
    fn title_written(&self, command: &str, params: &Value) -> Option<ClipId> {
        match command {
            // a new layer goes to the title named; without one a new clip is made
            "graphics.newText" | "graphics.newVerticalText" => crate::graphics::title_for_text(self, params),
            "graphics.newShape" | "graphics.newRectangle" | "graphics.newEllipse" | "graphics.newPolygon" => {
                crate::graphics::title_for_shape(self, params)
            }
            "graphics.arrangeLayer"
            | "graphics.deleteLayer"
            | "graphics.pin"
            | "graphics.resetAllParameters"
            | "graphics.set"
            | "graphics.setCharStyle"
            | "graphics.setResponsiveTime"
            | "graphics.setRoll"
            | "graphics.setText"
            | "graphics.setTextType"
            | "graphics.upgradeToSourceGraphic" => crate::graphics::target_clip(self, params),
            _ if LAYER_COMMANDS.iter().any(|family| command.starts_with(family)) => crate::graphics::target_clip(self, params),
            _ if command.starts_with("graphics.nudge") && crate::keyboard::nudges_layers(self) => crate::graphics::target_clip(self, params),
            _ => None,
        }
    }

    /// A locked track keeps what is on it. An empty one has nothing to keep.
    fn locked_deletions(&self, command: &str, params: &Value) -> Vec<TrackId> {
        let Some(q) = self.active_sequence() else { return Vec::new() };
        let kept = |key: &str| {
            let id = track_p(self, params, key, command).ok().flatten()?;
            q.track(id).filter(|track| track.locked && !track.items.is_empty()).map(|track| track.id)
        };
        if command == "sequence.deleteTrack" {
            return kept("track").into_iter().collect();
        }
        // "empty" names no track, and the last track of a kind stays whatever is named.
        let named = |key: &str| !matches!(str_p(params, key), Some("empty" | "allEmpty" | "all-empty"));
        [("video", &q.video_tracks), ("audio", &q.audio_tracks)]
            .into_iter()
            .filter(|(key, tracks)| tracks.len() > 1 && named(key))
            .filter_map(|(key, tracks)| kept(key).filter(|id| tracks.iter().any(|track| track.id == *id)))
            .collect()
    }

    /// The clips `command` changes with `params`, found as the command finds them; none for a command that
    /// changes no clip, that finds none, or whose edit asks the tracks itself.
    fn clip_targets(&self, command: &str, params: &Value) -> Vec<ClipId> {
        let Some(q) = self.active_sequence() else { return Vec::new() };
        let of_kind = |clips: Vec<ClipId>, kind: TrackKind| -> Vec<ClipId> {
            clips
                .into_iter()
                .filter(|clip| q.find_item(*clip).and_then(|(track, _)| q.track(track)).is_some_and(|track| track.kind == kind))
                .collect()
        };
        let sounds = |takes: fn(&TrackItem) -> bool| -> Vec<ClipId> {
            crate::audio_mixing::targets(self, params).into_iter().filter(|clip| q.find_item(*clip).is_some_and(|(_, it)| takes(it))).collect()
        };
        let stream = |audio: bool| if audio { TrackKind::Audio } else { TrackKind::Video };
        match command {
            "effect.apply" => match str_p(params, "effect").and_then(|name| resolve_effect_name(self, params, name)).map(|def| def.kind) {
                Some(kind @ (EffectKind::Video | EffectKind::Audio)) => of_kind(clips_p(self, params), stream(kind == EffectKind::Audio)),
                _ => Vec::new(),
            },
            "effect.remove"
            | "effect.move"
            | "effect.setParam"
            | "effect.toggleAnimation"
            | "effect.toggleEnabled"
            | "effect.reset"
            | "effect.addKeyframe"
            | "effect.deleteKeyframe"
            | "effect.moveKeyframe"
            | "effect.setInterpolation"
            | "effect.setKeyframe"
            | "clipMixer.set" => clip_p(params, "clip").into_iter().collect(),
            "edit.pasteAttributes" | "edit.removeAttributes" => crate::clip_ops::attribute_targets(self, command, params),
            "clip.fitToFrame" | "clip.fillFrame" | "color.applyPreset" => of_kind(clips_p(self, params), TrackKind::Video),
            "preset.apply" => match str_p(params, "preset").and_then(|name| self.presets.find(name)) {
                Some(preset) => of_kind(crate::presets::apply_clips(self, params).unwrap_or_default(), stream(crate::presets::is_audio(&preset))),
                None => Vec::new(),
            },
            "color.setInputLut" | "color.setLook" | "color.setSection" | "color.applyMatch" => {
                crate::color::target_clip(self, params, command).into_iter().collect()
            }
            "mask.add"
            | "mask.remove"
            | "mask.set"
            | "mask.moveVertex"
            | "mask.translate"
            | "mask.addVertex"
            | "mask.removeVertex"
            | "mask.toggleVertexSmooth"
            | "mask.track" => crate::masks::target_clip(self, params).into_iter().collect(),
            "audioMixing.setType" | "audioMixing.clearType" | "audioMixing.set" | "audioMixing.applyPreset" => sounds(|_| true),
            // these two pass over the clips they have nothing to do with
            "audioMixing.autoMatch" => sounds(|it| it.audio_mixing.is_some()),
            "audioMixing.savePreset" => {
                // the clips of the saved kind show the preset's name
                let typed = sounds(|it| it.audio_mixing.is_some());
                let kind = |clip: &ClipId| q.find_item(*clip).and_then(|(_, it)| it.audio_mixing.as_ref()).map(|sound| sound.kind);
                let saved = typed.first().and_then(kind);
                typed.into_iter().filter(|clip| kind(clip) == saved).collect()
            }
            "audioMixing.generateDucking" => sounds(|it| it.audio_mixing.as_ref().is_some_and(|sound| sound.kind.has(Section::Ducking))),
            "clip.volumeUp"
            | "clip.volumeDown"
            | "clip.volumeUpMany"
            | "clip.volumeDownMany"
            | "clip.nudgeVolumeUp1"
            | "clip.nudgeVolumeUp3"
            | "clip.nudgeVolumeDown1"
            | "clip.nudgeVolumeDown3" => of_kind(with_links(self, &self.state.selection), TrackKind::Audio),
            "clip.audioGain" => of_kind(crate::mixer::gain_targets(self, params, command).unwrap_or_default(), TrackKind::Audio),
            "clip.remix" | "clip.remix.enable" | "clip.remix.properties" | "clip.remix.revert" => {
                // without a length or a slider, Remix Properties only reads
                let reads = command == "clip.remix.properties"
                    && !["duration", "frame", "frames", "timecode", "segments", "variations"].iter().any(|key| params.get(*key).is_some());
                crate::remix::target_clip(self, params, command).ok().filter(|_| !reads).into_iter().collect()
            }
            // a call that names one `clip`, or a list of something else than clips, is refused before its clips are looked for
            "clip.audioChannels" => {
                let listed = crate::commands::listed_clips(self, params, command).and_then(|_| crate::clip_ops::channel_clips(self, params));
                listed.ok().flatten().unwrap_or_default()
            }
            "clip.frameHold" => {
                let at = time_p(self, params, "").unwrap_or(self.playhead());
                let held = |clip: &ClipId| q.find_item(*clip).is_some_and(|(_, it)| it.start <= at && at < it.end());
                of_kind(clips_p(self, params), TrackKind::Video).into_iter().filter(held).collect()
            }
            "clip.frameHoldOptions" | "clip.fieldOptions" | "clip.setTimeInterpolation" => of_kind(clips_p(self, params), TrackKind::Video),
            "clip.rename" => crate::commands::renamed_clip(self, params).into_iter().collect(),
            "clip.enable" | "clip.speedDuration" => with_links(self, &clips_p(self, params)),
            "clip.link" => clips_p(self, params),
            "clip.group" | "clip.ungroup" | "clip.scaleToFrameSize" | "edit.label" => self.state.selection.clone(),
            "clip.multicamEnable" => with_links(self, &clips_p(self, params))
                .into_iter()
                .filter(|clip| q.find_item(*clip).is_some_and(|(_, it)| self.project.sequence(it.item).is_some()))
                .collect(),
            "graphics.resetDuration" => crate::graphics::target_clip(self, params).into_iter().collect(),
            "timeline.trim" | "timeline.slip" | "timeline.slide" | "timeline.rateStretch" => {
                clip_p(params, "clip").map(|clip| with_links(self, &[clip])).unwrap_or_default()
            }
            "timeline.roll" => ["left", "right"].iter().filter_map(|key| clip_p(params, key)).collect(),
            _ if command.starts_with("graphics.nudge") => of_kind(self.state.selection.clone(), TrackKind::Video),
            _ if command.starts_with("clip.timeInterpolation.") => of_kind(clips_p(self, params), TrackKind::Video),
            _ if command.starts_with("edit.label.") => crate::clip_ops::label_clips(self, params, command).unwrap_or_default(),
            _ if command.starts_with("timeline.slip") || command.starts_with("timeline.slide") => with_links(self, &self.state.selection),
            _ => Vec::new(),
        }
    }
}
