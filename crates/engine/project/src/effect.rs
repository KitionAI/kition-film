//! Effect definitions (parameter schemas, categories) and effect instances on track items.
//!
//! Definitions are data: the Effects panel tree, the Effect Controls rows and the MCP schema are
//! all generated from [`EffectDef`]. Pixel/audio implementations live in the render/audio crates
//! and are looked up by `EffectDef::id`.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use kition_film_geom::Vec2;
use serde::{Deserialize, Serialize};

use crate::keyframe::{Param, ParamValue};

mod audio;
use crate::mask::Mask;
pub use audio::{AUDIO_EFFECT_SET, GEQ10_LABELS, GEQ20_LABELS, GEQ30_LABELS};

mod vfx;
pub use vfx::{EASINGS, ECHO_OPERATORS, FRAME_LAYOUTS, LIGHT_IDS, SIMPLE_BLEND, TRACK_CHOICES, auto_point};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EffectKind {
    Video,
    Audio,
    VideoTransition,
    AudioTransition,
}

impl EffectKind {
    pub const ALL: [EffectKind; 4] = [EffectKind::Video, EffectKind::Audio, EffectKind::VideoTransition, EffectKind::AudioTransition];

    /// The kind's word in commands and reads (`video`, `audio`, `videoTransition`, `audioTransition`).
    pub fn word(self) -> &'static str {
        match self {
            EffectKind::Video => "video",
            EffectKind::Audio => "audio",
            EffectKind::VideoTransition => "videoTransition",
            EffectKind::AudioTransition => "audioTransition",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub enum ParamKind {
    /// Scalar with a slider range (`soft_*` is the slider range; hard min/max clamp typed values).
    Float {
        min: f64,
        max: f64,
        soft_min: f64,
        soft_max: f64,
        unit: &'static str,
        decimals: u8,
    },
    Point,
    Color,
    Bool,
    Choice(&'static [&'static str]),
    Angle,
    Text,
    /// Tone curve (x in, y out); `hue` curves use a rainbow baseline with y = 0.5 as neutral.
    Curve {
        hue: bool,
    },
    /// Colour wheel offset (x, y in −1..1).
    Wheel,
    /// A mask path (edited on the Program monitor).
    Path,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ParamDef {
    pub id: &'static str,
    pub label: &'static str,
    pub kind: ParamKind,
    pub default: ParamValue,
    /// Can have keyframes (the stopwatch appears).
    pub animatable: bool,
    /// Group (twirl) label within the effect, e.g. "Basic Correction".
    pub group: Option<&'static str>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct EffectDef {
    pub id: &'static str,
    pub name: &'static str,
    pub kind: EffectKind,
    /// Effects-panel folder path, e.g. `["Video Effects", "Blur & Sharpen"]`.
    pub category: &'static [&'static str],
    pub params: Vec<ParamDef>,
    /// Intrinsic (fixed) effects appear on every clip and cannot be deleted.
    pub intrinsic: bool,
    /// GPU accelerated badge in the Effects panel.
    pub accelerated: bool,
    /// 32-bit colour badge.
    pub float32: bool,
    /// YUV badge.
    pub yuv: bool,
}

impl EffectDef {
    pub fn param(&self, id: &str) -> Option<&ParamDef> {
        self.params.iter().find(|p| p.id == id)
    }
    pub fn instance(&self) -> EffectInstance {
        EffectInstance {
            effect: self.id.to_string(),
            enabled: true,
            params: self.params.iter().map(|p| (p.id.to_string(), Param::new(p.default.clone()))).collect(),
            masks: Vec::new(),
            post_fader: false,
            audio_mixing: false,
            layer: None,
        }
    }
}

/// The word a choice option is stored, taken and read as: its label in lower camelCase
/// (`Linear Dodge (Add)` is `linearDodgeAdd`, `From East` is `fromEast`, `60 Hz` is `60Hz`).
pub fn option_word(label: &str) -> String {
    let mut out = String::new();
    for (i, part) in label.split(|c: char| !c.is_ascii_alphanumeric()).filter(|part| !part.is_empty()).enumerate() {
        if i == 0 {
            out.push_str(&part.to_ascii_lowercase());
        } else {
            let mut chars = part.chars();
            out.extend(chars.next().map(|c| c.to_ascii_uppercase()));
            out.push_str(chars.as_str());
        }
    }
    out
}

/// The words of a choice's options ([`option_word`] of each label, in order); an option whose word
/// is empty or already taken is `option<n>` (n from 1).
pub fn option_words(options: &[&str]) -> Vec<String> {
    let mut words: Vec<String> = Vec::with_capacity(options.len());
    for (i, label) in options.iter().enumerate() {
        let word = option_word(label);
        words.push(if word.is_empty() || words.contains(&word) { format!("option{}", i + 1) } else { word });
    }
    words
}

impl ParamKind {
    /// A choice's option words ([`option_words`]); `None` for other kinds.
    pub fn option_words(&self) -> Option<Vec<String>> {
        match self {
            ParamKind::Choice(options) => Some(option_words(options)),
            _ => None,
        }
    }
}

impl ParamDef {
    /// The word of option `index` of a choice parameter.
    pub fn choice_word(&self, index: u32) -> Option<String> {
        self.kind.option_words()?.into_iter().nth(index as usize)
    }

    /// The option a word names, as an index. An unknown word is an error naming the words.
    pub fn choice_index(&self, word: &str) -> Result<u32, String> {
        let words = self.kind.option_words().ok_or_else(|| format!("`{}` is not a choice", self.id))?;
        words
            .iter()
            .position(|w| w == word)
            .map(|i| i as u32)
            .ok_or_else(|| format!("`{word}` is not an option of `{}`; one of {}", self.id, words.join(", ")))
    }

