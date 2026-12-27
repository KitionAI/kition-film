//! `film_check` against its catalogue (`agent/checks.json`, KHP A38): every fixture in
//! `conformance/` (written by `examples/checks.rs`) reports its code when opened, every
//! code it reports is catalogued, and `basic.kfilm` reports nothing.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use std::path::Path;

use kition_film_kit::FilmDocument;
use kition_kit::KitDocument;
use serde_json::Value;

fn repo() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

fn check(fixture: &str) -> Vec<kition_kit::diagnostics::Diagnostic> {
    let bytes = std::fs::read(repo().join("conformance").join(fixture)).unwrap_or_else(|error| panic!("{fixture}: {error}"));
    FilmDocument::open(fixture, &bytes).unwrap_or_else(|error| panic!("{fixture}: {error}")).check()
}

#[test]
fn every_fixture_reports_its_code() {
    let catalogue: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(repo().join("agent/checks.json")).unwrap()).unwrap();
    let codes: Vec<&str> = catalogue.iter().map(|entry| entry["code"].as_str().unwrap()).collect();
    let mut failures = Vec::new();
    for entry in &catalogue {
        let (code, fixture) = (entry["code"].as_str().unwrap(), entry["fixture"].as_str().unwrap());
        let found = check(fixture);
        if !found.iter().any(|d| d.code == code && serde_json::to_value(d.severity).unwrap() == entry["severity"]) {
            failures.push(format!("{fixture} does not report {code}: {:?}", found.iter().map(|d| &d.code).collect::<Vec<_>>()));
        }
        for d in &found {
            if !codes.contains(&d.code.as_str()) {
                failures.push(format!("{fixture} reports {} outside the catalogue", d.code));
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn the_basic_fixture_is_clean() {
    let found: Vec<String> = check("basic.kfilm").into_iter().map(|d| d.code).collect();
    assert_eq!(found, Vec::<String>::new());
}

/// The fixes repair what they say: `sequence.closeGap` closes the gap and `clip.enable` enables the
/// clip, so the check no longer reports them.
#[test]
fn the_fixes_repair_the_gap_and_the_disabled_clip() {
    for (fixture, code) in [("check-gap.kfilm", "film.gap"), ("check-disabled-clip.kfilm", "film.disabled-clip")] {
        let bytes = std::fs::read(repo().join("conformance").join(fixture)).unwrap();
        let mut doc = FilmDocument::open(fixture, &bytes).unwrap();
        let fix = doc.check().into_iter().find(|d| d.code == code).and_then(|d| d.fix).unwrap_or_else(|| panic!("{fixture}: a fix"));
        doc.execute(&fix.command, fix.params.clone().unwrap_or_default()).unwrap_or_else(|error| panic!("{fixture}: {error}"));
        assert!(!doc.check().iter().any(|d| d.code == code), "{fixture}: {:?}", doc.check());
    }
}

/// An agent reading the check through the person's editor (`agent_check`) gets each fix in its own
/// words, as the headless `kition-film` answers it: `clip.set` with `enabled` and `timeline.move`,
/// naming `clip:` ids, never the editor's `clip.enable` or `sequence.closeGap`; run as the agent
/// (`executeAs` with an agent origin, the agent's face), each fix repairs what it says. The
/// person's check keeps the editor's fixes.
#[test]
fn an_agent_reads_each_fix_in_its_own_words_and_it_repairs() {
    let agent = kition_kit::kdm::Origin::agent("agent:check");
    for (fixture, code, person, words) in [
        ("check-gap.kfilm", "film.gap", "sequence.closeGap", "timeline.move"),
        ("check-disabled-clip.kfilm", "film.disabled-clip", "clip.enable", "clip.set"),
    ] {
        let bytes = std::fs::read(repo().join("conformance").join(fixture)).unwrap();
        let mut doc = FilmDocument::open(fixture, &bytes).unwrap();
        let fix_of = |found: Vec<kition_kit::diagnostics::Diagnostic>| {
            found.into_iter().find(|d| d.code == code).and_then(|d| d.fix).unwrap_or_else(|| panic!("{fixture}: a fix"))
        };
        assert_eq!(fix_of(doc.check()).command, person, "{fixture}: the person's check keeps the editor's fix");
        let fix = fix_of(doc.agent_check());
        assert_eq!(fix.command, words, "{fixture}");
        let params = fix.params.clone().unwrap_or_default();
        assert!(params.to_string().contains("\"clip:"), "{fixture}: the fix names clips as the agent reads them: {params}");
        doc.execute_as(&fix.command, params, &agent).unwrap_or_else(|error| panic!("{fixture}: {error}"));
        assert!(!doc.agent_check().iter().any(|d| d.code == code), "{fixture}: {:?}", doc.agent_check());
    }
}

/// Close Gap refuses a locked track, so the check does not offer it there. It still reports the gap.
#[test]
fn a_gap_on_a_locked_track_is_reported_without_a_fix() {
    let bytes = std::fs::read(repo().join("conformance/check-gap.kfilm")).unwrap();
    let mut doc = FilmDocument::open("check-gap.kfilm", &bytes).unwrap();
    let gap = |doc: &FilmDocument| doc.check().into_iter().find(|d| d.code == "film.gap").unwrap();
    let fix = gap(&doc).fix.unwrap();
    doc.execute("timeline.setTrack", serde_json::json!({ "track": "V1", "locked": true })).unwrap();
    assert!(doc.execute(&fix.command, fix.params.unwrap()).is_err(), "Close Gap edits a locked track");
    assert!(gap(&doc).fix.is_none(), "{:?}", gap(&doc));
}
