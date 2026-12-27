//! A locked track keeps the effects of its clips as they are. Whose effects a command writes is said
//! here once ([`Session::effect_targets`]): [`Session::execute`] refuses the command while one of
//! those clips is on a locked track, before it changes anything, and the call rests on the lock of
//! those tracks alone ([`Session::effect_locks`]). An effect goes with its clip to a track somebody
//! made since, so the lock of an open track is nothing a call rests on.
//!
//! A title's layers (`graphics.*`) and the level and pan a pass of the Clip Mixer records are not
//! here.

use kition_film_project::audio_mixing::Section;
use kition_film_project::{ClipId, EffectKind, TrackId, TrackItem, TrackKind};
use serde_json::Value;

use crate::Session;
use crate::commands::{clip_p, clips_p, resolve_effect_name, str_p, with_links};

impl Session {
    /// The locked tracks that stop `command` with `params`: those with a clip whose effects it writes.
    pub fn effect_locks(&self, command: &str, params: &Value) -> Vec<TrackId> {
        let targets = self.effect_targets(command, params);
        let Some(q) = self.active_sequence().filter(|_| !targets.is_empty()) else { return Vec::new() };
        q.all_tracks().filter(|track| track.locked && targets.iter().any(|clip| track.item(*clip).is_some())).map(|track| track.id).collect()
    }

    /// The clips whose effects `command` writes with `params`, found as the command finds them; none
    /// for a command that writes no clip's effects, or that finds no clip.
    fn effect_targets(&self, command: &str, params: &Value) -> Vec<ClipId> {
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
                Some(preset) => of_kind(crate::presets::apply_clips(self, params), stream(crate::presets::is_audio(&preset))),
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
            "audioMixing.generateDucking" => sounds(|it| it.audio_mixing.as_ref().is_some_and(|sound| sound.kind.has(Section::Ducking))),
            "clip.volumeUp"
            | "clip.volumeDown"
            | "clip.volumeUpMany"
            | "clip.volumeDownMany"
            | "clip.nudgeVolumeUp1"
            | "clip.nudgeVolumeUp3"
            | "clip.nudgeVolumeDown1"
            | "clip.nudgeVolumeDown3" => of_kind(with_links(self, &self.state.selection), TrackKind::Audio),
            "graphics.nudgeLeft"
            | "graphics.nudgeRight"
            | "graphics.nudgeUp"
            | "graphics.nudgeDown"
            | "graphics.nudgeLeft5"
            | "graphics.nudgeRight5"
            | "graphics.nudgeUp5"
            | "graphics.nudgeDown5"
                if !crate::keyboard::nudges_layers(self) =>
            {
                of_kind(self.state.selection.clone(), TrackKind::Video)
            }
            _ => Vec::new(),
        }
    }
}
