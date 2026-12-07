//! Model fields <-> JSON Schema properties. Standard keywords carry what JSON Schema can say: type and format,
//! maxLength, minimum and maximum, pattern, enum, default, readOnly. x- extensions carry the rest, so that nothing is
//! lost:
//!
//! - `x-precision`, `x-scale`: parameters of DECIMAL; x-precision also of TIME, TIMESTAMP, TIMESTAMP_TZ and DURATION
//! - `x-ref`: model of an OBJECT field when the document has no schema of that model
//! - `x-default-function`: default: { function } (now, currentDate, uuid)
//! - `x-identity`: identity: always | byDefault
//! - `x-primary-key`, `x-unique`, `x-foreign-key`, `x-required`: the constraints of the same names
//! - `x-targets`: target options of the field
//! - `x-sortable`, `x-filterable`: how records can be sorted and filtered by the field
//!
//! A field may be null unless it is nullable: false; such fields are required, and null is not among their types.

use serde_json::{Map, Value, json};

use crate::Error;

/// Finds the name of the schema component of a referenced model, if the document has one.
pub type RefResolver<'a> = dyn Fn(&str) -> Option<String> + 'a;

/// Finds the model a $ref points to.
pub type ComponentResolver<'a> = dyn Fn(&str) -> Result<String, Error> + 'a;

fn integer_format(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "INT16" => "int16",
        "INT32" | "integer" => "int32",
        "INT64" => "int64",
        _ => return None,
    })
}

fn string_format(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "UUID" => "uuid",
        "BYTES" => "byte",
        "DATE" | "date" => "date",
        "TIME" => "time",
        "DATETIME" | "TIMESTAMP" => "local-date-time",
        "TIMESTAMP_TZ" => "date-time",
        "DURATION" => "duration",
        _ => return None,
    })
}

const PRECISION_TYPES: &[&str] = &["TIME", "DATETIME", "TIMESTAMP", "TIMESTAMP_TZ", "DURATION"];

