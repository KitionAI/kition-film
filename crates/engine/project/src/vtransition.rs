//! Video transition definitions: the Effects-panel folders (84 transitions in 10 folders, plus
//! the Legacy folder) and each transition's Effect Controls parameters.
//!
//! Transition parameters are not animatable. Pixel implementations live in
//! `kition-film-render` (`transitions`), looked up by id. Ids are stable: projects reference
//! transitions by id, so an id is never renamed (a few modern transitions reuse the id of the
//! transition they replaced, e.g. `push`, `clockWipe`, `pagePeel`; the old behaviour lives on
//! under a `*Legacy` id).

use crate::effect::{EffectDef, EffectKind, ParamDef, ang, b, ch, col, fs, pt};

/// Top-level Effects panel folders, in panel order.
pub const EFFECT_TOP_FOLDERS: &[&str] =
    &["Presets", "Color Presets", "Audio Effects", "Audio Transitions", "Video Effects", "Video Transitions", "Legacy"];

/// The ten `Video Transitions` sub-folders, in panel order.
pub const VIDEO_TRANSITION_FOLDERS: &[&str] =
    &["Animation", "Dissolve", "Grunge & Distort", "Immersive Video", "Lights & Blurs", "Slide", "Smart Tools", "Text", "Transformers", "Wipe"];

/// Category of the legacy transitions (`Legacy > Video Transitions`).
pub const LEGACY_VIDEO_TRANSITIONS: &[&str] = &["Legacy", "Video Transitions"];
/// Category of the Obsolete transitions: current transitions that `effect.list` lists and
/// `sequence.applyVideoTransition` applies, but that the Effects panel does not show.
pub const OBSOLETE_VIDEO_TRANSITIONS: &[&str] = &["Obsolete", "Video Transitions"];

const ANIMATION: &[&str] = &["Video Transitions", "Animation"];
const DISSOLVE: &[&str] = &["Video Transitions", "Dissolve"];
const GRUNGE: &[&str] = &["Video Transitions", "Grunge & Distort"];
const IMMERSIVE: &[&str] = &["Video Transitions", "Immersive Video"];
const LIGHTS: &[&str] = &["Video Transitions", "Lights & Blurs"];
const SLIDE: &[&str] = &["Video Transitions", "Slide"];
const SMART: &[&str] = &["Video Transitions", "Smart Tools"];
const TEXT: &[&str] = &["Video Transitions", "Text"];
const TRANSFORMERS: &[&str] = &["Video Transitions", "Transformers"];
const WIPE: &[&str] = &["Video Transitions", "Wipe"];

/// Direction choices (index 3, "From West", moves left → right).
pub const DIR_OPTS: &[&str] = &["From North", "From East", "From South", "From West"];
pub const AA_OPTS: &[&str] = &["Off", "Low", "Medium", "High"];
pub const AXIS_OPTS: &[&str] = &["Horizontal", "Vertical"];
pub const CORNER_OPTS: &[&str] = &["Top Left", "Top Right", "Bottom Right", "Bottom Left"];
pub const SHAPE_OPTS: &[&str] = &["Circle", "Square", "Diamond", "Star", "Heart", "Triangle", "Hexagon"];
pub const SPIN_OPTS: &[&str] = &["Clockwise", "Counter-clockwise"];
pub const ORDER_OPTS: &[&str] = &["Random", "Left to Right", "Center Out"];

