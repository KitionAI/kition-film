//! `NOTICE` names what the kit is built with, as the lock file has it.
#![allow(clippy::unwrap_used)]

const NOTICE: &str = include_str!("../../../NOTICE");
const LOCK: &str = include_str!("../../../Cargo.lock");

/// The sound decoders are under MPL-2.0, which asks for them to be named, each crate of them.
// regressions/issue-notice-names-old-decoders
#[test]
fn the_notice_names_the_sound_decoders_the_kit_is_built_with() {
    let listed = NOTICE.split("\n- ").find(|entry| entry.starts_with("MPL-2.0 crates")).unwrap();
    let words = listed.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-'));
    let named: Vec<&str> = words.filter(|word| word.starts_with("symphonia")).collect();
    let crates = LOCK.lines().filter_map(|line| line.strip_prefix("name = \"")?.strip_suffix('"'));
    let built: Vec<&str> = crates.filter(|name| name.starts_with("symphonia")).collect();
    assert!(built.len() > 1, "{built:?}");
    assert_eq!(named, built);
}
