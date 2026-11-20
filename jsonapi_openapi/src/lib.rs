//! OpenAPI 3.1 schemas for `jsonapi_core` resources, built on `utoipa`.
//!
//! Derive [`JsonApiSchema`] next to `jsonapi_core::JsonApi`. Every
//! `#[jsonapi(relationship)]` field must carry `#[jsonapi_schema(to_one)]` or
//! `#[jsonapi_schema(to_many)]`.
#![deny(missing_docs)]

mod resource;

pub use jsonapi_openapi_derive::JsonApiSchema;
pub use resource::{identifier_schema, linkage_schema};
pub use utoipa;

#[doc(hidden)]
pub use jsonapi_core;

#[doc(hidden)]
pub mod __private {
    pub use crate::resource::ResourceSchemaBuilder;
}
