//! [`JsonApiError`] — the single error type used both as an extractor
//! `Rejection` and as an error responder.
//!
//! It carries a pre-built JSON:API error [`Response`](http::Response) produced by
//! [`jsonapi_http`], so every error — whether raised by an extractor, a layer,
//! or a handler — renders identically.

use std::sync::Arc;

use axum::body::Body;
use axum::response::{IntoResponse, Response};
use bytes::Bytes;
use http::StatusCode;

use jsonapi_core::{ApiError, Error};
use jsonapi_http::{
    ApiErrorExt, ApiErrors, error_response, error_response_for, error_response_for_status,
    id_conflict, with_status,
};

/// A JSON:API error response, usable both as an axum extractor `Rejection` and
/// as an [`IntoResponse`] error returned from a handler.
///
/// # Using with other error types
///
/// `JsonApiError` implements [`std::error::Error`] (`Send + Sync + 'static`), so
/// it can travel inside another error type, such as `anyhow::Error` or a
/// third-party framework's own error type, and be recovered by downcasting:
///
/// ```
/// use jsonapi_axum::JsonApiError;
///
/// let boxed: Box<dyn std::error::Error + Send + Sync> =
///     Box::new(JsonApiError::not_found("no such article"));
///
/// let recovered = boxed.downcast::<JsonApiError>().expect("still a JsonApiError");
/// assert_eq!(recovered.status(), http::StatusCode::NOT_FOUND);
/// ```
///
/// `Display` writes only the status line (`JSON:API error response (404 Not
/// Found)`), never the body, so scrubbed `internal` details cannot reach a log
/// through it.
///
/// # Logging the cause
///
/// A `JsonApiError` built by `From<sqlx::Error>`, `From<anyhow::Error>` or
/// `From<jsonapi_core::Error>` keeps the original error, available through
/// [`std::error::Error::source`]. It is never written to the response body,
/// so log it on the server side, for example in a middleware or in the
/// handler before returning:
///
/// ```
/// use std::error::Error as _;
/// use jsonapi_axum::JsonApiError;
///
/// fn log(error: &JsonApiError) {
///     if let Some(cause) = error.source() {
///         eprintln!("{}: {cause}", error.status());
///     }
/// }
/// # log(&JsonApiError::not_found("x"));
/// ```
///
/// `Debug` also prints the source. An error built from a status, an
/// [`ApiError`] or a detail string has no source.
#[derive(Debug, Clone)]
pub struct JsonApiError {
    // Boxed so `JsonApiError` stays pointer-sized: `http::Response<Bytes>` is large
    // (its `HeaderMap` alone is well over the `clippy::result_large_err` threshold),
    // and this type is routinely used as a `Result<_, JsonApiError>` Err arm and as
    // an `IncludeResolver::Error`. Boxing keeps those results cheap to move.
    response: Box<http::Response<Bytes>>,
    // The error this one was converted from, for `source()`. Never rendered
    // into the response body. `Arc` keeps `JsonApiError: Clone`.
    source: Option<Arc<dyn std::error::Error + Send + Sync + 'static>>,
}

impl JsonApiError {
    /// The HTTP status this error responds with.
    #[must_use]
    pub fn status(&self) -> StatusCode {
        self.response.status()
    }

    /// Build from a [`jsonapi_core::Error`], mapping it to the correct status and
    /// a JSON:API error document.
    #[must_use]
    pub fn from_core(error: &Error) -> Self {
        Self {
            response: Box::new(error_response_for(error)),
            source: None,
        }
    }

    /// Build from one or more [`ApiError`]s.
    #[must_use]
    pub fn from_api_errors(errors: impl IntoIterator<Item = ApiError>) -> Self {
        Self {
            response: Box::new(error_response(errors)),
            source: None,
        }
    }

    /// Build from a single [`ApiError`].
    #[must_use]
    pub fn from_api_error(error: ApiError) -> Self {
        Self::from_api_errors(std::iter::once(error))
    }

    /// Build a JSON:API error response for a bare HTTP `status` (with optional
    /// human-readable `detail`).
    ///
    /// Used to re-shape errors that originate as a plain status rather than a
    /// [`jsonapi_core::Error`] — e.g. an axum body-size-limit rejection (`413`)
    /// or an unmatched-route fallback (`404`).
    #[must_use]
    pub fn from_status(status: StatusCode, detail: Option<String>) -> Self {
        Self {
            response: Box::new(error_response_for_status(status, detail)),
            source: None,
        }
    }

    /// Build a **409 Conflict** JSON:API error for an id collision (a chosen id
    /// that already exists), with `source.pointer` `/data/id`. Collision
    /// *detection* is the application's job; this produces the error to return.
    #[must_use]
    pub fn conflict(detail: impl Into<String>) -> Self {
        Self::from_api_error(id_conflict(detail))
    }

