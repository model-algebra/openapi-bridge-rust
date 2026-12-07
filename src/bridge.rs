use std::collections::HashSet;

use model_algebra::to_model_data;
use model_algebra_common::{Model, ModelBridge, ModelSet, ModelSetBridge};
use serde_json::{Map, Value, json};

use crate::names::{collection_path, component_name, plural};
use crate::query::query_parameters;
use crate::schemas::{field_schema, parameter_schema, read_field, without_extensions};
use crate::{Error, OPENAPI_VERSION};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CrudOperation {
    List,
    Create,
    Read,
    Replace,
    Update,
    Delete,
}

pub const CRUD_OPERATIONS: [CrudOperation; 6] = [
    CrudOperation::List,
    CrudOperation::Create,
    CrudOperation::Read,
    CrudOperation::Replace,
    CrudOperation::Update,
    CrudOperation::Delete,
];

#[derive(Debug, Clone, Default)]
pub struct OpenApiBridgeOptions {
    /// info.title (default: "API", or "<model> API" for one model).
    pub title: Option<String>,
    /// info.version (default: the version of the model, or 1.0.0).
    pub version: Option<String>,
    /// info.description.
    pub description: Option<String>,
    /// Server objects, e.g. `{ "url": "https://api.example.com/v3" }`.
    pub servers: Option<Vec<Value>>,
    /// Operations to describe (default: all). Models without a primary key only get list and create.
    pub operations: Option<Vec<CrudOperation>>,
    /// Collection paths by model name, e.g. Person -> /people (default: /user-profiles for UserProfile).
    pub paths: Vec<(String, String)>,
    /// Page size when the client gives none (default: 20).
    pub default_page_size: Option<u32>,
    /// Largest page size a client may ask for (default: 100).
    pub max_page_size: Option<u32>,
    /// Optimistic locking: responses with a record have an ETag header, and PUT, PATCH and DELETE take If-Match,
    /// failing with 412 when the record has changed since, so that no client overwrites changes it hasn't seen.
    pub etags: bool,
    /// Links to the first, previous, next and last pages in list responses.
    pub page_links: bool,
}

pub const JSON_CONTENT: &str = "application/json";
pub const MERGE_PATCH_CONTENT: &str = "application/merge-patch+json";
pub const PROBLEM_CONTENT: &str = "application/problem+json";

/// RFC 9457 problem details, the body of error responses.
fn problem_schema() -> Value {
    json!({
        "type": "object",
        "description": "Problem details (RFC 9457)",
        "properties": {
            "type": { "type": "string", "format": "uri-reference" },
            "title": { "type": "string" },
            "status": { "type": "integer" },
            "detail": { "type": "string" },
            "instance": { "type": "string", "format": "uri-reference" }
        }
    })
}

const ERROR_RESPONSES: [(&str, &str); 6] = [
    (
        "BadRequest",
        "The request is malformed, e.g. the body is not valid JSON or a query parameter is not valid",
    ),
    ("NotFound", "There is no such record"),
    (
        "Conflict",
        "The record conflicts with another one, e.g. a duplicate unique value",
    ),
    (
        "UnsupportedMediaType",
        "The body is not in a media type the operation accepts",
    ),
    (
        "UnprocessableContent",
        "The record is not valid: a value breaks a constraint of the model",
    ),
    ("Error", "An unexpected error"),
];

const PRECONDITION_FAILED: &str = "The record has changed since the version given in If-Match";

fn page_links_schema() -> Value {
    let properties: Map<String, Value> = ["self", "first", "prev", "next", "last"]
        .iter()
        .map(|name| {
            (
                name.to_string(),
                json!({ "type": "string", "format": "uri-reference" }),
            )
        })
        .collect();
    json!({
        "type": "object",
        "description": "Links to pages of the same list",
        "properties": properties,
        "required": ["self", "first", "last"]
    })
}

fn problem(name: &str) -> Value {
    json!({ "$ref": format!("#/components/responses/{name}") })
}

fn schema_ref(name: &str) -> Value {
    json!({ "$ref": format!("#/components/schemas/{name}") })
}

fn json_content(schema: Value) -> Value {
    json!({ JSON_CONTENT: { "schema": schema } })
}

