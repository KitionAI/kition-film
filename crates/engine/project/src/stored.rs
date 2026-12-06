//! The JSON forms of the values whose stored shape differs from their Rust shape (kition-sdk
//! `KitModel` M28, M29; `KitLinks` LR-S1). Every other type's JSON follows from its serde
//! attributes: lower camelCase member names and words, a `kind` member naming the shape of a value
//! that has several, no `null` (an unset member is left out). The same JSON is what the `.kfilm`
//! content holds, what commands take and answer and what the editor reads: one value has one
//! JSON form. The interchange formats (EDL, XML, AAF, OTIO) are written from the Rust values, not
//! from this JSON.

use kition_film_media::Generator;
use serde::{Deserialize, Serialize};

use crate::MediaRef;

/// [`MediaRef`] as stored: a file of the workspace is a stored link of kind `media`
/// (`{"kind":"media","target":{"path":"clips/a.mov"}}`, kition-sdk's `kdm.Link`); a generator is
/// `{"kind":"generator","generator":{…}}`.
#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum MediaRefForm {
    /// A link to a file of the workspace, by its path relative to the project.
    Media { target: LinkTarget },
    /// A synthetic source.
    Generator { generator: Generator },
}

/// The target of a stored link: the file's path.
#[derive(Serialize, Deserialize)]
pub struct LinkTarget {
    pub path: String,
}

impl From<MediaRef> for MediaRefForm {
    fn from(media: MediaRef) -> Self {
        match media {
            MediaRef::File { path } => MediaRefForm::Media { target: LinkTarget { path } },
            MediaRef::Generator(generator) => MediaRefForm::Generator { generator },
        }
    }
}

impl From<MediaRefForm> for MediaRef {
    fn from(form: MediaRefForm) -> Self {
        match form {
            MediaRefForm::Media { target } => MediaRef::File { path: target.path },
            MediaRefForm::Generator { generator } => MediaRef::Generator(generator),
        }
    }
}

/// [`crate::ParamValue`] as stored: the shape named by `kind`, its value in named members. A
/// point's coordinate that is "auto" (NaN in the engine) is left out, never `null`.
#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ParamValueForm {
    Float {
        value: f64,
    },
    Point {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        x: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        y: Option<f64>,
    },
    Color {
        rgba: [f32; 4],
    },
    Bool {
        value: bool,
    },
    Choice {
        index: u32,
    },
    /// A text; `text` is left out where the text is kept apart (a `Param` object's `text` field).
    Text {
        #[serde(default)]
        text: String,
    },
    Curve {
        points: Vec<[f64; 2]>,
    },
    Path {
        path: crate::mask::MaskPath,
    },
}

fn coordinate(value: f64) -> Option<f64> {
    (!value.is_nan()).then_some(value)
}

impl From<crate::ParamValue> for ParamValueForm {
    fn from(value: crate::ParamValue) -> Self {
        use crate::ParamValue as V;
        match value {
            V::Float(value) => ParamValueForm::Float { value },
            V::Vec2(point) => ParamValueForm::Point { x: coordinate(point.x), y: coordinate(point.y) },
            V::Color(rgba) => ParamValueForm::Color { rgba },
            V::Bool(value) => ParamValueForm::Bool { value },
            V::Choice(index) => ParamValueForm::Choice { index },
            V::Text(text) => ParamValueForm::Text { text },
            V::Curve(points) => ParamValueForm::Curve { points },
            V::Path(path) => ParamValueForm::Path { path },
        }
    }
}

impl From<ParamValueForm> for crate::ParamValue {
    fn from(form: ParamValueForm) -> Self {
        use crate::ParamValue as V;
        match form {
            ParamValueForm::Float { value } => V::Float(value),
            ParamValueForm::Point { x, y } => V::Vec2(kition_film_geom::Vec2::new(x.unwrap_or(f64::NAN), y.unwrap_or(f64::NAN))),
            ParamValueForm::Color { rgba } => V::Color(rgba),
            ParamValueForm::Bool { value } => V::Bool(value),
            ParamValueForm::Choice { index } => V::Choice(index),
            ParamValueForm::Text { text } => V::Text(text),
            ParamValueForm::Curve { points } => V::Curve(points),
            ParamValueForm::Path { path } => V::Path(path),
        }
    }
}

/// [`crate::PinTarget`] as stored.
#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum PinTargetForm {
    Frame,
    Layer { layer: u64 },
}

impl From<crate::PinTarget> for PinTargetForm {
    fn from(target: crate::PinTarget) -> Self {
        match target {
            crate::PinTarget::Frame => PinTargetForm::Frame,
            crate::PinTarget::Layer(layer) => PinTargetForm::Layer { layer },
        }
    }
}

impl From<PinTargetForm> for crate::PinTarget {
    fn from(form: PinTargetForm) -> Self {
        match form {
            PinTargetForm::Frame => crate::PinTarget::Frame,
            PinTargetForm::Layer { layer } => crate::PinTarget::Layer(layer),
        }
    }
}

/// [`crate::BinEntry`] as stored.
#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum BinEntryForm {
    Item { item: crate::ItemId },
    Bin(crate::Bin),
}

impl From<crate::BinEntry> for BinEntryForm {
    fn from(entry: crate::BinEntry) -> Self {
        match entry {
            crate::BinEntry::Item(item) => BinEntryForm::Item { item },
            crate::BinEntry::Bin(bin) => BinEntryForm::Bin(bin),
        }
    }
}

impl From<BinEntryForm> for crate::BinEntry {
    fn from(form: BinEntryForm) -> Self {
        match form {
            BinEntryForm::Item { item } => crate::BinEntry::Item(item),
            BinEntryForm::Bin(bin) => crate::BinEntry::Bin(bin),
        }
    }
}

/// A [`crate::Param`] the engine keeps in percent (0..100, a mask's opacity), stored as a fraction
/// (`KitModel` M29: 1 is 100%): its value and every keyframe's value, when they are numbers, are
/// divided by 100 when written and multiplied by 100 when read, rounded to 1e-9 percent so a value
/// written and read back is the number the engine held.
pub mod percent_param {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    use crate::{Param, ParamValue};

    fn scaled(param: &Param, by: impl Fn(f64) -> f64) -> Param {
        let mut param = param.clone();
        param.map_values(|value| match value {
            ParamValue::Float(number) => ParamValue::Float(by(number)),
            other => other,
        });
        param
    }

    pub fn serialize<S: Serializer>(param: &Param, serializer: S) -> Result<S::Ok, S::Error> {
        scaled(param, |percent| percent / 100.0).serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Param, D::Error> {
        let param = Param::deserialize(deserializer)?;
        Ok(scaled(&param, |fraction| (fraction * 100.0 * 1e9).round() / 1e9))
    }
}