    /// A value as stored and read ([`crate::ParamValue`]'s JSON): a choice is `{"kind": "choice",
    /// "value": <option word>}`.
    pub fn stored_value(&self, value: &ParamValue) -> serde_json::Value {
        stored_value(Some(self), value)
    }
}

/// [`ParamValue`]'s JSON as a project stores it and reads answer it. A choice needs its
/// parameter's definition `def`: `{"kind": "choice", "value": "<option word>"}`; without one (or
/// for an index beyond the options) it keeps the engine's index form, which no read takes back.
pub fn stored_value(def: Option<&ParamDef>, value: &ParamValue) -> serde_json::Value {
    let mut json = serde_json::to_value(value).unwrap_or_default();
    if let ParamValue::Choice(index) = value
        && let Some(word) = def.and_then(|def| def.choice_word(*index))
    {
        json = serde_json::json!({ "kind": "choice", "value": word });
    }
    json
}

/// [`stored_value`]'s inverse: a choice by its option's word. A choice stored by an index, or by a
/// word that is not an option of `def`, is an error naming the words.
pub fn value_from_stored(def: Option<&ParamDef>, mut json: serde_json::Value) -> Result<ParamValue, String> {
    if json["kind"] == "choice" {
        let def = def.ok_or("a choice needs its parameter's definition")?;
        let word = json["value"]
            .as_str()
            .ok_or_else(|| format!("`{}` is stored as its option's word ({{\"kind\": \"choice\", \"value\": \"<word>\"}}), got {json}", def.id))?;
        let index = def.choice_index(word)?;
        json = serde_json::json!({ "kind": "choice", "index": index });
    }
    serde_json::from_value(json).map_err(|e| e.to_string())
}

/// A parameter (value and keyframes) as stored: each value as [`stored_value`].
pub fn stored_param(def: Option<&ParamDef>, param: &Param) -> serde_json::Value {
    let mut json = serde_json::to_value(param).unwrap_or_default();
    json["value"] = stored_value(def, &param.value);
    if let Some(keys) = json.get_mut("keyframes").and_then(serde_json::Value::as_array_mut) {
        for (key, keyframe) in keys.iter_mut().zip(&param.keyframes) {
            key["value"] = stored_value(def, &keyframe.value);
        }
    }
    json
}

/// [`stored_param`]'s inverse.
pub fn param_from_stored(def: Option<&ParamDef>, mut json: serde_json::Value) -> Result<Param, String> {
    let value = value_from_stored(def, json["value"].take())?;
    if let Some(keys) = json.get_mut("keyframes").and_then(serde_json::Value::as_array_mut) {
        for key in keys.iter_mut() {
            let stored = key["value"].take();
            key["value"] = serde_json::to_value(value_from_stored(def, stored)?).map_err(|e| e.to_string())?;
        }
    }
    json["value"] = serde_json::to_value(value).map_err(|e| e.to_string())?;
    serde_json::from_value(json).map_err(|e| e.to_string())
}

/// An effect instance on a clip, track or graphic. Its JSON stores each choice parameter by its
/// option's word ([`stored_param`]), mapped through the effect's definition.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", into = "EffectInstanceForm", try_from = "EffectInstanceForm")]
pub struct EffectInstance {
    pub effect: String,
    pub enabled: bool,
    pub params: BTreeMap<String, Param>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub masks: Vec<Mask>,
    /// Track/Mix inserts only: process after the fader instead of before it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub post_fader: bool,
    /// Managed by the Audio Mixing panel (see [`crate::audio_mixing`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub audio_mixing: bool,
    /// Graphic layers only: stable uid, per-character styles and responsive pin
    /// ([`crate::graphic_design::LayerExtra`]). Schema v12.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layer: Option<Box<crate::graphic_design::LayerExtra>>,
}

/// [`EffectInstance`] as stored: its parameters as [`stored_param`] gives them.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EffectInstanceForm {
    effect: String,
    enabled: bool,
    params: BTreeMap<String, serde_json::Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    masks: Vec<Mask>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    post_fader: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    audio_mixing: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    layer: Option<Box<crate::graphic_design::LayerExtra>>,
}

impl From<EffectInstance> for EffectInstanceForm {
    fn from(e: EffectInstance) -> Self {
        let def = find_effect(&e.effect);
        let params = e.params.iter().map(|(id, param)| (id.clone(), stored_param(def.and_then(|d| d.param(id)), param))).collect();
        EffectInstanceForm {
            effect: e.effect,
            enabled: e.enabled,
            params,
            masks: e.masks,
            post_fader: e.post_fader,
            audio_mixing: e.audio_mixing,
            layer: e.layer,
        }
    }
}

impl TryFrom<EffectInstanceForm> for EffectInstance {
    type Error = String;
    fn try_from(form: EffectInstanceForm) -> Result<Self, String> {
        let def = find_effect(&form.effect);
        let mut params = BTreeMap::new();
        for (id, json) in form.params {
            let param = param_from_stored(def.and_then(|d| d.param(&id)), json).map_err(|e| format!("{}.{id}: {e}", form.effect))?;
            params.insert(id, param);
        }
        Ok(EffectInstance {
            effect: form.effect,
            enabled: form.enabled,
            params,
            masks: form.masks,
            post_fader: form.post_fader,
            audio_mixing: form.audio_mixing,
            layer: form.layer,
        })
    }
}

impl EffectInstance {
    pub fn def(&self) -> Option<&'static EffectDef> {
        find_effect(&self.effect)
    }
    pub fn param(&self, id: &str) -> Option<&Param> {
        self.params.get(id)
    }
    pub fn param_mut(&mut self, id: &str) -> Option<&mut Param> {
        self.params.get_mut(id)
    }
    pub fn f64_at(&self, id: &str, t: kition_media_time::Tick) -> f64 {
        self.params.get(id).map(|p| p.f64_at(t)).or_else(|| self.def().and_then(|d| d.param(id)).and_then(|p| p.default.as_f64())).unwrap_or(0.0)
    }
    pub fn vec2_at(&self, id: &str, t: kition_media_time::Tick) -> Vec2 {
        self.params.get(id).map(|p| p.vec2_at(t)).unwrap_or_default()
    }
    pub fn is_animated(&self) -> bool {
        self.params.values().any(Param::is_animated) || self.masks.iter().any(Mask::is_animated)
    }

    /// Whether the picture this effect makes depends on how long its clip has played, or on the
    /// clip's length: on a part of the clip it looks different.
    pub fn runs_with_its_clip(&self) -> bool {
        const RUNNING: [&str; 19] = [
            "autoReframe",
            "cameraShake",
            "echo",
            "echoGlow",
            "grow",
            "lightLeaks",
            "lightning",
            "metadataBurnin",
            "move",
            "noise",
            "noiseLegacy",
            "posterizeTime",
            "shrink",
            "spin",
            "strobe",
            "warpStabilizer",
            "waveWarp",
            "wiggle",
            "writeOn",
        ];
        let sphere = self.effect.strip_prefix("vr").is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_uppercase()));
        self.enabled && (sphere || RUNNING.contains(&self.effect.as_str()))
    }

    /// Whether this fixed effect has no settings to keep when flattening a clip.
    pub fn is_default_intrinsic(&self) -> bool {
        let Some(def) = self.def().filter(|d| d.intrinsic) else { return false };
        if !self.enabled || self.post_fader || self.audio_mixing || self.layer.is_some() || !self.masks.is_empty() {
            return false;
        }
        // Resolved points count as defaults for the clip badge. Here a translation
        // matters even when scale and rotation have never been touched.
        if def.id == "motion" {
            let point = |id| self.param(id)?.value.as_vec2();
            let (Some(position), Some(origin)) = (point("position"), point("origin")) else { return false };
            if position != origin && !(position.x.is_nan() && origin.x.is_nan()) {
                return false;
            }
        }
        self.params.iter().all(|(id, p)| !p.is_animated() && def.param(id).is_some_and(|d| crate::param_eq_default(&p.value, &d.default)))
    }
}