fn obj(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

fn null_schema() -> Value {
    json!({ "type": "null" })
}

/// Schema of values of a type (an object with `type` and `parameters`), null not included.
pub fn type_schema(descriptor: &Value, resolve: &RefResolver, place: &str) -> Result<Value, Error> {
    let empty = Value::Object(Map::new());
    let params = descriptor.get("parameters").unwrap_or(&empty);
    let kind = descriptor.get("type").and_then(Value::as_str).unwrap_or("");
    if let Some(format) = integer_format(kind) {
        return Ok(json!({ "type": "integer", "format": format }));
    }
    let schema = match kind {
        "FLOAT32" => json!({ "type": "number", "format": "float" }),
        "FLOAT64" => json!({ "type": "number", "format": "double" }),
        "number" | "DECIMAL" => {
            let mut schema = json!({ "type": "number", "format": "decimal" });
            if let Some(p) = params.get("precision") {
                schema["x-precision"] = p.clone();
            }
            if let Some(s) = params.get("scale") {
                schema["x-scale"] = s.clone();
            }
            schema
        }
        "boolean" | "BOOLEAN" => json!({ "type": "boolean" }),
        "STRING" => match params.get("length") {
            Some(length) => json!({ "type": "string", "maxLength": length }),
            None => json!({ "type": "string" }),
        },
        "string" | "TEXT" => json!({ "type": "string" }),
        "ENUM" => match params.get("values").and_then(Value::as_array) {
            Some(values) if !values.is_empty() => json!({ "type": "string", "enum": values }),
            _ => {
                return Err(Error::Invalid(format!(
                    "ENUM {place} requires parameters.values"
                )));
            }
        },
        "JSON" | "object" => json!({}),
        "OBJECT" => {
            let Some(r) = params.get("ref").and_then(Value::as_str) else {
                return Err(Error::Invalid(format!(
                    "OBJECT {place} requires parameters.ref"
                )));
            };
            match resolve(r) {
                Some(component) => json!({ "$ref": format!("#/components/schemas/{component}") }),
                None => json!({ "type": "object", "x-ref": r }),
            }
        }
        "UNION" => match params.get("oneOf").and_then(Value::as_array) {
            Some(options) if !options.is_empty() => {
                let options = options
                    .iter()
                    .map(|o| type_schema(o, resolve, place))
                    .collect::<Result<Vec<_>, _>>()?;
                json!({ "oneOf": options })
            }
            _ => {
                return Err(Error::Invalid(format!(
                    "UNION {place} requires parameters.oneOf"
                )));
            }
        },
        "array" | "ARRAY" => {
            let items = match params.get("items") {
                None => json!({}),
                Some(items) => type_schema(items, resolve, place)?,
            };
            json!({ "type": "array", "items": items })
        }
        _ => {
            let Some(format) = string_format(kind) else {
                return Err(Error::Invalid(format!(
                    "Unsupported type {kind} of {place}"
                )));
            };
            let mut schema = json!({ "type": "string", "format": format });
            if PRECISION_TYPES.contains(&kind)
                && let Some(p) = params.get("precision")
            {
                schema["x-precision"] = p.clone();
            }
            schema
        }
    };
    Ok(schema)
}

/// Whether the schema says nothing about the type of values: any JSON value, null included, is valid.
fn untyped(schema: &Value) -> bool {
    !["type", "$ref", "oneOf", "anyOf", "not", "enum", "x-ref"]
        .iter()
        .any(|k| schema.get(*k).is_some())
}

/// The schema also accepts null.
fn or_null(schema: Value) -> Value {
    if untyped(&schema) {
        return schema;
    }
    let mut result = obj(schema);
    if let Some(Value::String(kind)) = result.get("type").cloned() {
        result.insert("type".into(), json!([kind, "null"]));
        if let Some(Value::Array(values)) = result.get_mut("enum") {
            values.push(Value::Null);
        }
        return Value::Object(result);
    }
    if let Some(Value::Array(options)) = result.get_mut("oneOf") {
        options.push(null_schema());
        return Value::Object(result);
    }
    json!({ "anyOf": [result, null_schema()] })
}

/// Schema of the property of a field (JSON of a canonical field) in the schema of the model.
pub fn field_schema(field: &Value, resolve: &RefResolver) -> Result<Value, Error> {
    let name = field["name"].as_str().unwrap_or("");
    let place = format!("field {name}");
    let empty = Value::Object(Map::new());
    let c = field.get("constraints").unwrap_or(&empty);
    let mut schema = type_schema(field, resolve, &place)?;

    // Constraints JSON Schema can check
    if let Some(values) = c.get("enum") {
        if schema["type"] == "array" {
            schema["items"]["enum"] = values.clone();
        } else {
            schema["enum"] = values.clone();
        }
    }
    if let Some(min) = c.get("min") {
        schema["minimum"] = min.clone();
    }
    if let Some(max) = c.get("max") {
        schema["maximum"] = max.clone();
    }
    if let Some(regex) = c.get("regex") {
        schema["pattern"] = regex.clone();
    }
    if c.get("nullable") != Some(&Value::Bool(false)) {
        schema = or_null(schema);
    } else if untyped(&schema) {
        // Any value but null
        schema["not"] = null_schema();
    }

    if let Some(description) = field.get("description") {
        let mut with = Map::new();
        with.insert("description".into(), description.clone());
        with.extend(obj(schema));
        schema = Value::Object(with);
    }
    if let Some(default) = c.get("default") {
        match default.get("value") {
            Some(value) => schema["default"] = value.clone(),
            None => {
                schema["x-default-function"] =
                    default.get("function").cloned().unwrap_or(Value::Null)
            }
        }
    }
    if let Some(identity) = c.get("identity") {
        schema["readOnly"] = json!(true);
        schema["x-identity"] = identity.clone();
    }
    for (constraint, extension) in [
        ("primaryKey", "x-primary-key"),
        ("unique", "x-unique"),
        ("required", "x-required"),
    ] {
        if c.get(constraint) == Some(&Value::Bool(true)) {
            schema[extension] = json!(true);
        }
    }
    if let Some(fk) = c.get("foreignKey") {
        schema["x-foreign-key"] = fk.clone();
    }
    for (key, extension) in [
        ("targets", "x-targets"),
        ("sortable", "x-sortable"),
        ("filterable", "x-filterable"),
    ] {
        if let Some(value) = field.get(key) {
            schema[extension] = value.clone();
        }
    }
    Ok(schema)
}

/// The schema without x- extensions, at any depth: for request bodies and parameters.
pub fn without_extensions(schema: &Value) -> Value {
    match schema {
        Value::Array(items) => Value::Array(items.iter().map(without_extensions).collect()),
        Value::Object(map) => Value::Object(
            map.iter()
                .filter(|(key, _)| !key.starts_with("x-"))
                .map(|(key, value)| {
                    let value = if key == "default" || key == "enum" {
                        value.clone()
                    } else {
                        without_extensions(value)
                    };
                    (key.clone(), value)
                })
                .collect(),
        ),
        other => other.clone(),
    }
}

/// The schema of a path parameter: the value of the field, which can't be null.
pub fn parameter_schema(field: &Value, resolve: &RefResolver) -> Result<Value, Error> {
    let mut field = field.clone();
    if !field.get("constraints").is_some_and(Value::is_object) {
        field["constraints"] = json!({});
    }
    field["constraints"]["nullable"] = json!(false);
    let mut schema = obj(without_extensions(&field_schema(&field, resolve)?));
    schema.shift_remove("readOnly");
    schema.shift_remove("default");
    schema.shift_remove("description");
    Ok(Value::Object(schema))
}

// Reading

fn is_null_schema(schema: &Value) -> bool {
    schema.get("type").is_some_and(|t| t == "null")
}

/// The schema without null among its values, and whether null was among them.
fn without_null(schema: &Value) -> (Value, bool) {
    if let Some(Value::Array(types)) = schema.get("type")
        && types.iter().any(|t| t == "null")
    {
        let mut result = obj(schema.clone());
        let types: Vec<Value> = types.iter().filter(|t| *t != "null").cloned().collect();
        result.insert(
            "type".into(),
            if types.len() == 1 {
                types[0].clone()
            } else {
                Value::Array(types)
            },
        );
        if let Some(Value::Array(values)) = result.get_mut("enum") {
            values.retain(|v| !v.is_null());
        }
        return (Value::Object(result), true);
    }
    for key in ["anyOf", "oneOf"] {
        let Some(Value::Array(options)) = schema.get(key) else {
            continue;
        };
        if !options.iter().any(is_null_schema) {
            continue;
        }
        let options: Vec<Value> = options
            .iter()
            .filter(|o| !is_null_schema(o))
            .cloned()
            .collect();
        let mut rest = obj(schema.clone());
        rest.shift_remove(key);
        if options.len() == 1 && key == "anyOf" {
            rest.extend(obj(options[0].clone()));
        } else {
            rest.insert(key.into(), Value::Array(options));
        }
        return (Value::Object(rest), true);
    }
    if schema.get("not").is_some_and(is_null_schema) {
        let mut rest = obj(schema.clone());
        rest.shift_remove("not");
        return (Value::Object(rest), false);
    }
    (schema.clone(), untyped(schema))
}

fn format_type(format: &str) -> Option<&'static str> {
    Some(match format {
        "uuid" => "UUID",
        "byte" | "binary" => "BYTES",
        "date" => "DATE",
        "time" => "TIME",
        "local-date-time" => "TIMESTAMP",
        "date-time" => "TIMESTAMP_TZ",
        "duration" => "DURATION",
        _ => return None,
    })
}