/// Responses in the order JavaScript gives object keys: status codes ascending, then the others.
fn responses(entries: Vec<(&str, Value)>) -> Value {
    let mut codes: Vec<(u16, Value)> = Vec::new();
    let mut others = Vec::new();
    for (key, value) in entries {
        match key.parse::<u16>() {
            Ok(code) => codes.push((code, value)),
            Err(_) => others.push((key.to_string(), value)),
        }
    }
    codes.sort_by_key(|(code, _)| *code);
    let mut map: Map<String, Value> = codes.into_iter().map(|(c, v)| (c.to_string(), v)).collect();
    map.extend(others);
    Value::Object(map)
}

fn constraint<'a>(field: &'a Value, name: &str) -> Option<&'a Value> {
    field.get("constraints").and_then(|c| c.get(name))
}

fn fields(model: &Value) -> &[Value] {
    model["fields"].as_array().map(Vec::as_slice).unwrap_or(&[])
}

/// Fields that identify a record: the primary key field, or the fields of the primaryKey table constraint.
fn key_fields(model: &Value) -> Result<Vec<Value>, Error> {
    let keys: Vec<Value> = fields(model)
        .iter()
        .filter(|f| constraint(f, "primaryKey") == Some(&json!(true)))
        .cloned()
        .collect();
    if !keys.is_empty() {
        return Ok(keys);
    }
    let names = model["constraints"]
        .as_array()
        .and_then(|cs| cs.iter().find(|c| c["type"] == "primaryKey"))
        .and_then(|c| c["fields"].as_array().cloned())
        .unwrap_or_default();
    names
        .iter()
        .map(|name| {
            fields(model)
                .iter()
                .find(|f| f["name"] == *name)
                .cloned()
                .ok_or_else(|| {
                    Error::Invalid(format!(
                        "Primary key of {} names unknown field {}",
                        model["metadata"]["name"].as_str().unwrap_or(""),
                        name.as_str().unwrap_or("")
                    ))
                })
        })
        .collect()
}

/// OpenAPI description of a CRUD API for a set of models, and the models back from such a description.
///
/// For each model, e.g. User, the document has:
/// - schemas User (records as the API returns them), UserInput (to create or replace one), UserPatch (to change some
///   fields) and UserList (a page of records);
/// - GET and POST on /users, to list records page by page and to create one;
/// - GET, PUT, PATCH and DELETE on /users/{id}, when the model has a primary key; composite keys give paths like
///   /tickets/{eventId}/{seat}.
///
/// The User schema carries the whole model, partly in x- extensions, so that `to_model()` gives it back.
#[derive(Debug, Clone, Default)]
pub struct OpenApiSetBridge {
    pub options: OpenApiBridgeOptions,
}

impl OpenApiSetBridge {
    pub fn new(options: OpenApiBridgeOptions) -> Self {
        OpenApiSetBridge { options }
    }

    /// The document for the models; `title` when the options give none.
    pub fn document(&self, models: &[Model], title: &str) -> Result<Value, Error> {
        let models: Vec<Model> = models.iter().map(to_model_data).collect();
        let mut names: Vec<(String, String)> = Vec::new();
        for model in &models {
            let component = component_name(model.name())?;
            if let Some((other, _)) = names.iter().find(|(_, c)| *c == component) {
                return Err(Error::Invalid(format!(
                    "Models {other} and {} would both be described by schema {component}",
                    model.name()
                )));
            }
            names.push((model.name().to_string(), component));
        }
        let resolve = |name: &str| {
            names
                .iter()
                .find(|(n, _)| n == name)
                .map(|(_, c)| c.clone())
        };
        let model_version = if models.len() == 1 && !models[0].metadata.version.is_empty() {
            Some(models[0].metadata.version.clone())
        } else {
            None
        };
        let version = self
            .options
            .version
            .clone()
            .or(model_version)
            .unwrap_or_else(|| "1.0.0".into());

        let mut info = json!({ "title": title, "version": version });
        if let Some(description) = &self.options.description {
            info["description"] = json!(description);
        }
        let mut document = json!({ "openapi": OPENAPI_VERSION, "info": info });
        if let Some(servers) = &self.options.servers {
            document["servers"] = json!(servers);
        }
        let tags: Vec<Value> = models
            .iter()
            .map(|model| {
                let mut tag = json!({ "name": resolve(model.name()) });
                if let Some(description) = &model.metadata.description {
                    tag["description"] = json!(description);
                }
                tag
            })
            .collect();
        document["tags"] = json!(tags);
        let mut paths = Map::new();
        let mut schemas = Map::new();
        for model in &models {
            let component = resolve(model.name()).unwrap();
            let data = serde_json::to_value(model)?;
            schemas.extend(self.schemas(&data, &component, &resolve)?);
            paths.extend(self.paths(model, &data, &component, &resolve)?);
        }
        schemas.insert("Problem".into(), problem_schema());
        if self.options.page_links {
            schemas.insert("PageLinks".into(), page_links_schema());
        }
        document["paths"] = Value::Object(paths);
        document["components"] = json!({
            "schemas": schemas,
            "parameters": self.parameters(),
            "headers": self.headers(),
            "responses": self.error_responses(),
        });
        Ok(document)
    }