pub const BLEND_MODES: &[&str] = &[
    "Normal",
    "Dissolve",
    "Darken",
    "Multiply",
    "Color Burn",
    "Linear Burn",
    "Darker Color",
    "Lighten",
    "Screen",
    "Color Dodge",
    "Linear Dodge (Add)",
    "Lighter Color",
    "Overlay",
    "Soft Light",
    "Hard Light",
    "Vivid Light",
    "Linear Light",
    "Pin Light",
    "Hard Mix",
    "Difference",
    "Exclusion",
    "Subtract",
    "Divide",
    "Hue",
    "Saturation",
    "Color",
    "Luminosity",
];

pub(crate) fn f(id: &'static str, label: &'static str, def: f64, min: f64, max: f64, unit: &'static str) -> ParamDef {
    ParamDef {
        id,
        label,
        kind: ParamKind::Float { min, max, soft_min: min, soft_max: max, unit, decimals: 1 },
        default: ParamValue::Float(def),
        animatable: true,
        group: None,
    }
}
pub(crate) fn fs(
    id: &'static str,
    label: &'static str,
    def: f64,
    (min, max): (f64, f64),
    (smin, smax): (f64, f64),
    unit: &'static str,
    decimals: u8,
) -> ParamDef {
    ParamDef {
        id,
        label,
        kind: ParamKind::Float { min, max, soft_min: smin, soft_max: smax, unit, decimals },
        default: ParamValue::Float(def),
        animatable: true,
        group: None,
    }
}
pub(crate) fn pt(id: &'static str, label: &'static str, x: f64, y: f64) -> ParamDef {
    ParamDef { id, label, kind: ParamKind::Point, default: ParamValue::Vec2(Vec2::new(x, y)), animatable: true, group: None }
}
pub(crate) fn col(id: &'static str, label: &'static str, c: [f32; 4]) -> ParamDef {
    ParamDef { id, label, kind: ParamKind::Color, default: ParamValue::Color(c), animatable: true, group: None }
}
pub(crate) fn b(id: &'static str, label: &'static str, v: bool) -> ParamDef {
    ParamDef { id, label, kind: ParamKind::Bool, default: ParamValue::Bool(v), animatable: false, group: None }
}
/// Wave Warp ▸ Pinning: the edges (or the centre) the waves leave still.
pub const WAVE_PINNING: &[&str] =
    &["None", "All Edges", "Center", "Left Edge", "Top Edge", "Right Edge", "Bottom Edge", "Horizontal Edges", "Vertical Edges"];

pub(crate) fn ch(id: &'static str, label: &'static str, opts: &'static [&'static str], def: u32) -> ParamDef {
    ParamDef { id, label, kind: ParamKind::Choice(opts), default: ParamValue::Choice(def), animatable: false, group: None }
}
pub(crate) fn ang(id: &'static str, label: &'static str, def: f64) -> ParamDef {
    ParamDef { id, label, kind: ParamKind::Angle, default: ParamValue::Float(def), animatable: true, group: None }
}
fn curve(id: &'static str, label: &'static str, hue: bool) -> ParamDef {
    let default = if hue { ParamValue::Curve(vec![]) } else { ParamValue::Curve(vec![[0.0, 0.0], [1.0, 1.0]]) };
    ParamDef { id, label, kind: ParamKind::Curve { hue }, default, animatable: false, group: None }
}
fn wheel(id: &'static str, label: &'static str) -> ParamDef {
    ParamDef { id, label, kind: ParamKind::Wheel, default: ParamValue::Vec2(Vec2::new(0.0, 0.0)), animatable: true, group: None }
}
pub(crate) fn txt(id: &'static str, label: &'static str) -> ParamDef {
    ParamDef { id, label, kind: ParamKind::Text, default: ParamValue::Text(String::new()), animatable: false, group: None }
}
fn grp(mut p: ParamDef, g: &'static str) -> ParamDef {
    p.group = Some(g);
    p
}

fn video(id: &'static str, name: &'static str, cat: &'static [&'static str], params: Vec<ParamDef>) -> EffectDef {
    EffectDef { id, name, kind: EffectKind::Video, category: cat, params, intrinsic: false, accelerated: true, float32: true, yuv: false }
}
fn audio(id: &'static str, name: &'static str, cat: &'static [&'static str], params: Vec<ParamDef>) -> EffectDef {
    EffectDef { id, name, kind: EffectKind::Audio, category: cat, params, intrinsic: false, accelerated: false, float32: true, yuv: false }
}

const ADJUST: &[&str] = &["Video Effects", "Adjust"];
const BLUR: &[&str] = &["Video Effects", "Blur & Sharpen"];
const COLOR_CORR: &[&str] = &["Video Effects", "Color Correction"];
const DISTORT: &[&str] = &["Video Effects", "Distort"];
const GENERATE: &[&str] = &["Video Effects", "Generate"];
const IMAGE_CONTROL: &[&str] = &["Video Effects", "Image Control"];
const KEYING: &[&str] = &["Video Effects", "Keying"];
const NOISE: &[&str] = &["Video Effects", "Noise & Grain"];
const PERSPECTIVE: &[&str] = &["Video Effects", "Perspective"];
const STYLIZE: &[&str] = &["Video Effects", "Stylize"];
const TRANSFORM: &[&str] = &["Video Effects", "Transform"];
const VIDEO: &[&str] = &["Video Effects", "Video"];
const A_AMP: &[&str] = &["Audio Effects", "Amplitude and Compression"];
const A_DELAY: &[&str] = &["Audio Effects", "Delay and Echo"];
const A_FILTER: &[&str] = &["Audio Effects", "Filter and EQ"];
const A_NOISE: &[&str] = &["Audio Effects", "Noise Reduction/Restoration"];
const A_REVERB: &[&str] = &["Audio Effects", "Reverb"];
const A_SPECIAL: &[&str] = &["Audio Effects", "Special"];
const A_STEREO: &[&str] = &["Audio Effects", "Stereo Imagery"];
const A_TIME: &[&str] = &["Audio Effects", "Time and Pitch"];
const A_TRANS: &[&str] = &["Audio Transitions", "Crossfade"];

