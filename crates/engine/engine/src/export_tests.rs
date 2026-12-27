//! Export through engine commands: every built-in preset exports the demo sequence
//! and ffprobe (an external test oracle only) confirms codec / size / rate / bitrate; the user
//! preset library; the export queue (order, cancel, retry, several sequences and time spans);
//! presets through file.export; time spans and caption sidecars.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use kition_film_project::ItemId;
use kition_media_time::FrameRate;

use crate::{Services, Session};

#[test]
fn hostile_export_ranges_are_rejected_without_panicking() {
    let mut session = demo();
    for params in [
        json!({"timeSpan":"custom", "start":i64::MIN, "end":i64::MAX}),
        json!({"timeSpan":"custom", "start":-254016000000_i64, "end":100_000}),
        json!({"timeSpan":"custom", "start":100_000, "end":100_000}),
    ] {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| session.execute("export.resolve", params)));
        assert!(result.is_ok(), "a hostile export range must not panic");
        assert!(result.unwrap().is_err());
    }
}

/// What the commands' parameters list as a codec or a format can be written: H.265, for which there is
/// no encoder, was listed and every export of it failed.
#[test]
fn every_codec_the_parameters_list_has_an_encoder() {
    let listed = |params: &str, key: &str| -> Vec<String> {
        let Some((_, rest)) = params.split_once(&format!("\"{key}\":\"")) else { return Vec::new() };
        rest.split('"').next().unwrap_or_default().split('|').map(str::to_owned).collect()
    };
    let mut seen = 0;
    for spec in crate::commands::command_specs() {
        if spec.id != "file.export" && !spec.id.starts_with("export.") {
            continue;
        }
        for name in listed(spec.params, "codec").iter().chain(&listed(spec.params, "format")) {
            let Some(format) = kition_film_export::Format::from_name(name) else { continue };
            assert!(kition_film_export::available(format), "{}: {name} has no encoder", spec.id);
            seen += 1;
        }
    }
    assert!(seen > 20, "{seen} names read");
    let refused = demo().execute("file.export", json!({"format": "mp4", "codec": "hevc", "wait": true})).unwrap_err().to_string();
    assert!(refused.contains("use h264"), "{refused}");
}

/// A scratch directory under the workspace `target/`, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let d = kition_film_testkit::workspace_root().join("target").join("export-tests").join(format!("engine-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Scratch(d)
    }
    fn path(&self, name: &str) -> String {
        self.0.join(name).to_string_lossy().to_string()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn demo() -> Session {
    let mut s = Session::default();
    s.execute("file.openDemoProject", json!({})).unwrap();
    s
}

#[test]
fn export_integer_parameters_cannot_wrap_or_overflow() {
    let mut s = demo();
    for (name, too_big) in [
        ("bitrate", json!((u64::from(u32::MAX) + 1) * 1000)),
        ("maxBitrate", json!((u64::from(u32::MAX) + 1) * 1000)),
        ("keyframeDistance", json!(u64::from(u32::MAX) + 1)),
    ] {
        for value in [json!(-1), json!(1.5), too_big] {
            let mut params = json!({});
            params[name] = value;
            assert!(s.execute("export.resolve", params).is_err(), "{name}");
        }
    }
    assert!(s.execute("export.resolve", json!({"bitrate":u64::from(u32::MAX) * 1000})).is_ok());
    assert!(s.execute("export.resolve", json!({"bitrate":8_000_000.0, "keyframeDistance":48.0})).is_ok(), "integer-valued floats are integers");
}

fn probe(path: &str) -> Option<Value> {
    let ffprobe = kition_film_testkit::ffprobe_or_skip("export presets")?;
    let out = std::process::Command::new(ffprobe).args(["-v", "error", "-of", "json", "-show_format", "-show_streams", path]).output().unwrap();
    assert!(out.status.success(), "{path}: {}", String::from_utf8_lossy(&out.stderr));
    Some(serde_json::from_slice(&out.stdout).unwrap())
}

fn stream<'a>(j: &'a Value, kind: &str) -> Option<&'a Value> {
    j["streams"].as_array().unwrap().iter().find(|s| s["codec_type"] == kind)
}

fn num(v: &Value) -> f64 {
    v.as_str().and_then(|s| s.parse().ok()).or_else(|| v.as_f64()).unwrap_or(f64::NAN)
}

fn files_in(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
    v.sort();
    v
}