    fn schemas(
        &self,
        model: &Value,
        name: &str,
        resolve: &dyn Fn(&str) -> Option<String>,
    ) -> Result<Map<String, Value>, Error> {
        let metadata = &model["metadata"];
        let mut properties = Map::new();
        for field in fields(model) {
            properties.insert(
                field["name"].as_str().unwrap_or("").to_string(),
                field_schema(field, resolve)?,
            );
        }
        let required: Vec<&Value> = fields(model)
            .iter()
            .filter(|f| constraint(f, "nullable") == Some(&json!(false)))
            .map(|f| &f["name"])
            .collect();
        let mut x_model = json!({ "name": metadata["name"] });
        for key in ["version", "schema"] {
            if let Some(value) = metadata.get(key) {
                x_model[key] = value.clone();
            }
        }
        for key in ["constraints", "indexes", "sortings", "filters"] {
            if let Some(value) = model.get(key) {
                x_model[key] = value.clone();
            }
        }

        // What clients send: no values the database generates, and none of the model's metadata
        let writable: Vec<&Value> = fields(model)
            .iter()
            .filter(|f| constraint(f, "identity") != Some(&json!("always")))
            .collect();
        let input: Map<String, Value> = writable
            .iter()
            .map(|field| {
                let name = field["name"].as_str().unwrap_or("").to_string();
                let mut schema = without_extensions(&properties[&name]);
                if let Value::Object(map) = &mut schema {
                    map.shift_remove("readOnly");
                }
                (name, schema)
            })
            .collect();
        let input_required: Vec<&Value> = writable
            .iter()
            .filter(|f| {
                constraint(f, "nullable") == Some(&json!(false))
                    && constraint(f, "default").is_none()
                    && constraint(f, "identity").is_none()
            })
            .map(|f| &f["name"])
            .collect();

        let mut record = json!({ "type": "object" });
        if let Some(description) = metadata.get("description") {
            record["description"] = description.clone();
        }
        record["properties"] = Value::Object(properties);
        if !required.is_empty() {
            record["required"] = json!(required);
        }
        record["x-model"] = x_model;

        let mut input_schema = json!({
            "type": "object",
            "description": format!("{name} to create, or to replace an existing one with"),
            "properties": input,
        });
        if !input_required.is_empty() {
            input_schema["required"] = json!(input_required);
        }
        let patch = json!({
            "type": "object",
            "description": format!("Fields of a {name} to change, as a JSON Merge Patch: null clears a field, fields not given keep their values"),
            "properties": input,
            "minProperties": 1,
        });
        let mut list_properties = json!({
            "items": { "type": "array", "items": schema_ref(name) },
            "total": { "type": "integer", "format": "int64", "minimum": 0, "description": "Number of records on all pages" },
        });
        let mut list_required = vec!["items", "total"];
        if self.options.page_links {
            list_properties["links"] = schema_ref("PageLinks");
            list_required.push("links");
        }
        let list = json!({
            "type": "object",
            "description": format!("A page of {name} records"),
            "properties": list_properties,
            "required": list_required,
        });

        let mut result = Map::new();
        result.insert(name.into(), record);
        result.insert(format!("{name}Input"), input_schema);
        result.insert(format!("{name}Patch"), patch);
        result.insert(format!("{name}List"), list);
        Ok(result)
    }