    /// Build a **404 Not Found** JSON:API error with a human-readable `detail`.
    #[must_use]
    pub fn not_found(detail: impl Into<String>) -> Self {
        Self::from_api_error(with_status(StatusCode::NOT_FOUND).detail(detail))
    }

    /// Build a **403 Forbidden** JSON:API error with a human-readable `detail`.
    #[must_use]
    pub fn forbidden(detail: impl Into<String>) -> Self {
        Self::from_api_error(with_status(StatusCode::FORBIDDEN).detail(detail))
    }

    /// Build a **422 Unprocessable Entity** JSON:API error with a human-readable
    /// `detail` — for a well-formed request that fails semantic validation.
    #[must_use]
    pub fn unprocessable(detail: impl Into<String>) -> Self {
        Self::from_api_error(with_status(StatusCode::UNPROCESSABLE_ENTITY).detail(detail))
    }

    /// Build a **422 Unprocessable Entity** error carrying both a `detail` and a
    /// `source.pointer` (an RFC 6901 JSON pointer to the offending member, e.g.
    /// `/data/relationships/author`) — the common shape for a failed
    /// attribute/relationship validation.
    #[must_use]
    pub fn unprocessable_with_pointer(
        pointer: impl Into<String>,
        detail: impl Into<String>,
    ) -> Self {
        Self::from_api_error(
            with_status(StatusCode::UNPROCESSABLE_ENTITY)
                .pointer(pointer)
                .detail(detail),
        )
    }

    /// Re-point every error in this response at operation `idx` of an Atomic
    /// Operations request: a relative `source.pointer` (`/data/attributes/name`)
    /// becomes `/atomic:operations/{idx}/data/attributes/name`, a missing or root
    /// pointer becomes `/atomic:operations/{idx}`, and `source.parameter` is
    /// kept. An already-scoped pointer is left alone, so calling this twice does
    /// not double-prefix. Status and headers are unchanged. Delegates to
    /// [`jsonapi_http::scope_error_pointers_in_bytes`].
    #[cfg(feature = "atomic-ops")]
    #[cfg_attr(docsrs, doc(cfg(feature = "atomic-ops")))]
    #[must_use]
    pub fn at_operation(mut self, idx: usize) -> Self {
        let scoped =
            jsonapi_http::scope_error_pointers_in_bytes(self.response.body(), idx).into_owned();
        *self.response.body_mut() = Bytes::from(scoped);
        self
    }

    /// Build a **500 Internal Server Error** JSON:API error.
    ///
    /// The `detail` you pass is treated as internal, potentially sensitive text:
    /// it is **not** placed in the response body unless the `debug-errors`
    /// feature is enabled, so raw error strings never leak to clients by
    /// default. Log the raw message in your application if you need it. The
    /// response always carries the generic "Internal Server Error" title and no
    /// `detail`.
    #[must_use]
    pub fn internal(detail: impl Into<String>) -> Self {
        let _detail = detail.into();
        let error = with_status(StatusCode::INTERNAL_SERVER_ERROR);
        #[cfg(feature = "debug-errors")]
        let error = error.detail(_detail);
        Self::from_api_error(error)
    }

    /// Keep `source` as this error's [`std::error::Error::source`]. The
    /// response body is not touched.
    fn with_source(
        mut self,
        source: impl Into<Box<dyn std::error::Error + Send + Sync + 'static>>,
    ) -> Self {
        self.source = Some(Arc::from(source.into()));
        self
    }
}

