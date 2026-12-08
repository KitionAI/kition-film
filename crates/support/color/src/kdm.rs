//! Colours as a project stores them, commands take them and reads answer them: kition-sdk's shared
//! `kdm.Color` (`kition_kdm::color`). A film colour is RGB in the project's working colour space
//! with `alpha` (0 to 1) when it is not opaque. A colour on the 8-bit grid (each channel 0 to 1 and a
//! whole number of 255ths) is `{"rgb":"#RRGGBB"}`; any other (a channel between the grid's steps, above
//! 1 or below 0, as a 16 or 32 bpc project keeps) is `{"rgbFloat":[r, g, b]}`, kept as it is. A grey
//! level (`{"gray": 0.5}`) and a named colour (`{"preset":"red"}`) are taken too and kept as their RGB.
//! Expressions and scripts see the same colour as `[r, g, b, a]`, converted where they read and write it.

pub use kition_kdm::color::Color as KdmColor;
use kition_kdm::color::{ColorBase, Rgb, preset_rgb};
use serde::Deserialize;

/// A channel 0 to 1 on the 8 bits `#RRGGBB` holds (clamped).
pub fn channel(v: f32) -> u8 {
    let v = if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 };
    (v * 255.0).round() as u8
}

/// The 8-bit step a channel is on, if it is on one (0 to 1, a whole number of 255ths, within what a
/// 32-bit float holds).
fn on_grid(v: f64) -> Option<u8> {
    if !(0.0..=1.0).contains(&v) {
        return None;
    }
    let step = (v * 255.0).round();
    ((v - step / 255.0).abs() <= 1e-6).then_some(step as u8)
}

/// A 32-bit channel as the shortest decimal that reads back as the same 32-bit value (so 0.3 is
/// written 0.3, not 0.30000001192092896).
fn wide(v: f32) -> f64 {
    if !v.is_finite() {
        return 0.0;
    }
    format!("{v}").parse().unwrap_or(f64::from(v))
}

/// Straight RGBA as `kdm.Color`: `rgb` on the 8-bit grid, `rgbFloat` otherwise, `alpha` when below 1.
pub fn to_kdm64(c: [f64; 4]) -> KdmColor {
    let finite = |v: f64| if v.is_finite() { v } else { 0.0 };
    let [r, g, b] = [finite(c[0]), finite(c[1]), finite(c[2])];
    let colour = match (on_grid(r), on_grid(g), on_grid(b)) {
        (Some(r), Some(g), Some(b)) => KdmColor::rgb(Rgb(r, g, b)),
        _ => KdmColor::rgb_float(r, g, b),
    };
    let a = if c[3].is_finite() { c[3].clamp(0.0, 1.0) } else { 1.0 };
    colour.with_alpha(a)
}

/// [`to_kdm64`] for a 32-bit colour.
pub fn to_kdm(c: [f32; 4]) -> KdmColor {
    to_kdm64(c.map(wide))
}

/// The straight RGBA a `kdm.Color` names, or why a film colour cannot be it: an RGB, floating-point
/// RGB, grey or named colour with an opacity, without transforms.
pub fn from_kdm64(c: &KdmColor) -> Result<[f64; 4], String> {
    if !c.mods.is_empty() {
        return Err("a colour has no `mods` here".into());
    }
    let unit = |v: u8| f64::from(v) / 255.0;
    let [r, g, b] = match &c.base {
        ColorBase::Rgb(rgb) => [unit(rgb.0), unit(rgb.1), unit(rgb.2)],
        ColorBase::RgbFloat(rgb) => *rgb,
        ColorBase::Gray(level) => [*level; 3],
        ColorBase::Preset(name) => {
            let rgb = preset_rgb(name).ok_or_else(|| format!("`{name}` is not a named colour"))?;
            [unit(rgb.0), unit(rgb.1), unit(rgb.2)]
        }
        _ => {
            return Err("a colour is `{\"rgb\": \"#RRGGBB\"}` or `{\"rgbFloat\": [r, g, b]}` (with `alpha` 0 to 1 when not opaque), `{\"gray\": level}` or `{\"preset\": name}`".into());
        }
    };
    Ok([r, g, b, c.opacity()])
}