    fn paths(
        &self,
        model: &Model,
        data: &Value,
        name: &str,
        resolve: &dyn Fn(&str) -> Option<String>,
    ) -> Result<Map<String, Value>, Error> {
        let operations: HashSet<CrudOperation> = self
            .options
            .operations
            .clone()
            .unwrap_or(CRUD_OPERATIONS.to_vec())
            .into_iter()
            .collect();
        let etags = self.options.etags;
        let collection = match self.options.paths.iter().find(|(m, _)| m == model.name()) {
            Some((_, path)) => path.clone(),
            None => collection_path(model.name())?,
        };
        let keys = key_fields(data)?;
        let names = plural(name);
        let tags = json!([name]);
        let body = |schema: &str, media: &str| json!({ "required": true, "content": { media: { "schema": schema_ref(schema) } } });
        // A response with a record; with its version when there are ETags
        let record = |description: String, mut headers: Map<String, Value>| {
            let mut response = json!({ "description": description });
            if etags {
                headers.insert(
                    "ETag".into(),
                    json!({ "$ref": "#/components/headers/ETag" }),
                );
            }
            if !headers.is_empty() {
                response["headers"] = Value::Object(headers);
            }
            response["content"] = json_content(schema_ref(name));
            response
        };
        // Responses of operations that write a record
        let write_errors = || {
            vec![
                ("400", problem("BadRequest")),
                ("409", problem("Conflict")),
                ("415", problem("UnsupportedMediaType")),
                ("422", problem("UnprocessableContent")),
            ]
        };
        let precondition = || {
            if etags {
                vec![("412", problem("PreconditionFailed"))]
            } else {
                vec![]
            }
        };
        let if_match = json!([{ "$ref": "#/components/parameters/IfMatch" }]);
        let unexpected = || ("default", problem("Error"));

        let mut paths = Map::new();
        let mut collection_operations = Map::new();
        if operations.contains(&CrudOperation::List) {
            let mut parameters = vec![
                json!({ "$ref": "#/components/parameters/Limit" }),
                json!({ "$ref": "#/components/parameters/Offset" }),
            ];
            parameters.extend(query_parameters(model, data, resolve)?);
            collection_operations.insert(
                "get".into(),
                json!({
                    "operationId": format!("list{names}"), "summary": format!("List {names}"), "tags": tags,
                    "parameters": parameters,
                    "responses": responses(vec![
                        ("200", json!({ "description": format!("A page of {names}"), "content": json_content(schema_ref(&format!("{name}List"))) })),
                        ("400", problem("BadRequest")),
                        unexpected(),
                    ]),
                }),
            );
        }
        if operations.contains(&CrudOperation::Create) {
            let mut location = Map::new();
            location.insert(
                "Location".into(),
                json!({ "$ref": "#/components/headers/Location" }),
            );
            let mut entries = vec![("201", record(format!("The created {name}"), location))];
            entries.extend(write_errors());
            entries.push(unexpected());
            collection_operations.insert(
                "post".into(),
                json!({
                    "operationId": format!("create{name}"), "summary": format!("Create a {name}"), "tags": tags,
                    "requestBody": body(&format!("{name}Input"), JSON_CONTENT),
                    "responses": responses(entries),
                }),
            );
        }
        if !collection_operations.is_empty() {
            paths.insert(collection.clone(), Value::Object(collection_operations));
        }
        if keys.is_empty() {
            return Ok(paths);
        }

        let mut path_parameters = Vec::new();
        for field in &keys {
            let mut parameter = json!({
                "name": field["name"], "in": "path", "required": true, "schema": parameter_schema(field, resolve)?,
            });
            if let Some(description) = field.get("description") {
                parameter["description"] = description.clone();
            }
            path_parameters.push(parameter);
        }
        let mut item = Map::new();
        item.insert("parameters".into(), json!(path_parameters));
        if operations.contains(&CrudOperation::Read) {
            item.insert(
                "get".into(),
                json!({
                    "operationId": format!("get{name}"), "summary": format!("Get a {name}"), "tags": tags,
                    "responses": responses(vec![("200", record(format!("The {name}"), Map::new())), ("404", problem("NotFound")), unexpected()]),
                }),
            );
        }
        let write = |id: String,
                     summary: String,
                     description: Option<&str>,
                     request: Value,
                     response: String| {
            let mut operation = json!({ "operationId": id, "summary": summary, "tags": tags });
            if let Some(description) = description {
                operation["description"] = json!(description);
            }
            operation["requestBody"] = request;
            if etags {
                operation["parameters"] = if_match.clone();
            }
            let mut entries = vec![("200", record(response, Map::new()))];
            entries.extend(write_errors());
            entries.push(("404", problem("NotFound")));
            entries.extend(precondition());
            entries.push(unexpected());
            operation["responses"] = responses(entries);
            operation
        };
        if operations.contains(&CrudOperation::Replace) {
            item.insert(
                "put".into(),
                write(
                    format!("replace{name}"),
                    format!("Replace a {name}"),
                    None,
                    body(&format!("{name}Input"), JSON_CONTENT),
                    format!("The {name} as replaced"),
                ),
            );
        }
        if operations.contains(&CrudOperation::Update) {
            item.insert(
                "patch".into(),
                write(
                    format!("update{name}"),
                    format!("Change fields of a {name}"),
                    Some("JSON Merge Patch (RFC 7396): the fields given replace the ones of the record, null clears a field, the others keep their values."),
                    body(&format!("{name}Patch"), MERGE_PATCH_CONTENT),
                    format!("The {name} as changed"),
                ),
            );
        }
        if operations.contains(&CrudOperation::Delete) {
            let mut operation = json!({ "operationId": format!("delete{name}"), "summary": format!("Delete a {name}"), "tags": tags });
            if etags {
                operation["parameters"] = if_match.clone();
            }
            let mut entries = vec![
                (
                    "204",
                    json!({ "description": format!("The {name} is deleted") }),
                ),
                ("404", problem("NotFound")),
            ];
            entries.extend(precondition());
            entries.push(unexpected());
            operation["responses"] = responses(entries);
            item.insert("delete".into(), operation);
        }
        if item.len() > 1 {
            let path: String = keys
                .iter()
                .map(|f| format!("/{{{}}}", f["name"].as_str().unwrap_or("")))
                .collect();
            paths.insert(format!("{collection}{path}"), Value::Object(item));
        }
        Ok(paths)
    }