/// Convert a domain error into a [`JsonApiError`].
///
/// Implement this for your own error types to map them to a JSON:API response,
/// then use [`ResultExt::or_json_api`] for a clean `?` in handlers.
///
/// The idiomatic impl builds an [`ApiError`] with [`with_status`] (adding
/// `detail`, `source`, etc. via [`ApiErrorExt`]), then wraps
/// it with [`JsonApiError::from_api_error`]:
///
/// ```
/// use jsonapi_axum::{ApiError, ApiErrorExt, IntoJsonApiError, JsonApiError, with_status};
/// use http::StatusCode;
///
/// enum AppError {
///     NotFound(String),
///     Invalid { field: String },
/// }
///
/// impl IntoJsonApiError for AppError {
///     fn into_json_api_error(self) -> JsonApiError {
///         let error: ApiError = match self {
///             AppError::NotFound(what) => {
///                 with_status(StatusCode::NOT_FOUND).detail(format!("no such {what}"))
///             }
///             AppError::Invalid { field } => with_status(StatusCode::UNPROCESSABLE_ENTITY)
///                 .detail("invalid field")
///                 .pointer(format!("/data/attributes/{field}")),
///         };
///         JsonApiError::from_api_error(error)
///     }
/// }
///
/// // In a handler: `repo.load(id).or_json_api()?` yields a `JsonApiError` on the error arm.
/// ```
///
/// # Why not a blanket `From` impl?
///
/// A blanket `impl<E: IntoJsonApiError> From<E> for JsonApiError` would overlap
/// with the existing concrete [`From<jsonapi_core::Error>`](JsonApiError) and
/// `From<Box<ApiError>>` impls — nothing stops a downstream crate from also
/// implementing `IntoJsonApiError` for those types, so the coherence checker
/// rejects the blanket impl. Keep the explicit `.into_json_api_error()` /
/// `.or_json_api()` path instead; do not "simplify" it into a blanket `From`.
pub trait IntoJsonApiError {
    /// Map `self` into a [`JsonApiError`] response.
    fn into_json_api_error(self) -> JsonApiError;
}

/// Extension over [`Result`] to convert a domain error into a [`JsonApiError`]
/// at a `?`, for any `E: IntoJsonApiError`.
pub trait ResultExt<T> {
    /// Map the error arm through [`IntoJsonApiError::into_json_api_error`].
    ///
    /// # Errors
    /// Propagates the original error, converted to a [`JsonApiError`].
    fn or_json_api(self) -> Result<T, JsonApiError>;
}

impl<T, E: IntoJsonApiError> ResultExt<T> for Result<T, E> {
    fn or_json_api(self) -> Result<T, JsonApiError> {
        self.map_err(IntoJsonApiError::into_json_api_error)
    }
}

#[cfg(feature = "anyhow")]
#[cfg_attr(docsrs, doc(cfg(feature = "anyhow")))]
impl From<anyhow::Error> for JsonApiError {
    /// A `JsonApiError` wrapped in the `anyhow::Error` (also under
    /// `.context(..)`) is returned unchanged, keeping its status and body.
    /// Any other `anyhow::Error` maps to a **500**; the raw message is scrubbed
    /// from the body unless `debug-errors` is enabled (see
    /// [`JsonApiError::internal`]).
    ///
    /// Only a `JsonApiError` that is the `anyhow::Error`'s own value or one of
    /// its context layers is found. One nested in another error's `source()`
    /// chain (a `thiserror` enum with `#[from] JsonApiError` that is then put
    /// into `anyhow`, say) is not, and still becomes a **500**: the outer error
    /// type decides.
    ///
    /// The `anyhow::Error` is kept as the 500's
    /// [`source`](std::error::Error::source).
    fn from(error: anyhow::Error) -> Self {
        match error.downcast::<Self>() {
            Ok(original) => original,
            Err(error) => Self::internal(error.to_string()).with_source(error),
        }
    }
}

