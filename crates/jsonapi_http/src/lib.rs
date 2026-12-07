//! Framework-agnostic HTTP integration for [`jsonapi_core`].
//!
//! This crate turns the pieces `jsonapi_core` already provides (content-type
//! validation, `Accept` negotiation, query parsing, document building) into
//! plain functions and [`tower`](https://docs.rs/tower) middleware over the
//! [`http`] crate's request/response types. It contains **no** web-framework
//! dependency; adapters such as `jsonapi_axum` provide the thin
//! `FromRequest`/`IntoResponse` bindings on top.
//!
//! # Module map
//!
//! - [`error`] — map [`jsonapi_core::Error`] to an HTTP status and a JSON:API
//!   error document response.
//! - [`id`] — resource-`id` consistency and client-id policy checks.
//! - [`request`] — parse an incoming request (content type, accept, query,
//!   typed body) into typed values.
//! - [`response`] — build a JSON:API [`http::Response`] from a document.
//! - [`linkage_ids`] / [`linkage_id`] — relationship-endpoint linkage type checks.
//! - [`mod@include`] / [`include_loaders`] — assemble a compound document's
//!   `included` array; `IncludeLoaders` builds a resolver from per-type closures.
//! - [`include_limit`] — `tower` layer bounding `include` depth and path count.
//! - [`layer`] — `tower` layers that reject non-conforming requests early.
//! - [`query_names`] — reject unknown or invalid query parameter names (`400`),
//!   with a per-request allowlist.
//! - `atomic` (feature `atomic-ops`) — parse an Atomic Operations request body
//!   and scope error pointers to an operation.
#![cfg_attr(docsrs, feature(doc_cfg))]

#[cfg(feature = "atomic-ops")]
#[cfg_attr(docsrs, doc(cfg(feature = "atomic-ops")))]
pub mod atomic;
pub mod error;
pub mod id;
pub mod include;
pub mod include_limit;
pub mod include_loaders;
pub mod layer;
mod linkage;
mod marker;
pub mod query_names;
pub mod request;
pub mod response;

#[cfg(feature = "atomic-ops")]
#[cfg_attr(docsrs, doc(cfg(feature = "atomic-ops")))]
pub use atomic::{
    ATOMIC_OPERATIONS_POINTER, DEFAULT_MAX_ATOMIC_OPERATIONS, LidMap, deserialize_atomic_body,
    deserialize_atomic_body_with_limit, operation_pointer, scope_error_pointers,
    scope_error_pointers_in_bytes,
};
pub use error::{
    ApiErrorExt, ApiErrors, api_error_for_status, error_response, error_response_for,
    error_response_for_status, stamp_error_ids, stamp_error_ids_in_bytes, status_for, to_api_error,
    with_status,
};
pub use id::{ClientIdPolicy, check_client_id, check_id_matches, id_conflict};
pub use include::{IncludeResolver, resolve_includes};
pub use include_limit::{IncludeLimitLayer, IncludeLimitService};
pub use include_loaders::IncludeLoaders;
pub use layer::{AcceptLayer, ContentTypeLayer, GuardService, JsonApiLayer};
pub use linkage::{linkage_id, linkage_ids};
pub use marker::ExplicitMediaType;
pub use query_names::{AllowedQueryParams, QueryNamesChecked, check_query_param_names};
pub use request::{
    check_content_type, check_content_type_with_ext, deserialize_body, negotiate, parse_query,
};
pub use response::{
    content_type_value, document_response, json_api_response, json_api_response_filtered,
    try_document_response, try_json_api_response, try_json_api_response_filtered,
};

/// The JSON:API media type: `application/vnd.api+json`.
pub const JSON_API_MEDIA_TYPE: &str = "application/vnd.api+json";

// Compiles the crate README's Rust blocks.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;
