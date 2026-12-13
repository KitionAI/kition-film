//! Audio effect definitions: the Audio Effects bin (Amplitude and Compression, Delay and
//! Echo, Filter and EQ, Modulation, Noise Reduction/Restoration, Reverb, Special, Stereo
//! Imagery, Time and Pitch, and the loose Balance / Mute / Volume items).
//!
//! Parameter ids match the `kition-media-audio-dsp` effect parameters wherever the mapping is
//! direct (`render::audio_fx` checks this), so agents can drive every DSP parameter by id.

use super::{A_AMP, A_DELAY, A_FILTER, A_NOISE, A_REVERB, A_SPECIAL, A_STEREO, A_TIME, EffectDef, ParamDef, audio, b, ch, f, fs, grp};

const A_MOD: &[&str] = &["Audio Effects", "Modulation"];
/// Loose items at the end of the Audio Effects bin.
const A_ROOT: &[&str] = &["Audio Effects"];

fn db(id: &'static str, label: &'static str, def: f64, min: f64, max: f64) -> ParamDef {
    fs(id, label, def, (min, max), (min, max), "dB", 1)
}
fn hz(id: &'static str, label: &'static str, def: f64, min: f64, max: f64) -> ParamDef {
    fs(id, label, def, (min, max), (min, max), "Hz", 0)
}
fn ms(id: &'static str, label: &'static str, def: f64, min: f64, max: f64) -> ParamDef {
    fs(id, label, def, (min, max), (min, max), "ms", 1)
}
fn pct(id: &'static str, label: &'static str, def: f64, min: f64, max: f64) -> ParamDef {
    fs(id, label, def, (min, max), (min, max), "%", 0)
}
fn num(id: &'static str, label: &'static str, def: f64, min: f64, max: f64, unit: &'static str, decimals: u8) -> ParamDef {
    fs(id, label, def, (min, max), (min, max), unit, decimals)
}
/// A non-animatable choice/bool already; non-animatable float (filter designs, impulses…).
fn fixed(mut p: ParamDef) -> ParamDef {
    p.animatable = false;
    p
}
fn group(g: &'static str, ps: Vec<ParamDef>) -> Vec<ParamDef> {
    ps.into_iter().map(|p| grp(p, g)).collect()
}

/// Band labels of the 10/20/30-band graphic equalisers (parameters `b1`…`bN`, plus `gain`).
pub const GEQ10_LABELS: [&str; 10] = ["31.5 Hz", "63 Hz", "125 Hz", "250 Hz", "500 Hz", "1 kHz", "2 kHz", "4 kHz", "8 kHz", "16 kHz"];
pub const GEQ20_LABELS: [&str; 20] = [
    "31.5 Hz", "44 Hz", "63 Hz", "88 Hz", "125 Hz", "177 Hz", "250 Hz", "355 Hz", "500 Hz", "710 Hz", "1 kHz", "1.4 kHz", "2 kHz", "2.8 kHz",
    "4 kHz", "5.6 kHz", "8 kHz", "11.2 kHz", "16 kHz", "22.4 kHz",
];
pub const GEQ30_LABELS: [&str; 30] = [
    "25 Hz", "31.5 Hz", "40 Hz", "50 Hz", "63 Hz", "80 Hz", "100 Hz", "125 Hz", "160 Hz", "200 Hz", "250 Hz", "315 Hz", "400 Hz", "500 Hz", "630 Hz",
    "800 Hz", "1 kHz", "1.25 kHz", "1.6 kHz", "2 kHz", "2.5 kHz", "3.15 kHz", "4 kHz", "5 kHz", "6.3 kHz", "8 kHz", "10 kHz", "12.5 kHz", "16 kHz",
    "20 kHz",
];
const BAND_IDS: [&str; 30] = [
    "b1", "b2", "b3", "b4", "b5", "b6", "b7", "b8", "b9", "b10", "b11", "b12", "b13", "b14", "b15", "b16", "b17", "b18", "b19", "b20", "b21", "b22",
    "b23", "b24", "b25", "b26", "b27", "b28", "b29", "b30",
];