#[cfg(feature = "sqlx")]
#[cfg_attr(docsrs, doc(cfg(feature = "sqlx")))]
impl From<sqlx::Error> for JsonApiError {
    /// Maps by [`sqlx::error::ErrorKind`]: unique, exclusion and foreign-key
    /// violations to **409**, not-null and check violations to **422**,
    /// `RowNotFound` to **404**, pool exhaustion or closure (`PoolTimedOut`,
    /// `PoolClosed`) to **503**, and everything else to **500**. Details are
    /// fixed generic text; the database message is appended only when
    /// `debug-errors` is enabled.
    ///
    /// A foreign-key violation is ambiguous (a create or update naming a
    /// missing related resource, or a delete blocked by dependents), so it
    /// defaults to 409. Where it can only mean a missing related resource, use
    /// [`SqlxResultExt::fk_as_not_found`] to answer the spec's **404**.
    ///
    /// The `sqlx::Error` is kept as the result's
    /// [`source`](std::error::Error::source) for every mapping.
    fn from(error: sqlx::Error) -> Self {
        use sqlx::error::ErrorKind;

        let (status, detail) = match &error {
            sqlx::Error::RowNotFound => {
                return Self::not_found("resource not found").with_source(error);
            }
            sqlx::Error::PoolTimedOut | sqlx::Error::PoolClosed => {
                (StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
            }
            sqlx::Error::Database(db) => match db.kind() {
                ErrorKind::UniqueViolation => (
                    StatusCode::CONFLICT,
                    "resource conflicts with an existing resource",
                ),
                ErrorKind::ExclusionViolation => (
                    StatusCode::CONFLICT,
                    "operation conflicts with an existing resource",
                ),
                ErrorKind::ForeignKeyViolation => (
                    StatusCode::CONFLICT,
                    "operation conflicts with a related resource",
                ),
                ErrorKind::NotNullViolation | ErrorKind::CheckViolation => (
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "resource failed a data constraint",
                ),
                _ => return Self::internal(error.to_string()).with_source(error),
            },
            _ => return Self::internal(error.to_string()).with_source(error),
        };
        #[cfg(feature = "debug-errors")]
        let detail = format!("{detail}: {error}");
        Self::from_api_error(with_status(status).detail(detail)).with_source(error)
    }
}

/// Extension over `Result<T, sqlx::Error>` for handlers whose foreign-key
/// violations can only mean "a referenced resource does not exist".
///
/// JSON:API answers **404** when a create or update names a related resource
/// that does not exist, but the default [`From<sqlx::Error>`](JsonApiError)
/// mapping answers 409 for every foreign-key violation, because the same error
/// also means a delete blocked by dependents. Call this on the create/update
/// query instead of relying on `?` alone:
///
/// ```no_run
/// use jsonapi_axum::{JsonApiError, SqlxResultExt};
///
/// # async fn insert_article(author_id: &str) -> Result<(), sqlx::Error> { Ok(()) }
/// async fn create(author_id: &str) -> Result<(), JsonApiError> {
///     // An unknown author is a 404, not the default 409.
///     insert_article(author_id).await.fk_as_not_found()?;
///     Ok(())
/// }
/// ```
#[cfg(feature = "sqlx")]
#[cfg_attr(docsrs, doc(cfg(feature = "sqlx")))]
pub trait SqlxResultExt<T> {
    /// Map a foreign-key violation to **404** `related resource not found`
    /// (the database message is appended only with `debug-errors`), and any
    /// other error through the default [`From<sqlx::Error>`](JsonApiError)
    /// mapping.
    ///
    /// # Errors
    /// The converted [`JsonApiError`] on the error arm.
    fn fk_as_not_found(self) -> Result<T, JsonApiError>;
}

#[cfg(feature = "sqlx")]
impl<T> SqlxResultExt<T> for Result<T, sqlx::Error> {
    fn fk_as_not_found(self) -> Result<T, JsonApiError> {
        self.map_err(|error| {
            let is_fk = matches!(
                &error,
                sqlx::Error::Database(db)
                    if matches!(db.kind(), sqlx::error::ErrorKind::ForeignKeyViolation)
            );
            if !is_fk {
                return JsonApiError::from(error);
            }
            let detail = "related resource not found";
            #[cfg(feature = "debug-errors")]
            let detail = format!("{detail}: {error}");
            JsonApiError::from_api_error(with_status(StatusCode::NOT_FOUND).detail(detail))
                .with_source(error)
        })
    }
}

impl std::fmt::Display for JsonApiError {
    /// Writes `JSON:API error response (<status>)`, for example
    /// `JSON:API error response (404 Not Found)`.
    ///
    /// The body is never included: [`JsonApiError::internal`] scrubs its detail
    /// on purpose, and `Display` must not put it back into logs. Log
    /// [`source()`](std::error::Error::source), or the original error before
    /// converting it.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "JSON:API error response ({})", self.status())
    }
}

