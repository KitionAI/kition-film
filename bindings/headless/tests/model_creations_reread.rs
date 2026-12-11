//! Model creations survive the saved-file reread.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod common;
use common::*;
use kition_film_kit::FilmDocument;
use kition_kit::KitDocument;
use serde_json::{Value, json};

/// `film_batch`, the object model's batch, which the kit does not offer an agent: on the
/// environment's route (`call_as_environment`), as the environment calls it.
async fn batch(f: &Fixture, mut input: Value) -> Value {
    input["path"] = json!(FILE);
    match kition_kits::tools::call_as_environment(&f.kits, "film_batch", &input, f.options, ME).await {
        Some(Ok(output)) => output.output,
        Some(Err(error)) => panic!("film_batch: {}", error.structured()),
        None => panic!("film_batch is no tool"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn creating_a_top_level_bin_preserves_it_under_the_fixed_root() {
    let f = Fixture::new(1);
    let answer = batch(
        &f,
        json!({"ops":[
            {"op":"create","type":"Bin","in":"root.bins","parent":null,"ref":"$new","fields":{"name":"Risks"}},
            {"op":"tree.move","target":"root","field":"bins","item":"$new","parent":null},
            {"op":"tree.move","target":"root","field":"bins","item":"0","parent":null}
        ]}),
    )
    .await;
    let created = answer["changes"]["created"].as_array().unwrap();
    assert_eq!(created.len(), 1, "{answer}");
    assert_eq!(created[0]["at"]["parent"], "0", "the saved format has one root: {answer}");
    let reopened = FilmDocument::open(FILE, &std::fs::read(f.file()).unwrap()).unwrap();
    assert!(reopened.inspect().unwrap().to_string().contains("Risks"));
    f.shutdown().await;
}
