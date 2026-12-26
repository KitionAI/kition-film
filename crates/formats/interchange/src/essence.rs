//! The audio an AAF or OMF export references, by Kition Film's ids (the SDK's
//! `kition_media_interchange::essence`, whose keys are the timeline's ids, which are film's).
//!
//! An export that embeds audio, consolidates (trims) it into new files, renders clip effects or
//! mixes the video down works in three steps:
//!
//! 1. [`audio_needs`] lists the audio ranges the document will reference (with handles);
//! 2. the engine decodes / renders each range and writes or keeps the PCM;
//! 3. the engine passes the results as [`AudioEssence`] in [`MediaOptions::essence`] (and a
//!    rendered video file as [`MediaOptions::mixdown_video`]) to [`crate::aaf::export`] /
//!    [`crate::omf::export`].

use kition_film_project::{ClipId, ItemId, Project};
use kition_media_interchange::essence as sdk;
pub use kition_media_interchange::essence::{EssenceData, MixdownVideo, NeedOptions, NestNeeds};
use kition_media_time::Tick;
use serde::{Deserialize, Serialize};

/// What a piece of essence stands in for: a whole media item, or one clip's rendered audio.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum EssenceKey {
    Media(ItemId),
    Clip(ClipId),
}

impl EssenceKey {
    fn to_sdk(self) -> sdk::EssenceKey {
        match self {
            EssenceKey::Media(i) => sdk::EssenceKey::Media(i.0),
            EssenceKey::Clip(c) => sdk::EssenceKey::Clip(c.0),
        }
    }

    fn from_sdk(k: sdk::EssenceKey) -> EssenceKey {
        match k {
            sdk::EssenceKey::Media(i) => EssenceKey::Media(ItemId(i)),
            sdk::EssenceKey::Clip(c) => EssenceKey::Clip(ClipId(c)),
        }
    }
}

/// One range of source audio an export references.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AudioNeed {
    pub key: EssenceKey,
    /// The media item (for a clip key: the clip's media).
    pub item: ItemId,
    /// The media file, when the item is file media.
    pub path: Option<String>,
    /// Media time range to supply (handles included, clamped to the media).
    pub start: Tick,
    pub end: Tick,
    /// Channels of the media's audio.
    pub channels: u32,
    pub sample_rate: u32,
}

/// Audio essence supplied by the caller for one [`EssenceKey`] (and channel, when broken out to
/// mono).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AudioEssence {
    pub key: EssenceKey,
    /// `Some(c)`: this essence carries only source channel `c` (0-based), as one mono stream.
    pub channel: Option<u32>,
    /// Media time of the first sample (trimmed essence starts after the media's 0).
    pub start: Tick,
    /// Sample frames.
    pub frames: u64,
    pub sample_rate: u32,
    pub bits: u16,
    pub channels: u32,
    pub data: EssenceData,
    /// Clip effects (volume, gain, audio effects) are rendered into these samples: the document
    /// carries no gain for clips that use it.
    pub effects_rendered: bool,
}

/// Options shared by the AAF and OMF exporters.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MediaOptions {
    /// Split multichannel audio into mono tracks (one slot per channel; essence per channel).
    pub breakout_to_mono: bool,
    /// Leave the video tracks out (OMF is audio-only).
    pub audio_only: bool,
    /// Essence the caller prepared (see the module docs). Media without essence is referenced at
    /// its original path.
    pub essence: Vec<AudioEssence>,
    /// Replace the video tracks with this rendered file.
    pub mixdown_video: Option<MixdownVideo>,
}

impl MediaOptions {
    /// Essence for `key` (and `channel` when broken out).
    pub fn essence_for(&self, key: EssenceKey, channel: Option<u32>) -> Option<&AudioEssence> {
        self.essence.iter().find(|e| e.key == key && (e.channel == channel || e.channel.is_none()))
    }

    pub(crate) fn to_sdk(&self) -> sdk::MediaOptions {
        sdk::MediaOptions {
            breakout_to_mono: self.breakout_to_mono,
            audio_only: self.audio_only,
            essence: self
                .essence
                .iter()
                .map(|e| sdk::AudioEssence {
                    key: e.key.to_sdk(),
                    channel: e.channel,
                    start: e.start,
                    frames: e.frames,
                    sample_rate: e.sample_rate,
                    bits: e.bits,
                    channels: e.channels,
                    data: e.data.clone(),
                    effects_rendered: e.effects_rendered,
                })
                .collect(),
            mixdown_video: self.mixdown_video.clone(),
        }
    }
}

/// The audio `sequence` references, by media item (or by clip, see [`NeedOptions`]).
pub fn audio_needs(project: &Project, sequence: ItemId, opts: &NeedOptions) -> Vec<AudioNeed> {
    sdk::audio_needs(&crate::map::to_timeline(project), sequence.0, opts)
        .into_iter()
        .map(|n| AudioNeed {
            key: EssenceKey::from_sdk(n.key),
            item: ItemId(n.item),
            path: n.path,
            start: n.start,
            end: n.end,
            channels: n.channels,
            sample_rate: n.sample_rate,
        })
        .collect()
}