impl std::error::Error for JsonApiError {
    /// The error this one was converted from, if any (see the type-level
    /// "Logging the cause" section). It is never part of the response body.
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.source
            .as_deref()
            .map(|source| source as &(dyn std::error::Error + 'static))
    }
}

impl IntoResponse for JsonApiError {
    fn into_response(self) -> Response {
        (*self.response).map(Body::from)
    }
}

impl From<Error> for JsonApiError {
    /// Same response as [`JsonApiError::from_core`]; the `jsonapi_core::Error`
    /// is kept as the [`source`](std::error::Error::source).
    fn from(error: Error) -> Self {
        Self::from_core(&error).with_source(error)
    }
}

impl From<Box<ApiError>> for JsonApiError {
    fn from(error: Box<ApiError>) -> Self {
        Self::from_api_error(*error)
    }
}

impl From<ApiErrors> for JsonApiError {
    fn from(errors: ApiErrors) -> Self {
        Self::from_api_errors(errors)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use http::StatusCode;
    use serde_json::Value;

    /// Read the status and JSON body from a response.
    fn read(response: Response) -> (StatusCode, Value) {
        let status = response.status();
        let bytes =
            pollster::block_on(axum::body::to_bytes(response.into_body(), usize::MAX)).unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    #[test]
    fn into_response_uses_mapped_status_and_body() {
        let response = JsonApiError::from_core(&Error::NoAcceptableMediaType).into_response();
        assert_eq!(
            response
                .headers()
                .get(http::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok()),
            Some("application/vnd.api+json")
        );

        let (status, json) = read(response);
        assert_eq!(status, StatusCode::NOT_ACCEPTABLE);
        assert_eq!(json["errors"][0]["status"], "406");
    }

    #[test]
    fn from_boxed_api_error_preserves_status_and_body() {
        let api = ApiError::new().with_status("422");
        let (status, json) = read(JsonApiError::from(Box::new(api)).into_response());
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(json["errors"][0]["status"], "422");
    }

    #[test]
    fn from_api_errors_aggregates_multiple_into_one_document() {
        // Two 422s aggregate into a single errors document; the shared status
        // becomes the top-level HTTP status.
        let errors = [
            ApiError::new()
                .with_status("422")
                .with_detail("title is required"),
            ApiError::new()
                .with_status("422")
                .with_detail("body is required"),
        ];
        let (status, json) = read(JsonApiError::from_api_errors(errors).into_response());
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(json["errors"].as_array().unwrap().len(), 2);
        assert_eq!(json["errors"][0]["detail"], "title is required");
        assert_eq!(json["errors"][1]["detail"], "body is required");
    }

    #[test]
    fn from_status_builds_error_document_with_status_and_detail() {
        let (status, json) = read(
            JsonApiError::from_status(StatusCode::PAYLOAD_TOO_LARGE, Some("too big".into()))
                .into_response(),
        );
        assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
        assert_eq!(json["errors"][0]["status"], "413");
        assert_eq!(json["errors"][0]["detail"], "too big");
    }

    #[test]
    fn from_core_conversion_builds_error_document() {
        let response: JsonApiError = Error::NoAcceptableMediaType.into();
        let (status, json) = read(response.into_response());
        assert_eq!(status, StatusCode::NOT_ACCEPTABLE);
        assert_eq!(json["errors"][0]["status"], "406");
    }

    #[cfg(not(feature = "debug-errors"))]
    #[test]
    fn internal_does_not_leak_raw_message() {
        let (status, json) =
            read(JsonApiError::internal("db url: postgres://user:hunter2@host/db").into_response());
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(json["errors"][0]["status"], "500");
        // Default build (no `debug-errors`): the raw message must be absent.
        let body = json.to_string();
        assert!(
            !body.contains("hunter2"),
            "raw internal message leaked: {body}"
        );
        assert!(json["errors"][0]["detail"].is_null());
    }

    #[cfg(feature = "debug-errors")]
    #[test]
    fn internal_includes_raw_message_when_debug_errors_enabled() {
        let (status, json) =
            read(JsonApiError::internal("db url: postgres://user:hunter2@host/db").into_response());
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(
            json["errors"][0]["detail"],
            "db url: postgres://user:hunter2@host/db"
        );
    }

    #[test]
    fn or_json_api_maps_domain_error_to_chosen_status() {
        struct Forbidden;
        impl IntoJsonApiError for Forbidden {
            fn into_json_api_error(self) -> JsonApiError {
                JsonApiError::forbidden("not your resource")
            }
        }

        fn handler() -> Result<(), JsonApiError> {
            Err(Forbidden).or_json_api()?;
            Ok(())
        }

        let (status, json) = read(handler().unwrap_err().into_response());
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(json["errors"][0]["status"], "403");
        assert_eq!(json["errors"][0]["detail"], "not your resource");
    }

    #[test]
    fn not_found_builds_404_with_detail() {
        let (status, json) = read(JsonApiError::not_found("article 99 missing").into_response());
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(json["errors"][0]["detail"], "article 99 missing");
    }

    #[test]
    fn unprocessable_builds_422_with_detail() {
        let (status, json) =
            read(JsonApiError::unprocessable("title must not be empty").into_response());
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(json["errors"][0]["detail"], "title must not be empty");
    }

    #[test]
    fn unprocessable_with_pointer_builds_422_with_pointer_and_detail() {
        let (status, json) = read(
            JsonApiError::unprocessable_with_pointer(
                "/data/relationships/author",
                "author is required",
            )
            .into_response(),
        );
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(json["errors"][0]["detail"], "author is required");
        assert_eq!(
            json["errors"][0]["source"]["pointer"],
            "/data/relationships/author"
        );
    }

    #[cfg(feature = "anyhow")]
    #[test]
    fn anyhow_error_maps_to_500() {
        let err: JsonApiError = anyhow::anyhow!("boom").into();
        let (status, json) = read(err.into_response());
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(json["errors"][0]["status"], "500");
    }

    #[test]
    fn status_reports_the_response_status() {
        assert_eq!(JsonApiError::not_found("x").status(), StatusCode::NOT_FOUND);
        assert_eq!(JsonApiError::conflict("x").status(), StatusCode::CONFLICT);
        assert_eq!(
            JsonApiError::internal("x").status(),
            StatusCode::INTERNAL_SERVER_ERROR
        );
        assert_eq!(
            JsonApiError::from_status(StatusCode::IM_A_TEAPOT, None).status(),
            StatusCode::IM_A_TEAPOT
        );
    }

    #[test]
    fn display_names_the_status_only() {
        let text = JsonApiError::not_found("secret detail").to_string();
        assert_eq!(text, "JSON:API error response (404 Not Found)");
        assert!(!text.contains("secret"));
    }

    #[test]
    fn internal_display_does_not_leak_detail() {
        let text = JsonApiError::internal("db password=x").to_string();
        assert!(!text.contains("password"));
    }

    #[test]
    fn is_send_sync_static_error() {
        fn assert_err<E: std::error::Error + Send + Sync + 'static>() {}
        assert_err::<JsonApiError>();
    }

    #[test]
    fn boxed_dyn_error_downcasts_back() {
        let original = JsonApiError::forbidden("no");
        let expected = original.response.body().clone();
        let boxed: Box<dyn std::error::Error + Send + Sync> = Box::new(original);
        let back = boxed
            .downcast::<JsonApiError>()
            .expect("still a JsonApiError");
        assert_eq!(back.status(), StatusCode::FORBIDDEN);
        assert_eq!(back.response.body(), &expected);
    }

    #[cfg(feature = "anyhow")]
    #[test]
    fn anyhow_round_trip_keeps_original_error() {
        let original = JsonApiError::conflict("dup");
        let expected = original.response.body().clone();
        let wrapped: anyhow::Error = original.into();
        let back = JsonApiError::from(wrapped);
        assert_eq!(back.status(), StatusCode::CONFLICT);
        assert_eq!(back.response.body(), &expected);
    }

    #[cfg(feature = "anyhow")]
    #[test]
    fn anyhow_context_round_trip_keeps_original_error() {
        use anyhow::Context;
        let original = JsonApiError::not_found("x");
        let expected = original.response.body().clone();
        let wrapped = Err::<(), _>(original).context("loading").unwrap_err();
        let back = JsonApiError::from(wrapped);
        assert_eq!(back.status(), StatusCode::NOT_FOUND);
        assert_eq!(back.response.body(), &expected);

        let original = JsonApiError::not_found("x");
        let expected = original.response.body().clone();
        let wrapped = Err::<(), _>(original)
            .context("loading")
            .context("handling request")
            .unwrap_err();
        let back = JsonApiError::from(wrapped);
        assert_eq!(back.status(), StatusCode::NOT_FOUND);
        assert_eq!(back.response.body(), &expected);
    }

    #[cfg(feature = "anyhow")]
    #[test]
    fn anyhow_other_error_is_still_500() {
        let err: JsonApiError = anyhow::anyhow!("boom").into();
        assert_eq!(err.status(), StatusCode::INTERNAL_SERVER_ERROR);
        #[cfg(not(feature = "debug-errors"))]
        assert!(!String::from_utf8_lossy(err.response.body()).contains("boom"));
    }

    #[cfg(feature = "sqlx")]
    #[derive(Debug)]
    struct FakeDbError {
        kind: sqlx::error::ErrorKind,
        msg: String,
    }

    #[cfg(feature = "sqlx")]
    impl std::fmt::Display for FakeDbError {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str(&self.msg)
        }
    }

    #[cfg(feature = "sqlx")]
    impl std::error::Error for FakeDbError {}

    #[cfg(feature = "sqlx")]
    impl sqlx::error::DatabaseError for FakeDbError {
        fn message(&self) -> &str {
            &self.msg
        }
        fn as_error(&self) -> &(dyn std::error::Error + Send + Sync + 'static) {
            self
        }
        fn as_error_mut(&mut self) -> &mut (dyn std::error::Error + Send + Sync + 'static) {
            self
        }
        fn into_error(self: Box<Self>) -> Box<dyn std::error::Error + Send + Sync + 'static> {
            self
        }
        fn kind(&self) -> sqlx::error::ErrorKind {
            match self.kind {
                sqlx::error::ErrorKind::UniqueViolation => sqlx::error::ErrorKind::UniqueViolation,
                sqlx::error::ErrorKind::ForeignKeyViolation => {
                    sqlx::error::ErrorKind::ForeignKeyViolation
                }
                sqlx::error::ErrorKind::NotNullViolation => {
                    sqlx::error::ErrorKind::NotNullViolation
                }
                sqlx::error::ErrorKind::CheckViolation => sqlx::error::ErrorKind::CheckViolation,
                sqlx::error::ErrorKind::ExclusionViolation => {
                    sqlx::error::ErrorKind::ExclusionViolation
                }
                _ => sqlx::error::ErrorKind::Other,
            }
        }
    }