/// [`from_kdm64`] for a 32-bit colour.
pub fn from_kdm(c: &KdmColor) -> Result<[f32; 4], String> {
    from_kdm64(c).map(|c| c.map(|v| v as f32))
}

/// The colour a project keeps for `c`: what saving and opening it gives back (an 8-bit colour as its
/// step, the opacity on `kdm.Color`'s grid).
pub fn stored(c: [f32; 4]) -> [f32; 4] {
    from_kdm(&to_kdm(c)).unwrap_or(c)
}

/// A 32-bit colour as the 64-bit colour a project keeps for it (a property's value): what saving
/// and opening it gives back, so a value set from a 32-bit colour equals the one read back (an
/// 8-bit colour as its exact step, another as the shortest decimal of its 32-bit value).
pub fn stored64(c: [f32; 4]) -> [f64; 4] {
    from_kdm64(&to_kdm(c)).unwrap_or(c.map(f64::from))
}

/// [`stored`] for an opaque colour.
pub fn stored_rgb(c: [f32; 3]) -> [f32; 3] {
    let [r, g, b, _] = stored([c[0], c[1], c[2], 1.0]);
    [r, g, b]
}

/// A colour parameter: a `kdm.Color` JSON value.
pub fn param64(v: &serde_json::Value) -> Result<[f64; 4], String> {
    let c = KdmColor::deserialize(v)
        .map_err(|e| format!("a colour is a kdm.Color (`{{\"rgb\": \"#RRGGBB\"}}` or `{{\"rgbFloat\": [r, g, b]}}`): {e}"))?;
    from_kdm64(&c)
}

/// [`param64`] for a 32-bit colour.
pub fn param(v: &serde_json::Value) -> Result<[f32; 4], String> {
    param64(v).map(|c| c.map(|v| v as f32))
}

/// An opaque colour parameter: a `kdm.Color` without `alpha`.
pub fn param_rgb(v: &serde_json::Value) -> Result<[f32; 3], String> {
    let [r, g, b, a] = param(v)?;
    if a < 1.0 {
        return Err("this colour is opaque: it has no `alpha`".into());
    }
    Ok([r, g, b])
}

/// A colour as reads answer it: `kdm.Color` JSON.
pub fn json(c: [f32; 4]) -> serde_json::Value {
    serde_json::to_value(to_kdm(c)).unwrap_or_default()
}

/// [`json`] for a 64-bit colour.
pub fn json64(c: [f64; 4]) -> serde_json::Value {
    serde_json::to_value(to_kdm64(c)).unwrap_or_default()
}

/// [`json`] for an opaque colour.
pub fn json_rgb(c: [f32; 3]) -> serde_json::Value {
    json([c[0], c[1], c[2], 1.0])
}

/// A colour as expressions and scripts write it, `[r, g, b]` or `[r, g, b, a]`, as `kdm.Color` JSON
/// (`None` when it is not such an array).
pub fn json_from_array(v: &serde_json::Value) -> Option<serde_json::Value> {
    let a = v.as_array()?;
    if !(3..=4).contains(&a.len()) {
        return None;
    }
    let n: Vec<f64> = a.iter().map(serde_json::Value::as_f64).collect::<Option<_>>()?;
    Some(json64([n[0], n[1], n[2], n.get(3).copied().unwrap_or(1.0)]))
}

/// A `kdm.Color` JSON value as expressions and scripts read it, `[r, g, b, a]` (`None` when it is
/// not a colour).
pub fn array_from_json(v: &serde_json::Value) -> Option<serde_json::Value> {
    param64(v).ok().map(|c| serde_json::json!(c))
}

