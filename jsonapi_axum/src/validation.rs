//! Optional [`validator`] integration (feature `validator`).
//!
//! Turns a [`validator::ValidationErrors`] into a list of JSON:API
//! [`ApiError`]s — one `422 Unprocessable Entity` per field violation, with
//! `source.pointer` set to `/data/attributes/<field>` (or the wire name via
//! [`from_validation_errors_for`]) — so a failed request-body
//! validation renders as a single spec-shaped errors document.

use std::ops::Deref;

use axum::extract::{FromRequest, Request};
use http::StatusCode;
use jsonapi_core::{ApiError, Document, FieldKind, PrimaryData, ResourceObject};
use jsonapi_http::{ApiErrorExt, with_status};
use serde::de::DeserializeOwned;
use validator::{Validate, ValidationErrors};

use crate::{JsonApi, JsonApiError};

/// [`JsonApi<T>`] that also runs [`validator::Validate`] on every primary
/// resource before the handler is called.
///
/// All violations across all primaries are aggregated into one `422` errors
/// document. A single resource reports pointers `/data/attributes/<wire>` (or
/// `/data/relationships/<wire>` for a relationship field); a collection reports
/// `/data/<index>/attributes/<wire>`. `<wire>` is the member name after
/// `rename` / `case`, resolved through [`ResourceObject::wire_member`]. Content-type, query
/// parameter and body-shape failures are rejected exactly as by [`JsonApi<T>`].
/// Documents without primary data (errors, meta-only) are not validated.
///
/// Derefs to [`JsonApi<T>`], so `require_id` / `check_client_id` work unchanged.
#[derive(Debug, Clone)]
pub struct JsonApiValidated<T>(pub JsonApi<T>);

impl<T> JsonApiValidated<T> {
    /// Unwrap into the validated [`Document`].
    #[must_use]
    pub fn into_inner(self) -> Document<T> {
        self.0.0
    }
}

impl<T> Deref for JsonApiValidated<T> {
    type Target = JsonApi<T>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl<T, S> FromRequest<S> for JsonApiValidated<T>
where
    T: ResourceObject + DeserializeOwned + Validate + 'static,
    S: Send + Sync,
{
    type Rejection = JsonApiError;

    async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
        let document = JsonApi::<T>::from_request(req, state).await?;

        let mut api_errors = Vec::new();
        if let Document::Data { data, .. } = &document.0 {
            match data {
                PrimaryData::Single(item) => {
                    if let Err(errors) = item.validate() {
                        api_errors.extend(validation_errors_at::<T>(&errors, "/data"));
                    }
                }
                PrimaryData::Many(items) => {
                    for (index, item) in items.iter().enumerate() {
                        if let Err(errors) = item.validate() {
                            api_errors.extend(validation_errors_at::<T>(
                                &errors,
                                &format!("/data/{index}"),
                            ));
                        }
                    }
                }
                _ => {}
            }
        }

        if api_errors.is_empty() {
            Ok(JsonApiValidated(document))
        } else {
            Err(JsonApiError::from_api_errors(api_errors))
        }
    }
}

impl JsonApiError {
    /// One-step: aggregate `validator` field violations into a single 422
    /// JSON:API error document. Shorthand for
    /// `JsonApiError::from_api_errors(from_validation_errors(errors))`.
    #[must_use]
    pub fn from_validation_errors(errors: &ValidationErrors) -> Self {
        Self::from_api_errors(from_validation_errors(errors))
    }

    /// Like [`from_validation_errors`](Self::from_validation_errors), but maps
    /// each field through `T`'s wire names (see
    /// [`from_validation_errors_for`]).
    #[must_use]
    pub fn from_validation_errors_for<T: ResourceObject>(errors: &ValidationErrors) -> Self {
        Self::from_api_errors(from_validation_errors_for::<T>(errors))
    }
}

