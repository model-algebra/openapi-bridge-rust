mod common;

use common::*;
use model_algebra::to_model_data;
use model_algebra_common::{Model, ModelBridge, ModelSet, ModelSetBridge};
use openapi_bridge::*;
use serde_json::{Value, json};

fn list_parameters(json: &Value, path: &str) -> Vec<Value> {
    let document = OpenApiBridge::default().to_target(&model(json)).unwrap();
    document["paths"][path]["get"]["parameters"]
        .as_array()
        .unwrap()[2..]
        .to_vec()
}

fn item(fields: Value, extra: Value) -> Value {
    let mut item = json!({ "metadata": { "name": "Item", "version": "1.0.0" }, "fields": fields });
    for (k, v) in extra.as_object().unwrap() {
        item[k] = v.clone();
    }
    item
}

#[test]
fn parameters_come_from_the_model() {
    let parameters = list_parameters(&read_example("person_search_model.json"), "/persons");
    let named: Vec<(String, Value)> = parameters
        .iter()
        .map(|p| (p["name"].as_str().unwrap().to_string(), p["schema"].clone()))
        .collect();
    assert_eq!(
        named,
        vec![
            (
                "sort".into(),
                json!({ "type": "array", "items": { "type": "string", "enum": [
            "lastName.plain", "-lastName.plain", "lastName.caseless", "-lastName.caseless", "firstName", "-firstName",
            "-age", "registeredAt", "-registeredAt", "byName", "newest", "relevance"] } })
            ),
            (
                "lastName.equals".into(),
                json!({ "type": "string", "maxLength": 100 })
            ),
            (
                "lastName.prefix".into(),
                json!({ "type": "string", "maxLength": 100 })
            ),
            ("lastName.similar".into(), json!({ "type": "string" })),
            (
                "firstName".into(),
                json!({ "type": "string", "maxLength": 100 })
            ),
            (
                "age.gte".into(),
                json!({ "type": "integer", "format": "int16", "minimum": 0 })
            ),
            (
                "age.lte".into(),
                json!({ "type": "integer", "format": "int16", "minimum": 0 })
            ),
            (
                "status.any".into(),
                json!({ "type": "string", "enum": ["ACTIVE", "BLOCKED"] })
            ),
            ("status.active".into(), json!({ "type": "boolean" })),
            ("email".into(), json!({ "type": "boolean" })),
            (
                "registeredAt.after".into(),
                json!({ "type": "string", "format": "date-time" })
            ),
            (
                "registeredAt.sinceBirth".into(),
                json!({ "type": "boolean" })
            ),
            ("adults".into(), json!({ "type": "boolean" })),
            ("verified".into(), json!({ "type": "boolean" })),
            (
                "nearby".into(),
                json!({ "type": "number", "format": "double" })
            ),
        ]
    );
    let by_name = |name: &str| {
        parameters
            .iter()
            .find(|p| p["name"] == name)
            .unwrap()
            .clone()
    };
    let sort = by_name("sort");
    assert_eq!(
        (&sort["in"], &sort["style"], &sort["explode"]),
        (&json!("query"), &json!("form"), &json!(false))
    );
    let description = sort["description"].as_str().unwrap();
    for part in [
        "lastName.caseless: by lower(lastName, row)",
        "age: by age, desc only",
        "byName: by lastName, firstName",
        "relevance: by relevanceOf(row) desc",
    ] {
        assert!(description.contains(part), "{description}");
    }
    for (name, text) in [
        (
            "lastName.prefix",
            "Only records where startsWith(lastName, row, value) is true",
        ),
        (
            "firstName",
            "Only records where lower(firstName, row) = the value",
        ),
        (
            "status.active",
            "With true, only records where status = \"ACTIVE\"",
        ),
        (
            "registeredAt.sinceBirth",
            "With true, only records where registeredAt >= bornAt",
        ),
        (
            "email",
            "With true, only records where isBlank(email, row) is true",
        ),
        ("adults", "With true, only records where age >= 18"),
        (
            "nearby",
            "Only records where isWithinKm(row, value) is true",
        ),
    ] {
        assert_eq!(by_name(name)["description"], text);
    }
}