fn geq(labels: &[&'static str]) -> Vec<ParamDef> {
    let mut v: Vec<ParamDef> = labels.iter().zip(BAND_IDS).map(|(l, id)| db(id, l, 0.0, -24.0, 24.0)).collect();
    v.push(db("gain", "Master Gain", 0.0, -24.0, 24.0));
    v
}

const SLOPES: &[&str] = &["12 dB/oct", "24 dB/oct", "36 dB/oct", "48 dB/oct"];

fn peq_band(p: [&'static str; 4], name: &'static str, freq: f64, q: f64) -> Vec<ParamDef> {
    group(
        name,
        vec![
            b(p[0], "On", true),
            hz(p[1], "Frequency", freq, 20.0, 20000.0),
            db(p[2], "Gain", 0.0, -30.0, 30.0),
            num(p[3], "Q", q, 0.1, 30.0, "", 2),
        ],
    )
}

fn parametric_eq() -> Vec<ParamDef> {
    let mut v = vec![db("masterGain", "Master Gain", 0.0, -30.0, 30.0)];
    v.extend(group("High Pass", vec![b("hpOn", "On", false), hz("hpFreq", "Frequency", 30.0, 10.0, 20000.0), ch("hpSlope", "Slope", SLOPES, 0)]));
    // Low shelf / band 3 / high shelf keep the ids of the earlier three-band version.
    v.extend(peq_band(["lowOn", "lowFreq", "lowGain", "lowQ"], "Low Shelf", 100.0, 0.71));
    v.extend(peq_band(["b1On", "b1Freq", "b1Gain", "b1Q"], "Band 1", 200.0, 1.0));
    v.extend(peq_band(["b2On", "b2Freq", "b2Gain", "b2Q"], "Band 2", 500.0, 1.0));
    v.extend(peq_band(["midOn", "midFreq", "midGain", "midQ"], "Band 3", 1000.0, 1.0));
    v.extend(peq_band(["b4On", "b4Freq", "b4Gain", "b4Q"], "Band 4", 2000.0, 1.0));
    v.extend(peq_band(["b5On", "b5Freq", "b5Gain", "b5Q"], "Band 5", 5000.0, 1.0));
    v.extend(peq_band(["highOn", "highFreq", "highGain", "highQ"], "High Shelf", 8000.0, 0.71));
    v.extend(group("Low Pass", vec![b("lpOn", "On", false), hz("lpFreq", "Frequency", 18000.0, 20.0, 22000.0), ch("lpSlope", "Slope", SLOPES, 0)]));
    v
}

fn multiband() -> Vec<ParamDef> {
    let mut v = group(
        "Crossovers",
        vec![hz("xo1", "Low", 120.0, 20.0, 1000.0), hz("xo2", "Mid", 2000.0, 100.0, 8000.0), hz("xo3", "High", 10000.0, 1000.0, 20000.0)],
    );
    let ids: [[&'static str; 7]; 4] = [
        ["b1Threshold", "b1Ratio", "b1Attack", "b1Release", "b1Gain", "b1Solo", "b1Bypass"],
        ["b2Threshold", "b2Ratio", "b2Attack", "b2Release", "b2Gain", "b2Solo", "b2Bypass"],
        ["b3Threshold", "b3Ratio", "b3Attack", "b3Release", "b3Gain", "b3Solo", "b3Bypass"],
        ["b4Threshold", "b4Ratio", "b4Attack", "b4Release", "b4Gain", "b4Solo", "b4Bypass"],
    ];
    for (k, i) in ids.iter().enumerate() {
        let name = ["Band 1", "Band 2", "Band 3", "Band 4"][k];
        v.extend(group(
            name,
            vec![
                db(i[0], "Threshold", -18.0, -60.0, 0.0),
                num(i[1], "Ratio", 3.0, 1.0, 30.0, ":1", 1),
                ms(i[2], "Attack", 10.0, 0.1, 500.0),
                ms(i[3], "Release", 100.0, 1.0, 5000.0),
                db(i[4], "Gain", 0.0, -18.0, 18.0),
                b(i[5], "Solo", false),
                b(i[6], "Bypass", false),
            ],
        ));
    }
    v.extend(group(
        "Output",
        vec![
            db("output", "Output Gain", 0.0, -18.0, 18.0),
            b("limOn", "Limiter", false),
            db("limThreshold", "Limiter Threshold", -0.1, -30.0, 0.0),
            ms("limRelease", "Limiter Release", 50.0, 1.0, 1000.0),
            b("link", "Link Channels", true),
        ],
    ));
    v
}

fn dynamics() -> Vec<ParamDef> {
    let mut v = group(
        "Auto Gate",
        vec![
            b("gateOn", "Auto Gate", false),
            db("gateThreshold", "Threshold", -50.0, -80.0, 0.0),
            ms("gateAttack", "Attack", 2.0, 0.1, 100.0),
            ms("gateRelease", "Release", 100.0, 1.0, 3000.0),
            ms("gateHold", "Hold", 50.0, 0.0, 1000.0),
        ],
    );
    v.extend(group(
        "Compressor",
        vec![
            b("compOn", "Compressor", true),
            db("compThreshold", "Threshold", -20.0, -60.0, 0.0),
            num("compRatio", "Ratio", 2.0, 1.0, 30.0, ":1", 1),
            ms("compAttack", "Attack", 10.0, 0.1, 300.0),
            ms("compRelease", "Release", 100.0, 1.0, 3000.0),
            b("compAuto", "Auto Makeup", false),
            db("compMakeup", "Makeup", 0.0, 0.0, 30.0),
        ],
    ));
    v.extend(group(
        "Expander",
        vec![b("expOn", "Expander", false), db("expThreshold", "Threshold", -60.0, -80.0, 0.0), num("expRatio", "Ratio", 2.0, 1.0, 30.0, ":1", 1)],
    ));
    v.extend(group(
        "Limiter",
        vec![
            b("limOn", "Limiter", false),
            db("limThreshold", "Threshold", -1.0, -30.0, 0.0),
            ms("limRelease", "Release", 50.0, 1.0, 1000.0),
            b("softClip", "Soft Clip", false),
        ],
    ));
    v.push(db("output", "Output Gain", 0.0, -30.0, 30.0));
    v
}

fn notch_filter() -> Vec<ParamDef> {
    let ids: [[&'static str; 3]; 6] = [
        ["n1On", "n1Freq", "n1Gain"],
        ["n2On", "n2Freq", "n2Gain"],
        ["n3On", "n3Freq", "n3Gain"],
        ["n4On", "n4Freq", "n4Gain"],
        ["n5On", "n5Freq", "n5Gain"],
        ["n6On", "n6Freq", "n6Gain"],
    ];
    let mut v = Vec::new();
    for (k, i) in ids.iter().enumerate() {
        let name = ["Notch 1", "Notch 2", "Notch 3", "Notch 4", "Notch 5", "Notch 6"][k];
        v.extend(group(
            name,
            vec![b(i[0], "On", false), hz(i[1], "Frequency", 60.0 * (k + 1) as f64, 20.0, 20000.0), db(i[2], "Gain", -30.0, -90.0, 0.0)],
        ));
    }
    v.push(ch("width", "Notch Width", &["Narrow", "Very Narrow", "Super Narrow"], 0));
    v
}

fn fft_filter() -> Vec<ParamDef> {
    let ids: [[&'static str; 2]; 8] = [
        ["p1Freq", "p1Gain"],
        ["p2Freq", "p2Gain"],
        ["p3Freq", "p3Gain"],
        ["p4Freq", "p4Gain"],
        ["p5Freq", "p5Gain"],
        ["p6Freq", "p6Gain"],
        ["p7Freq", "p7Gain"],
        ["p8Freq", "p8Gain"],
    ];
    let freqs = [40.0, 100.0, 250.0, 600.0, 1500.0, 4000.0, 9000.0, 16000.0];
    let mut v = Vec::new();
    for (k, i) in ids.iter().enumerate() {
        let name = ["Point 1", "Point 2", "Point 3", "Point 4", "Point 5", "Point 6", "Point 7", "Point 8"][k];
        v.extend(group(name, vec![hz(i[0], "Frequency", freqs[k], 20.0, 20000.0), db(i[1], "Gain", 0.0, -60.0, 20.0)]));
    }
    v.push(ch("interp", "Interpolation", &["Linear", "Smooth"], 1));
    v
}

/// All audio effect definitions, in Effects-panel order.
pub(super) fn defs() -> Vec<EffectDef> {
    vec![
        // ---- Amplitude and Compression ----
        audio("amplify", "Amplify", A_AMP, vec![fs("gain", "Gain", 0.0, (-96.0, 24.0), (-24.0, 24.0), "dB", 1)]),
        audio(
            "channelMixerA",
            "Channel Mixer",
            A_AMP,
            vec![
                pct("lFromL", "Left - Left", 100.0, -100.0, 100.0),
                pct("lFromR", "Left - Right", 0.0, -100.0, 100.0),
                b("invertL", "Invert Left", false),
                pct("rFromL", "Right - Left", 0.0, -100.0, 100.0),
                pct("rFromR", "Right - Right", 100.0, -100.0, 100.0),
                b("invertR", "Invert Right", false),
            ],
        ),
        audio(
            "channelVolumeA",
            "Channel Volume",
            A_AMP,
            vec![fs("left", "Left", 0.0, (-96.0, 24.0), (-60.0, 6.0), "dB", 1), fs("right", "Right", 0.0, (-96.0, 24.0), (-60.0, 6.0), "dB", 1)],
        ),
        audio(
            "deesser",
            "DeEsser",
            A_AMP,
            vec![
                hz("frequency", "Frequency", 6000.0, 2000.0, 12000.0),
                db("threshold", "Threshold", -12.0, -40.0, 0.0),
                db("reduction", "Maximum Reduction", 8.0, 0.0, 24.0),
            ],
        ),
        audio("dynamicsRack", "Dynamics", A_AMP, dynamics()),
        audio(
            "dynamics",
            "Dynamics Processing",
            A_AMP,
            vec![
                db("threshold", "Threshold", -20.0, -60.0, 0.0),
                num("ratio", "Ratio", 4.0, 1.0, 30.0, ":1", 1),
                ms("attack", "Attack", 10.0, 0.1, 500.0),
                fs("release", "Release", 100.0, (1.0, 5000.0), (1.0, 5000.0), "ms", 0),
            ],
        ),
        audio(
            "hardLimiter",
            "Hard Limiter",
            A_AMP,
            vec![
                db("max", "Maximum Amplitude", -0.1, -30.0, 0.0),
                db("boost", "Input Boost", 0.0, -30.0, 30.0),
                db_ms_lookahead(),
                fs("release", "Release Time", 100.0, (1.0, 1000.0), (1.0, 1000.0), "ms", 0),
            ],
        ),
        audio("multibandCompressor", "Multiband Compressor", A_AMP, multiband()),
        audio(
            "singleBandCompressor",
            "Single-band Compressor",
            A_AMP,
            vec![
                db("threshold", "Threshold", -20.0, -60.0, 0.0),
                num("ratio", "Ratio", 4.0, 1.0, 30.0, ":1", 1),
                ms("attack", "Attack", 10.0, 0.1, 300.0),
                ms("release", "Release", 100.0, 1.0, 3000.0),
                db("output", "Output Gain", 0.0, -30.0, 30.0),
            ],
        ),
        audio(
            "tubeCompressor",
            "Tube-modeled Compressor",
            A_AMP,
            vec![
                db("threshold", "Threshold", -20.0, -60.0, 0.0),
                num("ratio", "Ratio", 4.0, 1.0, 30.0, ":1", 1),
                ms("attack", "Attack", 10.0, 0.1, 500.0),
                ms("release", "Release", 100.0, 1.0, 5000.0),
                db("output", "Output Gain", 0.0, -30.0, 30.0),
            ],
        ),
        // ---- Delay and Echo ----
        audio(
            "analogDelay",
            "Analog Delay",
            A_DELAY,
            vec![
                ch("mode", "Mode", &["Tape", "Tape/Tube", "Analog"], 0),
                pct("dry", "Dry Out", 100.0, 0.0, 100.0),
                pct("wet", "Wet Out", 40.0, 0.0, 100.0),
                ms("delay", "Delay", 250.0, 5.0, 8000.0),
                pct("feedback", "Feedback", 40.0, 0.0, 200.0),
                pct("trash", "Trash", 0.0, 0.0, 200.0),
                pct("spread", "Spread", 0.0, 0.0, 200.0),
            ],
        ),
        audio(
            "delay",
            "Delay",
            A_DELAY,
            vec![
                fs("delay", "Delay", 1.0, (0.0, 2.0), (0.0, 2.0), "s", 2),
                f("feedback", "Feedback", 0.0, 0.0, 100.0, "%"),
                f("mix", "Mix", 50.0, 0.0, 100.0, "%"),
            ],
        ),
        audio(
            "multitapDelay",
            "Multitap Delay",
            A_DELAY,
            vec![
                ms("delay1", "Delay 1", 250.0, 1.0, 4000.0),
                pct("feedback1", "Feedback 1", 0.0, 0.0, 95.0),
                db("level1", "Level 1", -6.0, -96.0, 0.0),
                ms("delay2", "Delay 2", 500.0, 1.0, 4000.0),
                pct("feedback2", "Feedback 2", 0.0, 0.0, 95.0),
                db("level2", "Level 2", -9.0, -96.0, 0.0),
                ms("delay3", "Delay 3", 750.0, 1.0, 4000.0),
                pct("feedback3", "Feedback 3", 0.0, 0.0, 95.0),
                db("level3", "Level 3", -12.0, -96.0, 0.0),
                ms("delay4", "Delay 4", 1000.0, 1.0, 4000.0),
                pct("feedback4", "Feedback 4", 0.0, 0.0, 95.0),
                db("level4", "Level 4", -15.0, -96.0, 0.0),
                pct("mix", "Mix", 50.0, 0.0, 100.0),
            ],
        ),
        // ---- Filter and EQ ----
        audio("bandpass", "Bandpass", A_FILTER, vec![hz("center", "Center", 1000.0, 20.0, 20000.0), num("q", "Q", 1.0, 0.1, 20.0, "", 2)]),
        audio("bass", "Bass", A_FILTER, vec![db("boost", "Boost", 0.0, -24.0, 24.0)]),
        audio("fftFilter", "FFT Filter", A_FILTER, fft_filter()),
        audio("graphicEq", "Graphic Equalizer (10 Bands)", A_FILTER, geq(&GEQ10_LABELS)),
        audio("graphicEq20", "Graphic Equalizer (20 Bands)", A_FILTER, geq(&GEQ20_LABELS)),
        audio("graphicEq30", "Graphic Equalizer (30 Bands)", A_FILTER, geq(&GEQ30_LABELS)),
        audio("highpass", "Highpass", A_FILTER, vec![fs("cutoff", "Cutoff", 80.0, (20.0, 20000.0), (20.0, 2000.0), "Hz", 0)]),
        audio("lowpass", "Lowpass", A_FILTER, vec![fs("cutoff", "Cutoff", 8000.0, (20.0, 20000.0), (500.0, 20000.0), "Hz", 0)]),
        audio("notch", "Notch Filter", A_FILTER, notch_filter()),
        audio("parametricEq", "Parametric Equalizer", A_FILTER, parametric_eq()),
        audio(
            "scientificFilter",
            "Scientific Filter",
            A_FILTER,
            vec![
                ch("type", "Type", &["Bessel", "Butterworth", "Chebyshev", "Elliptical"], 1),
                ch("mode", "Mode", &["Low Pass", "High Pass", "Band Pass", "Band Stop"], 0),
                fixed(num("order", "Order", 6.0, 1.0, 12.0, "", 0)),
                hz("cutoff", "Cutoff", 1000.0, 20.0, 20000.0),
                hz("highCutoff", "High Cutoff", 4000.0, 20.0, 20000.0),
                fixed(num("ripple", "Passband Ripple", 1.0, 0.01, 6.0, "dB", 2)),
                fixed(db("stopAtten", "Stopband Attenuation", 60.0, 20.0, 120.0)),
                db("gain", "Master Gain", 0.0, -30.0, 30.0),
            ],
        ),
        audio(
            "simpleNotch",
            "Simple Notch Filter",
            A_FILTER,
            vec![hz("center", "Center", 1000.0, 20.0, 20000.0), num("q", "Q", 10.0, 0.1, 100.0, "", 1)],
        ),
        audio(
            "simpleEq",
            "Simple Parametric EQ",
            A_FILTER,
            vec![hz("center", "Center", 1000.0, 20.0, 20000.0), num("q", "Q", 1.0, 0.1, 20.0, "", 2), db("boost", "Boost", 0.0, -24.0, 24.0)],
        ),
        audio("treble", "Treble", A_FILTER, vec![db("boost", "Boost", 0.0, -24.0, 24.0)]),
        // ---- Modulation ----
        audio(
            "chorusFlanger",
            "Chorus/Flanger",
            A_MOD,
            vec![
                ch("mode", "Mode", &["Chorus", "Flanger"], 0),
                num("speed", "Speed", 0.8, 0.05, 10.0, "Hz", 2),
                pct("width", "Width", 50.0, 0.0, 100.0),
                pct("intensity", "Intensity", 30.0, 0.0, 100.0),
                pct("transience", "Transience", 0.0, 0.0, 100.0),
                pct("mix", "Mix", 50.0, 0.0, 100.0),
            ],
        ),
        audio(
            "flanger",
            "Flanger",
            A_MOD,
            vec![
                ms("initialDelay", "Initial Delay", 1.0, 0.1, 20.0),
                ms("finalDelay", "Final Delay", 5.0, 0.1, 20.0),
                num("stereoPhasing", "Stereo Phasing", 90.0, 0.0, 180.0, "°", 0),
                pct("feedback", "Feedback", 50.0, -100.0, 100.0),
                num("rate", "Modulation Rate", 0.5, 0.01, 10.0, "Hz", 2),
                b("inverted", "Inverted", false),
                b("special", "Special Effects", false),
                b("sinusoidal", "Sinusoidal", true),
                pct("mix", "Mix", 50.0, 0.0, 100.0),
            ],
        ),
        audio(
            "phaser",
            "Phaser",
            A_MOD,
            vec![
                fixed(num("stages", "Stages", 4.0, 2.0, 12.0, "", 0)),
                pct("intensity", "Intensity", 100.0, 0.0, 100.0),
                pct("depth", "Depth", 70.0, 0.0, 100.0),
                num("rate", "Modulation Rate", 0.5, 0.01, 10.0, "Hz", 2),
                num("phaseDiff", "Phase Difference", 90.0, 0.0, 180.0, "°", 0),
                hz("upperFreq", "Upper Frequency", 2500.0, 100.0, 20000.0),
                pct("feedback", "Feedback", 0.0, -100.0, 100.0),
                pct("mix", "Mix", 50.0, 0.0, 100.0),
                db("output", "Output Gain", 0.0, -24.0, 24.0),
            ],
        ),
        // ---- Noise Reduction/Restoration ----
        audio(
            "declicker",
            "Automatic Click Remover",
            A_NOISE,
            vec![num("threshold", "Threshold", 30.0, 1.0, 100.0, "", 0), num("complexity", "Complexity", 16.0, 1.0, 100.0, "", 0)],
        ),
        audio(
            "dehummer",
            "DeHummer",
            A_NOISE,
            vec![
                ch("freq", "Frequency", &["50 Hz", "60 Hz"], 1),
                f("gain", "Gain", -40.0, -80.0, 0.0, "dB"),
                fixed(num("harmonics", "Number of Harmonics", 5.0, 1.0, 10.0, "", 0)),
                num("q", "Q", 30.0, 1.0, 100.0, "", 0),
            ],
        ),
        audio("denoise", "DeNoise", A_NOISE, vec![f("amount", "Amount", 40.0, 0.0, 100.0, "%")]),
        audio(
            "dereverb",
            "DeReverb",
            A_NOISE,
            vec![f("amount", "Amount", 50.0, 0.0, 100.0, "%"), fs("rt60", "Decay Time (RT60)", 0.8, (0.1, 5.0), (0.1, 3.0), "s", 2)],
        ),
        audio(
            "speechEnhance",
            "Enhance Speech",
            A_NOISE,
            vec![f("mix", "Mix", 100.0, 0.0, 100.0, "%"), ch("tone", "Voice", &["Low Tone", "High Tone"], 0)],
        ),
        // ---- Reverb ----
        audio(
            "convolutionReverb",
            "Convolution Reverb",
            A_REVERB,
            vec![
                ch("impulse", "Impulse", &["Small Room", "Medium Room", "Large Hall", "Cathedral", "Plate", "Ambience", "Vocal Booth"], 1),
                pct("mix", "Mix", 30.0, 0.0, 100.0),
                fixed(pct("roomSize", "Room Size", 100.0, 10.0, 100.0)),
                fixed(hz("dampingLf", "Damping LF", 10.0, 10.0, 1000.0)),
                fixed(hz("dampingHf", "Damping HF", 20000.0, 1000.0, 20000.0)),
                ms("predelay", "Pre-Delay", 0.0, 0.0, 500.0),
                pct("width", "Width", 100.0, 0.0, 100.0),
                db("gain", "Gain", 0.0, -24.0, 12.0),
            ],
        ),
        audio(
            "studioReverb",
            "Studio Reverb",
            A_REVERB,
            vec![
                f("room", "Room Size", 50.0, 0.0, 100.0, "%"),
                f("decay", "Decay", 50.0, 0.0, 100.0, "%"),
                f("damping", "High Frequency Damping", 50.0, 0.0, 100.0, "%"),
                f("dry", "Dry", 90.0, 0.0, 100.0, "%"),
                f("wet", "Wet", 35.0, 0.0, 100.0, "%"),
            ],
        ),
        audio(
            "surroundReverb",
            "Surround Reverb",
            A_REVERB,
            vec![
                pct("centerInput", "Center Input", 100.0, 0.0, 100.0),
                pct("roomSize", "Room Size", 50.0, 0.0, 100.0),
                num("decay", "Decay", 1.5, 0.1, 20.0, "s", 2),
                ms("predelay", "Pre-Delay", 20.0, 0.0, 200.0),
                pct("damping", "Damping", 40.0, 0.0, 100.0),
                pct("early", "Early Reflections", 40.0, 0.0, 100.0),
                hz("lowCut", "Low Frequency Cut", 20.0, 20.0, 1000.0),
                hz("highCut", "High Frequency Cut", 12000.0, 1000.0, 20000.0),
                pct("width", "Width", 100.0, 0.0, 100.0),
                pct("dry", "Dry", 80.0, 0.0, 100.0),
                pct("wet", "Wet", 30.0, 0.0, 100.0),
            ],
        ),
        // ---- Special ----
        audio(
            "binauralizer",
            "Binauralizer - Ambisonics",
            A_SPECIAL,
            vec![
                num("angle", "Speaker Angle", 30.0, 0.0, 90.0, "°", 0),
                num("headSize", "Head Size", 17.5, 12.0, 24.0, "cm", 1),
                pct("mix", "Mix", 100.0, 0.0, 100.0),
            ],
        ),
        audio(
            "distortion",
            "Distortion",
            A_SPECIAL,
            vec![
                db("drive", "Drive", 12.0, 0.0, 48.0),
                ch("curve", "Curve", &["Soft Clip", "Hard Clip", "Tube", "Foldback"], 0),
                pct("symmetry", "Asymmetry", 0.0, -100.0, 100.0),
                hz("tone", "Tone", 20000.0, 500.0, 20000.0),
                db("output", "Output Gain", 0.0, -48.0, 12.0),
                pct("mix", "Mix", 100.0, 0.0, 100.0),
            ],
        ),
        audio("fillLeft", "Fill Left with Right", A_SPECIAL, vec![]),
        audio("fillRight", "Fill Right with Left", A_SPECIAL, vec![]),
        audio(
            "guitarSuite",
            "GuitarSuite",
            A_SPECIAL,
            vec![
                pct("compressor", "Compressor", 30.0, 0.0, 100.0),
                pct("distortion", "Distortion", 40.0, 0.0, 100.0),
                ch("distType", "Distortion Type", &["Soft", "Hard", "Fuzz"], 0),
                ch("amp", "Amplifier", &["None", "Clean Combo", "British Stack", "Tweed", "Modern High Gain"], 1),
                ch("filter", "Filter", &["None", "Low Pass", "High Pass", "Band Pass"], 0),
                hz("filterFreq", "Filter Frequency", 2000.0, 100.0, 10000.0),
                pct("filterRes", "Filter Resonance", 20.0, 0.0, 100.0),
                pct("mix", "Mix", 100.0, 0.0, 100.0),
                db("output", "Output Gain", 0.0, -24.0, 12.0),
            ],
        ),
        audio("invertA", "Invert", A_SPECIAL, vec![]),
        audio("loudnessRadar", "Loudness Meter", A_SPECIAL, vec![num("target", "Target Loudness", -23.0, -36.0, -5.0, "LUFS", 1)]),
        audio(
            "mastering",
            "Mastering",
            A_SPECIAL,
            vec![
                db("eqLow", "Low Shelf Gain", 0.0, -12.0, 12.0),
                hz("eqMidFreq", "Peak Frequency", 1000.0, 100.0, 10000.0),
                db("eqMid", "Peak Gain", 0.0, -12.0, 12.0),
                db("eqHigh", "High Shelf Gain", 0.0, -12.0, 12.0),
                pct("reverb", "Reverb Amount", 0.0, 0.0, 100.0),
                pct("exciter", "Exciter Amount", 0.0, 0.0, 100.0),
                ch("exciterMode", "Exciter Mode", &["Retro", "Tape", "Tube"], 1),
                pct("widener", "Widener", 100.0, 0.0, 200.0),
                pct("loudness", "Loudness Maximizer", 0.0, 0.0, 100.0),
                db("output", "Output Gain", 0.0, -24.0, 12.0),
            ],
        ),
        audio(
            "pannerAmbisonics",
            "Panner - Ambisonics",
            A_SPECIAL,
            vec![
                num("pan", "Pan", 0.0, -180.0, 180.0, "°", 1),
                num("tilt", "Tilt", 0.0, -90.0, 90.0, "°", 1),
                num("roll", "Roll", 0.0, -180.0, 180.0, "°", 1),
            ],
        ),
        audio("swapChannels", "Swap Channels", A_SPECIAL, vec![]),
        audio("vocalEnhancer", "Vocal Enhancer", A_SPECIAL, vec![ch("mode", "Mode", &["Male", "Female", "Music"], 0)]),
        // ---- Stereo Imagery ----
        audio(
            "stereoExpander",
            "Stereo Expander",
            A_STEREO,
            vec![num("centerPan", "Center Channel Pan", 0.0, -100.0, 100.0, "", 0), pct("expand", "Stereo Expand", 100.0, 0.0, 300.0)],
        ),
        audio("stereoWidth", "Stereo Width", A_STEREO, vec![fs("width", "Width", 100.0, (0.0, 200.0), (0.0, 200.0), "%", 0)]),
        // ---- Time and Pitch ----
        audio(
            "pitchShifter",
            "Pitch Shifter",
            A_TIME,
            vec![
                fs("semitones", "Semi-tones", 0.0, (-12.0, 12.0), (-12.0, 12.0), "", 0),
                fs("cents", "Cents", 0.0, (-100.0, 100.0), (-100.0, 100.0), "", 0),
            ],
        ),
        // ---- loose items ----
        audio("balanceA", "Balance", A_ROOT, vec![num("balance", "Balance", 0.0, -1.0, 1.0, "ratio", 3)]),
        audio("mute", "Mute", A_ROOT, vec![mute_param()]),
        audio("volumeA", "Volume", A_ROOT, vec![b("bypass", "Bypass", false), fs("level", "Level", 0.0, (-96.0, 15.0), (-60.0, 15.0), "dB", 1)]),
    ]
}

fn db_ms_lookahead() -> ParamDef {
    fs("lookahead", "Look-Ahead Time", 7.0, (0.0, 30.0), (0.0, 30.0), "ms", 1)
}

/// Mute is keyframed to silence passages, so it is animatable (unlike most toggles).
fn mute_param() -> ParamDef {
    let mut p = b("mute", "Mute", false);
    p.animatable = true;
    p
}

/// Ids of the effects listed in the Audio Effects bin (excluding Audio Units).
pub const AUDIO_EFFECT_SET: [&str; 53] = [
    "amplify",
    "channelMixerA",
    "channelVolumeA",
    "deesser",
    "dynamicsRack",
    "dynamics",
    "hardLimiter",
    "multibandCompressor",
    "singleBandCompressor",
    "tubeCompressor",
    "analogDelay",
    "delay",
    "multitapDelay",
    "bandpass",
    "bass",
    "fftFilter",
    "graphicEq",
    "graphicEq20",
    "graphicEq30",
    "highpass",
    "lowpass",
    "notch",
    "parametricEq",
    "scientificFilter",
    "simpleNotch",
    "simpleEq",
    "treble",
    "chorusFlanger",
    "flanger",
    "phaser",
    "declicker",
    "dehummer",
    "denoise",
    "dereverb",
    "convolutionReverb",
    "studioReverb",
    "surroundReverb",
    "binauralizer",
    "distortion",
    "fillLeft",
    "fillRight",
    "guitarSuite",
    "invertA",
    "loudnessRadar",
    "mastering",
    "pannerAmbisonics",
    "swapChannels",
    "vocalEnhancer",
    "stereoExpander",
    "pitchShifter",
    "balanceA",
    "mute",
    "volumeA",
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effect::{EffectKind, find_effect};

    #[test]
    fn audio_effect_set_is_complete_and_foldered() {
        let mut seen = std::collections::HashSet::new();
        for id in AUDIO_EFFECT_SET {
            assert!(seen.insert(id), "duplicate {id}");
            let d = find_effect(id).unwrap_or_else(|| panic!("missing {id}"));
            assert_eq!(d.kind, EffectKind::Audio, "{id}");
            assert!(!d.intrinsic, "{id}");
            assert_eq!(d.category.first(), Some(&"Audio Effects"), "{id}");
        }
        let folder = |id: &str| find_effect(id).unwrap().category.get(1).copied();
        assert_eq!(folder("multibandCompressor"), Some("Amplitude and Compression"));
        assert_eq!(folder("multitapDelay"), Some("Delay and Echo"));
        assert_eq!(folder("graphicEq30"), Some("Filter and EQ"));
        assert_eq!(folder("phaser"), Some("Modulation"));
        assert_eq!(folder("declicker"), Some("Noise Reduction/Restoration"));
        assert_eq!(folder("surroundReverb"), Some("Reverb"));
        assert_eq!(folder("guitarSuite"), Some("Special"));
        assert_eq!(folder("stereoExpander"), Some("Stereo Imagery"));
        assert_eq!(folder("pitchShifter"), Some("Time and Pitch"));
        assert_eq!(folder("mute"), None, "loose item");
    }

    #[test]
    fn parametric_eq_keeps_the_three_band_ids() {
        let d = find_effect("parametricEq").unwrap();
        for id in ["lowFreq", "lowGain", "midFreq", "midGain", "midQ", "highFreq", "highGain"] {
            assert!(d.param(id).is_some(), "{id}");
        }
    }
}
