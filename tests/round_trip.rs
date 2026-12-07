//! Model -> OpenAPI -> model. Models in canonical form come back exactly; other models come back in canonical form,
//! and documents written from read models are the same documents.
mod common;

use common::*;
use model_algebra::to_model_data;
use model_algebra_common::{Model, ModelBridge, ModelSetBridge};
use openapi_bridge::*;
use serde_json::{Value, json};

fn round_trip(json: &[Value]) -> Vec<Model> {
    let bridge = OpenApiSetBridge::default();
    bridge
        .to_model(&bridge.to_target(&models(json)).unwrap())
        .unwrap()
        .iter()
        .map(to_model_data)
        .collect()
}

fn item(field: Value) -> Vec<Value> {
    let mut field = field;
    field["name"] = json!("value");
    vec![json!({ "metadata": { "name": "Item", "version": "1.0.0" }, "fields": [field] })]
}

#[test]
fn canonical_fields_come_back_unchanged() {
    for field in [
        json!({ "type": "INT16" }),
        json!({ "type": "INT32" }),
        json!({ "type": "INT64" }),
        json!({ "type": "FLOAT32" }),
        json!({ "type": "FLOAT64" }),
        json!({ "type": "DECIMAL" }),
        json!({ "type": "DECIMAL", "parameters": { "precision": 10, "scale": 2 } }),
        json!({ "type": "STRING", "parameters": { "length": 20 } }),
        json!({ "type": "TEXT" }),
        json!({ "type": "BOOLEAN" }),
        json!({ "type": "BYTES" }),
        json!({ "type": "UUID" }),
        json!({ "type": "DATE" }),
        json!({ "type": "TIME" }),
        json!({ "type": "TIME", "parameters": { "precision": 3 } }),
        json!({ "type": "TIMESTAMP", "parameters": { "precision": 0 } }),
        json!({ "type": "TIMESTAMP_TZ" }),
        json!({ "type": "DURATION", "parameters": { "precision": 6 } }),
        json!({ "type": "JSON" }),
        json!({ "type": "JSON", "description": "Settings", "constraints": { "nullable": false } }),
        json!({ "type": "ENUM", "parameters": { "values": ["A", "B'C"] } }),
        json!({ "type": "ENUM", "parameters": { "values": ["A", "B"] }, "targets": { "postgresql": { "enumType": "kind" } } }),
        json!({ "type": "OBJECT", "parameters": { "ref": "Address" } }),
        json!({ "type": "UNION", "parameters": { "oneOf": [{ "type": "TEXT" }, { "type": "INT32" }, { "type": "OBJECT", "parameters": { "ref": "Address" } }] } }),
        json!({ "type": "UNION", "parameters": { "oneOf": [{ "type": "BOOLEAN" }, { "type": "DATE" }] }, "constraints": { "nullable": false } }),
        json!({ "type": "ARRAY", "parameters": { "items": { "type": "INT32" } } }),
        json!({ "type": "ARRAY", "parameters": { "items": { "type": "STRING", "parameters": { "length": 5 } } } }),
        json!({ "type": "ARRAY", "parameters": { "items": { "type": "ENUM", "parameters": { "values": ["x", "y"] } } } }),
        json!({ "type": "ARRAY", "parameters": { "items": { "type": "OBJECT", "parameters": { "ref": "Address" } } }, "constraints": { "nullable": false } }),
        json!({ "type": "ARRAY", "parameters": { "items": { "type": "ARRAY", "parameters": { "items": { "type": "FLOAT64" } } } } }),
        json!({ "type": "TEXT", "targets": { "postgresql": { "type": "inet" } } }),
        json!({ "type": "TEXT", "constraints": { "nullable": false } }),
        json!({ "type": "INT64", "constraints": { "primaryKey": true, "nullable": false } }),
        json!({ "type": "UUID", "constraints": { "unique": true } }),
        json!({ "type": "INT64", "constraints": { "identity": "always", "nullable": false } }),
        json!({ "type": "INT16", "constraints": { "identity": "byDefault" } }),
        json!({ "type": "INT32", "constraints": { "default": { "value": -7 } } }),
        json!({ "type": "TEXT", "constraints": { "default": { "value": null } } }),
        json!({ "type": "JSON", "constraints": { "default": { "value": { "a": [1, "x"] } } } }),
        json!({ "type": "TIMESTAMP_TZ", "constraints": { "default": { "function": "now" } } }),
        json!({ "type": "DECIMAL", "parameters": { "precision": 8, "scale": 2 }, "constraints": { "min": 0.01, "max": 999.99 } }),
        json!({ "type": "TEXT", "constraints": { "regex": "^[a-z]+\\d*'?$" } }),
        json!({ "type": "STRING", "parameters": { "length": 10 }, "constraints": { "enum": ["a", "b"] } }),
        json!({ "type": "ARRAY", "parameters": { "items": { "type": "STRING", "parameters": { "length": 3 } } }, "constraints": { "enum": ["abc"] } }),
        json!({ "type": "INT64", "constraints": { "foreignKey": { "ref": "Item", "field": "value", "onDelete": "setNull", "onUpdate": "cascade" } } }),
        json!({ "type": "TEXT", "constraints": { "required": true } }),
        json!({ "type": "TEXT", "description": "Shown as it's typed" }),
    ] {
        assert_eq!(
            round_trip(&item(field.clone())),
            data(&item(field.clone())),
            "{field}"
        );
    }
}

