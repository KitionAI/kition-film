//! The JSON forms of the values whose stored shape differs from their Rust shape (kition-sdk
//! `KitModel` M28, M29; `KitLinks` LR-S1). Every other type's JSON follows from its serde
//! attributes: lower camelCase member names and words, a `kind` member naming the shape of a value
//! that has several, no `null` (an unset member is left out). The same JSON is what the `.kfilm`
//! content holds, what commands take and answer and what the editor reads: one value has one
//! JSON form. The interchange formats (EDL, XML, AAF, OTIO) are written from the Rust values, not
//! from this JSON.

use kition_media_source::Generator;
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
        #[serde(with = "kition_media_color::kdm::rgba32")]
        value: [f32; 4],
    },
    Bool {
        value: bool,
    },
    /// The engine's form of a choice, by the option's index. Stored and read JSON names the
    /// option's word instead (`{"kind":"choice","value":"screen"}`): [`crate::stored_value`] and
    /// [`crate::value_from_stored`] map the two through the parameter's definition.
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
            V::Color(value) => ParamValueForm::Color { value },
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
            ParamValueForm::Color { value } => V::Color(value),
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

/// A pixel aspect ratio `(numerator, denominator)` as stored: `{"numerator": 10, "denominator": 11}`,
/// a pixel's width over its height.
pub mod aspect_ratio {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    /// Film 0.2.4 and earlier stored `{"num": n, "den": d}`, which still reads.
    #[derive(Serialize, Deserialize)]
    struct AspectRatio {
        #[serde(alias = "num")]
        numerator: u32,
        #[serde(alias = "den")]
        denominator: u32,
    }

    pub fn serialize<S: Serializer>(value: &(u32, u32), s: S) -> Result<S::Ok, S::Error> {
        AspectRatio { numerator: value.0, denominator: value.1 }.serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<(u32, u32), D::Error> {
        let AspectRatio { numerator, denominator } = AspectRatio::deserialize(d)?;
        Ok((numerator, denominator))
    }

    /// The same for an optional value (left out when it is `None`).
    pub mod optional {
        use serde::{Deserialize, Deserializer, Serializer};

        pub fn serialize<S: Serializer>(value: &Option<(u32, u32)>, s: S) -> Result<S::Ok, S::Error> {
            match value {
                Some(value) => super::serialize(value, s),
                None => s.serialize_none(),
            }
        }

        pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<(u32, u32)>, D::Error> {
            Ok(Option::<super::AspectRatio>::deserialize(d)?.map(|r| (r.numerator, r.denominator)))
        }
    }
}

/// A frame rate as stored: `kdm.FrameRate`, `{"numerator": 30000, "denominator": 1001}`. Film 0.2.5
/// and earlier stored `{"num": 30000, "den": 1001}`, which still reads.
pub mod frame_rate {
    use kition_media_time::FrameRate;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    #[derive(Deserialize)]
    struct Stored {
        #[serde(alias = "num")]
        numerator: i64,
        #[serde(alias = "den")]
        denominator: i64,
    }

    impl From<Stored> for FrameRate {
        fn from(Stored { numerator, denominator }: Stored) -> Self {
            FrameRate { num: numerator, den: denominator }
        }
    }

    pub fn serialize<S: Serializer>(value: &FrameRate, s: S) -> Result<S::Ok, S::Error> {
        value.serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<FrameRate, D::Error> {
        Ok(Stored::deserialize(d)?.into())
    }

    /// The same for an optional value (left out when it is `None`).
    pub mod optional {
        use kition_media_time::FrameRate;
        use serde::{Deserialize, Deserializer, Serialize, Serializer};

        pub fn serialize<S: Serializer>(value: &Option<FrameRate>, s: S) -> Result<S::Ok, S::Error> {
            value.serialize(s)
        }

        pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<FrameRate>, D::Error> {
            Ok(Option::<super::Stored>::deserialize(d)?.map(FrameRate::from))
        }
    }
}

/// A margin `(horizontal, vertical)` as stored: `{"horizontal": 0.1, "vertical": 0.1}`, each a ratio
/// of the frame from 0 to 0.5. Film 0.2.4 and earlier stored percent (`{"horizontal": 10,
/// "vertical": 10}`): a margin with a member above 0.5, which no ratio is, reads as percent.
pub mod margin {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    #[derive(Serialize, Deserialize)]
    struct Margin {
        horizontal: f64,
        vertical: f64,
    }

