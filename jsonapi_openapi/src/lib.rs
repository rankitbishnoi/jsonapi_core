//! OpenAPI 3.1 schemas for `jsonapi_core` resources, built on `utoipa`.
//!
//! Derive [`JsonApiSchema`] next to `jsonapi_core::JsonApi`. Every
//! `#[jsonapi(relationship)]` field must carry `#[jsonapi_schema(to_one)]` or
//! `#[jsonapi_schema(to_many)]`.
#![deny(missing_docs)]

mod document;
mod media;
pub mod params;
mod resource;

#[cfg(feature = "atomic-ops")]
pub use document::{AtomicRequestDocument, AtomicResponseDocument};
pub use document::{
    CollectionDocument, ErrorDocument, SingleDocument, ToManyDocument, ToOneDocument, register,
    schema_ref,
};
pub use jsonapi_openapi_derive::JsonApiSchema;
#[cfg(feature = "atomic-ops")]
pub use media::{ATOMIC_MEDIA_TYPE, atomic_request_body};
pub use media::{
    JSON_API_MEDIA_TYPE, error_response, json_api_content, json_api_request_body, json_api_response,
};
pub use resource::{identifier_schema, linkage_schema};
pub use utoipa;

#[doc(hidden)]
pub use jsonapi_core;

#[doc(hidden)]
pub mod __private {
    pub use crate::resource::ResourceSchemaBuilder;
}