fn build_effects() -> Vec<EffectDef> {
    let mut v = vec![
        // ---- intrinsic ----
        EffectDef {
            id: "motion",
            name: "Motion",
            kind: EffectKind::Video,
            category: &[],
            params: vec![
                pt("position", "Position", f64::NAN, f64::NAN),
                fs("scale", "Scale", 1.0, (0.0, 100.0), (0.0, 1.0), "ratio", 3),
                fs("scaleWidth", "Scale Width", 1.0, (0.0, 100.0), (0.0, 1.0), "ratio", 3),
                b("uniformScale", "Uniform Scale", true),
                ang("rotation", "Rotation", 0.0),
                pt("origin", "Anchor Point", f64::NAN, f64::NAN),
                fs("antiFlicker", "Anti-flicker Filter", 0.0, (0.0, 1.0), (0.0, 1.0), "", 2),
            ],
            intrinsic: true,
            accelerated: true,
            float32: true,
            yuv: true,
        },
        EffectDef {
            id: "opacity",
            name: "Opacity",
            kind: EffectKind::Video,
            category: &[],
            params: vec![fs("opacity", "Opacity", 1.0, (0.0, 1.0), (0.0, 1.0), "ratio", 3), ch("blend", "Blend Mode", BLEND_MODES, 0)],
            intrinsic: true,
            accelerated: true,
            float32: true,
            yuv: true,
        },
        EffectDef {
            id: "timeRemap",
            name: "Time Remapping",
            kind: EffectKind::Video,
            category: &[],
            params: vec![fs("speed", "Speed", 1.0, (-100.0, 100.0), (0.0, 2.0), "ratio", 4)],
            intrinsic: true,
            accelerated: true,
            float32: true,
            yuv: true,
        },
        EffectDef {
            id: "volume",
            name: "Volume",
            kind: EffectKind::Audio,
            category: &[],
            params: vec![b("bypass", "Bypass", false), fs("level", "Level", 0.0, (-287.5, 15.0), (-60.0, 15.0), "dB", 1)],
            intrinsic: true,
            accelerated: false,
            float32: true,
            yuv: false,
        },
        EffectDef {
            id: "channelVolume",
            name: "Channel Volume",
            kind: EffectKind::Audio,
            category: &[],
            params: vec![
                b("bypass", "Bypass", false),
                fs("left", "Left", 0.0, (-287.5, 6.0), (-60.0, 6.0), "dB", 1),
                fs("right", "Right", 0.0, (-287.5, 6.0), (-60.0, 6.0), "dB", 1),
            ],
            intrinsic: true,
            accelerated: false,
            float32: true,
            yuv: false,
        },
        EffectDef {
            id: "panner",
            name: "Panner",
            kind: EffectKind::Audio,
            category: &[],
            params: vec![fs("balance", "Balance", 0.0, (-1.0, 1.0), (-1.0, 1.0), "ratio", 3)],
            intrinsic: true,
            accelerated: false,
            float32: true,
            yuv: false,
        },
        // ---- video effects ----
        video(
            "brightnessContrast",
            "Brightness & Contrast",
            COLOR_CORR,
            vec![f("brightness", "Brightness", 0.0, -100.0, 100.0, ""), f("contrast", "Contrast", 0.0, -100.0, 100.0, "")],
        ),
        video(
            "tint",
            "Tint",
            COLOR_CORR,
            vec![
                col("black", "Map Black To", [0.0, 0.0, 0.0, 1.0]),
                col("white", "Map White To", [1.0, 1.0, 1.0, 1.0]),
                f("amount", "Amount to Tint", 100.0, 0.0, 100.0, "%"),
            ],
        ),
        video(
            "colorBalance",
            "Color Balance",
            vfx::OBSOLETE,
            vec![
                f("shadowR", "Shadow Red Balance", 0.0, -100.0, 100.0, ""),
                f("shadowG", "Shadow Green Balance", 0.0, -100.0, 100.0, ""),
                f("shadowB", "Shadow Blue Balance", 0.0, -100.0, 100.0, ""),
                f("midR", "Midtone Red Balance", 0.0, -100.0, 100.0, ""),
                f("midG", "Midtone Green Balance", 0.0, -100.0, 100.0, ""),
                f("midB", "Midtone Blue Balance", 0.0, -100.0, 100.0, ""),
                f("hiR", "Highlight Red Balance", 0.0, -100.0, 100.0, ""),
                f("hiG", "Highlight Green Balance", 0.0, -100.0, 100.0, ""),
                f("hiB", "Highlight Blue Balance", 0.0, -100.0, 100.0, ""),
                b("preserve", "Preserve Luminosity", false),
            ],
        ),
        video(
            "leaveColor",
            "Leave Color",
            vfx::OBSOLETE,
            vec![
                f("amount", "Amount to Decolor", 0.0, 0.0, 100.0, "%"),
                col("color", "Color To Leave", [1.0, 0.0, 0.0, 1.0]),
                f("tolerance", "Tolerance", 15.0, 0.0, 100.0, "%"),
                f("softness", "Edge Softness", 0.0, 0.0, 100.0, "%"),
            ],
        ),
        video(
            "changeToColor",
            "Change to Color",
            vfx::OBSOLETE,
            vec![
                col("from", "From", [1.0, 0.0, 0.0, 1.0]),
                col("to", "To", [0.0, 0.0, 1.0, 1.0]),
                f("hueTol", "Hue Tolerance", 5.0, 0.0, 100.0, "%"),
                f("softness", "Softness", 50.0, 0.0, 100.0, "%"),
            ],
        ),
        video(
            "color",
            "Color",
            COLOR_CORR,
            vec![
                grp(b("basicOn", "Basic Correction", true), "Basic Correction"),
                grp(txt("inputLut", "Input LUT"), "Basic Correction"),
                grp(f("temperature", "Temperature", 0.0, -100.0, 100.0, ""), "Basic Correction"),
                grp(f("tint", "Tint", 0.0, -100.0, 100.0, ""), "Basic Correction"),
                grp(fs("exposure", "Exposure", 0.0, (-5.0, 5.0), (-5.0, 5.0), "", 1), "Basic Correction"),
                grp(f("contrast", "Contrast", 0.0, -100.0, 100.0, ""), "Basic Correction"),
                grp(f("highlights", "Highlights", 0.0, -100.0, 100.0, ""), "Basic Correction"),
                grp(f("shadows", "Shadows", 0.0, -100.0, 100.0, ""), "Basic Correction"),
                grp(f("whites", "Whites", 0.0, -100.0, 100.0, ""), "Basic Correction"),
                grp(f("blacks", "Blacks", 0.0, -100.0, 100.0, ""), "Basic Correction"),
                grp(fs("saturation", "Saturation", 100.0, (0.0, 200.0), (0.0, 200.0), "", 1), "Basic Correction"),
                // HDR mode (PQ / HLG sequences): the grading range in cd/m² and the speculars above it
                grp(fs("hdrWhite", "HDR White", 1000.0, (100.0, 10_000.0), (100.0, 10_000.0), "nits", 0), "Basic Correction"),
                grp(f("hdrSpecular", "HDR Specular", 0.0, -100.0, 100.0, ""), "Basic Correction"),
                grp(b("creativeOn", "Creative", true), "Creative"),
                grp(
                    ch(
                        "look",
                        "Look",
                        &["None", "Teal & Orange", "Warm Film", "Cool Blue", "Bleach Bypass", "Faded Matte", "Monochrome", "Golden Hour", "Night"],
                        0,
                    ),
                    "Creative",
                ),
                grp(txt("lookLut", "Look LUT"), "Creative"),
                grp(fs("lookIntensity", "Intensity", 100.0, (0.0, 200.0), (0.0, 200.0), "", 1), "Creative"),
                grp(f("fadedFilm", "Faded Film", 0.0, 0.0, 100.0, ""), "Creative"),
                grp(f("sharpen", "Sharpen", 0.0, -100.0, 100.0, ""), "Creative"),
                grp(f("vibrance", "Vibrance", 0.0, -100.0, 100.0, ""), "Creative"),
                grp(fs("creativeSat", "Saturation", 100.0, (0.0, 200.0), (0.0, 200.0), "", 1), "Creative"),
                grp(col("shadowTint", "Shadow Tint", [0.5, 0.5, 0.5, 1.0]), "Creative"),
                grp(col("highlightTint", "Highlight Tint", [0.5, 0.5, 0.5, 1.0]), "Creative"),
                grp(b("curvesOn", "Curves", true), "Curves"),
                grp(curve("curveLuma", "Luma Curve", false), "Curves"),
                grp(curve("curveRed", "Red Curve", false), "Curves"),
                grp(curve("curveGreen", "Green Curve", false), "Curves"),
                grp(curve("curveBlue", "Blue Curve", false), "Curves"),
                grp(curve("hueVsSat", "Hue vs Sat", true), "Curves"),
                grp(curve("hueVsHue", "Hue vs Hue", true), "Curves"),
                grp(curve("hueVsLuma", "Hue vs Luma", true), "Curves"),
                grp(curve("lumaVsSat", "Luma vs Sat", true), "Curves"),
                grp(curve("satVsSat", "Sat vs Sat", true), "Curves"),
                grp(fs("curvesHdrRange", "HDR Range", 1000.0, (100.0, 10_000.0), (100.0, 10_000.0), "nits", 0), "Curves"),
                grp(b("wheelsOn", "Color Wheels & Match", true), "Color Wheels & Match"),
                grp(wheel("wheelShadows", "Shadows"), "Color Wheels & Match"),
                grp(f("wheelShadowsL", "Shadows Lightness", 0.0, -100.0, 100.0, ""), "Color Wheels & Match"),
                grp(wheel("wheelMidtones", "Midtones"), "Color Wheels & Match"),
                grp(f("wheelMidtonesL", "Midtones Lightness", 0.0, -100.0, 100.0, ""), "Color Wheels & Match"),
                grp(wheel("wheelHighlights", "Highlights"), "Color Wheels & Match"),
                grp(f("wheelHighlightsL", "Highlights Lightness", 0.0, -100.0, 100.0, ""), "Color Wheels & Match"),
                grp(b("hslOn", "Enable HSL Secondary", false), "HSL Secondary"),
                grp(fs("hslHue", "Hue Center", 0.0, (0.0, 360.0), (0.0, 360.0), "°", 0), "HSL Secondary"),
                grp(fs("hslHueRange", "Hue Range", 30.0, (1.0, 180.0), (1.0, 180.0), "°", 0), "HSL Secondary"),
                grp(fs("hslSatMin", "Saturation Min", 10.0, (0.0, 100.0), (0.0, 100.0), "", 0), "HSL Secondary"),
                grp(fs("hslLumaMin", "Luma Min", 5.0, (0.0, 100.0), (0.0, 100.0), "", 0), "HSL Secondary"),
                grp(fs("hslLumaMax", "Luma Max", 95.0, (0.0, 100.0), (0.0, 100.0), "", 0), "HSL Secondary"),
                grp(f("hslSoft", "Soften", 20.0, 0.0, 100.0, ""), "HSL Secondary"),
                grp(ch("hslShowMask", "Show Mask", &["Off", "Color/Gray", "Color/Black", "White/Black"], 0), "HSL Secondary"),
                grp(f("hslDenoise", "Denoise", 0.0, 0.0, 100.0, ""), "HSL Secondary"),
                grp(f("hslBlur", "Blur", 0.0, 0.0, 100.0, ""), "HSL Secondary"),
                grp(f("hslTemp", "Temperature", 0.0, -100.0, 100.0, ""), "HSL Secondary"),
                grp(f("hslTint", "Tint", 0.0, -100.0, 100.0, ""), "HSL Secondary"),
                grp(fs("hslSat", "Saturation", 100.0, (0.0, 200.0), (0.0, 200.0), "", 1), "HSL Secondary"),
                grp(f("hslHueShift", "Hue Shift", 0.0, -180.0, 180.0, "°"), "HSL Secondary"),
                grp(b("vignetteOn", "Vignette", true), "Vignette"),
                grp(f("vignetteAmount", "Amount", 0.0, -5.0, 5.0, ""), "Vignette"),
                grp(f("vignetteMidpoint", "Midpoint", 50.0, 0.0, 100.0, ""), "Vignette"),
                grp(f("vignetteRoundness", "Roundness", 0.0, -100.0, 100.0, ""), "Vignette"),
                grp(f("vignetteFeather", "Feather", 50.0, 0.0, 100.0, ""), "Vignette"),
            ],
        ),
        video(
            "gaussianBlur",
            "Gaussian Blur",
            BLUR,
            vec![
                fs("blurriness", "Blurriness", 0.0, (0.0, 3000.0), (0.0, 100.0), "", 1),
                ch("dimensions", "Blur Dimensions", &["Horizontal and Vertical", "Horizontal", "Vertical"], 0),
                b("repeatEdge", "Repeat Edge Pixels", false),
            ],
        ),
        video(
            "directionalBlur",
            "Directional Blur",
            BLUR,
            vec![ang("direction", "Direction", 0.0), fs("length", "Blur Length", 0.0, (0.0, 1000.0), (0.0, 20.0), "", 1)],
        ),
        video("sharpen", "Sharpen", BLUR, vec![fs("amount", "Sharpen Amount", 0.0, (0.0, 4000.0), (0.0, 100.0), "", 0)]),
        video(
            "unsharpMask",
            "Unsharp Mask",
            BLUR,
            vec![
                fs("amount", "Amount", 50.0, (0.0, 500.0), (0.0, 500.0), "", 0),
                fs("radius", "Radius", 1.0, (0.1, 250.0), (0.1, 250.0), "", 1),
                fs("threshold", "Threshold", 0.0, (0.0, 255.0), (0.0, 255.0), "", 0),
            ],
        ),
        video("cameraBlur", "Camera Blur", vfx::LEGACY, vec![f("percent", "Percent Blur", 0.0, 0.0, 100.0, "")]),
        video("blackWhite", "Black & White", IMAGE_CONTROL, vec![]),
        video(
            "colorPass",
            "Color Pass",
            IMAGE_CONTROL,
            vec![col("color", "Color", [1.0, 0.0, 0.0, 1.0]), f("similarity", "Similarity", 10.0, 0.0, 100.0, ""), b("reverse", "Reverse", false)],
        ),
        video("gammaCorrection", "Gamma Correction", IMAGE_CONTROL, vec![fs("gamma", "Gamma", 10.0, (1.0, 28.0), (1.0, 28.0), "", 0)]),
        video(
            "invert",
            "Invert",
            IMAGE_CONTROL,
            vec![ch("channel", "Channel", &["RGB", "Red", "Green", "Blue", "Alpha"], 0), f("blend", "Blend With Original", 0.0, 0.0, 100.0, "%")],
        ),
        video(
            "levels",
            "Levels",
            ADJUST,
            vec![
                fs("inBlack", "(RGB) Input Black Level", 0.0, (0.0, 255.0), (0.0, 255.0), "", 0),
                fs("inWhite", "(RGB) Input White Level", 255.0, (0.0, 255.0), (0.0, 255.0), "", 0),
                fs("outBlack", "(RGB) Output Black Level", 0.0, (0.0, 255.0), (0.0, 255.0), "", 0),
                fs("outWhite", "(RGB) Output White Level", 255.0, (0.0, 255.0), (0.0, 255.0), "", 0),
                fs("gamma", "(RGB) Gamma", 100.0, (10.0, 1000.0), (10.0, 300.0), "", 0),
            ],
        ),
        video(
            "procAmp",
            "ProcAmp",
            ADJUST,
            vec![
                f("brightness", "Brightness", 0.0, -100.0, 100.0, ""),
                fs("contrast", "Contrast", 100.0, (0.0, 200.0), (0.0, 200.0), "", 1),
                ang("hue", "Hue", 0.0),
                fs("saturation", "Saturation", 100.0, (0.0, 200.0), (0.0, 200.0), "", 1),
            ],
        ),
        video(
            "extract",
            "Extract",
            ADJUST,
            vec![
                fs("black", "Black Input Level", 0.0, (0.0, 255.0), (0.0, 255.0), "", 0),
                fs("white", "White Input Level", 255.0, (0.0, 255.0), (0.0, 255.0), "", 0),
                f("softness", "Softness", 0.0, 0.0, 100.0, ""),
                b("invert", "Invert", false),
            ],
        ),
        video("posterize", "Posterize", STYLIZE, vec![fs("levels", "Level", 7.0, (2.0, 255.0), (2.0, 32.0), "", 0)]),
        video(
            "mosaic",
            "Mosaic",
            STYLIZE,
            vec![
                fs("horizontal", "Horizontal Blocks", 10.0, (1.0, 4000.0), (1.0, 200.0), "", 0),
                fs("vertical", "Vertical Blocks", 10.0, (1.0, 4000.0), (1.0, 200.0), "", 0),
                b("sharp", "Sharp Colors", false),
            ],
        ),
        video("findEdges", "Find Edges", STYLIZE, vec![b("invert", "Invert", false), f("blend", "Blend With Original", 0.0, 0.0, 100.0, "%")]),
        video(
            "emboss",
            "Emboss",
            vfx::OBSOLETE,
            vec![
                ang("direction", "Direction", 45.0),
                fs("relief", "Relief", 1.8, (0.0, 10.0), (0.0, 10.0), "", 1),
                f("contrast", "Contrast", 100.0, 0.0, 500.0, ""),
                f("blend", "Blend With Original", 0.0, 0.0, 100.0, "%"),
            ],
        ),
        video("replicate", "Replicate", vfx::LEGACY, vec![fs("count", "Count", 2.0, (2.0, 16.0), (2.0, 16.0), "", 0)]),
        video(
            "strobe",
            "Strobe Light",
            STYLIZE,
            vec![
                col("color", "Strobe Color", [1.0, 1.0, 1.0, 1.0]),
                f("blend", "Blend With Original", 0.0, 0.0, 100.0, "%"),
                fs("duration", "Strobe Duration (secs)", 0.05, (0.0, 30.0), (0.0, 1.0), "", 2),
                fs("period", "Strobe Period (secs)", 0.5, (0.0, 30.0), (0.0, 2.0), "", 2),
            ],
        ),
        video(
            "noise",
            "Noise",
            NOISE,
            vec![f("amount", "Amount of Noise", 0.0, 0.0, 100.0, "%"), b("color", "Use Color Noise", true), b("clip", "Clipping", true)],
        ),
        video("median", "Median", vfx::OBSOLETE, vec![fs("radius", "Radius", 0.0, (0.0, 100.0), (0.0, 20.0), "", 0)]),
        video(
            "crop",
            "Crop",
            vfx::LEGACY,
            vec![
                f("left", "Left", 0.0, 0.0, 100.0, "%"),
                f("top", "Top", 0.0, 0.0, 100.0, "%"),
                f("right", "Right", 0.0, 0.0, 100.0, "%"),
                f("bottom", "Bottom", 0.0, 0.0, 100.0, "%"),
                b("zoom", "Zoom", false),
                fs("feather", "Edge Feather", 0.0, (0.0, 1000.0), (0.0, 100.0), "", 0),
            ],
        ),
        video("horizontalFlip", "Horizontal Flip", TRANSFORM, vec![]),
        video("verticalFlip", "Vertical Flip", TRANSFORM, vec![]),
        video("edgeFeather", "Edge Feather", vfx::LEGACY, vec![fs("amount", "Amount", 0.0, (0.0, 100.0), (0.0, 100.0), "", 0)]),
        video(
            "transform",
            "Transform",
            TRANSFORM,
            vec![
                pt("origin", "Anchor Point", f64::NAN, f64::NAN),
                pt("position", "Position", f64::NAN, f64::NAN),
                b("uniformScale", "Uniform Scale", true),
                fs("scaleHeight", "Scale Height", 1.0, (0.0, 100.0), (0.0, 6.0), "ratio", 3),
                fs("scaleWidth", "Scale Width", 1.0, (0.0, 100.0), (0.0, 6.0), "ratio", 3),
                f("skew", "Skew", 0.0, -70.0, 70.0, ""),
                ang("skewAxis", "Skew Axis", 0.0),
                ang("rotation", "Rotation", 0.0),
                fs("opacity", "Opacity", 1.0, (0.0, 1.0), (0.0, 1.0), "ratio", 3),
                f("shutterAngle", "Shutter Angle", 0.0, 0.0, 360.0, ""),
            ],
        ),
        video("mirror", "Mirror", DISTORT, vec![pt("center", "Reflection Center", f64::NAN, f64::NAN), ang("angle", "Reflection Angle", 0.0)]),
        video(
            "offset",
            "Offset",
            TRANSFORM,
            vec![pt("shift", "Shift Center To", f64::NAN, f64::NAN), f("blend", "Blend With Original", 0.0, 0.0, 100.0, "%")],
        ),
        video(
            "lensDistortion",
            "Lens Distortion",
            DISTORT,
            vec![
                f("curvature", "Curvature", 0.0, -100.0, 100.0, ""),
                f("vDecentering", "Vertical Decentering", 0.0, -100.0, 100.0, ""),
                f("hDecentering", "Horizontal Decentering", 0.0, -100.0, 100.0, ""),
            ],
        ),
        video(
            "twirl",
            "Twirl",
            DISTORT,
            vec![
                ang("angle", "Angle", 50.0),
                fs("radius", "Twirl Radius", 30.0, (0.0, 100.0), (0.0, 100.0), "", 1),
                pt("center", "Twirl Center", f64::NAN, f64::NAN),
            ],
        ),
        video(
            "waveWarp",
            "Wave Warp",
            DISTORT,
            vec![
                fs("height", "Wave Height", 10.0, (-4000.0, 4000.0), (-100.0, 100.0), "", 0),
                fs("width", "Wave Width", 40.0, (1.0, 4000.0), (1.0, 400.0), "", 0),
                ang("direction", "Direction", 90.0),
                fs("speed", "Wave Speed", 1.0, (-100.0, 100.0), (-10.0, 10.0), "", 1),
                ch("pinning", "Pinning", WAVE_PINNING, 0),
            ],
        ),
        video(
            "basic3d",
            "Basic 3D",
            PERSPECTIVE,
            vec![
                ang("swivel", "Swivel", 0.0),
                ang("tilt", "Tilt", 0.0),
                fs("distance", "Distance to Image", 0.0, (-10000.0, 10000.0), (-100.0, 100.0), "", 1),
            ],
        ),
        video(
            "dropShadow",
            "Drop Shadow",
            PERSPECTIVE,
            vec![
                col("color", "Shadow Color", [0.0, 0.0, 0.0, 1.0]),
                fs("opacity", "Opacity", 0.5, (0.0, 1.0), (0.0, 1.0), "ratio", 3),
                ang("direction", "Direction", 135.0),
                fs("distance", "Distance", 5.0, (0.0, 4000.0), (0.0, 120.0), "", 1),
                fs("softness", "Softness", 0.0, (0.0, 1000.0), (0.0, 250.0), "", 1),
                b("only", "Shadow Only", false),
            ],
        ),
        video(
            "bevelAlpha",
            "Bevel Alpha",
            vfx::OBSOLETE,
            vec![
                fs("thickness", "Edge Thickness", 2.0, (0.0, 200.0), (0.0, 10.0), "", 1),
                ang("angle", "Light Angle", -60.0),
                col("color", "Light Color", [1.0, 1.0, 1.0, 1.0]),
                f("intensity", "Light Intensity", 40.0, 0.0, 100.0, ""),
            ],
        ),
        video(
            "ultraKey",
            "Ultra Key",
            KEYING,
            vec![
                col("keyColor", "Key Color", [0.0, 0.8, 0.2, 1.0]),
                ch("output", "Output", &["Composite", "Alpha Channel", "Color Channel"], 0),
                ch("setting", "Setting", &["Default", "Relaxed", "Aggressive", "Custom"], 0),
                grp(f("transparency", "Transparency", 45.0, 0.0, 100.0, ""), "Matte Generation"),
                grp(f("highlight", "Highlight", 10.0, 0.0, 100.0, ""), "Matte Generation"),
                grp(f("shadow", "Shadow", 50.0, 0.0, 100.0, ""), "Matte Generation"),
                grp(f("tolerance", "Tolerance", 50.0, 0.0, 100.0, ""), "Matte Generation"),
                grp(f("pedestal", "Pedestal", 10.0, 0.0, 100.0, ""), "Matte Generation"),
                grp(f("choke", "Choke", 0.0, 0.0, 100.0, ""), "Matte Cleanup"),
                grp(f("soften", "Soften", 0.0, 0.0, 100.0, ""), "Matte Cleanup"),
                grp(f("spill", "Spill", 50.0, 0.0, 100.0, ""), "Spill Suppression"),
            ],
        ),
        video(
            "trackMatte",
            "Track Matte Key",
            KEYING,
            vec![
                ch("matte", "Matte", &["None", "Video 1", "Video 2", "Video 3", "Video 4"], 0),
                ch("composite", "Composite Using", &["Matte Alpha", "Matte Luma"], 0),
                b("reverse", "Reverse", false),
            ],
        ),
        video(
            "colorKey",
            "Color Key",
            KEYING,
            vec![
                col("color", "Key Color", [0.0, 0.0, 1.0, 1.0]),
                fs("tolerance", "Color Tolerance", 0.0, (0.0, 255.0), (0.0, 255.0), "", 0),
                fs("thin", "Edge Thin", 0.0, (-5.0, 5.0), (-5.0, 5.0), "", 0),
                fs("feather", "Edge Feather", 0.0, (0.0, 50.0), (0.0, 50.0), "", 1),
            ],
        ),
        video("lumaKey", "Luma Key", KEYING, vec![f("threshold", "Threshold", 0.0, 0.0, 100.0, "%"), f("cutoff", "Cutoff", 0.0, 0.0, 100.0, "%")]),
        video(
            "fourColorGradient",
            "4-Color Gradient",
            GENERATE,
            vec![
                col("c1", "Color 1", [1.0, 1.0, 0.0, 1.0]),
                col("c2", "Color 2", [0.0, 1.0, 0.0, 1.0]),
                col("c3", "Color 3", [1.0, 0.0, 1.0, 1.0]),
                col("c4", "Color 4", [0.0, 0.0, 1.0, 1.0]),
                f("blend", "Blend", 100.0, 1.0, 1000.0, ""),
                fs("opacity", "Opacity", 1.0, (0.0, 1.0), (0.0, 1.0), "ratio", 3),
            ],
        ),
        video(
            "ramp",
            "Ramp",
            vfx::LEGACY,
            vec![
                pt("start", "Start of Ramp", f64::NAN, 0.0),
                col("startColor", "Start Color", [0.0, 0.0, 0.0, 1.0]),
                pt("end", "End of Ramp", f64::NAN, f64::NAN),
                col("endColor", "End Color", [1.0, 1.0, 1.0, 1.0]),
                ch("shape", "Ramp Shape", &["Linear Ramp", "Radial Ramp"], 0),
                f("blend", "Blend With Original", 0.0, 0.0, 100.0, "%"),
            ],
        ),
        video(
            "circle",
            "Circle",
            vfx::OBSOLETE,
            vec![
                pt("center", "Center", f64::NAN, f64::NAN),
                fs("radius", "Radius", 75.0, (0.0, 4000.0), (0.0, 400.0), "", 1),
                col("color", "Color", [1.0, 1.0, 1.0, 1.0]),
                fs("opacity", "Opacity", 1.0, (0.0, 1.0), (0.0, 1.0), "ratio", 3),
            ],
        ),
        video(
            "grid",
            "Grid",
            vfx::OBSOLETE,
            vec![
                fs("size", "Width", 60.0, (1.0, 4000.0), (1.0, 400.0), "", 0),
                fs("border", "Border", 2.0, (0.0, 100.0), (0.0, 20.0), "", 1),
                col("color", "Color", [1.0, 1.0, 1.0, 1.0]),
                fs("opacity", "Opacity", 1.0, (0.0, 1.0), (0.0, 1.0), "ratio", 3),
            ],
        ),
        video(
            "lensFlare",
            "Lens Flare",
            vfx::LIGHTS,
            vec![
                pt("center", "Flare Center", f64::NAN, f64::NAN),
                f("brightness", "Flare Brightness", 100.0, 0.0, 300.0, "%"),
                f("blend", "Blend With Original", 0.0, 0.0, 100.0, "%"),
            ],
        ),
        video(
            "timecode",
            "Timecode",
            vfx::OBSOLETE,
            vec![
                pt("position", "Position", f64::NAN, f64::NAN),
                fs("size", "Size", 15.0, (1.0, 100.0), (1.0, 50.0), "%", 1),
                fs("opacity", "Opacity", 1.0, (0.0, 1.0), (0.0, 1.0), "ratio", 3),
            ],
        ),
        video(
            "clipName",
            "Clip Name",
            vfx::OBSOLETE,
            vec![pt("position", "Position", f64::NAN, f64::NAN), fs("size", "Size", 15.0, (1.0, 100.0), (1.0, 50.0), "%", 1)],
        ),
        video("simpleText", "Simple Text", vfx::UTILITY, vec![]),
        // ---- audio effects ----
        // (defined in effect/audio.rs; appended below)
        EffectDef {
            id: "constantPower",
            name: "Constant Power",
            kind: EffectKind::AudioTransition,
            category: A_TRANS,
            params: vec![],
            intrinsic: false,
            accelerated: false,
            float32: true,
            yuv: false,
        },
        EffectDef {
            id: "constantGain",
            name: "Constant Gain",
            kind: EffectKind::AudioTransition,
            category: A_TRANS,
            params: vec![],
            intrinsic: false,
            accelerated: false,
            float32: true,
            yuv: false,
        },
        EffectDef {
            id: "exponentialFade",
            name: "Exponential Fade",
            kind: EffectKind::AudioTransition,
            category: A_TRANS,
            params: vec![],
            intrinsic: false,
            accelerated: false,
            float32: true,
            yuv: false,
        },
    ];
    v.extend(audio::defs());
    v.extend(vfx::defs());
    vfx::extend_core(&mut v);
    v.extend(crate::vtransition::video_transition_defs());
    v.extend(crate::graphic::layer_defs());
    // YUV badge for the colour/intrinsic set
    for e in &mut v {
        if matches!(e.id, "brightnessContrast" | "procAmp" | "crop" | "gaussianBlur" | "tint" | "color") {
            e.yuv = true;
        }
    }
    vfx::apply_badges(&mut v);
    v
}

