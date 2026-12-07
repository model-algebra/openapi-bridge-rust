//! The documents are the ones openapi-bridge-typescript writes, key for key (tests/fixtures/golden.json was written by
//! it from the same models).
mod common;

use common::*;
use model_algebra_common::{ModelBridge, ModelSetBridge};
use openapi_bridge::*;
use serde_json::Value;

fn same(name: &str, document: Value) {
    let golden = &read_json("golden.json")[name];
    assert_eq!(
        serde_json::to_string_pretty(&document).unwrap(),
        serde_json::to_string_pretty(golden).unwrap(),
        "{name}"
    );
    assert_eq!(openapi_errors(&document), Vec::<String>::new(), "{name}");
}

#[test]
fn documents_are_the_ones_of_the_typescript_bridge() {
    let bridge = OpenApiSetBridge::default();
    same("events", bridge.to_target(&models(&events_json())).unwrap());
    same("shop", bridge.to_target(&models(&shop_json())).unwrap());
    same(
        "all_types",
        bridge
            .to_target(&models(&[read_example("all_types_model.json")]))
            .unwrap(),
    );
    same(
        "user_core",
        bridge
            .to_target(&models(&[read_example("user_core_add_extended.json")]))
            .unwrap(),
    );
    same(
        "person",
        OpenApiBridge::default()
            .to_target(&model(&read_example("person_search_model.json")))
            .unwrap(),
    );
    same(
        "venue",
        OpenApiBridge::default()
            .to_target(&model(&events_json()[0]))
            .unwrap(),
    );
    let options = OpenApiBridgeOptions {
        title: Some("Events API".into()),
        version: Some("3.0.0".into()),
        description: Some("d".into()),
        servers: Some(vec![
            serde_json::json!({ "url": "https://api.example.com/v3" }),
        ]),
        etags: true,
        page_links: true,
        paths: vec![("Venue".into(), "/places".into())],
        default_page_size: Some(50),
        max_page_size: Some(500),
        operations: Some(vec![
            CrudOperation::List,
            CrudOperation::Read,
            CrudOperation::Update,
        ]),
    };
    same(
        "events_options",
        OpenApiSetBridge::new(options)
            .to_target(&models(&events_json()))
            .unwrap(),
    );
}