#[test]
fn canonical_models_come_back_unchanged() {
    assert_eq!(round_trip(&events_json()), data(&events_json()));
    let single = OpenApiBridge::default();
    let venue = model(&events_json()[0]);
    assert_eq!(
        to_model_data(&single.to_model(&single.to_target(&venue).unwrap()).unwrap()),
        to_model_data(&venue)
    );
}

#[test]
fn other_models_come_back_in_canonical_form() {
    for (field, canonical) in [
        (json!({ "type": "integer" }), json!({ "type": "INT32" })),
        (json!({ "type": "number" }), json!({ "type": "DECIMAL" })),
        (json!({ "type": "string" }), json!({ "type": "TEXT" })),
        (json!({ "type": "STRING" }), json!({ "type": "TEXT" })),
        (json!({ "type": "boolean" }), json!({ "type": "BOOLEAN" })),
        (json!({ "type": "date" }), json!({ "type": "DATE" })),
        (json!({ "type": "object" }), json!({ "type": "JSON" })),
        (
            json!({ "type": "array" }),
            json!({ "type": "ARRAY", "parameters": { "items": { "type": "JSON" } } }),
        ),
        (
            json!({ "type": "DATETIME" }),
            json!({ "type": "TIMESTAMP" }),
        ),
        (
            json!({ "type": "TEXT", "constraints": { "enum": ["A", "B"] } }),
            json!({ "type": "ENUM", "parameters": { "values": ["A", "B"] } }),
        ),
        (
            json!({ "type": "ARRAY", "parameters": { "items": { "type": "TEXT" } }, "constraints": { "enum": ["x"] } }),
            json!({ "type": "ARRAY", "parameters": { "items": { "type": "ENUM", "parameters": { "values": ["x"] } } } }),
        ),
        (
            json!({ "type": "TEXT", "constraints": { "nullable": true } }),
            json!({ "type": "TEXT" }),
        ),
        (
            json!({ "type": "INT32", "constraints": { "foreign_key": { "ref": "Item", "field": "id" } } }),
            json!({ "type": "INT32", "constraints": { "foreignKey": { "ref": "Item", "field": "id" } } }),
        ),
    ] {
        let mut expected = canonical;
        expected["name"] = json!("value");
        assert_eq!(
            serde_json::to_value(&round_trip(&item(field.clone()))[0].fields[0]).unwrap(),
            expected,
            "{field}"
        );
    }
    let read = round_trip(&shop_json());
    assert_eq!(
        read.iter().map(|m| m.name()).collect::<Vec<_>>(),
        ["User", "DeliveryType", "Discount", "Product", "Order"]
    );
    let read_json: Vec<Value> = read
        .iter()
        .map(|m| serde_json::to_value(m).unwrap())
        .collect();
    assert_eq!(round_trip(&read_json), read);
}

#[test]
fn documents_of_read_models_are_the_same_documents() {
    let bridge = OpenApiSetBridge::default();
    for json in [
        events_json(),
        shop_json(),
        vec![read_example("all_types_model.json")],
    ] {
        let document = bridge.to_target(&models(&json)).unwrap();
        assert_eq!(
            bridge
                .to_target(&bridge.to_model(&document).unwrap())
                .unwrap(),
            document
        );
    }
    let text = serde_json::to_string(&bridge.to_target(&models(&events_json())).unwrap()).unwrap();
    let read: Vec<Model> = bridge
        .to_model(&serde_json::from_str(&text).unwrap())
        .unwrap()
        .iter()
        .map(to_model_data)
        .collect();
    assert_eq!(read, data(&events_json()));
}