#[test]
fn defaults_and_directions() {
    let p = list_parameters(
        &item(
            json!([{ "name": "code", "type": "TEXT", "sortable": true, "filterable": true }]),
            json!({}),
        ),
        "/items",
    );
    assert_eq!(
        p.iter()
            .map(|p| p["name"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["sort", "code"]
    );
    assert_eq!(p[0]["schema"]["items"]["enum"], json!(["code", "-code"]));
    assert_eq!(p[1]["description"], "Only records where code = the value");
    let p = list_parameters(
        &item(
            json!([{ "name": "at", "type": "DATE", "sortable": { "direction": "asc" } }]),
            json!({}),
        ),
        "/items",
    );
    assert_eq!(p[0]["schema"]["items"]["enum"], json!(["at"]));
    assert!(
        list_parameters(
            &item(json!([{ "name": "code", "type": "TEXT" }]), json!({})),
            "/items"
        )
        .is_empty()
    );
}

#[test]
fn come_back_with_the_model() {
    let person = Model::from_json(&read_example("person_search_model.json")).unwrap();
    let bridge = OpenApiBridge::default();
    assert_eq!(
        to_model_data(
            &bridge
                .to_model(&bridge.to_target(&person).unwrap())
                .unwrap()
        ),
        to_model_data(&person)
    );
    let set = OpenApiSetBridge::default();
    let document = set
        .to_target(&ModelSet::new(vec![person]).unwrap())
        .unwrap();
    assert_eq!(
        set.to_target(&set.to_model(&document).unwrap()).unwrap(),
        document
    );
}

#[test]
fn errors() {
    for (json, message) in [
        (
            item(
                json!([{ "name": "limit", "type": "INT32", "filterable": true }]),
                json!({}),
            ),
            "Query parameter limit of model Item is defined twice",
        ),
        (
            item(
                json!([{ "name": "code", "type": "TEXT", "filterable": true }]),
                json!({ "filters": { "code": { "predicate": "x" } } }),
            ),
            "Query parameter code of model Item is defined twice",
        ),
        (
            item(
                json!([{ "name": "a", "type": "TEXT" }]),
                json!({ "filters": { "sort": { "predicate": "x" } } }),
            ),
            "Query parameter sort of model Item is defined twice",
        ),
        (
            item(
                json!([{ "name": "code", "type": "TEXT", "sortable": true }]),
                json!({ "sortings": { "code": [{ "field": "code" }] } }),
            ),
            "Sort key code of model Item is defined twice",
        ),
        (
            item(
                json!([]),
                json!({ "sortings": { "byX": [{ "field": "x" }] } }),
            ),
            "Sort order byX of model Item names unknown field x",
        ),
        (
            item(
                json!([]),
                json!({ "filters": { "f": { "field": "x", "op": "=", "value": 1 } } }),
            ),
            "Filter f of model Item names unknown field x",
        ),
        (
            item(
                json!([{ "name": "a", "type": "INT32" }]),
                json!({ "filters": { "f": { "field": "a", "op": "<", "otherField": "x" } } }),
            ),
            "Filter f of model Item names unknown field x",
        ),
        (
            item(
                json!([{ "name": "a", "type": "INT32", "filterable": { "op": "<", "otherField": "x" } }]),
                json!({}),
            ),
            "Filter a of model Item names unknown field x",
        ),
        (
            item(
                json!([{ "name": "a", "type": "TEXT", "filterable": { "predicate": "p", "argument": { "type": "MONEY" } } }]),
                json!({}),
            ),
            "Unsupported type MONEY of argument of filter a",
        ),
    ] {
        let err = OpenApiBridge::default()
            .to_target(&model(&json))
            .unwrap_err()
            .to_string();
        assert!(err.contains(message), "{err}");
    }
}
