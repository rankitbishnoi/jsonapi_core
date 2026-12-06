use utoipa::openapi::request_body::{RequestBody, RequestBodyBuilder};
use utoipa::openapi::schema::Schema;
use utoipa::openapi::{Content, RefOr, Required, Response, ResponseBuilder};

use crate::document::{ErrorDocument, schema_ref};

/// The JSON:API media type, `application/vnd.api+json`.
pub const JSON_API_MEDIA_TYPE: &str = "application/vnd.api+json";

/// The JSON:API media type with the Atomic Operations extension.
#[cfg(feature = "atomic-ops")]
#[cfg_attr(docsrs, doc(cfg(feature = "atomic-ops")))]
pub const ATOMIC_MEDIA_TYPE: &str =
    "application/vnd.api+json; ext=\"https://jsonapi.org/ext/atomic\"";

/// Media-type content carrying `schema`.
pub fn json_api_content(schema: impl Into<RefOr<Schema>>) -> Content {
    Content::new(Some(schema))
}

/// A response whose single content entry is keyed `application/vnd.api+json`.
pub fn json_api_response(description: &str, schema: impl Into<RefOr<Schema>>) -> Response {
    ResponseBuilder::new()
        .description(description)
        .content(JSON_API_MEDIA_TYPE, json_api_content(schema))
        .build()
}

/// A required request body keyed `application/vnd.api+json`.
pub fn json_api_request_body(schema: impl Into<RefOr<Schema>>) -> RequestBody {
    RequestBodyBuilder::new()
        .required(Some(Required::True))
        .content(JSON_API_MEDIA_TYPE, json_api_content(schema))
        .build()
}

/// An error response referencing the JSON:API error document.
///
/// The caller must also `register::<ErrorDocument>` so the referenced components
/// exist.
pub fn error_response(description: &str) -> Response {
    json_api_response(description, schema_ref::<ErrorDocument>())
}

/// A response for an Atomic Operations request, keyed by [`ATOMIC_MEDIA_TYPE`].
///
/// This is the media type `AtomicJsonApiResponse` sends. The caller must also
/// `register::<AtomicResponseDocument>` so the referenced component exists.
#[cfg(feature = "atomic-ops")]
#[cfg_attr(docsrs, doc(cfg(feature = "atomic-ops")))]
pub fn atomic_response(description: &str) -> Response {
    ResponseBuilder::new()
        .description(description)
        .content(
            ATOMIC_MEDIA_TYPE,
            json_api_content(schema_ref::<crate::document::AtomicResponseDocument>()),
        )
        .build()
}

/// A required request body for an Atomic Operations request.
#[cfg(feature = "atomic-ops")]
#[cfg_attr(docsrs, doc(cfg(feature = "atomic-ops")))]
pub fn atomic_request_body() -> RequestBody {
    RequestBodyBuilder::new()
        .required(Some(Required::True))
        .content(
            ATOMIC_MEDIA_TYPE,
            json_api_content(schema_ref::<crate::document::AtomicRequestDocument>()),
        )
        .build()
}
