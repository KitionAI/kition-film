//! The fonts an exported film has are the editor's: a title in Korean, Chinese or Japanese, in a
//! family without those characters, is drawn in the faces the kit brings (KHP A39), not as the box of
//! a missing glyph. They are files the kit's lock lists, beside the executable or in the machine's
//! folder for all kits: the executable holds none.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use std::path::Path;

use common::*;
use kition_resources::RepositoryFiles;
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

/// The files the kit's lock lists, which the page's build and the executable's host both bring.
fn files() -> RepositoryFiles {
    RepositoryFiles::of(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")).unwrap()
}

#[test]
fn the_executable_has_the_fonts_the_editor_gives_its_engine() {
    let build = include_str!("../../../web/scripts/build-engine.sh");
    assert!(
        build.contains("tools/resources.mjs\" folder --kit \"$repo\" --out \"$web/public\""),
        "the engine's fonts are put into the editor's package"
    );
    let asked: Vec<String> = kition_film_text::shipped::FONTS.iter().map(|font| format!("fonts/{}", font.file)).collect();
    let files = files();
    let mut brought: Vec<&str> = files.paths().collect();
    let mut wanted: Vec<&str> = asked.iter().map(String::as_str).collect();
    brought.sort_unstable();
    wanted.sort_unstable();
    assert_eq!(brought, wanted, "every font the engine may ask for, and no other file");
    let served = ["fonts/droid-sans-fallback/DroidSansFallbackFull.ttf", "fonts/nanum-gothic/NanumGothic-Regular.ttf"];
    assert_eq!(asked[7..], served, "the Korean face after the one with Chinese and Japanese");
}

#[test]
fn the_executable_holds_no_font() {
    let program = std::fs::read(env!("CARGO_BIN_EXE_kition-film")).unwrap();
    let files = files();
    for path in files.paths() {
        let font = files.read(path).unwrap();
        // A stretch from its middle, where outlines are: no other file has the same.
        let part = &font[font.len() / 2..font.len() / 2 + 64];
        assert!(!program.windows(part.len()).any(|window| window == part), "{path} is compiled in");
    }
}