    fn parameters(&self) -> Value {
        let mut parameters = Map::new();
        if self.options.etags {
            parameters.insert(
                "IfMatch".into(),
                json!({
                    "name": "If-Match", "in": "header",
                    "description": "ETag of the version of the record the change is based on; the change fails with 412 if the record has changed since",
                    "schema": { "type": "string" },
                }),
            );
        }
        parameters.insert(
            "Limit".into(),
            json!({
                "name": "limit", "in": "query", "description": "Number of records on the page",
                "schema": { "type": "integer", "minimum": 1, "maximum": self.options.max_page_size.unwrap_or(100), "default": self.options.default_page_size.unwrap_or(20) },
            }),
        );
        parameters.insert(
            "Offset".into(),
            json!({
                "name": "offset", "in": "query", "description": "Number of records to skip",
                "schema": { "type": "integer", "minimum": 0, "default": 0 },
            }),
        );
        Value::Object(parameters)
    }

    fn headers(&self) -> Value {
        let mut headers = json!({
            "Location": { "description": "URL of the created record", "schema": { "type": "string", "format": "uri-reference" } }
        });
        if self.options.etags {
            headers["ETag"] = json!({ "description": "Version of the record, for If-Match", "schema": { "type": "string" } });
        }
        headers
    }

    fn error_responses(&self) -> Value {
        let mut entries: Vec<(&str, &str)> = ERROR_RESPONSES.to_vec();
        if self.options.etags {
            entries.push(("PreconditionFailed", PRECONDITION_FAILED));
        }
        let map: Map<String, Value> = entries
            .into_iter()
            .map(|(name, description)| {
                (name.to_string(), json!({ "description": description, "content": { PROBLEM_CONTENT: { "schema": schema_ref("Problem") } } }))
            })
            .collect();
        Value::Object(map)
    }