/// `#[serde(with = "kition_film_color::kdm::rgb")]` for an opaque `[f32; 3]` colour stored as `kdm.Color`.
pub mod rgb {
    use super::{KdmColor, from_kdm, to_kdm};
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(c: &[f32; 3], s: S) -> Result<S::Ok, S::Error> {
        to_kdm([c[0], c[1], c[2], 1.0]).serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<[f32; 3], D::Error> {
        let c = KdmColor::deserialize(d)?;
        let [r, g, b, a] = from_kdm(&c).map_err(serde::de::Error::custom)?;
        if a < 1.0 {
            return Err(serde::de::Error::custom("this colour is opaque: it has no `alpha`"));
        }
        Ok([r, g, b])
    }
}

/// `#[serde(with = "kition_film_color::kdm::rgb8")]` for an opaque `[u8; 3]` colour stored as `kdm.Color`.
pub mod rgb8 {
    use super::{KdmColor, Rgb, channel, rgb};
    use serde::{Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(c: &[u8; 3], s: S) -> Result<S::Ok, S::Error> {
        KdmColor::rgb(Rgb(c[0], c[1], c[2])).serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<[u8; 3], D::Error> {
        let [r, g, b] = rgb::deserialize(d)?;
        Ok([channel(r), channel(g), channel(b)])
    }
}

/// `#[serde(with = "kition_film_color::kdm::rgba")]` for a straight `[f64; 4]` colour stored as `kdm.Color`.
pub mod rgba {
    use super::{KdmColor, from_kdm64, to_kdm64};
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(c: &[f64; 4], s: S) -> Result<S::Ok, S::Error> {
        to_kdm64(*c).serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<[f64; 4], D::Error> {
        let c = KdmColor::deserialize(d)?;
        from_kdm64(&c).map_err(serde::de::Error::custom)
    }
}

/// `#[serde(with = "kition_film_color::kdm::rgb64")]` for an opaque `[f64; 3]` colour stored as `kdm.Color`.
pub mod rgb64 {
    use super::{KdmColor, from_kdm64, to_kdm64};
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(c: &[f64; 3], s: S) -> Result<S::Ok, S::Error> {
        to_kdm64([c[0], c[1], c[2], 1.0]).serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<[f64; 3], D::Error> {
        let c = KdmColor::deserialize(d)?;
        let [r, g, b, a] = from_kdm64(&c).map_err(serde::de::Error::custom)?;
        if a < 1.0 {
            return Err(serde::de::Error::custom("this colour is opaque: it has no `alpha`"));
        }
        Ok([r, g, b])
    }
}

/// `#[serde(with = "kition_film_color::kdm::rgba32")]` for a straight `[f32; 4]` colour stored as `kdm.Color`.
pub mod rgba32 {
    use super::{KdmColor, from_kdm, to_kdm};
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(c: &[f32; 4], s: S) -> Result<S::Ok, S::Error> {
        to_kdm(*c).serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<[f32; 4], D::Error> {
        let c = KdmColor::deserialize(d)?;
        from_kdm(&c).map_err(serde::de::Error::custom)
    }
}

/// `#[serde(with = "kition_film_color::kdm::opt_rgba32", default)]` for an optional straight
/// `[f32; 4]` colour stored as `kdm.Color` (left out when absent, with `skip_serializing_if`).
pub mod opt_rgba32 {
    use super::{KdmColor, from_kdm, to_kdm};
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(c: &Option<[f32; 4]>, s: S) -> Result<S::Ok, S::Error> {
        c.map(to_kdm).serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<[f32; 4]>, D::Error> {
        Option::<KdmColor>::deserialize(d)?.map(|c| from_kdm(&c).map_err(serde::de::Error::custom)).transpose()
    }
}

/// An 8-bit straight colour (`[r, g, b, a]`, each 0 to 255) as `kdm.Color`: `rgb`, with `alpha`
/// (`a / 255`) when it is not opaque.
pub fn to_kdm8(c: [u8; 4]) -> KdmColor {
    KdmColor::rgb(Rgb(c[0], c[1], c[2])).with_alpha(f64::from(c[3]) / 255.0)
}

/// The 8-bit straight colour a `kdm.Color` names (each channel and the opacity to the nearest
/// 255th), or why a film colour cannot be it.
pub fn from_kdm8(c: &KdmColor) -> Result<[u8; 4], String> {
    let [r, g, b, a] = from_kdm64(c)?;
    let step = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    Ok([step(r), step(g), step(b), step(a)])
}

/// An 8-bit colour parameter: a `kdm.Color` JSON value.
pub fn param8(v: &serde_json::Value) -> Result<[u8; 4], String> {
    let c = KdmColor::deserialize(v)
        .map_err(|e| format!("a colour is a kdm.Color (`{{\"rgb\": \"#RRGGBB\"}}`, with `alpha` 0 to 1 when not opaque): {e}"))?;
    from_kdm8(&c)
}

/// An 8-bit colour as reads answer it: `kdm.Color` JSON.
pub fn json8(c: [u8; 4]) -> serde_json::Value {
    serde_json::to_value(to_kdm8(c)).unwrap_or_default()
}

/// `#[serde(with = "kition_film_color::kdm::rgba8")]` for an 8-bit straight `[u8; 4]` colour stored
/// as `kdm.Color`.
pub mod rgba8 {
    use super::{KdmColor, from_kdm8, to_kdm8};
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(c: &[u8; 4], s: S) -> Result<S::Ok, S::Error> {
        to_kdm8(*c).serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<[u8; 4], D::Error> {
        let c = KdmColor::deserialize(d)?;
        from_kdm8(&c).map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn colours_are_the_shared_kdm_colour() {
        assert_eq!(json([1.0, 0.0, 0.0, 1.0]), json!({"rgb": "#FF0000"}));
        assert_eq!(json([0.0, 0.0, 1.0, 0.5]), json!({"rgb": "#0000FF", "alpha": 0.5}));
        assert_eq!(param(&json!({"rgb": "#FF0000"})), Ok([1.0, 0.0, 0.0, 1.0]));
        assert_eq!(param(&json!({"preset": "white"})), Ok([1.0, 1.0, 1.0, 1.0]));
        assert!(param(&json!("#ff0000")).is_err(), "a bare hex string is not a kdm.Color");
        assert!(param(&json!([1, 0, 0])).is_err(), "an array is not a kdm.Color");
        assert!(param(&json!({"theme": "accent1"})).is_err(), "a film colour has no theme");
        assert!(param_rgb(&json!({"rgb": "#FF0000", "alpha": 0.5})).is_err());
        // A colour off the 8-bit grid, above 1 or below 0 is rgbFloat, kept as it is.
        assert_eq!(json([0.5, 0.25, 1.0, 1.0]), json!({"rgbFloat": [0.5, 0.25, 1.0]}));
        assert_eq!(json([0.3, 1.5, -0.25, 0.5]), json!({"rgbFloat": [0.3, 1.5, -0.25], "alpha": 0.5}));
        assert_eq!(param(&json!({"rgbFloat": [1.5, 1.25, 0.75]})), Ok([1.5, 1.25, 0.75, 1.0]));
        assert_eq!(param(&json!({"gray": 0.5})), Ok([0.5, 0.5, 0.5, 1.0]));
        assert_eq!(json_from_array(&json!([1, 0, 0])), Some(json!({"rgb": "#FF0000"})));
        assert_eq!(array_from_json(&json!({"rgb": "#FF0000", "alpha": 0.5})), Some(json!([1.0, 0.0, 0.0, 0.5])));
        let s = stored_rgb([0.5, 0.25, 1.0]);
        assert_eq!(s, [0.5, 0.25, 1.0]);
        let s = stored_rgb([128.0 / 255.0, 64.0 / 255.0, 1.0]);
        assert_eq!(json_rgb(s), json!({"rgb": "#8040FF"}));
        assert_eq!(param_rgb(&json_rgb(s)), Ok(s));
    }

    #[test]
    fn an_8_bit_colour_reads_back_as_written() {
        assert_eq!(json8([0, 0, 0, 191]), json!({"rgb": "#000000", "alpha": 0.74902}));
        assert_eq!(json8([255, 214, 10, 255]), json!({"rgb": "#FFD60A"}));
        for c in (0..=255).map(|a| [12, 34, 56, a]).chain([[0, 0, 0, 191], [255, 214, 10, 255]]) {
            assert_eq!(param8(&json8(c)), Ok(c));
        }
        assert!(param8(&json!("#ffffff")).is_err(), "a bare hex string is not a kdm.Color");
    }
}
