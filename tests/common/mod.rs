#![allow(dead_code)]

use model_algebra::to_model_data;
use model_algebra_common::{Model, ModelSet};
use serde_json::Value;

pub fn read_json(path: &str) -> Value {
    let path = format!("{}/tests/fixtures/{path}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}")))
        .unwrap()
}

pub fn read_example(name: &str) -> Value {
    read_json(&format!("examples/{name}"))
}

/// Models using every feature: references between models, composite keys, identity, defaults, table constraints...
pub fn events_json() -> Vec<Value> {
    read_json("events.json").as_array().unwrap().clone()
}

/// Models of examples/shop_database.
pub fn shop_json() -> Vec<Value> {
    ["user", "delivery_type", "discount", "product", "order"]
        .iter()
        .map(|n| read_example(&format!("shop_database/{n}.json")))
        .collect()
}

pub fn models(json: &[Value]) -> ModelSet {
    ModelSet::from_json(json).unwrap()
}

pub fn model(json: &Value) -> Model {
    Model::from_json(json).unwrap()
}

pub fn data(json: &[Value]) -> Vec<Model> {
    json.iter().map(|j| to_model_data(&model(j))).collect()
}

/// Errors of an OpenAPI 3.1 document: against the schema of OpenAPI documents, and each schema component against
/// the JSON Schema 2020-12 meta-schema.
pub fn openapi_errors(document: &Value) -> Vec<String> {
    let validator = jsonschema::validator_for(&read_json("openapi-3.1-schema.json")).unwrap();
    let mut errors: Vec<String> = validator
        .iter_errors(document)
        .map(|e| format!("{} at {}", e, e.instance_path()))
        .collect();
    if let Some(Value::Object(schemas)) = document.pointer("/components/schemas") {
        for (name, schema) in schemas {
            if let Err(e) = jsonschema::meta::validate(schema) {
                errors.push(format!("schema {name}: {e}"));
            }
        }
    }
    errors
}
