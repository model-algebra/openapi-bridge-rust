mod common;

use common::*;
use model_algebra_common::{ModelBridge, ModelSetBridge};
use openapi_bridge::*;
use serde_json::{Value, json};

fn events() -> Value {
    OpenApiSetBridge::default()
        .to_target(&models(&events_json()))
        .unwrap()
}

fn keys(value: &Value) -> Vec<String> {
    value.as_object().unwrap().keys().cloned().collect()
}

#[test]
fn validation_finds_errors() {
    let mut document = events();
    document["paths"]["/events"]["get"]["responses"] = json!("nothing");
    assert!(!openapi_errors(&document).is_empty());
}

#[test]
fn paths_and_operations() {
    let paths = &events()["paths"];
    assert_eq!(
        keys(paths),
        [
            "/venues",
            "/venues/{id}",
            "/addresses",
            "/events",
            "/events/{id}",
            "/tickets",
            "/tickets/{eventId}/{seat}",
            "/log-entries"
        ]
    );
    let ids = |path: &str| -> Vec<String> {
        paths[path]
            .as_object()
            .unwrap()
            .iter()
            .filter(|(m, _)| *m != "parameters")
            .map(|(m, o)| format!("{m} {}", o["operationId"].as_str().unwrap()))
            .collect()
    };
    assert_eq!(ids("/events"), ["get listEvents", "post createEvent"]);
    assert_eq!(
        ids("/events/{id}"),
        [
            "get getEvent",
            "put replaceEvent",
            "patch updateEvent",
            "delete deleteEvent"
        ]
    );
    assert_eq!(
        ids("/log-entries"),
        ["get listLogEntries", "post createLogEntry"]
    );
    let responses = |path: &str, method: &str| keys(&paths[path][method]["responses"]);
    assert_eq!(
        responses("/events", "post"),
        ["201", "400", "409", "415", "422", "default"]
    );
    assert_eq!(
        responses("/events/{id}", "put"),
        ["200", "400", "404", "409", "415", "422", "default"]
    );
    assert_eq!(
        responses("/events/{id}", "delete"),
        ["204", "404", "default"]
    );
    assert_eq!(
        paths["/tickets/{eventId}/{seat}"]["parameters"],
        json!([
            { "name": "eventId", "in": "path", "required": true, "schema": { "type": "integer", "format": "int64" } },
            { "name": "seat", "in": "path", "required": true, "schema": { "type": "string", "maxLength": 10 } }
        ])
    );
}

#[test]
fn schemas_of_records_and_input() {
    let document = events();
    let schemas = &document["components"]["schemas"];
    assert_eq!(
        schemas["Venue"],
        json!({
            "type": "object",
            "description": "Places events happen at",
            "properties": {
                "id": { "type": "integer", "format": "int32", "readOnly": true, "x-identity": "byDefault", "x-primary-key": true },
                "name": { "description": "Shown to visitors", "type": "string", "maxLength": 100, "x-unique": true },
                "capacity": { "type": ["integer", "null"], "format": "int32", "minimum": 1, "maximum": 100000, "default": 100 },
                "address": { "anyOf": [{ "$ref": "#/components/schemas/Address" }, { "type": "null" }] },
                "location": { "not": { "type": "null" }, "default": { "lat": 0, "lng": 0 } }
            },
            "required": ["id", "name", "location"],
            "x-model": { "name": "Venue", "version": "2.1.0", "schema": "events", "indexes": [{ "name": "venue_name", "fields": ["name"], "unique": true }] }
        })
    );
    assert!(!keys(&schemas["EventInput"]["properties"]).contains(&"id".to_string()));
    assert_eq!(
        schemas["EventInput"]["required"],
        json!(["venueId", "title", "host"])
    );
    assert_eq!(
        schemas["VenueInput"]["properties"]["id"],
        json!({ "type": "integer", "format": "int32" })
    );
    assert!(schemas["EventPatch"].get("required").is_none());
    assert!(!schemas["EventInput"].to_string().contains("x-"));
    let venue = OpenApiBridge::default()
        .to_target(&model(&events_json()[0]))
        .unwrap();
    assert_eq!(
        venue["components"]["schemas"]["Venue"]["properties"]["address"],
        json!({ "type": ["object", "null"], "x-ref": "Address" })
    );
    assert_eq!(
        venue["info"],
        json!({ "title": "Venue API", "version": "2.1.0" })
    );
    assert_eq!(
        document["info"],
        json!({ "title": "API", "version": "1.0.0" })
    );
}