/// Type of the values of a schema: an object with `type` and maybe `parameters`.
pub fn read_type(schema: &Value, resolve: &ComponentResolver) -> Result<Value, Error> {
    if let Some(r) = schema.get("$ref").and_then(Value::as_str) {
        return Ok(json!({ "type": "OBJECT", "parameters": { "ref": resolve(r)? } }));
    }
    if let Some(r) = schema.get("x-ref").and_then(Value::as_str) {
        return Ok(json!({ "type": "OBJECT", "parameters": { "ref": r } }));
    }
    if let Some(Value::Array(options)) = schema.get("oneOf").or_else(|| schema.get("anyOf")) {
        let options = options
            .iter()
            .map(|o| read_type(o, resolve))
            .collect::<Result<Vec<_>, _>>()?;
        return Ok(json!({ "type": "UNION", "parameters": { "oneOf": options } }));
    }
    if let Some(Value::Array(types)) = schema.get("type") {
        let options = types
            .iter()
            .map(|t| read_type(&json!({ "type": t }), resolve))
            .collect::<Result<Vec<_>, _>>()?;
        return Ok(json!({ "type": "UNION", "parameters": { "oneOf": options } }));
    }
    let format = schema.get("format").and_then(Value::as_str);
    Ok(match schema.get("type").and_then(Value::as_str) {
        Some("integer") => {
            json!({ "type": match format { Some("int16") => "INT16", Some("int64") => "INT64", _ => "INT32" } })
        }
        Some("number") => match format {
            Some("float") => json!({ "type": "FLOAT32" }),
            Some("decimal") => {
                let mut parameters = Map::new();
                if let Some(p) = schema.get("x-precision") {
                    parameters.insert("precision".into(), p.clone());
                }
                if let Some(s) = schema.get("x-scale") {
                    parameters.insert("scale".into(), s.clone());
                }
                if parameters.is_empty() {
                    json!({ "type": "DECIMAL" })
                } else {
                    json!({ "type": "DECIMAL", "parameters": parameters })
                }
            }
            _ => json!({ "type": "FLOAT64" }),
        },
        Some("boolean") => json!({ "type": "BOOLEAN" }),
        Some("string") => {
            if let Some(kind) = format.and_then(format_type) {
                match schema.get("x-precision") {
                    Some(p) if PRECISION_TYPES.contains(&kind) => {
                        json!({ "type": kind, "parameters": { "precision": p } })
                    }
                    _ => json!({ "type": kind }),
                }
            } else if let Some(length) = schema.get("maxLength") {
                json!({ "type": "STRING", "parameters": { "length": length } })
            } else if let Some(values @ Value::Array(_)) = schema.get("enum") {
                json!({ "type": "ENUM", "parameters": { "values": values } })
            } else {
                json!({ "type": "TEXT" })
            }
        }
        Some("array") => {
            let items = without_null(schema.get("items").unwrap_or(&json!({}))).0;
            json!({ "type": "ARRAY", "parameters": { "items": read_type(&items, resolve)? } })
        }
        _ => json!({ "type": "JSON" }),
    })
}