/// Not animatable (transition parameters have no stopwatch).
fn fixed(mut p: ParamDef) -> ParamDef {
    p.animatable = false;
    p
}
fn num(id: &'static str, label: &'static str, def: f64, max: f64, unit: &'static str) -> ParamDef {
    fixed(fs(id, label, def, (0.0, max), (0.0, max), unit, 1))
}
fn range(id: &'static str, label: &'static str, def: f64, min: f64, max: f64, unit: &'static str) -> ParamDef {
    fixed(fs(id, label, def, (min, max), (min, max), unit, 0))
}
fn colour(id: &'static str, label: &'static str, c: [f32; 4]) -> ParamDef {
    fixed(col(id, label, c))
}
fn angle(id: &'static str, label: &'static str, def: f64) -> ParamDef {
    fixed(ang(id, label, def))
}
fn centre() -> ParamDef {
    fixed(pt("center", "Center", f64::NAN, f64::NAN))
}
fn direction() -> ParamDef {
    ch("direction", "Direction", DIR_OPTS, 3)
}
fn motion_blur() -> ParamDef {
    num("motionBlur", "Motion Blur", 50.0, 100.0, "%")
}
fn seed() -> ParamDef {
    range("seed", "Random Seed", 1.0, 0.0, 9999.0, "")
}
fn amount(def: f64) -> ParamDef {
    num("amount", "Amount", def, 100.0, "%")
}
fn feather(def: f64) -> ParamDef {
    fixed(fs("feather", "Feather", def, (0.0, 2000.0), (0.0, 500.0), "px", 0))
}
/// Border Width / Border Color / Anti-aliasing Quality (the wipe and iris controls).
fn border() -> [ParamDef; 3] {
    [
        num("borderWidth", "Border Width", 0.0, 200.0, "px"),
        colour("borderColor", "Border Color", [0.0, 0.0, 0.0, 1.0]),
        ch("antialias", "Anti-aliasing Quality", AA_OPTS, 1),
    ]
}

#[derive(Clone, Copy)]
enum Badges {
    /// Accelerated + 32-bit (every modern transition).
    A32,
    /// Accelerated only.
    A,
    /// Accelerated + YUV.
    AYuv,
    /// Accelerated + 32-bit + YUV.
    A32Yuv,
}

fn tr(id: &'static str, name: &'static str, cat: &'static [&'static str], badges: Badges, params: Vec<ParamDef>) -> EffectDef {
    let (float32, yuv) = match badges {
        Badges::A32 => (true, false),
        Badges::A => (false, false),
        Badges::AYuv => (false, true),
        Badges::A32Yuv => (true, true),
    };
    EffectDef { id, name, kind: EffectKind::VideoTransition, category: cat, params, intrinsic: false, accelerated: true, float32, yuv }
}

fn with(mut v: Vec<ParamDef>, extra: impl IntoIterator<Item = ParamDef>) -> Vec<ParamDef> {
    v.extend(extra);
    v
}