/// Convert field-level [`validator::ValidationErrors`] into JSON:API
/// [`ApiError`]s.
///
/// Each violation becomes a `422` error whose `source.pointer` is
/// `/data/attributes/<field>`. The error `detail` is the validator's custom
/// message when present, otherwise its `code`; `code` is always carried through.
/// Output is ordered by field name so the document is deterministic.
///
/// Nested (`Struct`/`List`) validation errors are not expanded — only the
/// top-level field errors are mapped, which matches flat JSON:API attribute
/// validation. Feed the result to `JsonApiError::from_api_errors` (or collect it
/// into [`ApiErrors`](jsonapi_http::ApiErrors)) to build the response.
#[must_use]
pub fn from_validation_errors(errors: &ValidationErrors) -> Vec<ApiError> {
    build_errors(errors, "/data", |field| format!("attributes/{field}"))
}

/// Like [`from_validation_errors`], but resolves each field through
/// [`ResourceObject::wire_member`] of `T`, so a `rename` / `case` is reflected
/// and a validated relationship field points under `relationships` rather than
/// `attributes`. Fields `T` does not know fall back to `attributes/<field>`.
#[must_use]
pub fn from_validation_errors_for<T: ResourceObject>(errors: &ValidationErrors) -> Vec<ApiError> {
    validation_errors_at::<T>(errors, "/data")
}

/// Typed variant of [`build_errors`] with pointers under `prefix`.
fn validation_errors_at<T: ResourceObject>(
    errors: &ValidationErrors,
    prefix: &str,
) -> Vec<ApiError> {
    build_errors(errors, prefix, |field| match T::wire_member(field) {
        Some((FieldKind::Relationship, wire)) => format!("relationships/{wire}"),
        Some((_, wire)) => format!("attributes/{wire}"),
        None => format!("attributes/{field}"),
    })
}

/// Build one 422 per violation; `member` yields the pointer segment after
/// `prefix` (e.g. `attributes/title`).
fn build_errors(
    errors: &ValidationErrors,
    prefix: &str,
    member: impl Fn(&str) -> String,
) -> Vec<ApiError> {
    let mut fields: Vec<_> = errors.field_errors().into_iter().collect();
    fields.sort_by(|(a, _), (b, _)| a.cmp(b));

    let mut api_errors = Vec::new();
    for (field, violations) in fields {
        for violation in violations {
            let detail = violation
                .message
                .as_ref()
                .map_or_else(|| violation.code.to_string(), |m| m.to_string());
            api_errors.push(
                with_status(StatusCode::UNPROCESSABLE_ENTITY)
                    .pointer(format!("{prefix}/{}", member(&field)))
                    .code(violation.code.to_string())
                    .detail(detail),
            );
        }
    }
    api_errors
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::borrow::Cow;
    use validator::ValidationError;

    fn field_error(code: &'static str, message: Option<&'static str>) -> ValidationError {
        ValidationError {
            code: Cow::Borrowed(code),
            message: message.map(Cow::Borrowed),
            params: std::collections::HashMap::new(),
        }
    }

    #[test]
    fn two_invalid_fields_map_to_two_422_errors_with_pointers() {
        let mut errors = ValidationErrors::new();
        errors.add("title", field_error("length", Some("must not be empty")));
        errors.add("age", field_error("range", None));

        let api = from_validation_errors(&errors);
        assert_eq!(api.len(), 2);

        // Ordered by field name: "age" before "title".
        assert_eq!(api[0].status.as_deref(), Some("422"));
        assert_eq!(
            api[0].source.as_ref().unwrap().pointer.as_deref(),
            Some("/data/attributes/age")
        );
        assert_eq!(api[0].detail.as_deref(), Some("range")); // no message → code
        assert_eq!(api[0].code.as_deref(), Some("range"));

        assert_eq!(
            api[1].source.as_ref().unwrap().pointer.as_deref(),
            Some("/data/attributes/title")
        );
        assert_eq!(api[1].detail.as_deref(), Some("must not be empty"));
    }

    #[test]
    fn json_api_error_from_validation_errors_aggregates_into_one_document() {
        let mut errors = ValidationErrors::new();
        errors.add("title", field_error("length", Some("must not be empty")));
        errors.add("age", field_error("range", None));

        use axum::response::IntoResponse;
        let err = JsonApiError::from_validation_errors(&errors);
        let response = err.into_response();
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }
}