/// Every built-in preset: a quarter second of the demo sequence (seven frames at 23.976) exported
/// with `file.export {format, preset}`; ffprobe checks container, codec, profile, frame size, frame
/// rate and audio format, and the data rate where the codec fixes it.
#[test]
fn every_builtin_preset_exports_and_ffprobe_confirms() {
    let mut s = demo();
    let presets = s.execute("export.presets.list", json!({})).unwrap()["presets"].as_array().unwrap().clone();
    assert!(presets.len() >= 24);
    let dir = Scratch::new("presets");
    for pr in &presets {
        let name = pr["name"].as_str().unwrap();
        let sub = dir.0.join(format!("p{}", kition_film_export::presets::preset_key(name)));
        std::fs::create_dir_all(&sub).unwrap();
        let path = sub.join("Demo").to_string_lossy().to_string();
        let params = json!({"preset": name, "path": path, "timeSpan": "custom", "start": 254016000000_i64, "end": 317520000000_i64, "wait": true});
        let frames = s.execute("export.resolve", params.clone()).unwrap()["frames"].as_u64().unwrap();
        let settings = s.execute("export.presets.get", json!({"name": name})).unwrap()["settings"].clone();
        // file.export names the file type: the preset's container
        let container = serde_json::from_value::<kition_film_export::ExportSettings>(settings.clone()).unwrap().extension();
        let mut params = params;
        params["format"] = json!(container);
        let r = s.execute("file.export", params).unwrap_or_else(|e| panic!("{name}: {e}"));
        let out = r["path"].as_str().unwrap().to_string();
        let fmt = settings["format"].as_str().unwrap().to_string();
        let (w, h) = match settings["frameSize"].as_array() {
            Some(a) => (a[0].as_u64().unwrap(), a[1].as_u64().unwrap()),
            None => (1920, 1080),
        };
        if matches!(fmt.as_str(), "png" | "tiff" | "bmp") {
            let files = files_in(&sub);
            let ext = Path::new(&out).extension().unwrap().to_string_lossy().to_string();
            assert_eq!(frames, 7, "frames 23..=29 at 23.976 fps");
            let want: Vec<String> = (0..frames).map(|i| format!("Demo{i:03}.{ext}")).collect();
            assert_eq!(files, want, "{name}");
            if let Some(j) = probe(&sub.join(&want[0]).to_string_lossy()) {
                let v = stream(&j, "video").unwrap();
                let codec = match fmt.as_str() {
                    "png" => "png",
                    "tiff" => "tiff",
                    _ => "bmp",
                };
                assert_eq!(v["codec_name"], codec, "{name}");
                assert_eq!((v["width"].as_u64().unwrap(), v["height"].as_u64().unwrap()), (w, h), "{name}");
            }
            continue;
        }
        assert!(Path::new(&out).exists(), "{name}: {out}");
        let Some(j) = probe(&out) else { continue };
        let fmt_name = j["format"]["format_name"].as_str().unwrap();
        match fmt.as_str() {
            "wav" | "aiff" => {
                let a = stream(&j, "audio").unwrap();
                let bits = settings["audio"]["bits"].as_u64().unwrap();
                let codec = match (fmt.as_str(), bits) {
                    ("wav", 24) => "pcm_s24le",
                    ("wav", _) => "pcm_s16le",
                    (_, 24) => "pcm_s24be",
                    _ => "pcm_s16be",
                };
                assert_eq!(a["codec_name"], codec, "{name}");
                assert_eq!(a["sample_rate"], "48000", "{name}");
                assert_eq!(a["channels"], 2, "{name}");
                assert!((num(&j["format"]["duration"]) - 0.25).abs() < 0.01, "{name}: {}", j["format"]["duration"]);
                continue;
            }
            "gif" => {
                let v = stream(&j, "video").unwrap();
                assert_eq!(v["codec_name"], "gif");
                assert_eq!((v["width"].as_u64().unwrap(), v["height"].as_u64().unwrap()), (640, 360));
                continue;
            }
            "mxf-opatom" => {
                // Avid style: picture only in Demo.mxf, one mono PCM file per channel
                assert_eq!(fmt_name, "mxf", "{name}");
                assert_eq!(j["streams"].as_array().unwrap().len(), 1, "{name}");
                assert_eq!(stream(&j, "video").unwrap()["codec_name"], "dnxhd", "{name}");
                for k in 1..=2 {
                    let a = probe(&format!("{}_A{k}.mxf", out.trim_end_matches(".mxf"))).unwrap();
                    let a = stream(&a, "audio").unwrap();
                    assert_eq!((a["codec_name"].as_str(), a["channels"].as_u64()), (Some("pcm_s24le"), Some(1)), "{name} A{k}");
                }
                continue;
            }
            _ => {}
        }
        let v = stream(&j, "video").unwrap_or_else(|| panic!("{name}: no video"));
        assert_eq!((v["width"].as_u64().unwrap(), v["height"].as_u64().unwrap()), (w, h), "{name}");
        assert_eq!(v["r_frame_rate"], "24000/1001", "{name}");
        let a = stream(&j, "audio").unwrap_or_else(|| panic!("{name}: no audio"));
        assert_eq!(a["sample_rate"], "48000", "{name}");
        assert_eq!(a["channels"], 2, "{name}");
        let vbr = num(&v["bit_rate"]) / 1e6;
        let px = (w * h) as f64 / (1920.0 * 1080.0) * (24000.0 / 1001.0) / 29.97;
        match fmt.as_str() {
            "h264" => {
                assert!(fmt_name.contains("mp4"), "{name}: {fmt_name}");
                assert_eq!(v["codec_name"], "h264", "{name}");
                assert_eq!(v["profile"], "High", "{name}");
                assert_eq!(a["codec_name"], "aac", "{name}");
                assert!((num(&a["bit_rate"]) / 1000.0 - 320.0).abs() < 80.0, "{name}: AAC {}", a["bit_rate"]);
            }
            "prores" => {
                assert!(fmt_name.contains("mov"), "{name}: {fmt_name}");
                assert_eq!(v["codec_name"], "prores", "{name}");
                let (profile, mbps) = match settings["proresProfile"].as_str().unwrap() {
                    "proxy" => ("Proxy", 45.0),
                    "lt" => ("LT", 102.0),
                    "standard" => ("Standard", 147.0),
                    _ => ("HQ", 220.0),
                };
                assert_eq!(v["profile"], profile, "{name}");
                assert!(vbr <= mbps * px * 1.5, "{name}: {vbr:.1} Mb/s vs nominal {:.1}", mbps * px);
                assert_eq!(a["codec_name"], "pcm_s24le", "{name}");
            }
            "dnxhr" => {
                assert_eq!(v["codec_name"], "dnxhd", "{name}");
                let p = settings["dnxProfile"].as_str().unwrap().to_ascii_uppercase();
                assert_eq!(v["profile"], format!("DNXHR {p}"), "{name}");
                let mbps = match p.as_str() {
                    "LB" => 45.0,
                    "SQ" => 145.0,
                    _ => 220.0,
                };
                assert!((vbr / (mbps * px) - 1.0).abs() < 0.25, "{name}: {vbr:.1} Mb/s vs nominal {:.1}", mbps * px);
                assert_eq!(a["codec_name"], "pcm_s24le", "{name}");
            }
            "apv" => {
                assert!(fmt_name.contains("mov"), "{name}: {fmt_name}");
                assert_eq!(v["codec_name"], "apv", "{name}");
                let p = settings["apvProfile"].as_str().unwrap();
                let idc = match p {
                    "422-10" => "33",
                    "422-12" => "44",
                    "444-10" => "55",
                    "444-12" => "66",
                    "4444-10" => "77",
                    "4444-12" => "88",
                    "400-10" => "99",
                    other => other,
                };
                let got_profile = v["profile"].as_str().unwrap_or("");
                assert!(got_profile == p || got_profile == idc, "{name}: profile {got_profile} != {p} ({idc})");
                assert_eq!(a["codec_name"], "pcm_s24le", "{name}");
            }
            "mxf-op1a" => {
                assert_eq!(fmt_name, "mxf", "{name}");
                let codec = match settings["mxfVideoCodec"].as_str().unwrap() {
                    "proRes" => "prores",
                    "h264" => "h264",
                    _ => "dnxhd",
                };
                assert_eq!(v["codec_name"], codec, "{name}");
                assert_eq!(a["codec_name"], "pcm_s24le", "{name}");
            }
            other => panic!("{name}: unexpected format {other}"),
        }
    }
}

/// H.264 bitrate control over three seconds of the demo: the adaptive Match Source preset
/// targets width × height × fps × bpp, the 1080p delivery presets their fixed targets; ffprobe's
/// measured video bitrate stays within the VBR maximum and close to the target.
#[test]
fn h264_presets_hit_their_bitrates() {
    let mut s = demo();
    let dir = Scratch::new("bitrate");
    for (preset, target_kbps, max_kbps) in [
        ("Match Source – Adaptive High Bitrate", 1920.0 * 1080.0 * (24000.0 / 1001.0) * 0.2 / 1000.0, 1.5),
        ("YouTube 1080p Full HD", 16_000.0, 20.0 / 16.0),
        ("Vimeo 1080p Full HD", 18_000.0, 24.0 / 18.0),
    ] {
        let path = dir.path(&format!("{}.mp4", kition_film_export::presets::preset_key(preset)));
        s.execute(
            "file.export",
            json!({"format": "mp4", "preset": preset, "path": path, "timeSpan": "custom", "start": 0, "end": 762048000000_i64, "audio": false, "wait": true}),
        )
        .unwrap();
        let Some(j) = probe(&path) else { return };
        let v = stream(&j, "video").unwrap();
        let kbps = num(&v["bit_rate"]) / 1000.0;
        eprintln!("{preset}: {kbps:.0} kbps (target {target_kbps:.0})");
        assert!(kbps <= target_kbps * max_kbps * 1.1, "{preset}: {kbps:.0} kbps over the maximum");
        assert!(kbps >= target_kbps * 0.5, "{preset}: {kbps:.0} kbps far under the target {target_kbps:.0}");
    }
}