    pub fn serialize<S: Serializer>(value: &(f64, f64), s: S) -> Result<S::Ok, S::Error> {
        Margin { horizontal: value.0, vertical: value.1 }.serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<(f64, f64), D::Error> {
        let Margin { horizontal, vertical } = Margin::deserialize(d)?;
        let scale = if horizontal > 0.5 || vertical > 0.5 { 100.0 } else { 1.0 };
        Ok((horizontal / scale, vertical / scale))
    }
}

/// Four distances `[left, top, right, bottom]` as stored: `{"left": 0, "top": 0, "right": 0,
/// "bottom": 0}`.
pub mod edges {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    #[derive(Serialize, Deserialize)]
    struct Edges {
        left: f64,
        top: f64,
        right: f64,
        bottom: f64,
    }

    pub fn serialize<S: Serializer>(value: &[f64; 4], s: S) -> Result<S::Ok, S::Error> {
        let [left, top, right, bottom] = *value;
        Edges { left, top, right, bottom }.serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<[f64; 4], D::Error> {
        let Edges { left, top, right, bottom } = Edges::deserialize(d)?;
        Ok([left, top, right, bottom])
    }
}

/// A media file's [`MediaInfo`](kition_media_source::MediaInfo) as stored: as its serde form, with
/// the video stream's pixel aspect ratio `par` as [`aspect_ratio`] writes it.
pub mod media_info {
    use kition_media_source::MediaInfo;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use serde_json::{Value, json};

    fn par_mut(value: &mut Value) -> Option<&mut Value> {
        value.get_mut("video")?.get_mut("par")
    }

    /// `info` as stored, and as every command that answers it gives it.
    pub fn to_json(info: &MediaInfo) -> Result<Value, serde_json::Error> {
        let mut value = serde_json::to_value(info)?;
        if let Some(par) = par_mut(&mut value)
            && let Some([numerator, denominator]) = par.as_array().and_then(|pair| <&[Value; 2]>::try_from(pair.as_slice()).ok()).cloned()
        {
            *par = json!({ "numerator": numerator, "denominator": denominator });
        }
        Ok(value)
    }

    pub fn serialize<S: Serializer>(info: &MediaInfo, s: S) -> Result<S::Ok, S::Error> {
        to_json(info).map_err(serde::ser::Error::custom)?.serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<MediaInfo, D::Error> {
        let mut value = Value::deserialize(d)?;
        if let Some(par) = par_mut(&mut value) {
            let pair = match par {
                Value::Object(members) => {
                    match (members.get("numerator").or(members.get("num")), members.get("denominator").or(members.get("den")), members.len()) {
                        (Some(numerator), Some(denominator), 2) => json!([numerator, denominator]),
                        _ => return Err(serde::de::Error::custom("a pixel aspect ratio is {\"numerator\": n, \"denominator\": d}")),
                    }
                }
                _ => return Err(serde::de::Error::custom("a pixel aspect ratio is {\"numerator\": n, \"denominator\": d}")),
            };
            *par = pair;
        }
        if let Some(rate) = value.get_mut("video").and_then(|video| video.get_mut("frameRate")) {
            let read = super::frame_rate::deserialize(rate.take()).map_err(serde::de::Error::custom)?;
            *rate = serde_json::to_value(read).map_err(serde::de::Error::custom)?;
        }
        serde_json::from_value(value).map_err(serde::de::Error::custom)
    }
}