    #[cfg(feature = "sqlx")]
    fn db_error(kind: sqlx::error::ErrorKind) -> JsonApiError {
        JsonApiError::from(sqlx::Error::Database(Box::new(FakeDbError {
            kind,
            msg: "constraint uq_articles_title failed".into(),
        })))
    }

    #[cfg(feature = "sqlx")]
    #[test]
    fn unique_is_409() {
        let (status, json) =
            read(db_error(sqlx::error::ErrorKind::UniqueViolation).into_response());
        assert_eq!(status, StatusCode::CONFLICT);
        assert!(
            json["errors"][0]["detail"]
                .as_str()
                .unwrap()
                .starts_with("resource conflicts with an existing resource")
        );
    }

    #[cfg(feature = "sqlx")]
    #[test]
    fn fk_is_409() {
        let (status, json) =
            read(db_error(sqlx::error::ErrorKind::ForeignKeyViolation).into_response());
        assert_eq!(status, StatusCode::CONFLICT);
        assert!(
            json["errors"][0]["detail"]
                .as_str()
                .unwrap()
                .starts_with("operation conflicts with a related resource")
        );
    }

    #[cfg(feature = "sqlx")]
    fn raw_db_error(kind: sqlx::error::ErrorKind) -> sqlx::Error {
        sqlx::Error::Database(Box::new(FakeDbError {
            kind,
            msg: "constraint fk_articles_author failed".into(),
        }))
    }