#[test]
fn user_presets_persist_with_favourites_import_and_export() {
    let dir = Scratch::new("library");
    let mut s = demo();
    s.export_presets.set_dir(&dir.0);
    // a custom preset from a built-in plus overrides
    s.execute(
        "export.presets.save",
        json!({"name": "Review 720p", "from": "YouTube 1080p Full HD", "width": 1280, "height": 720, "bitrate": 5_000_000, "description": "client review"}),
    )
    .unwrap();
    let got = s.execute("export.presets.get", json!({"name": "review 720P"})).unwrap();
    assert_eq!(got["builtin"], false);
    assert_eq!(got["settings"]["frameSize"], json!([1280, 720]));
    assert_eq!(got["settings"]["bitrate"], 5_000_000);
    assert!(s.execute("export.presets.save", json!({"name": "YouTube 1080p Full HD"})).is_err(), "built-in names are reserved");
    assert!(s.execute("export.presets.delete", json!({"name": "Apple ProRes 422 HQ"})).is_err(), "built-ins cannot be deleted");
    // favourites
    s.execute("export.presets.favorite", json!({"name": "Apple ProRes 422 HQ"})).unwrap();
    s.execute("export.presets.favorite", json!({"name": "Review 720p", "favorite": true})).unwrap();
    let favs = s.execute("export.presets.list", json!({"favorites": true})).unwrap()["presets"].as_array().unwrap().len();
    assert_eq!(favs, 2);
    let hits = s.execute("export.presets.list", json!({"query": "prores"})).unwrap()["presets"].as_array().unwrap().len();
    assert_eq!(hits, 5, "four QuickTime ProRes presets and MXF OP1a ProRes 422 HQ");
    // persisted: a fresh session with the same data directory sees both
    let mut s2 = demo();
    s2.export_presets.set_dir(&dir.0);
    assert!(s2.export_presets.find("Review 720p").is_some());
    assert!(s2.export_presets.is_favorite("Apple ProRes 422 HQ"));
    // export → delete → import
    let file = dir.path("mine.json");
    s2.execute("export.presets.export", json!({"path": file, "names": ["Review 720p"]})).unwrap();
    s2.execute("export.presets.delete", json!({"name": "Review 720p"})).unwrap();
    assert!(s2.export_presets.find("Review 720p").is_none());
    let imp = s2.execute("export.presets.import", json!({"path": file})).unwrap();
    assert_eq!(imp["imported"], json!(["Review 720p"]));
    // and it exports
    let out = dir.path("review.mp4");
    s2.execute(
        "file.export",
        json!({"format": "mp4", "preset": "Review 720p", "path": out, "timeSpan": "custom", "start": 0, "end": 63504000000_i64, "wait": true}),
    )
    .unwrap();
    if let Some(j) = probe(&out) {
        assert_eq!(stream(&j, "video").unwrap()["width"], 1280);
    }
    assert!(s2.execute("export.presets.import", json!({"path": dir.path("missing.json")})).is_err());
}

/// A preset file holds every setting, each section whole: a preset whose settings lack a member,
/// or hold a section without one of its members, is refused and names what is missing.
#[test]
fn a_preset_file_missing_a_setting_is_refused() {
    let mut s = demo();
    let dir = Scratch::new("preset-partial");
    let file = dir.path("mine.json");
    s.execute("export.presets.save", json!({"name": "Review 720p", "from": "YouTube 1080p Full HD", "width": 1280, "height": 720})).unwrap();
    s.execute("export.presets.export", json!({"path": file, "names": ["Review 720p"]})).unwrap();
    s.execute("export.presets.delete", json!({"name": "Review 720p"})).unwrap();
    let whole: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    // the file as written imports
    assert_eq!(s.execute("export.presets.import", json!({"path": file})).unwrap()["imported"], json!(["Review 720p"]));
    s.execute("export.presets.delete", json!({"name": "Review 720p"})).unwrap();
    // without the audio section
    let mut missing = whole.clone();
    missing["presets"][0]["settings"].as_object_mut().unwrap().remove("audio");
    std::fs::write(&file, serde_json::to_vec(&missing).unwrap()).unwrap();
    let e = s.execute("export.presets.import", json!({"path": file})).unwrap_err().to_string();
    assert!(e.contains("audio"), "{e}");
    // with an audio section that lacks its bit depth
    let mut partial = whole.clone();
    partial["presets"][0]["settings"]["audio"].as_object_mut().unwrap().remove("bits");
    std::fs::write(&file, serde_json::to_vec(&partial).unwrap()).unwrap();
    let e = s.execute("export.presets.import", json!({"path": file})).unwrap_err().to_string();
    assert!(e.contains("bits"), "{e}");
    assert!(s.export_presets.find("Review 720p").is_none());
    // without any one member, at any depth: every setting and every member of every section
    // (audio, the effects' overlays, limiter and loudness, metadata). A member the writer writes as
    // `null` is an unset option and is not in this list.
    fn members(value: &Value, path: &[String], out: &mut Vec<Vec<String>>) {
        let Some(object) = value.as_object() else { return };
        for (key, member) in object {
            let at: Vec<String> = path.iter().cloned().chain([key.clone()]).collect();
            if path.is_empty() || !member.is_null() {
                out.push(at.clone());
            }
            members(member, &at, out);
        }
    }
    let mut paths = Vec::new();
    members(&whole["presets"][0]["settings"], &[], &mut paths);
    for section in ["audio", "effects", "metadata"] {
        assert!(paths.iter().any(|p| p.len() > 1 && p[0] == section), "{section} has members");
    }
    for section in ["imageOverlay", "nameOverlay", "timecodeOverlay", "videoLimiter", "loudness"] {
        assert!(paths.iter().any(|p| p.len() > 2 && p[1] == section), "effects.{section} has members");
    }
    for path in &paths {
        let mut lacking = whole.clone();
        let (last, parents) = path.split_last().unwrap();
        let mut at = &mut lacking["presets"][0]["settings"];
        for key in parents {
            at = &mut at[key.as_str()];
        }
        at.as_object_mut().unwrap().remove(last.as_str());
        std::fs::write(&file, serde_json::to_vec(&lacking).unwrap()).unwrap();
        let e =
            s.execute("export.presets.import", json!({"path": file})).err().unwrap_or_else(|| panic!("{} is refused", path.join("."))).to_string();
        assert!(e.contains(last.as_str()), "{}: {e}", path.join("."));
    }
    assert!(s.export_presets.find("Review 720p").is_none());
    // the user library: a library file holding a preset that lacks a member loads no preset
    let library = Scratch::new("preset-partial-library");
    std::fs::write(library.0.join("export-presets.json"), serde_json::to_vec(&whole).unwrap()).unwrap();
    let mut loaded = demo();
    loaded.export_presets.set_dir(&library.0);
    assert!(loaded.export_presets.find("Review 720p").is_some(), "the library as written loads");
    std::fs::write(library.0.join("export-presets.json"), serde_json::to_vec(&missing).unwrap()).unwrap();
    let mut refused = demo();
    refused.export_presets.set_dir(&library.0);
    assert!(refused.export_presets.find("Review 720p").is_none(), "a library preset without `audio` is refused");
}

