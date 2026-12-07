//! Converts model-algebra models to OpenAPI 3.1 descriptions of CRUD APIs, and back. A port of
//! openapi-bridge-typescript: the documents are the same, key for key.

mod bridge;
pub mod names;
pub mod query;
pub mod schemas;

pub use bridge::{
    CRUD_OPERATIONS, CrudOperation, JSON_CONTENT, MERGE_PATCH_CONTENT, OpenApiBridge,
    OpenApiBridgeOptions, OpenApiSetBridge, PROBLEM_CONTENT,
};
pub use names::{collection_path, component_name, plural};

pub const OPENAPI_VERSION: &str = "3.1.0";

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Invalid(String),
    #[error("{0}")]
    Json(#[from] serde_json::Error),
}

impl From<model_algebra_common::Error> for Error {
    fn from(e: model_algebra_common::Error) -> Self {
        Error::Invalid(e.to_string())
    }
}
