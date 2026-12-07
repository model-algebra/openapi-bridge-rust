# openapi-bridge (Rust)

Converts [model-algebra](https://github.com/model-algebra) models to OpenAPI 3.1 descriptions of CRUD APIs, and
back. A port of openapi-bridge-typescript: the tests check that the documents are the same, key for key.

```rust
use model_algebra_common::{ModelBridge, ModelSetBridge};
use openapi_bridge::{OpenApiBridge, OpenApiBridgeOptions, OpenApiSetBridge};

let document = OpenApiSetBridge::default().to_target(&models)?;   // serde_json::Value
let models = OpenApiSetBridge::default().to_model(&document)?;   // and back
let one = OpenApiBridge::default().to_target(&user_model)?;      // "User API"
```

For each model, e.g. `User`, the document has:

- schemas `User` (records as the API returns them, with the whole model in `x-` extensions), `UserInput` (to create
  or replace one: no generated values; required only without a default), `UserPatch` (JSON Merge Patch) and
  `UserList` (`items`, `total`, optionally `links`)
- `GET` and `POST` on `/users`: list page by page (`limit`, `offset`, `sort` and filter parameters from the model's
  sortable and filterable fields, sort orders and filters), and create (201 with `Location`)
- `GET`, `PUT`, `PATCH` and `DELETE` on `/users/{id}` when the model has a primary key; composite keys give paths like
  `/tickets/{eventId}/{seat}`
- RFC 9457 problem responses: 400, 404, 409, 415, 422, default (and 412 with ETags)

Options (`OpenApiBridgeOptions`): title, version, description, servers, operations to describe, collection paths
per model, default and max page size, `etags` (ETag header, If-Match, 412), `page_links`.

Documents written by others are read too: every object schema becomes a model, types come from `type` and `format`.

Field ↔ JSON Schema: type and format, `maxLength`, `minimum`/`maximum`, `pattern`, `enum`, `default`, `readOnly`
carry what JSON Schema can say; `x-precision`, `x-scale`, `x-ref`, `x-default-function`, `x-identity`,
`x-primary-key`, `x-unique`, `x-foreign-key`, `x-required`, `x-targets`, `x-sortable`, `x-filterable` carry the rest.
Fields are nullable (`[type, "null"]`) unless `nullable: false`, which also makes them required.

## Tests

`cargo test`. `tests/fixtures/golden.json` holds documents written by openapi-bridge-typescript
(see `tests/fixtures/golden.mjs`); every document is also validated against the OpenAPI 3.1 schema and its schema
components against the JSON Schema 2020-12 meta-schema.