fn queue(s: &mut Session) -> Vec<Value> {
    s.execute("export.queue.list", json!({})).unwrap()["items"].as_array().unwrap().clone()
}

#[test]
fn queue_orders_cancels_and_retries() {
    let mut s = demo();
    let dir = Scratch::new("queue");
    let add = |s: &mut Session, name: &str, preset: &str| -> u64 {
        let r = s
            .execute("export.queue.add", json!({"preset": preset, "path": dir.path(name), "timeSpan": "custom", "start": 0, "end": 63504000000_i64}))
            .unwrap();
        r["added"][0].as_u64().unwrap()
    };
    let a = add(&mut s, "a.mp4", "Match Source – Adaptive Low Bitrate");
    let b = add(&mut s, "b.mov", "Apple ProRes 422 Proxy");
    let c = add(&mut s, "c.wav", "Waveform Audio 48 kHz 16-bit");
    let d = add(&mut s, "d.mp4", "Match Source – Adaptive Low Bitrate");
    assert!(queue(&mut s).iter().all(|i| i["status"] == "ready"));
    // reorder: c to the front, a one down
    s.execute("export.queue.move", json!({"id": c, "to": 0})).unwrap();
    s.execute("export.queue.move", json!({"id": a, "by": 1})).unwrap();
    let order: Vec<u64> = queue(&mut s).iter().map(|i| i["id"].as_u64().unwrap()).collect();
    assert_eq!(order, [c, b, a, d]);
    // cancel one before it starts, then run the queue to completion
    s.execute("export.queue.cancel", json!({"id": d})).unwrap();
    s.execute("export.queue.start", json!({"wait": true})).unwrap();
    let items = queue(&mut s);
    let status = |id: u64| items.iter().find(|i| i["id"] == id).unwrap()["status"].clone();
    assert_eq!([status(c), status(b), status(a), status(d)], [json!("done"), json!("done"), json!("done"), json!("cancelled")]);
    // jobs ran in queue order
    let job = |id: u64| items.iter().find(|i| i["id"] == id).unwrap()["job"].as_u64().unwrap();
    assert!(job(c) < job(b) && job(b) < job(a));
    for f in ["a.mp4", "b.mov", "c.wav"] {
        assert!(Path::new(&dir.path(f)).exists(), "{f}");
    }
    assert!(!Path::new(&dir.path("d.mp4")).exists());
    // retry the cancelled one
    s.execute("export.queue.retry", json!({"id": d, "start": true, "wait": true})).unwrap();
    assert_eq!(queue(&mut s).iter().find(|i| i["id"] == d).unwrap()["status"], "done");
    assert!(Path::new(&dir.path("d.mp4")).exists());
    assert!(s.execute("export.queue.retry", json!({"id": 999})).is_err());
    // clear finished
    s.execute("export.queue.clear", json!({})).unwrap();
    assert!(queue(&mut s).is_empty());
}

#[test]
fn queue_cancels_a_running_export_and_retries_a_failed_one() {
    let mut s = demo();
    let dir = Scratch::new("queue-cancel");
    // a long encode, cancelled while it runs
    let long = s
        .execute("export.queue.add", json!({"preset": "Apple ProRes 422 HQ", "path": dir.path("long.mov"), "timeSpan": "entire", "start": true}))
        .unwrap()["added"][0]
        .as_u64()
        .unwrap();
    assert_eq!(queue(&mut s)[0]["status"], "encoding");
    s.execute("export.queue.cancel", json!({"id": long, "wait": true})).unwrap();
    assert_eq!(queue(&mut s)[0]["status"], "cancelled");
    // a failure (the output directory cannot be created: a file is in the way) and a retry
    std::fs::write(dir.path("blocker"), b"x").unwrap();
    let bad = s
        .execute(
            "export.queue.add",
            json!({"preset": "Waveform Audio 48 kHz 16-bit", "path": dir.path("blocker/x.wav"), "timeSpan": "custom", "start": 0, "end": 25401600000_i64}),
        )
        .unwrap()["added"][0]
        .as_u64()
        .unwrap();
    s.execute("export.queue.start", json!({"wait": true})).unwrap();
    let it = queue(&mut s).into_iter().find(|i| i["id"] == bad).unwrap();
    assert_eq!(it["status"], "failed");
    assert!(it["error"].as_str().unwrap().contains("I/O"), "{it}");
    s.execute("export.queue.retry", json!({"id": bad})).unwrap();
    assert_eq!(queue(&mut s).into_iter().find(|i| i["id"] == bad).unwrap()["status"], "ready");
    s.execute("export.queue.remove", json!({"id": bad})).unwrap();
    assert!(queue(&mut s).iter().all(|i| i["id"] != bad));
}

#[test]
fn jobs_and_queue_items_report_the_time_they_have_left() {
    use std::sync::atomic::Ordering;
    use std::time::Duration;

    use crate::export_tools::QueueStatus;
    let mut s = demo();
    let dir = Scratch::new("eta");
    let job = crate::Job { id: 77, label: "Exporting".into(), progress: Default::default(), result: Default::default() };
    job.progress.total.store(1000, Ordering::Relaxed);
    assert!(job.to_json()["eta"].is_null(), "no speed measured yet");
    // 50 units a second for 5 s, read from the near future (the JSON reads the real clock, which is then behind them)
    let t0 = web_time::Instant::now() + Duration::from_secs(60);
    for i in 0..=50u64 {
        job.progress.done.store(i * 5, Ordering::Relaxed);
        job.progress.eta_at(t0 + Duration::from_millis(i * 100));
    }
    let eta = job.to_json()["eta"].as_f64().expect("a number once the job has a speed");
    assert!((eta - 15_000.0).abs() < 500.0, "750 units left at 50 a second: {eta} ms");
    s.jobs.push(job);

    // a queue item encoding that job shows it; one that waits shows nothing
    for name in ["a.wav", "b.wav"] {
        s.execute(
            "export.queue.add",
            json!({"preset": "Waveform Audio 48 kHz 16-bit", "path": dir.path(name), "timeSpan": "custom", "start": 0, "end": 63504000000_i64}),
        )
        .unwrap();
    }
    s.export_queue.items[0].status = QueueStatus::Encoding;
    s.export_queue.items[0].job = Some(77);
    let items = queue(&mut s);
    assert!((items[0]["eta"].as_f64().expect("encoding") - 15_000.0).abs() < 500.0, "{}", items[0]);
    assert_eq!(items[0]["status"], "encoding");
    assert!(items[1]["eta"].is_null(), "{}", items[1]);
    // and `job.list` carries it too
    let jobs = s.execute("job.list", json!({})).unwrap();
    let listed =
        jobs["jobs"].as_array().or(jobs.as_array()).expect("a list of jobs").iter().find(|j| j["id"] == 77).cloned().expect("the job is listed");
    assert!(listed["eta"].as_f64().is_some(), "{listed}");
}