pub(crate) fn video_transition_defs() -> Vec<EffectDef> {
    use Badges::*;
    let m = A32;
    vec![
        // ---- Animation ----
        tr("blockMotion", "Block Motion", ANIMATION, m, vec![direction(), range("blocks", "Blocks", 6.0, 2.0, 32.0, ""), motion_blur()]),
        tr("flipMotion", "Flip Motion", ANIMATION, m, vec![direction(), num("perspective", "Perspective", 50.0, 100.0, "%"), motion_blur()]),
        tr("foldMotion", "Fold Motion", ANIMATION, m, vec![direction(), num("perspective", "Perspective", 50.0, 100.0, "%")]),
        tr("popMotion", "Pop Motion", ANIMATION, m, vec![range("overshoot", "Overshoot", 20.0, 0.0, 100.0, "%"), motion_blur()]),
        tr("pullMotion", "Pull Motion", ANIMATION, m, vec![direction(), motion_blur()]),
        tr(
            "spinMotion",
            "Spin Motion",
            ANIMATION,
            m,
            vec![range("rotation", "Rotation", 360.0, 0.0, 1440.0, "°"), ch("spin", "Spin Direction", SPIN_OPTS, 0), motion_blur()],
        ),
        tr("springMotion", "Spring Motion", ANIMATION, m, vec![direction(), range("bounce", "Bounce", 40.0, 0.0, 100.0, "%"), motion_blur()]),
        tr("travelMotion", "Travel Motion", ANIMATION, m, vec![direction(), range("zoom", "Zoom Out", 40.0, 0.0, 90.0, "%"), motion_blur()]),
        // ---- Dissolve ----
        tr("additiveDissolve", "Additive Dissolve", DISSOLVE, m, vec![]),
        tr("blurDissolve", "Blur Dissolve", DISSOLVE, m, vec![num("blur", "Blur", 40.0, 400.0, "px")]),
        tr(
            "burnAlpha",
            "Burn Alpha",
            DISSOLVE,
            m,
            vec![colour("burnColor", "Burn Color", [1.0, 0.45, 0.1, 1.0]), num("softness", "Softness", 25.0, 100.0, "%"), seed()],
        ),
        tr("crossDissolve", "Cross Dissolve", DISSOLVE, m, vec![]),
        tr("dipToBlack", "Dip to Black", DISSOLVE, m, vec![]),
        tr("dipToColor", "Dip to Color", DISSOLVE, m, vec![colour("color", "Color", [0.85, 0.2, 0.2, 1.0]), num("hold", "Hold", 0.0, 90.0, "%")]),
        tr("dipToWhite", "Dip to White", DISSOLVE, m, vec![]),
        tr("filmDissolve", "Film Dissolve", DISSOLVE, m, vec![]),
        tr(
            "lumaFade",
            "Luma Fade",
            DISSOLVE,
            m,
            vec![
                ch("source", "Luma Source", &["Outgoing", "Incoming"], 0),
                num("softness", "Softness", 20.0, 100.0, "%"),
                b("invert", "Invert", false),
            ],
        ),
        tr("morphCut", "Morph Cut", DISSOLVE, m, vec![]),
        tr(
            "mosaicTransition",
            "Mosaic",
            DISSOLVE,
            m,
            vec![num("blockSize", "Maximum Block Size", 64.0, 400.0, "px"), b("dissolve", "Dissolve Blocks", true)],
        ),
        // ---- Grunge & Distort ----
        tr("chaos", "Chaos", GRUNGE, m, vec![amount(60.0), seed()]),
        tr("earthquake", "Earthquake", GRUNGE, m, vec![num("shake", "Shake", 40.0, 400.0, "px"), seed(), motion_blur()]),
        tr("flicker", "Flicker", GRUNGE, m, vec![range("flickers", "Flickers", 8.0, 1.0, 40.0, ""), seed()]),
        tr(
            "glass",
            "Glass",
            GRUNGE,
            m,
            vec![num("cellSize", "Shard Size", 90.0, 1000.0, "px"), num("refraction", "Refraction", 40.0, 400.0, "px"), seed()],
        ),
        tr("glitch", "Glitch", GRUNGE, m, vec![amount(60.0), seed()]),
        tr(
            "grunge",
            "Grunge",
            GRUNGE,
            m,
            vec![
                num("scale", "Scale", 120.0, 1000.0, "px"),
                colour("edgeColor", "Edge Color", [0.22, 0.14, 0.08, 1.0]),
                num("edgeWidth", "Edge Width", 12.0, 200.0, "px"),
                seed(),
            ],
        ),
        tr("kaleidoscope", "Kaleidoscope", GRUNGE, m, vec![range("segments", "Segments", 6.0, 2.0, 32.0, ""), num("zoom", "Zoom", 30.0, 100.0, "%")]),
        tr(
            "liquidDistortion",
            "Liquid Distortion",
            GRUNGE,
            m,
            vec![num("amount", "Amount", 60.0, 500.0, "px"), num("scale", "Scale", 200.0, 2000.0, "px"), seed()],
        ),
        tr(
            "tvPower",
            "TV Power",
            GRUNGE,
            m,
            vec![colour("glowColor", "Glow Color", [0.85, 0.95, 1.0, 1.0]), num("line", "Line Thickness", 4.0, 50.0, "px")],
        ),
        tr("vhsDamage", "VHS Damage", GRUNGE, m, vec![amount(60.0), seed()]),
        // ---- Immersive Video (flat equirectangular approximations; see the render crate) ----
        tr("vrChromaLeaks", "VR Chroma Leaks", IMMERSIVE, m, vec![amount(70.0), seed()]),
        tr(
            "vrGradientWipe",
            "VR Gradient Wipe",
            IMMERSIVE,
            m,
            vec![num("softness", "Softness", 20.0, 100.0, "%"), b("invert", "Invert Gradient", false)],
        ),
        tr("vrIrisWipe", "VR Iris Wipe", IMMERSIVE, m, with(vec![centre(), feather(8.0)], border())),
        tr("vrLightLeaks", "VR Light Leaks", IMMERSIVE, m, vec![amount(70.0), seed()]),
        tr("vrLightRays", "VR Light Rays", IMMERSIVE, m, vec![centre(), amount(70.0)]),
        tr("vrMobiusZoom", "VR Mobius Zoom", IMMERSIVE, m, vec![num("zoom", "Zoom", 60.0, 100.0, "%"), angle("twist", "Twist", 180.0)]),
        tr(
            "vrRandomBlocks",
            "VR Random Blocks",
            IMMERSIVE,
            m,
            vec![num("blockSize", "Block Size", 80.0, 1000.0, "px"), num("softness", "Softness", 10.0, 100.0, "%"), seed()],
        ),
        tr("vrSphericalBlur", "VR Spherical Blur", IMMERSIVE, m, vec![num("blur", "Blur", 60.0, 400.0, "px")]),
        // ---- Lights & Blurs ----
        tr("burnChroma", "Burn Chroma", LIGHTS, m, vec![amount(80.0)]),
        tr("chromaLeak", "Chroma Leak", LIGHTS, m, vec![amount(70.0), seed()]),
        tr("crossZoom", "Cross Zoom", LIGHTS, m, vec![centre(), num("strength", "Zoom Strength", 60.0, 100.0, "%")]),
        tr(
            "directionalBlurTransition",
            "Directional Blur",
            LIGHTS,
            m,
            vec![angle("angle", "Angle", 90.0), num("blur", "Blur Length", 160.0, 1000.0, "px")],
        ),
        tr("flare", "Flare", LIGHTS, m, vec![colour("color", "Color", [1.0, 0.8, 0.55, 1.0]), amount(80.0), angle("angle", "Angle", 20.0)]),
        tr("flash", "Flash", LIGHTS, m, vec![colour("color", "Color", [1.0, 1.0, 1.0, 1.0]), num("intensity", "Intensity", 100.0, 100.0, "%")]),
        tr("glow", "Glow", LIGHTS, m, vec![num("radius", "Radius", 40.0, 400.0, "px"), num("intensity", "Intensity", 80.0, 100.0, "%")]),
        tr("lensBlur", "Lens Blur", LIGHTS, m, vec![num("radius", "Iris Radius", 30.0, 200.0, "px")]),
        tr("lightLeak", "Light Leak", LIGHTS, m, vec![colour("color", "Color", [1.0, 0.55, 0.2, 1.0]), amount(80.0), seed()]),
        tr(
            "lightSweep",
            "Light Sweep",
            LIGHTS,
            m,
            vec![
                angle("angle", "Angle", 70.0),
                num("width", "Width", 160.0, 1000.0, "px"),
                colour("color", "Color", [1.0, 0.97, 0.9, 1.0]),
                amount(80.0),
            ],
        ),
        tr(
            "phosphor",
            "Phosphor",
            LIGHTS,
            m,
            vec![colour("color", "Phosphor Color", [0.55, 1.0, 0.6, 1.0]), num("decay", "Decay", 50.0, 100.0, "%")],
        ),
        tr("radialBlur", "Radial Blur", LIGHTS, m, vec![centre(), range("angle", "Blur Angle", 40.0, 0.0, 180.0, "°")]),
        tr("ray", "Ray", LIGHTS, m, vec![centre(), amount(80.0), num("length", "Ray Length", 50.0, 100.0, "%")]),
        tr("solarize", "Solarize", LIGHTS, m, vec![amount(100.0)]),
        tr(
            "stripe",
            "Stripe",
            LIGHTS,
            m,
            vec![range("stripes", "Stripes", 8.0, 1.0, 64.0, ""), angle("angle", "Angle", 30.0), colour("color", "Color", [1.0, 1.0, 1.0, 1.0])],
        ),
        tr("zoomBlur", "Zoom Blur", LIGHTS, m, vec![centre(), num("strength", "Strength", 50.0, 100.0, "%")]),
        // ---- Slide ----
        tr("roll3d", "3D Roll", SLIDE, m, vec![direction(), num("perspective", "Perspective", 50.0, 100.0, "%")]),
        tr(
            "filmRoll",
            "Film Roll",
            SLIDE,
            m,
            vec![direction(), num("gap", "Gap", 40.0, 400.0, "px"), colour("gapColor", "Gap Color", [0.03, 0.03, 0.03, 1.0]), motion_blur()],
        ),
        tr("push", "Push", SLIDE, m, vec![direction(), motion_blur()]),
        tr("roll", "Roll", SLIDE, m, vec![direction(), motion_blur()]),
        tr("slide", "Slide", SLIDE, m, vec![direction(), motion_blur()]),
        tr("split", "Split", SLIDE, m, vec![ch("orientation", "Orientation", AXIS_OPTS, 0), motion_blur()]),
        tr("stretch", "Stretch", SLIDE, m, vec![direction()]),
        tr("whip", "Whip", SLIDE, m, vec![direction(), num("blur", "Blur", 80.0, 100.0, "%")]),
        // ---- Smart Tools ----
        tr(
            "motionCamera",
            "Motion Camera",
            SMART,
            m,
            vec![range("zoom", "Zoom", 40.0, 0.0, 200.0, "%"), angle("rotation", "Rotation", 8.0), motion_blur()],
        ),
        tr("motionTween", "Motion Tween", SMART, m, vec![range("scale", "Scale Match", 15.0, 0.0, 100.0, "%")]),
        tr(
            "shapeDissolve",
            "Shape Dissolve",
            SMART,
            m,
            vec![
                ch("shape", "Shape", SHAPE_OPTS, 0),
                num("size", "Shape Size", 120.0, 1000.0, "px"),
                num("softness", "Softness", 2.0, 100.0, "px"),
                angle("rotation", "Rotation", 0.0),
                ch("order", "Order", ORDER_OPTS, 0),
                seed(),
            ],
        ),
        tr(
            "shapeFlow",
            "Shape Flow",
            SMART,
            m,
            vec![ch("shape", "Shape", SHAPE_OPTS, 0), direction(), num("softness", "Softness", 4.0, 200.0, "px")],
        ),
        // ---- Text ----
        tr(
            "textAnimator",
            "Text Animator",
            TEXT,
            m,
            vec![range("columns", "Columns", 24.0, 2.0, 128.0, ""), range("rows", "Rows", 10.0, 1.0, 64.0, "")],
        ),
        tr(
            "typewriter",
            "Typewriter",
            TEXT,
            m,
            vec![range("columns", "Columns", 32.0, 2.0, 128.0, ""), range("rows", "Rows", 12.0, 1.0, 64.0, ""), b("cursor", "Cursor", true)],
        ),
        // ---- Transformers ----
        tr("spin3d", "3D Spin", TRANSFORMERS, m, vec![direction(), num("perspective", "Perspective", 50.0, 100.0, "%")]),
        tr("spinback3d", "3D Spinback", TRANSFORMERS, m, vec![direction(), num("depth", "Depth", 60.0, 100.0, "%")]),
        tr(
            "frame",
            "Frame",
            TRANSFORMERS,
            m,
            vec![
                num("frameWidth", "Frame Width", 24.0, 200.0, "px"),
                colour("frameColor", "Frame Color", [1.0, 1.0, 1.0, 1.0]),
                range("scale", "Scale", 60.0, 10.0, 95.0, "%"),
            ],
        ),
        tr("louver", "Louver", TRANSFORMERS, m, vec![range("slats", "Slats", 8.0, 1.0, 64.0, ""), ch("orientation", "Orientation", AXIS_OPTS, 0)]),
        tr("mirrorTransition", "Mirror", TRANSFORMERS, m, vec![direction()]),
        tr(
            "pagePeel",
            "Page Peel",
            TRANSFORMERS,
            m,
            vec![ch("corner", "Corner", CORNER_OPTS, 2), num("radius", "Curl Radius", 60.0, 500.0, "px"), b("shadow", "Shadow", true)],
        ),
        tr("slice", "Slice", TRANSFORMERS, m, vec![range("slices", "Slices", 8.0, 1.0, 64.0, ""), angle("angle", "Angle", 20.0), motion_blur()]),
        tr(
            "wave",
            "Wave",
            TRANSFORMERS,
            m,
            vec![direction(), num("amplitude", "Amplitude", 60.0, 500.0, "px"), num("wavelength", "Wavelength", 300.0, 3000.0, "px")],
        ),
        // ---- Wipe ----
        tr("clockWipe", "Clock Wipe", WIPE, m, with(vec![centre(), angle("start", "Start Angle", 0.0), feather(0.0)], border())),
        tr("linearWipe", "Linear Wipe", WIPE, m, with(vec![angle("angle", "Wipe Angle", 90.0), feather(0.0)], border())),
        tr(
            "neonWipe",
            "Neon Wipe",
            WIPE,
            m,
            vec![
                angle("angle", "Wipe Angle", 90.0),
                colour("color", "Neon Color", [0.2, 0.9, 1.0, 1.0]),
                num("glow", "Glow Width", 40.0, 400.0, "px"),
                amount(100.0),
            ],
        ),
        tr("panelWipe", "Panel Wipe", WIPE, m, with(vec![direction(), range("panels", "Panels", 6.0, 1.0, 64.0, ""), feather(0.0)], border())),
        tr(
            "plateauWipe",
            "Plateau Wipe",
            WIPE,
            m,
            with(vec![angle("angle", "Wipe Angle", 90.0), range("plateaus", "Plateaus", 5.0, 1.0, 64.0, ""), feather(4.0)], border()),
        ),
        tr("radialWipe", "Radial Wipe", WIPE, m, with(vec![ch("corner", "Corner", CORNER_OPTS, 0), feather(0.0)], border())),
        tr("softWipe", "Soft Wipe", WIPE, m, vec![angle("angle", "Wipe Angle", 90.0), feather(300.0)]),
        tr(
            "starWipe",
            "Star Wipe",
            WIPE,
            m,
            with(
                vec![
                    centre(),
                    range("points", "Points", 5.0, 3.0, 24.0, ""),
                    range("inner", "Inner Radius", 45.0, 5.0, 100.0, "%"),
                    angle("rotation", "Rotation", 0.0),
                    feather(0.0),
                ],
                border(),
            ),
        ),
        tr("stretchWipe", "Stretch Wipe", WIPE, m, vec![direction(), num("stretch", "Stretch", 200.0, 2000.0, "px")]),
        // ---- Legacy ----
        tr("additiveDissolveLegacy", "Additive Dissolve (Legacy)", LEGACY_VIDEO_TRANSITIONS, A, vec![]),
        tr("barnDoors", "Barn Doors", LEGACY_VIDEO_TRANSITIONS, A, with(vec![ch("orientation", "Orientation", AXIS_OPTS, 1)], border())),
        tr("centerSplit", "Center Split", LEGACY_VIDEO_TRANSITIONS, A, vec![]),
        tr("clockWipeLegacy", "Clock Wipe (Legacy)", LEGACY_VIDEO_TRANSITIONS, A, vec![]),
        tr("crossDissolveLegacy", "Cross Dissolve (Legacy)", LEGACY_VIDEO_TRANSITIONS, A32Yuv, vec![]),
        tr("crossZoomLegacy", "Cross Zoom (Legacy)", LEGACY_VIDEO_TRANSITIONS, A, vec![]),
        tr("dipToBlackLegacy", "Dip to Black (Legacy)", LEGACY_VIDEO_TRANSITIONS, A32Yuv, vec![]),
        tr("dipToWhiteLegacy", "Dip to White (Legacy)", LEGACY_VIDEO_TRANSITIONS, A32Yuv, vec![]),
        tr("filmDissolveLegacy", "Film Dissolve (Legacy)", LEGACY_VIDEO_TRANSITIONS, A32Yuv, vec![]),
        tr("inset", "Inset", LEGACY_VIDEO_TRANSITIONS, A, with(vec![ch("corner", "Corner", CORNER_OPTS, 0)], border())),
        tr("irisBox", "Iris Box", LEGACY_VIDEO_TRANSITIONS, AYuv, with(vec![centre()], border())),
        tr("irisCross", "Iris Cross", LEGACY_VIDEO_TRANSITIONS, AYuv, with(vec![centre()], border())),
        tr("irisDiamond", "Iris Diamond", LEGACY_VIDEO_TRANSITIONS, AYuv, with(vec![centre()], border())),
        tr("irisRound", "Iris Round", LEGACY_VIDEO_TRANSITIONS, AYuv, with(vec![centre()], border())),
        tr("nonAdditiveDissolve", "Non-Additive Dissolve", LEGACY_VIDEO_TRANSITIONS, A, vec![]),
        tr("pushLegacy", "Push (Legacy)", LEGACY_VIDEO_TRANSITIONS, A, vec![direction()]),
        tr("radialWipeLegacy", "Radial Wipe (Legacy)", LEGACY_VIDEO_TRANSITIONS, A, vec![]),
        tr("slideLegacy", "Slide (Legacy)", LEGACY_VIDEO_TRANSITIONS, A, vec![direction()]),
        tr("splitLegacy", "Split (Legacy)", LEGACY_VIDEO_TRANSITIONS, A, vec![]),
        tr("whipLegacy", "Whip (Legacy)", LEGACY_VIDEO_TRANSITIONS, A32Yuv, vec![direction()]),
        tr("wipe", "Wipe", LEGACY_VIDEO_TRANSITIONS, AYuv, vec![direction()]),
        // ---- Obsolete (listed and applied by command; not shown in the Effects panel) ----
        tr("bandSlide", "Band Slide", OBSOLETE_VIDEO_TRANSITIONS, A, vec![]),
        tr("checkerWipe", "Checker Wipe", OBSOLETE_VIDEO_TRANSITIONS, A, vec![]),
        tr("cubeSpin", "Cube Spin", OBSOLETE_VIDEO_TRANSITIONS, A, vec![]),
        tr("flipOver", "Flip Over", OBSOLETE_VIDEO_TRANSITIONS, A, vec![]),
        tr(
            "gradientWipe",
            "Gradient Wipe",
            OBSOLETE_VIDEO_TRANSITIONS,
            A,
            vec![fixed(crate::effect::f("softness", "Softness", 10.0, 0.0, 100.0, ""))],
        ),
        tr("pageTurn", "Page Turn", OBSOLETE_VIDEO_TRANSITIONS, A, vec![]),
        tr("venetianBlinds", "Venetian Blinds", OBSOLETE_VIDEO_TRANSITIONS, A, vec![]),
    ]
}

