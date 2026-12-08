//! Makes the editor's sample project (`web/public/sample/films/Sample.kfilm`) natively, with no
//! WebAssembly build. It mirrors `web/scripts/sample.mjs` step for step and does nothing the script
//! does not: `../clips/bars.mp4` imported, named relative to the project, and placed on V1 at 0 s.
//! The files are lent from the folder above the project's, as the development host lends
//! `public/sample/`. Change the two together.
//!
//! `cargo run -p kition-film-kit --example sample -- web/public/sample/films/Sample.kfilm`
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::Path;

use kition_film_kit::FilmDocument;
use kition_kit::KitDocument;
use serde_json::{Value, json};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = std::env::args().nth(1).ok_or("usage: sample <path of the .kfilm to write>")?;
    let films = Path::new(&out).parent().ok_or("the project needs a folder")?.canonicalize()?;
    let lent = films.parent().ok_or("the project's folder needs a parent")?;
    kition_kit::host::set_root(Some(lent.to_path_buf()));
    kition_kit::host::set_folder(&films.file_name().ok_or("the project's folder has no name")?.to_string_lossy());
    let mut doc = FilmDocument::create("Sample.kfilm", 1280, 720)?;
    let mut run = |command: &str, params: Value| doc.execute(command, params).unwrap_or_else(|error| panic!("{command}: {error}"));
    let imported = run("file.import", json!({ "paths": ["../clips/bars.mp4"] }));
    run("timeline.place", json!({ "item": imported["items"][0], "track": "V1", "time": { "seconds": 0 } }));
    std::fs::write(&out, doc.save(None)?)?;
    println!("wrote {out}");
    Ok(())
}