#[test]
fn hardware_encoding_is_off_unless_asked_for() {
    use kition_film_export::HardwareEncoding::{Auto, Off};
    let s = demo();
    let setting = |p: Value| crate::export_tools::settings_from_params(&s, &p, "file.export").map(|(_, st)| st.hardware_encoding);
    assert_eq!(setting(json!({"path": "x.mp4"})).unwrap(), Off);
    assert_eq!(setting(json!({"path": "x.mp4", "hardwareEncoding": "auto"})).unwrap(), Auto);
    assert_eq!(setting(json!({"path": "x.mp4", "hardwareEncoding": "off"})).unwrap(), Off);
    // a boolean is understood too: true is auto
    assert_eq!(setting(json!({"path": "x.mp4", "hardwareEncoding": true})).unwrap(), Auto);
    assert_eq!(setting(json!({"path": "x.mp4", "hardwareEncoding": false})).unwrap(), Off);
    // anything else names the choices
    let e = setting(json!({"path": "x.mp4", "hardwareEncoding": "gpu"})).unwrap_err().to_string();
    assert!(e.contains("off | auto"), "{e}");
    // and it travels in the settings object, with the default filling in when it is missing
    assert_eq!(setting(json!({"path": "x.mp4", "settings": {"hardwareEncoding": "auto"}})).unwrap(), Auto);
    let old: kition_film_export::ExportSettings = serde_json::from_value(json!({"format": "h264"})).unwrap();
    assert_eq!(old.hardware_encoding, Off);
}

#[test]
fn queue_exports_several_sequences_and_ranges() {
    let mut s = demo();
    let dir = Scratch::new("queue-many");
    let first = s.state.active_sequence.unwrap();
    let second =
        s.execute("sequence.new", json!({"name": "Second Cut", "width": 640, "height": 360, "fps": 25})).unwrap()["sequence"].as_u64().unwrap();
    let r = s
        .execute(
            "export.queue.add",
            json!({"preset": "Waveform Audio 48 kHz 16-bit", "path": format!("{}/", dir.0.display()), "sequences": [first.0, second], "timeSpan": "custom", "start": 0, "end": 127008000000_i64}),
        )
        .unwrap();
    assert_eq!(r["added"].as_array().unwrap().len(), 2);
    let r = s
        .execute(
            "export.queue.add",
            json!({"preset": "Waveform Audio 48 kHz 16-bit", "sequence": first.0, "path": dir.path("parts.wav"),
                   "timeSpans": [{"start": 0, "end": 127008000000_i64}, {"start": 254016000000_i64, "end": 317520000000_i64}]}),
        )
        .unwrap();
    assert_eq!(r["added"].as_array().unwrap().len(), 2);
    s.execute("export.queue.start", json!({"wait": true})).unwrap();
    assert!(queue(&mut s).iter().all(|i| i["status"] == "done"), "{:?}", queue(&mut s));
    let names = files_in(&dir.0);
    let first_name = s.project.item(first).unwrap().name.clone();
    assert!(names.contains(&format!("{first_name}.wav")), "{names:?}");
    assert!(names.contains(&"Second Cut.wav".to_string()), "{names:?}");
    assert!(names.contains(&"parts.wav".to_string()) && names.contains(&"parts_2.wav".to_string()), "{names:?}");
    let len = |f: &str| std::fs::metadata(dir.0.join(f)).unwrap().len();
    assert_eq!(len("parts_2.wav"), 44 + 12_000 * 4, "0.25 s of 16-bit stereo");
}

#[test]
fn queue_folder_paths_expand_home_and_take_either_separator() {
    let mut s = demo();
    let first = s.state.active_sequence.unwrap();
    let second =
        s.execute("sequence.new", json!({"name": "Second Cut", "width": 640, "height": 360, "fps": 25})).unwrap()["sequence"].as_u64().unwrap();
    let preset = "Waveform Audio 48 kHz 16-bit";
    // a folder that does not exist yet, named by a trailing `\`: each sequence keeps its own name
    s.execute("export.queue.add", json!({"preset": preset, "path": "not-yet-made\\", "sequences": [first.0, second]})).unwrap();
    let paths: Vec<String> = queue(&mut s).iter().map(|i| i["path"].as_str().unwrap().to_string()).collect();
    assert!(paths.iter().any(|p| p.ends_with("Second Cut.wav")), "{paths:?}");
    if let Some(home) = crate::media_browser::std_home_dir() {
        s.execute("export.queue.add", json!({"preset": preset, "path": "~/Exports/", "sequence": first.0})).unwrap();
        let last = queue(&mut s).last().unwrap()["path"].as_str().unwrap().to_string();
        assert!(last.starts_with(&home), "{last}");
    }
}

#[test]
fn file_export_takes_a_preset_whose_container_is_the_format() {
    let mut s = demo();
    let dir = Scratch::new("preset");
    let r = s
        .execute(
            "file.export",
            json!({"format": "mp4", "preset": kition_film_export::presets::DEFAULT_PRESET, "path": dir.path("quick"), "timeSpan": "custom", "start": 0, "end": 63504000000_i64, "wait": true}),
        )
        .unwrap();
    assert_eq!(r["preset"], kition_film_export::presets::DEFAULT_PRESET);
    assert_eq!(r["path"], dir.path("quick.mp4"));
    assert!(Path::new(&dir.path("quick.mp4")).exists());
    let r = s
        .execute(
            "file.export",
            json!({"format": "mov", "preset": "Apple ProRes 422 LT", "path": dir.path("q2"), "timeSpan": "custom", "start": 0, "end": 25401600000_i64, "wait": true}),
        )
        .unwrap();
    assert_eq!(r["preset"], "Apple ProRes 422 LT");
    assert!(Path::new(&dir.path("q2.mov")).exists());
}

