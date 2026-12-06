//! The projects the repository keeps besides the conformance fixtures are the ones
//! `examples/inputs.rs` makes: the case inputs with the kit's own commands, the model's fixture on
//! the project model. Each committed file holds the project its generator makes (its document id
//! and object ids aside, which every run mints anew).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

#[allow(dead_code)]
#[path = "../examples/inputs.rs"]
mod inputs;

use std::path::Path;

/// The project a `.kfilm` holds, as JSON without its ids' minting.
fn project(bytes: &[u8]) -> serde_json::Value {
    let project = kdm_model::file::decode(bytes).unwrap_or_else(|error| panic!("{error}")).project;
    serde_json::to_value(kdm_model::normalize(&project)).unwrap()
}

#[test]
fn committed_inputs_are_the_projects_their_generator_makes() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for (path, bytes) in inputs::files().unwrap() {
        let committed = std::fs::read(root.join(path)).unwrap_or_else(|error| panic!("{path}: {error}"));
        assert_eq!(project(&committed), project(&bytes), "{path} is what `cargo run -p kition-film-kit --example inputs -- .` writes");
    }
}