    fn read_model(
        &self,
        name: &str,
        schema: &Value,
        model_name: &dyn Fn(&str) -> Result<String, Error>,
    ) -> Result<Model, Error> {
        let empty = json!({});
        let x_model = schema.get("x-model").unwrap_or(&empty);
        let required: HashSet<&str> = schema["required"]
            .as_array()
            .map(|r| r.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        let mut metadata = json!({ "name": x_model.get("name").cloned().unwrap_or(json!(name)) });
        for key in ["version", "schema"] {
            if let Some(value) = x_model.get(key) {
                metadata[key] = value.clone();
            }
        }
        if let Some(description) = schema.get("description") {
            metadata["description"] = description.clone();
        }
        let mut fields = Vec::new();
        if let Some(Value::Object(properties)) = schema.get("properties") {
            for (field, property) in properties {
                fields.push(read_field(
                    field,
                    property,
                    required.contains(field.as_str()),
                    model_name,
                )?);
            }
        }
        let mut model = json!({ "metadata": metadata, "fields": fields });
        for key in ["constraints", "indexes", "sortings", "filters"] {
            if let Some(value) = x_model.get(key) {
                model[key] = value.clone();
            }
        }
        Ok(Model::from_json(&model)?)
    }
}

impl ModelSetBridge for OpenApiSetBridge {
    type Target = Value;
    type Error = Error;

    fn to_target(&self, models: &ModelSet) -> Result<Value, Error> {
        self.document(
            &models.to_vec(),
            self.options.title.as_deref().unwrap_or("API"),
        )
    }

    /// Reads the models from the schemas of the document. Schemas written by `to_target()` are recognized by their
    /// x-model extension; in documents without any, every object schema becomes a model.
    fn to_model(&self, document: &Value) -> Result<ModelSet, Error> {
        let empty = Map::new();
        let schemas = document
            .get("components")
            .and_then(|c| c.get("schemas"))
            .and_then(Value::as_object)
            .unwrap_or(&empty);
        let marked: Vec<(&String, &Value)> = schemas
            .iter()
            .filter(|(_, s)| s.get("x-model").is_some())
            .collect();
        let entries = if !marked.is_empty() {
            marked
        } else {
            schemas
                .iter()
                .filter(|(_, s)| s["type"] == "object" && s.get("properties").is_some())
                .collect()
        };
        let model_name = |r: &str| -> Result<String, Error> {
            let name = r.strip_prefix("#/components/schemas/").unwrap_or(r);
            let Some(schema) = schemas.get(name) else {
                return Err(Error::Invalid(format!("Reference {r} points to no schema")));
            };
            Ok(schema
                .get("x-model")
                .and_then(|x| x.get("name"))
                .and_then(Value::as_str)
                .unwrap_or(name)
                .to_string())
        };
        let models = entries
            .into_iter()
            .map(|(name, schema)| self.read_model(name, schema, &model_name))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(ModelSet::new(models)?)
    }
}

/// OpenAPI description of a CRUD API for one model, and the model back from such a description.
/// See [`OpenApiSetBridge`] for what the document holds; OBJECT fields describe the referenced model by name only.
#[derive(Debug, Clone, Default)]
pub struct OpenApiBridge {
    set: OpenApiSetBridge,
}

impl OpenApiBridge {
    pub fn new(options: OpenApiBridgeOptions) -> Self {
        OpenApiBridge {
            set: OpenApiSetBridge::new(options),
        }
    }
}

impl ModelBridge for OpenApiBridge {
    type Target = Value;
    type Error = Error;

    fn to_target(&self, model: &Model) -> Result<Value, Error> {
        let title = self
            .set
            .options
            .title
            .clone()
            .unwrap_or_else(|| format!("{} API", model.name()));
        self.set.document(std::slice::from_ref(model), &title)
    }

    /// Reads the one model the document describes.
    fn to_model(&self, document: &Value) -> Result<Model, Error> {
        let models = self.set.to_model(document)?;
        if models.len() != 1 {
            return Err(Error::Invalid(format!(
                "OpenApiBridge::to_model() needs a document of exactly one model, found {}; use OpenApiSetBridge for several",
                models.len()
            )));
        }
        Ok(models.to_vec().remove(0))
    }
}