    #[cfg(feature = "sqlx")]
    #[test]
    fn fk_as_not_found_maps_fk_violation_to_404() {
        let result: Result<(), sqlx::Error> =
            Err(raw_db_error(sqlx::error::ErrorKind::ForeignKeyViolation));
        let (status, json) = read(result.fk_as_not_found().unwrap_err().into_response());
        assert_eq!(status, StatusCode::NOT_FOUND);
        let detail = json["errors"][0]["detail"].as_str().unwrap();
        assert!(detail.starts_with("related resource not found"), "{detail}");
        #[cfg(not(feature = "debug-errors"))]
        assert!(!detail.contains("fk_articles_author"), "{detail}");
        #[cfg(feature = "debug-errors")]
        assert!(detail.ends_with("fk_articles_author failed"), "{detail}");
    }

    #[cfg(feature = "sqlx")]
    #[test]
    fn fk_as_not_found_keeps_default_mapping_for_other_errors() {
        let result: Result<(), sqlx::Error> =
            Err(raw_db_error(sqlx::error::ErrorKind::UniqueViolation));
        let (status, _) = read(result.fk_as_not_found().unwrap_err().into_response());
        assert_eq!(status, StatusCode::CONFLICT);

        let result: Result<(), sqlx::Error> = Err(sqlx::Error::RowNotFound);
        let (status, _) = read(result.fk_as_not_found().unwrap_err().into_response());
        assert_eq!(status, StatusCode::NOT_FOUND);

        let ok: Result<u8, sqlx::Error> = Ok(7);
        assert_eq!(ok.fk_as_not_found().unwrap(), 7);
    }

    #[cfg(feature = "sqlx")]
    #[test]
    fn not_null_is_422() {
        let (status, json) =
            read(db_error(sqlx::error::ErrorKind::NotNullViolation).into_response());
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert!(
            json["errors"][0]["detail"]
                .as_str()
                .unwrap()
                .starts_with("resource failed a data constraint")
        );
    }

    #[cfg(feature = "sqlx")]
    #[test]
    fn check_is_422() {
        let (status, _) = read(db_error(sqlx::error::ErrorKind::CheckViolation).into_response());
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    }

    #[cfg(feature = "sqlx")]
    #[test]
    fn other_db_is_500() {
        let (status, _) = read(db_error(sqlx::error::ErrorKind::Other).into_response());
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    }

    /// sqlx 0.9 reports a Postgres exclusion-constraint violation as
    /// `ExclusionViolation` (under 0.8 it was `Other`, so 500). Like a unique
    /// violation, it is a conflict with an existing resource.
    #[cfg(feature = "sqlx")]
    #[test]
    fn exclusion_violation_is_409() {
        let (status, json) =
            read(db_error(sqlx::error::ErrorKind::ExclusionViolation).into_response());
        assert_eq!(status, StatusCode::CONFLICT);
        #[cfg(not(feature = "debug-errors"))]
        assert!(!json.to_string().contains("uq_articles_title"));
        #[cfg(feature = "debug-errors")]
        let _ = json;
    }

