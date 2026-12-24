//! Builds the kition-fonts faces of the editor's package into a native build of the kit, for the
//! headless `kition-film` ([`no_system_fonts`] adds them): the ones the web build copies into the
//! package (`web/scripts/build-engine.sh`), in the order the page looks through them
//! (`crates/support/text/src/shipped.rs`), from the same fonts folder: `KITION_FONTS_DIR`, else `kition-fonts` beside this repository. The
//! executable then draws a title in Chinese, Japanese or Korean as the editor does, wherever it runs.
//! Without them a native build fails and says which file is missing. The web build embeds none.

use std::fmt::Write as _;
use std::path::PathBuf;

/// The files, in a kition-fonts checkout (bindings/headless `tests/shipped_fonts.rs` checks that they are the editor's).
const FONTS: &[&str] = &["fonts/droid-sans-fallback/DroidSansFallbackFull.ttf", "fonts/nanum-gothic/NanumGothic-Regular.ttf"];

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("wasm32") {
        return;
    }
    println!("cargo::rerun-if-env-changed=KITION_FONTS_DIR");
    let manifest = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap_or_default());
    let dir = std::env::var_os("KITION_FONTS_DIR").map(PathBuf::from).unwrap_or_else(|| manifest.join("../../../kition-fonts"));
    let mut src = String::from("/// The kition-fonts files of the editor's package, built in.\nconst SHIPPED_FONTS: &[&[u8]] = &[\n");
    for font in FONTS {
        let path = dir.join(font);
        match std::fs::canonicalize(&path) {
            Ok(path) => {
                println!("cargo::rerun-if-changed={}", path.display());
                let _ = writeln!(src, "    include_bytes!({:?}),", path.display().to_string());
            }
            Err(_) => println!(
                "cargo::error=the font file {} is missing: clone KitionAI/kition-fonts beside this repository, or set KITION_FONTS_DIR to a checkout \
                 (docs/development.md, \"Building with kition-fonts\")",
                path.display()
            ),
        }
    }
    src.push_str("];\n");
    let out = PathBuf::from(std::env::var_os("OUT_DIR").unwrap_or_default()).join("shipped_fonts.rs");
    if let Err(error) = std::fs::write(&out, src) {
        println!("cargo::error=writing {}: {error}", out.display());
    }
}