/// The field (as JSON) of a property of the schema of a model.
pub fn read_field(
    name: &str,
    property: &Value,
    required: bool,
    resolve: &ComponentResolver,
) -> Result<Value, Error> {
    let (schema, nullable) = without_null(property);
    let descriptor = read_type(&schema, resolve)?;
    let kind = descriptor["type"].as_str().unwrap_or("").to_string();
    let mut field = json!({ "name": name, "type": kind });
    if let Some(description) = property.get("description") {
        field["description"] = description.clone();
    }
    if let Some(parameters) = descriptor.get("parameters") {
        field["parameters"] = parameters.clone();
    }

    let mut c = Map::new();
    if required && !nullable {
        c.insert("nullable".into(), json!(false));
    }
    // Allowed values the type does not express: of a STRING with a length, or of the items of an array
    if let Some(values @ Value::Array(_)) = schema.get("enum")
        && kind == "STRING"
    {
        c.insert("enum".into(), values.clone());
    }
    if kind == "ARRAY" {
        let items = without_null(schema.get("items").unwrap_or(&json!({}))).0;
        if let Some(values @ Value::Array(_)) = items.get("enum")
            && items.get("maxLength").is_some()
        {
            c.insert("enum".into(), values.clone());
        }
    }
    for (keyword, constraint) in [("minimum", "min"), ("maximum", "max"), ("pattern", "regex")] {
        if let Some(value) = schema.get(keyword) {
            c.insert(constraint.into(), value.clone());
        }
    }
    if let Some(value) = property.get("default") {
        c.insert("default".into(), json!({ "value": value }));
    }
    if let Some(function) = property.get("x-default-function") {
        c.insert("default".into(), json!({ "function": function }));
    }
    if let Some(identity) = property.get("x-identity") {
        c.insert("identity".into(), identity.clone());
    }
    for (extension, constraint) in [("x-primary-key", "primaryKey"), ("x-unique", "unique")] {
        if property.get(extension) == Some(&Value::Bool(true)) {
            c.insert(constraint.into(), json!(true));
        }
    }
    if let Some(fk) = property.get("x-foreign-key") {
        c.insert("foreignKey".into(), fk.clone());
    }
    if property.get("x-required") == Some(&Value::Bool(true)) {
        c.insert("required".into(), json!(true));
    }
    if !c.is_empty() {
        field["constraints"] = Value::Object(c);
    }
    for (extension, key) in [
        ("x-targets", "targets"),
        ("x-sortable", "sortable"),
        ("x-filterable", "filterable"),
    ] {
        if let Some(value) = property.get(extension) {
            field[key] = value.clone();
        }
    }
    Ok(field)
}