#[test]
fn ranges_resolve_and_sidecar_captions_are_written() {
    let mut s = demo();
    let dir = Scratch::new("ranges");
    let fps = 24000.0 / 1001.0;
    let frames = |s: &mut Session, p: Value| s.execute("export.resolve", p).unwrap()["frames"].as_i64().unwrap();
    let whole = frames(&mut s, json!({"preset": "PNG Sequence", "timeSpan": "entire"}));
    let dur = s.active_sequence().unwrap().duration();
    assert_eq!(whole, (dur.seconds() * fps).ceil() as i64);
    s.execute("marker.markIn", json!({"time": 254016000000_i64})).unwrap();
    s.execute("marker.markOut", json!({"time": 508032000000_i64})).unwrap();
    let io = frames(&mut s, json!({"preset": "PNG Sequence", "timeSpan": "inOut"}));
    assert!((24..=26).contains(&io), "{io}");
    assert_eq!(frames(&mut s, json!({"preset": "PNG Sequence"})), io, "In/Out is the default");
    assert!(s.execute("export.resolve", json!({"timeSpan": "workArea"})).is_err(), "no work area");
    assert_eq!(frames(&mut s, json!({"preset": "Animated GIF 640×360", "timeSpan": "custom", "start": 0, "end": 508032000000_i64})), 30, "15 fps");
    let bare = frames(&mut s, json!({"preset": "Animated GIF 640×360", "start": 0, "end": 508032000000_i64}));
    assert_eq!(bare, 30, "start/end times without `range` are a custom range, not the In/Out or whole sequence");
    assert!(s.execute("export.resolve", json!({"start": 254016000000_i64})).is_err(), "a start without an end is an error");
    let res = s.execute("export.resolve", json!({"preset": "YouTube 2160p 4K Ultra HD"})).unwrap();
    assert_eq!(res["output"]["width"], 3840);
    assert!(res["summary"]["video"].as_str().unwrap().contains("3840x2160"));
    assert!(res["summary"]["estimatedSize"].as_u64().unwrap() > 1_000_000);
    // caption sidecar next to the output
    s.execute("caption.add", json!({"time": 381024000000_i64, "duration": 254016000000_i64, "text": "Hello sidecar"})).unwrap();
    let out = dir.path("cap.wav");
    s.execute("file.export", json!({"format": "wav", "preset": "Waveform Audio 48 kHz 16-bit", "path": out, "captionSidecar": "srt", "wait": true}))
        .unwrap();
    let srt = std::fs::read_to_string(dir.path("cap.srt")).unwrap();
    // timed from the start of the export range (In at 1 s; the caption starts on frame 35) and cut at its end
    assert!(srt.contains("Hello sidecar") && srt.contains("00:00:00,460 --> 00:00:01,042"), "{srt}");
    s.execute("file.export", json!({"format": "wav", "preset": "Waveform Audio 48 kHz 16-bit", "path": out, "captionSidecar": "vtt", "wait": true}))
        .unwrap();
    assert!(std::fs::read_to_string(dir.path("cap.vtt")).unwrap().starts_with("WEBVTT"));
    // a bad preset name is a clean error
    assert!(s.execute("file.export", json!({"format": "wav", "preset": "Nope", "path": out})).is_err());
}

/// A host whose exports wait in memory, with room for `room` bytes of numbered pictures.
struct InMemory {
    room: u64,
    files: Mutex<BTreeMap<String, usize>>,
    writes: Mutex<Vec<String>>,
}

impl Services for InMemory {
    fn read_file(&self, path: &str) -> std::io::Result<Vec<u8>> {
        Err(std::io::Error::new(std::io::ErrorKind::NotFound, path.to_string()))
    }
    fn write_file(&self, path: &str, data: &[u8]) -> std::io::Result<()> {
        self.files.lock().unwrap().insert(path.into(), data.len());
        self.writes.lock().unwrap().push(path.into());
        Ok(())
    }
    fn export_in_memory(&self) -> bool {
        true
    }
    fn held_write(&self, path: &str) -> u64 {
        self.writes.lock().unwrap().iter().rposition(|written| written == path).map_or(0, |at| at as u64 + 1)
    }
    fn discard_file(&self, path: &str, write: u64) {
        if self.held_write(path) == write {
            self.files.lock().unwrap().remove(path);
        }
    }
    fn export_room(&self) -> Option<u64> {
        Some(self.room)
    }
}

/// The demo project on such a host.
fn demo_in_memory(room: u64) -> (Session, Arc<InMemory>) {
    let host = Arc::new(InMemory { room, files: Mutex::default(), writes: Mutex::default() });
    let mut s = Session::new(host.clone());
    s.execute("file.openDemoProject", json!({})).unwrap();
    (s, host)
}

const HALF_SECOND: i64 = 127_008_000_000;

/// A compressed picture says its size only when it is made: the export ends at the first one there
/// is no room for, asked for at once or through the queue, and the pictures of another export are
/// not counted with its own.
#[test]
fn numbered_pictures_of_one_export_have_the_room_there_is() {
    let pictures = |format: &str| json!({"format": format, "path": "p", "width": 64, "height": 36, "timeSpan": "custom", "start": 0, "end": HALF_SECOND, "wait": true});
    let too_many = |error: &str| assert!(error.contains("larger together than the editor can hold"), "{error}");
    let queued = |s: &mut Session| {
        s.execute("export.queue.add", pictures("png")).unwrap();
        s.execute("export.queue.start", json!({"wait": true})).unwrap();
        queue(s).pop().unwrap()
    };
    let (mut s, host) = demo_in_memory(u64::MAX);
    s.execute("file.export", pictures("png")).unwrap();
    let sizes: Vec<usize> = host.files.lock().unwrap().values().copied().collect();
    assert!(sizes.len() > 2, "{sizes:?}");
    let together = sizes.iter().sum::<usize>() as u64;

    let (mut s, host) = demo_in_memory(together - 1);
    too_many(&s.execute("file.export", pictures("png")).unwrap_err().to_string());
    assert_eq!(host.files.lock().unwrap().len(), sizes.len() - 1, "all but the last found room");
    let item = queued(&mut s);
    assert_eq!(item["status"], "failed", "{item}");
    too_many(item["error"].as_str().unwrap());

    // Enough for one export is enough for the next ones too.
    let (mut s, _) = demo_in_memory(together);
    s.execute("file.export", pictures("png")).unwrap();
    s.execute("file.export", pictures("png")).unwrap();
    let item = queued(&mut s);
    assert_eq!(item["status"], "done", "{item}");

    // Uncompressed pictures are refused before the first.
    let (mut s, host) = demo_in_memory(1000);
    too_many(&s.execute("file.export", pictures("bmp")).unwrap_err().to_string());
    assert!(host.files.lock().unwrap().is_empty());
}