/// A transition of `kind` by its id, or by its display name in any ASCII case (names such as
/// "Mosaic" or "Mirror" also name video effects, so plain name lookup is ambiguous).
pub fn find_transition(name: &str, kind: EffectKind) -> Option<&'static EffectDef> {
    let n = name.trim();
    let defs = || crate::effect::effect_defs().iter().filter(move |d| d.kind == kind);
    // An id exactly (ids are camelCase), else a display name in any ASCII case.
    defs().find(|d| d.id == n).or_else(|| defs().find(|d| d.name.eq_ignore_ascii_case(n)))
}

/// The Effects panel folder tree for video transitions: `(folder path, transition ids)` in panel
/// order (sub-folders as [`VIDEO_TRANSITION_FOLDERS`], then `Legacy/Video Transitions`); items are
/// sorted by name as in the panel.
pub fn video_transition_tree() -> Vec<(String, Vec<&'static str>)> {
    let defs = crate::effect::effect_defs();
    let folder = |cat: &[&str]| -> Vec<&'static str> {
        let mut v: Vec<&EffectDef> = defs.iter().filter(|d| d.kind == EffectKind::VideoTransition && d.category == cat).collect();
        v.sort_by_key(|d| d.name.to_ascii_lowercase());
        v.into_iter().map(|d| d.id).collect()
    };
    let mut out: Vec<(String, Vec<&'static str>)> =
        VIDEO_TRANSITION_FOLDERS.iter().map(|f| (format!("Video Transitions/{f}"), folder(&["Video Transitions", f]))).collect();
    out.push(("Legacy/Video Transitions".into(), folder(LEGACY_VIDEO_TRANSITIONS)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn video_transition_tree_folders() {
        let tree = video_transition_tree();
        let counts: Vec<usize> = tree.iter().map(|(_, v)| v.len()).collect();
        assert_eq!(counts, vec![8, 11, 10, 8, 16, 8, 4, 2, 8, 9, 21], "{tree:?}");
        assert_eq!(counts[..10].iter().sum::<usize>(), 84);
        // every transition is in a known folder, ids and names are unique per kind
        let mut names = std::collections::HashSet::new();
        for d in crate::effect::effect_defs().iter().filter(|d| d.kind == EffectKind::VideoTransition) {
            assert!(names.insert(d.name), "duplicate transition name {}", d.name);
            let ok = (d.category.len() == 2 && d.category[0] == "Video Transitions" && VIDEO_TRANSITION_FOLDERS.contains(&d.category[1]))
                || d.category == LEGACY_VIDEO_TRANSITIONS
                || d.category == OBSOLETE_VIDEO_TRANSITIONS;
            assert!(ok, "{} in {:?}", d.id, d.category);
            assert!(d.params.iter().all(|p| !p.animatable), "{}: transition params are not animatable", d.id);
        }
        // spot checks: names in the right folders
        let at = |id: &str| crate::effect::find_effect(id).unwrap().category;
        assert_eq!(at("crossDissolve"), &["Video Transitions", "Dissolve"]);
        assert_eq!(at("pagePeel"), &["Video Transitions", "Transformers"]);
        assert_eq!(at("crossZoom"), &["Video Transitions", "Lights & Blurs"]);
        assert_eq!(at("shapeDissolve"), &["Video Transitions", "Smart Tools"]);
        assert_eq!(at("irisRound"), LEGACY_VIDEO_TRANSITIONS);
        assert_eq!(at("venetianBlinds"), OBSOLETE_VIDEO_TRANSITIONS);
    }

    #[test]
    fn transition_lookup_by_kind() {
        assert_eq!(find_transition("Mosaic", EffectKind::VideoTransition).unwrap().id, "mosaicTransition");
        assert_eq!(crate::effect::find_effect_by_name("Mosaic").unwrap().kind, EffectKind::Video);
        assert_eq!(find_transition("push (legacy)", EffectKind::VideoTransition).unwrap().id, "pushLegacy");
        assert_eq!(find_transition("3D Spinback", EffectKind::VideoTransition).unwrap().id, "spinback3d");
        assert!(find_transition("Constant Power", EffectKind::VideoTransition).is_none());
    }
}