pub fn effect_defs() -> &'static [EffectDef] {
    static DEFS: OnceLock<Vec<EffectDef>> = OnceLock::new();
    DEFS.get_or_init(build_effects)
}

pub fn find_effect(id: &str) -> Option<&'static EffectDef> {
    effect_defs().iter().find(|e| e.id == id)
}

/// An effect by its id, or by its display name in any ASCII case.
pub fn find_effect_by_name(name: &str) -> Option<&'static EffectDef> {
    // An id exactly (ids are camelCase) beats a display name another effect happens to share
    // (`dynamics` vs Dynamics); a display name matches in any ASCII case.
    find_effect(name).or_else(|| effect_defs().iter().find(|e| e.name.eq_ignore_ascii_case(name)))
}

/// Intrinsic video effects every video track item carries (Motion, Opacity, Time Remapping).
pub fn intrinsic_video() -> Vec<EffectInstance> {
    ["motion", "opacity", "timeRemap"].iter().filter_map(|id| find_effect(id)).map(EffectDef::instance).collect()
}

pub fn intrinsic_audio() -> Vec<EffectInstance> {
    ["volume", "channelVolume", "panner"].iter().filter_map(|id| find_effect(id)).map(EffectDef::instance).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unique_ids_and_defaults() {
        let mut ids = std::collections::HashSet::new();
        for e in effect_defs() {
            assert!(ids.insert(e.id), "duplicate {}", e.id);
            let inst = e.instance();
            assert_eq!(inst.params.len(), e.params.len());
        }
        assert!(effect_defs().len() > 90);
        assert_eq!(find_effect_by_name("Gaussian Blur").unwrap().id, "gaussianBlur");
        assert_eq!(intrinsic_video().len(), 3);
    }
}
