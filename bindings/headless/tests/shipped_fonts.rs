//! The fonts an exported film has are the editor's: a title in Korean, Chinese or Japanese, in a
//! family without those characters, is drawn in the faces of the editor's package, not as the
//! box of a missing glyph.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use std::path::Path;

use common::*;
use serde_json::json;

const TEXT: [char; 9] = ['한', '국', '어', '中', '文', '字', 'か', 'な', '語'];

#[tokio::test(flavor = "multi_thread")]
async fn korean_chinese_and_japanese_titles_are_drawn_in_an_exported_film() {
    let f = Fixture::new(1);
    let sequence = f.read().await.0["sequences"][0]["id"].clone();
    let layers = |c: char| {
        let text = json!({ "kind": "text", "text": c, "fontFamily": "Inter", "fontSize": 80, "fillColor": { "rgb": "#FFFFFF" }, "position": [160, 120], "align": "center" });
        let ground =
            json!({ "kind": "shape", "shape": "rectangle", "width": 640, "height": 360, "fillColor": { "rgb": "#000000" }, "position": [160, 90] });
        json!([ground, text])
    };
    let title = json!({ "track": f.track("V2").await, "start": 0, "duration": 1, "layers": layers(TEXT[0]) });
    let made = f.ok("run", json!({ "steps": [{ "command": "graphics.add", "params": title }] })).await;
    let title = made["completed"][0]["result"]["id"].clone();
    let mut pictures = Vec::new();
    for (n, c) in TEXT.into_iter().enumerate() {
        f.ok("run", json!({ "steps": [{ "command": "graphics.set", "params": { "id": title, "layers": layers(c) } }] })).await;
        // A PNG is the opening frame.
        f.ok("export", json!({ "to": format!("{n}.png"), "options": { "sequence": sequence, "width": 320, "height": 180 } })).await;
        pictures.push(image::open(f.workspace.path().join(format!("{n}.png"))).unwrap().to_luma8().into_raw());
    }
    for (n, c) in TEXT.iter().enumerate() {
        let ink = pictures[n].iter().filter(|value| **value > 128).count();
        assert!((150..6400).contains(&ink), "{c} is drawn: {ink} light pixels");
        // Boxes are all alike.
        for (m, other) in TEXT.iter().enumerate().skip(n + 1) {
            let differ = pictures[n].iter().zip(&pictures[m]).filter(|(a, b)| a.abs_diff(**b) > 64).count();
            assert!(differ > 150, "{c} and {other} differ in {differ} pixels");
        }
    }
    f.shutdown().await;
}

#[test]
fn the_executable_has_the_fonts_the_editor_gives_its_engine() {
    let quoted = |text: &str, quote: char| -> Vec<String> {
        text.split(quote).filter(|part| part.ends_with(".ttf")).map(|path| path.rsplit('/').next().unwrap().to_owned()).collect()
    };
    let build = include_str!("../../../web/scripts/build-engine.sh");
    assert!(build.contains("$web/public/resources/fonts/"), "the engine's fonts are put into the editor's package");
    // The kit's own fonts are built in with the text engine; the others come from kition-fonts.
    let own = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/fonts");
    let (own, served): (Vec<String>, Vec<String>) =
        kition_film_text::shipped::FONTS.iter().map(|font| font.file.to_owned()).partition(|file| own.join(file).is_file());
    assert_eq!(own.len(), 7);
    assert_eq!(served, ["DroidSansFallbackFull.ttf", "NanumGothic-Regular.ttf"], "the Korean face after the one with Chinese and Japanese");
    let (_, built_in) = include_str!("../../wasm/build.rs").split_once("const FONTS: &[&str] = &[").unwrap();
    assert_eq!(quoted(built_in.split_once(']').unwrap().0, '"'), served);
    let script = include_str!("../../../web/scripts/build-engine.sh");
    for file in served {
        assert!(script.lines().any(|line| line.trim_start().contains(&format!("/{file}:"))), "build-engine.sh copies {file}");
    }
    assert!(script.lines().any(|line| line.trim_start().starts_with("cp ") && line.contains("/assets/fonts/*.ttf")), "and the kit's own");
}