#[test]
fn options() {
    let only = |operations: Vec<CrudOperation>| {
        OpenApiSetBridge::new(OpenApiBridgeOptions {
            operations: Some(operations),
            ..Default::default()
        })
        .to_target(&models(&events_json()))
        .unwrap()
    };
    let paths = only(vec![CrudOperation::List, CrudOperation::Read])["paths"].clone();
    assert_eq!(keys(&paths["/events"]), ["get"]);
    assert_eq!(keys(&paths["/events/{id}"]), ["parameters", "get"]);
    assert!(
        only(vec![CrudOperation::Create])["paths"]
            .get("/events/{id}")
            .is_none()
    );

    let document = OpenApiSetBridge::new(OpenApiBridgeOptions {
        etags: true,
        ..Default::default()
    })
    .to_target(&models(&events_json()))
    .unwrap();
    let item = &document["paths"]["/events/{id}"];
    assert_eq!(
        item["get"]["responses"]["200"]["headers"],
        json!({ "ETag": { "$ref": "#/components/headers/ETag" } })
    );
    for method in ["put", "patch", "delete"] {
        assert_eq!(
            item[method]["parameters"],
            json!([{ "$ref": "#/components/parameters/IfMatch" }])
        );
        assert_eq!(
            item[method]["responses"]["412"],
            json!({ "$ref": "#/components/responses/PreconditionFailed" })
        );
    }
    assert_eq!(openapi_errors(&document), Vec::<String>::new());
    assert!(
        events()["paths"]["/events/{id}"]["put"]
            .get("parameters")
            .is_none()
    );
    assert!(events()["components"]["headers"].get("ETag").is_none());
}

#[test]
fn errors() {
    let bridge = OpenApiSetBridge::default();
    let fails = |json: Vec<Value>| bridge.to_target(&models(&json)).unwrap_err().to_string();
    assert_eq!(
        fails(vec![
            json!({ "metadata": { "name": "Log entry" }, "fields": [] }),
            json!({ "metadata": { "name": "LogEntry" }, "fields": [] })
        ]),
        "Models Log entry and LogEntry would both be described by schema LogEntry"
    );
    assert_eq!(
        fails(vec![
            json!({ "metadata": { "name": "A" }, "fields": [], "constraints": [{ "name": "k", "type": "primaryKey", "fields": ["x"] }] })
        ]),
        "Primary key of A names unknown field x"
    );
    for (field, message) in [
        (
            json!({ "type": "MONEY" }),
            "Unsupported type MONEY of field v",
        ),
        (
            json!({ "type": "ENUM" }),
            "ENUM field v requires parameters.values",
        ),
        (
            json!({ "type": "OBJECT" }),
            "OBJECT field v requires parameters.ref",
        ),
        (
            json!({ "type": "UNION", "parameters": { "oneOf": [] } }),
            "UNION field v requires parameters.oneOf",
        ),
    ] {
        let mut f = field;
        f["name"] = json!("v");
        assert_eq!(
            fails(vec![json!({ "metadata": { "name": "A" }, "fields": [f] })]),
            message
        );
    }
    assert!(
        fails(vec![json!({ "metadata": { "name": "1st" }, "fields": [] })])
            .contains("cannot be turned into a schema name")
    );
}

#[test]
fn names() {
    for (model, component, path) in [
        ("User", "User", "/users"),
        ("UserProfile", "UserProfile", "/user-profiles"),
        ("User db model", "UserDbModel", "/user-db-models"),
        ("category", "Category", "/categories"),
        ("Address", "Address", "/addresses"),
        ("Box", "Box", "/boxes"),
        ("Day", "Day", "/days"),
        ("Batch", "Batch", "/batches"),
        ("order_line", "OrderLine", "/order-lines"),
        ("Line2Item", "Line2Item", "/line2-items"),
    ] {
        assert_eq!(component_name(model).unwrap(), component);
        assert_eq!(collection_path(model).unwrap(), path);
    }
    assert_eq!(
        ["user", "city", "key", "bus", "wish"].map(plural),
        ["users", "cities", "keys", "buses", "wishes"]
    );
}
