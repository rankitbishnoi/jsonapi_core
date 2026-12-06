//! Atomic Operations extension responder (feature `atomic-ops`).
//!
//! [`AtomicJsonApiResponse`] wraps a [`jsonapi_core::AtomicResponse`] and renders
//! it as a `200 OK` body with the atomic `Content-Type`
//! (`application/vnd.api+json; ext="https://jsonapi.org/ext/atomic"`) — the
//! counterpart to [`JsonApiResponse`](crate::JsonApiResponse) for the normal case.

use axum::body::Body;
use axum::extract::{FromRequest, Request};
use axum::response::{IntoResponse, Response};
use bytes::Bytes;
use http::{HeaderValue, StatusCode, header};

use jsonapi_core::atomic::AtomicRequest;
use jsonapi_core::{ATOMIC_EXT_URI, AtomicResponse, Error, JsonApiMediaType};
use jsonapi_http::{
    DEFAULT_MAX_ATOMIC_OPERATIONS, ExplicitMediaType, check_content_type,
    deserialize_atomic_body_with_limit,
};

use crate::error::JsonApiError;
use crate::extract::check_names;

/// Atomic Operations request-body extractor. Requires the atomic `Content-Type`
/// (`application/vnd.api+json; ext="https://jsonapi.org/ext/atomic"`, `profile`
/// allowed alongside; any other `ext` URI is a `415`), checks the query parameter
/// names, buffers the body and parses it into an [`AtomicRequest`], rejecting
/// with a JSON:API error document (415 / 400 / 413) on failure.
///
/// Behind `JsonApiLayer`/`ContentTypeLayer`, advertise `ATOMIC_EXT_URI` there,
/// or the layer answers 415/406 first.
///
/// Every `415` names the atomic media type in its `detail`, so the client
/// learns what the route expects.
///
/// A body that is not a valid envelope, or an invalid operation, is a `400`
/// whose `source.pointer` is `/atomic:operations` or `/atomic:operations/{i}`.
///
/// `MAX_OPERATIONS` caps the number of operations per request (default
/// [`DEFAULT_MAX_ATOMIC_OPERATIONS`], 100). A longer `atomic:operations` array
/// is a `413` with `source.pointer` `/atomic:operations`, answered before any
/// operation is deserialized. Raise or lower it per route with
/// `JsonApiAtomic<N>`.
///
/// ```no_run
/// use axum::Router;
/// use axum::routing::post;
/// use jsonapi_axum::{AtomicJsonApiResponse, JsonApiAtomic};
/// use jsonapi_core::{AtomicResponse, AtomicResult};
///
/// async fn ops(JsonApiAtomic(req): JsonApiAtomic) -> AtomicJsonApiResponse {
///     let results = req.operations.iter().map(|_| AtomicResult::default()).collect();
///     AtomicJsonApiResponse(AtomicResponse::new(results))
/// }
///
/// // A bulk route that accepts up to 500 operations.
/// async fn bulk(JsonApiAtomic(req): JsonApiAtomic<500>) -> AtomicJsonApiResponse {
///     let results = req.operations.iter().map(|_| AtomicResult::default()).collect();
///     AtomicJsonApiResponse(AtomicResponse::new(results))
/// }
///
/// let app: Router = Router::new()
///     .route("/operations", post(ops))
///     .route("/bulk", post(bulk));
/// ```
#[derive(Debug, Clone)]
pub struct JsonApiAtomic<const MAX_OPERATIONS: usize = DEFAULT_MAX_ATOMIC_OPERATIONS>(
    pub AtomicRequest,
);

impl<S, const MAX_OPERATIONS: usize> FromRequest<S> for JsonApiAtomic<MAX_OPERATIONS>
where
    S: Send + Sync,
{
    type Rejection = JsonApiError;

    async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
        let got = req
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("(missing)")
            .to_owned();
        let mismatch = || {
            JsonApiError::from_core(&Error::MediaTypeMismatch {
                expected: JsonApiMediaType::with_ext([ATOMIC_EXT_URI]).to_header_value(),
                got: got.clone(),
            })
        };
        if !req.headers().contains_key(header::CONTENT_TYPE) {
            return Err(mismatch());
        }
        // Every 415 names the atomic media type; a malformed or non-UTF-8
        // header is the same 400 parse error `JsonApi<T>` answers.
        let media = check_content_type(req.headers()).map_err(|err| match err {
            Error::MediaTypeMismatch { .. } | Error::UnsupportedMediaTypeParam { .. } => mismatch(),
            other => JsonApiError::from_core(&other),
        })?;
        // JSON:API 1.1: a server MUST answer 415 for any ext URI it does not
        // support, so the atomic URI must be the only one.
        if media.ext.is_empty() || media.ext.iter().any(|ext| ext != ATOMIC_EXT_URI) {
            return Err(mismatch());
        }
        check_names(req.uri(), req.extensions())?;

        let bytes = Bytes::from_request(req, state).await.map_err(|rejection| {
            JsonApiError::from_status(rejection.status(), Some(rejection.body_text()))
        })?;

        let request = deserialize_atomic_body_with_limit(&bytes, MAX_OPERATIONS)
            .map_err(JsonApiError::from)?;
        Ok(JsonApiAtomic(request))
    }
}

/// An [`IntoResponse`] wrapper serializing an [`AtomicResponse`] with the atomic
/// extension `Content-Type`.
///
/// Defaults to `200 OK`. On the (rare) serialization failure it degrades to a
/// JSON:API `500` rather than panicking at the responder boundary, mirroring
/// [`JsonApiResponse`](crate::JsonApiResponse).
#[derive(Debug, Clone)]
pub struct AtomicJsonApiResponse(pub AtomicResponse);

impl From<AtomicResponse> for AtomicJsonApiResponse {
    fn from(response: AtomicResponse) -> Self {
        Self(response)
    }
}

impl IntoResponse for AtomicJsonApiResponse {
    fn into_response(self) -> Response {
        let body = match serde_json::to_vec(&self.0) {
            Ok(bytes) => bytes,
            Err(err) => return JsonApiError::internal(err.to_string()).into_response(),
        };

        let content_type = JsonApiMediaType::with_ext([ATOMIC_EXT_URI]).to_header_value();
        let mut response = Response::new(Body::from(body));
        *response.status_mut() = StatusCode::OK;
        // The header value is assembled from a static ext URI, so it is always a
        // valid ASCII header value; on the impossible parse failure we omit it
        // rather than panic in a responder.
        if let Ok(value) = HeaderValue::from_str(&content_type) {
            response.headers_mut().insert(header::CONTENT_TYPE, value);
        }
        // The atomic content type is always explicit; never restamp it.
        response.extensions_mut().insert(ExplicitMediaType);
        response
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jsonapi_core::AtomicResult;

    fn read(response: Response) -> (StatusCode, String, serde_json::Value) {
        let status = response.status();
        let content_type = response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let bytes =
            pollster::block_on(axum::body::to_bytes(response.into_body(), usize::MAX)).unwrap();
        let json = serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null);
        (status, content_type, json)
    }

    #[test]
    fn serializes_with_atomic_content_type() {
        let atomic = AtomicResponse::new(vec![AtomicResult::default()]);
        let (status, content_type, json) = read(AtomicJsonApiResponse(atomic).into_response());

        assert_eq!(status, StatusCode::OK);
        assert!(
            content_type.starts_with("application/vnd.api+json")
                && content_type.contains("ext=\"https://jsonapi.org/ext/atomic\""),
            "content-type was {content_type:?}"
        );
        assert!(json.get("atomic:results").is_some(), "body: {json}");
    }
}