/// What a queued export left in the host's memory goes when it failed or was cancelled, and with it when
/// it leaves the queue or is made again. A finished one's files wait for the host till then.
#[test]
fn a_queued_export_leaves_nothing_in_memory_that_nobody_takes() {
    let pictures = json!({"format": "png", "path": "p", "width": 64, "height": 36, "timeSpan": "custom", "start": 0, "end": HALF_SECOND,
                          "captionSidecar": "srt"});
    let held = |host: &InMemory| host.files.lock().unwrap().len();
    let run = |s: &mut Session| {
        s.execute("export.queue.add", pictures.clone()).unwrap();
        s.execute("export.queue.start", json!({"wait": true})).unwrap();
        queue(s).pop().unwrap()
    };
    let (mut s, host) = demo_in_memory(u64::MAX);
    s.execute("caption.add", json!({"time": 0, "duration": HALF_SECOND, "text": "Said"})).unwrap();
    let done = run(&mut s);
    assert_eq!(done["status"], "done", "{done}");
    let (files, together) = (held(&host), host.files.lock().unwrap().values().sum::<usize>() as u64);
    assert!(files > 2, "the pictures and their captions wait: {files}");
    s.execute("export.queue.retry", json!({"id": done["id"]})).unwrap();
    assert_eq!(held(&host), 0, "made again");
    s.execute("export.queue.start", json!({"wait": true})).unwrap();
    assert_eq!(held(&host), files);
    s.execute("export.queue.remove", json!({"id": done["id"]})).unwrap();
    assert_eq!(held(&host), 0, "removed from the queue");
    run(&mut s);
    s.execute("export.queue.clear", json!({})).unwrap();
    assert_eq!(held(&host), 0, "cleared from it");

    let (mut s, host) = demo_in_memory(together / 2);
    s.execute("caption.add", json!({"time": 0, "duration": HALF_SECOND, "text": "Said"})).unwrap();
    let failed = run(&mut s);
    assert_eq!(failed["status"], "failed", "{failed}");
    assert_eq!(held(&host), 0, "the pictures made before it failed");
}

/// Two queued exports of one name: when the first leaves the queue, or is made again, what the second one
/// wrote over its files still waits for the page, and goes with that one alone.
#[test]
fn an_export_that_leaves_the_queue_takes_no_files_of_another() {
    let pictures = json!({"format": "png", "path": "p", "width": 64, "height": 36, "timeSpan": "custom", "start": 0, "end": HALF_SECOND});
    let (mut s, host) = demo_in_memory(u64::MAX);
    let held = || host.files.lock().unwrap().len();
    let run = |s: &mut Session| {
        s.execute("export.queue.add", pictures.clone()).unwrap();
        s.execute("export.queue.start", json!({"wait": true})).unwrap();
        queue(s).pop().unwrap()["id"].clone()
    };
    let first = run(&mut s);
    let files = held();
    // The page takes them.
    host.files.lock().unwrap().clear();
    let second = run(&mut s);
    assert_eq!(held(), files);
    s.execute("export.queue.retry", json!({"id": first})).unwrap();
    assert_eq!(held(), files, "made again");
    s.execute("export.queue.remove", json!({"id": first})).unwrap();
    assert_eq!(held(), files, "removed");
    s.execute("export.queue.remove", json!({"id": second})).unwrap();
    assert_eq!(held(), 0);
}

/// A sound or a movie is one file, made in memory before it is kept: the captions written beside it
/// first do not make it the picture too many.
#[test]
fn a_movie_or_a_sound_with_a_caption_file_has_no_limit_of_numbered_pictures() {
    let (mut s, host) = demo_in_memory(10);
    s.execute("caption.add", json!({"time": 0, "duration": HALF_SECOND / 2, "text": "A caption longer than the room"})).unwrap();
    for format in ["wav", "mov"] {
        let export = json!({"format": format, "path": format!("{format}/a.{format}"), "timeSpan": "custom", "start": 0, "end": HALF_SECOND / 4,
                            "captionSidecar": "srt", "wait": true});
        s.execute("file.export", export).unwrap();
        let files = host.files.lock().unwrap();
        assert!(files[&format!("{format}/a.srt")] > 10 && files[&format!("{format}/a.{format}")] > 10, "{files:?}");
    }
}

/// A caption file beside an export holds the captions of its range: one that starts once the range
/// is over belongs to a part that was not exported.
#[test]
fn a_caption_file_leaves_out_what_is_said_after_the_range() {
    const SECOND: i64 = 254_016_000_000;
    let mut s = demo();
    let dir = Scratch::new("caption-range");
    for (at, text) in [(SECOND / 4, "Inside"), (3 * SECOND, "Later")] {
        s.execute("caption.add", json!({"time": at, "duration": SECOND / 2, "text": text})).unwrap();
    }
    for kind in ["srt", "vtt"] {
        let span = json!({"format": "wav", "path": dir.path("cut.wav"), "timeSpan": "custom", "start": 0, "end": SECOND, "captionSidecar": kind, "wait": true});
        s.execute("file.export", span).unwrap();
        let written = std::fs::read_to_string(dir.path(&format!("cut.{kind}"))).unwrap();
        assert!(written.contains("Inside") && !written.contains("Later"), "{written}");
    }
}

/// The caption file beside a sound export of `s` from `start` to `end` (ticks).
fn caption_file(s: &mut Session, dir: &Scratch, kind: &str, start: i64, end: i64) -> String {
    let span = json!({"format": "wav", "path": dir.path("part.wav"), "timeSpan": "custom", "start": start, "end": end, "captionSidecar": kind, "wait": true});
    s.execute("file.export", span).unwrap();
    std::fs::read_to_string(dir.path(&format!("part.{kind}"))).unwrap()
}