    #[cfg(all(feature = "sqlx", not(feature = "debug-errors")))]
    #[test]
    fn detail_does_not_leak_message() {
        for kind in [
            sqlx::error::ErrorKind::UniqueViolation,
            sqlx::error::ErrorKind::ForeignKeyViolation,
            sqlx::error::ErrorKind::NotNullViolation,
            sqlx::error::ErrorKind::CheckViolation,
            sqlx::error::ErrorKind::ExclusionViolation,
            sqlx::error::ErrorKind::Other,
        ] {
            let (_, json) = read(db_error(kind).into_response());
            assert!(!json.to_string().contains("uq_articles_title"));
        }
    }

    #[cfg(feature = "sqlx")]
    #[test]
    fn pool_errors_are_503() {
        for e in [sqlx::Error::PoolTimedOut, sqlx::Error::PoolClosed] {
            let err = JsonApiError::from(e);
            assert_eq!(err.status(), StatusCode::SERVICE_UNAVAILABLE);
            let (status, json) = read(err.into_response());
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
            let detail = json["errors"][0]["detail"].as_str().unwrap();
            #[cfg(not(feature = "debug-errors"))]
            assert_eq!(detail, "database unavailable");
            #[cfg(feature = "debug-errors")]
            assert!(detail.starts_with("database unavailable: "), "{detail}");
        }
    }

    #[cfg(all(feature = "sqlx", feature = "debug-errors"))]
    #[test]
    fn detail_includes_message_with_debug_errors() {
        let (_, json) = read(db_error(sqlx::error::ErrorKind::UniqueViolation).into_response());
        assert!(
            json["errors"][0]["detail"]
                .as_str()
                .unwrap()
                .ends_with("uq_articles_title failed")
        );
    }

    #[cfg(feature = "sqlx")]
    #[test]
    fn sqlx_error_is_kept_as_source_and_body_is_unchanged() {
        use std::error::Error as _;

        let err = db_error(sqlx::error::ErrorKind::UniqueViolation);
        let source = err.source().expect("sqlx error kept as source");
        assert!(source.to_string().contains("uq_articles_title"), "{source}");
        let detail = "resource conflicts with an existing resource";
        #[cfg(feature = "debug-errors")]
        let detail = format!("{detail}: {source}");
        let plain = JsonApiError::from_api_error(with_status(StatusCode::CONFLICT).detail(detail));
        assert_eq!(err.response.body(), plain.response.body());

        let err = JsonApiError::from(sqlx::Error::Protocol("bad packet".into()));
        assert!(
            err.source()
                .expect("source")
                .to_string()
                .contains("bad packet")
        );
        assert_eq!(
            err.response.body(),
            JsonApiError::internal(sqlx::Error::Protocol("bad packet".into()).to_string())
                .response
                .body()
        );

        for e in [sqlx::Error::RowNotFound, sqlx::Error::PoolTimedOut] {
            assert!(JsonApiError::from(e).source().is_some());
        }
        let result: Result<(), sqlx::Error> =
            Err(raw_db_error(sqlx::error::ErrorKind::ForeignKeyViolation));
        assert!(result.fk_as_not_found().unwrap_err().source().is_some());
    }

    #[cfg(feature = "anyhow")]
    #[test]
    fn anyhow_error_is_kept_as_source_and_body_is_unchanged() {
        use std::error::Error as _;

        let err: JsonApiError = anyhow::anyhow!("boom").into();
        assert_eq!(err.source().expect("anyhow kept").to_string(), "boom");
        assert_eq!(
            err.response.body(),
            JsonApiError::internal("boom").response.body()
        );
        // A clone shares the source.
        assert!(err.clone().source().is_some());
    }

    #[test]
    fn core_error_is_kept_as_source_and_plain_constructors_have_none() {
        use std::error::Error as _;

        let err = JsonApiError::from(Error::NoAcceptableMediaType);
        assert!(err.source().is_some());
        assert_eq!(
            err.response.body(),
            JsonApiError::from_core(&Error::NoAcceptableMediaType)
                .response
                .body()
        );
        assert!(JsonApiError::not_found("x").source().is_none());
        assert!(JsonApiError::internal("x").source().is_none());
    }

    #[cfg(feature = "sqlx")]
    #[test]
    fn sqlx_row_not_found_maps_to_404_others_500() {
        let (status, _) = read(JsonApiError::from(sqlx::Error::RowNotFound).into_response());
        assert_eq!(status, StatusCode::NOT_FOUND);

        let (status, _) =
            read(JsonApiError::from(sqlx::Error::Protocol("bad packet".into())).into_response());
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    }
}
