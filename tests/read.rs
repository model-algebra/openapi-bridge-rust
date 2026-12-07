//! Reading documents written by others, without the extensions of this bridge.
mod common;

use model_algebra::to_model_data;
use model_algebra_common::{ModelBridge, ModelSetBridge};
use openapi_bridge::*;
use serde_json::{Value, json};

fn petstore() -> Value {
    json!({
        "openapi": "3.1.0",
        "info": { "title": "Petstore", "version": "1.0.0" },
        "paths": {},
        "components": { "schemas": {
            "Pet": {
                "type": "object", "description": "A pet for sale", "required": ["id", "name", "nick"],
                "properties": {
                    "id": { "type": "integer", "format": "int64" },
                    "name": { "type": "string", "description": "Name of the pet" },
                    "nick": { "type": ["string", "null"], "maxLength": 10 },
                    "status": { "type": "string", "enum": ["available", "sold"] },
                    "photoUrls": { "type": "array", "items": { "type": "string" } },
                    "category": { "$ref": "#/components/schemas/Category" },
                    "born": { "type": "string", "format": "date-time" },
                    "weight": { "type": "number", "minimum": 0 },
                    "chip": { "type": "string", "format": "binary" },
                    "meta": { "type": "object" },
                    "either": { "oneOf": [{ "type": "string" }, { "type": "integer" }] },
                    "numbers": { "type": ["integer", "string"] },
                    "anything": {}
                }
            },
            "Category": { "type": "object", "properties": { "id": { "type": "integer" }, "name": { "type": "string", "pattern": "^[a-z]+$" } } },
            "Id": { "type": "string" }
        } }
    })
}

#[test]
fn reads_every_object_schema_as_a_model() {
    let read: Vec<Value> = OpenApiSetBridge::default()
        .to_model(&petstore())
        .unwrap()
        .iter()
        .map(|m| serde_json::to_value(to_model_data(m)).unwrap())
        .collect();
    assert_eq!(
        read.iter()
            .map(|m| m["metadata"].clone())
            .collect::<Vec<_>>(),
        [
            json!({ "name": "Pet", "description": "A pet for sale" }),
            json!({ "name": "Category" })
        ]
    );
    assert_eq!(
        read[0]["fields"],
        json!([
            { "name": "id", "type": "INT64", "constraints": { "nullable": false } },
            { "name": "name", "type": "TEXT", "description": "Name of the pet", "constraints": { "nullable": false } },
            { "name": "nick", "type": "STRING", "parameters": { "length": 10 } },
            { "name": "status", "type": "ENUM", "parameters": { "values": ["available", "sold"] } },
            { "name": "photoUrls", "type": "ARRAY", "parameters": { "items": { "type": "TEXT" } } },
            { "name": "category", "type": "OBJECT", "parameters": { "ref": "Category" } },
            { "name": "born", "type": "TIMESTAMP_TZ" },
            { "name": "weight", "type": "FLOAT64", "constraints": { "min": 0 } },
            { "name": "chip", "type": "BYTES" },
            { "name": "meta", "type": "JSON" },
            { "name": "either", "type": "UNION", "parameters": { "oneOf": [{ "type": "TEXT" }, { "type": "INT32" }] } },
            { "name": "numbers", "type": "UNION", "parameters": { "oneOf": [{ "type": "INT32" }, { "type": "TEXT" }] } },
            { "name": "anything", "type": "JSON" }
        ])
    );
    assert_eq!(
        read[1]["fields"][1],
        json!({ "name": "name", "type": "TEXT", "constraints": { "regex": "^[a-z]+$" } })
    );
}

#[test]
fn edge_cases() {
    assert_eq!(OpenApiSetBridge::default().to_model(&json!({ "openapi": "3.1.0", "info": { "title": "x", "version": "1" }, "paths": {} })).unwrap().len(), 0);
    let mut document = petstore();
    document["components"]["schemas"]["Pet"]["properties"]["category"] =
        json!({ "$ref": "#/components/schemas/Missing" });
    assert_eq!(
        OpenApiSetBridge::default()
            .to_model(&document)
            .unwrap_err()
            .to_string(),
        "Reference #/components/schemas/Missing points to no schema"
    );
    let mut single = petstore();
    single["components"]["schemas"]
        .as_object_mut()
        .unwrap()
        .shift_remove("Category");
    single["components"]["schemas"]["Pet"]["properties"]
        .as_object_mut()
        .unwrap()
        .shift_remove("category");
    assert_eq!(
        OpenApiBridge::default().to_model(&single).unwrap().name(),
        "Pet"
    );
    assert!(
        OpenApiBridge::default()
            .to_model(&petstore())
            .unwrap_err()
            .to_string()
            .contains("exactly one model, found 2")
    );
}