/// A caption that crosses a border of the exported range is cut there, at the start as at the end. One
/// whose start and end are then the same millisecond after rounding is not in the file.
#[test]
fn a_caption_that_crosses_a_border_of_the_range_is_cut_there() {
    const TENTH_OF_MS: i64 = 254_016_000_000 / 10_000;
    let mut s = Session::default();
    s.execute("sequence.new", json!({"width": 64, "height": 36, "fps": 25})).unwrap();
    for (start, end, text) in [(400, 1400, "One"), (1600, 2000, "Two"), (2200, 3400, "Three"), (3400, 4400, "Four")] {
        let caption = json!({"time": start * 10 * TENTH_OF_MS, "duration": (end - start) * 10 * TENTH_OF_MS, "text": text});
        s.execute("caption.add", caption).unwrap();
    }
    let dir = Scratch::new("caption-cut");
    // The range in tenths of a millisecond; each caption's start and end in the file in milliseconds.
    type Written = &'static [(i64, i64, &'static str)];
    let parts: [(&str, i64, i64, Written); 7] = [
        ("one crosses the start and one the end", 10_000, 30_000, &[(0, 400, "One"), (600, 1000, "Two"), (1200, 2000, "Three")]),
        ("one spans the whole range", 24_000, 30_000, &[(0, 600, "Three")]),
        ("one starts exactly at the end", 10_000, 34_000, &[(0, 400, "One"), (600, 1000, "Two"), (1200, 2400, "Three")]),
        ("0.4 ms are left before the end", 10_000, 22_004, &[(0, 400, "One"), (600, 1000, "Two")]),
        ("0.6 ms are left before the end", 10_000, 22_006, &[(0, 400, "One"), (600, 1000, "Two"), (1200, 1201, "Three")]),
        ("0.4 ms are left after the start", 13_996, 20_000, &[(200, 600, "Two")]),
        ("0.6 ms are left after the start", 13_994, 20_000, &[(0, 1, "One"), (201, 601, "Two")]),
    ];
    for (what, start, end, captions) in parts {
        let clock = |ms: i64, sep: char| format!("00:00:{:02}{sep}{:03}", ms / 1000, ms % 1000);
        let mut srt = String::new();
        let mut vtt = String::from("WEBVTT\n\n");
        for (n, (from, to, text)) in captions.iter().enumerate() {
            srt.push_str(&format!("{}\n{} --> {}\n{text}\n\n", n + 1, clock(*from, ','), clock(*to, ',')));
            vtt.push_str(&format!("{} --> {}\n{text}\n\n", clock(*from, '.'), clock(*to, '.')));
        }
        for (kind, wanted) in [("srt", srt), ("vtt", vtt)] {
            assert_eq!(caption_file(&mut s, &dir, kind, start * TENTH_OF_MS, end * TENTH_OF_MS), wanted, "{what}: {kind}");
        }
    }
}

/// The word timestamps in a caption's text go with the caption, and those outside what is left of it
/// are dropped: the words stay, without a time of their own.
#[test]
fn word_timestamps_go_with_their_caption_into_the_caption_file() {
    const MS: i64 = 254_016_000_000 / 1000;
    const FRAME: i64 = 254_016_000_000 / 24;
    let sung = |fps: i64, words: &[(&str, i64, i64)]| {
        let mut s = Session::default();
        s.execute("sequence.new", json!({"width": 64, "height": 36, "fps": fps})).unwrap();
        let words: Vec<Value> = words.iter().map(|(text, start, end)| json!({"text": text, "start": start, "end": end})).collect();
        s.execute("caption.add", json!({"words": words})).unwrap();
        s
    };
    let dir = Scratch::new("caption-words");
    let mut s =
        sung(25, &[("one", 1000 * MS, 1400 * MS), ("two", 1400 * MS, 1800 * MS), ("three", 1800 * MS, 2200 * MS), ("four", 2200 * MS, 2600 * MS)]);
    for (start, end, wanted) in [
        (0, 3000, "00:00:01.000 --> 00:00:02.600\n<00:00:01.000>one <00:00:01.400>two <00:00:01.800>three <00:00:02.200>four<00:00:02.600>"),
        (500, 3000, "00:00:00.500 --> 00:00:02.100\n<00:00:00.500>one <00:00:00.900>two <00:00:01.300>three <00:00:01.700>four<00:00:02.100>"),
        (1400, 2000, "00:00:00.000 --> 00:00:00.600\none <00:00:00.000>two <00:00:00.400>three four"),
    ] {
        assert_eq!(caption_file(&mut s, &dir, "vtt", start * MS, end * MS), format!("WEBVTT\n\n{wanted}\n\n"), "{start} to {end}");
    }
    // A timestamp holds whole milliseconds and a frame of 24 a second starts between two: a word that
    // starts with the range, or with its caption, keeps its time.
    let mut s = sung(24, &[("one", 25 * FRAME, 37 * FRAME), ("two", 37 * FRAME, 49 * FRAME)]);
    for (start, end, wanted) in [
        (0, 72, "00:00:01.042 --> 00:00:02.042\n<00:00:01.042>one <00:00:01.541>two<00:00:02.041>"),
        (25, 72, "00:00:00.000 --> 00:00:01.000\n<00:00:00.000>one <00:00:00.499>two<00:00:00.999>"),
    ] {
        assert_eq!(caption_file(&mut s, &dir, "vtt", start * FRAME, end * FRAME), format!("WEBVTT\n\n{wanted}\n\n"), "frame {start} to {end}");
    }
}

/// A sequence is exported by its own frames and timecode, whichever sequence is active.
#[test]
fn a_custom_span_is_read_in_the_exported_sequences_frames() {
    const SECOND: i64 = 254_016_000_000;
    let mut s = Session::default();
    s.execute("file.newProject", json!({})).unwrap();
    let make = |s: &mut Session, name: &str, fps: f64, drop: bool| {
        let id = s.execute("sequence.new", json!({"name": name, "width": 64, "height": 36, "fps": fps})).unwrap()["sequence"].as_u64().unwrap();
        s.edit("Drop Frame", |p, _| {
            p.sequence_mut(ItemId(id)).unwrap().settings.drop_frame = drop;
            Ok(())
        })
        .unwrap();
        id
    };
    let fast = make(&mut s, "Fast", 50.0, false);
    let ntsc = make(&mut s, "NTSC", 29.97, true);
    make(&mut s, "Active", 25.0, false);
    let mut span = |params: Value| {
        let mut full = json!({"preset": "PNG Sequence", "timeSpan": "custom"});
        full.as_object_mut().unwrap().extend(params.as_object().unwrap().clone());
        let seen = s.execute("export.resolve", full).unwrap();
        (seen["range"]["start"].as_i64().unwrap(), seen["range"]["duration"].as_i64().unwrap())
    };
    assert_eq!(span(json!({"sequence": fast, "startFrame": 50, "endFrame": 100})), (SECOND, SECOND), "50 frames of a 50 fps sequence");
    assert_eq!(span(json!({"sequence": fast, "startTimecode": "00:00:01:00", "endTimecode": "00:00:01:25"})), (SECOND, SECOND / 2));
    // Drop-frame timecode has no frames 0 and 1 in a minute's first second: 00:01:00;02 is frame 1800.
    let frame = FrameRate::FPS_29_97.tick_of(1800).0;
    assert_eq!(span(json!({"sequence": ntsc, "startTimecode": "00:01:00;02", "endFrame": 1801})).0, frame);
}

/// Export mode asks for a default folder as soon as it opens. With no saved project and no
/// HOME (the web build) this used to reach `std::env::temp_dir()`, which panics on wasm32 and
/// killed the web app whenever the Export tab was clicked.
#[test]
fn default_export_dir_never_needs_a_real_filesystem() {
    let s = Session::default();
    let d = crate::export_tools::default_export_dir(&s);
    assert!(!d.as_os_str().is_empty());
    // the shared temp-dir helper is what every former `std::env::temp_dir()` call goes through
    assert!(!crate::temp_dir().as_os_str().is_empty());
    // a saved project exports next to itself
    let s = Session { path: Some("/projects/show/edit.kfilm".into()), ..Default::default() };
    assert_eq!(crate::export_tools::default_export_dir(&s), std::path::PathBuf::from("/projects/show"));
}
