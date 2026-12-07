//! Optional [`validator`] integration (feature `validator`).
//!
//! Turns a [`validator::ValidationErrors`] into a list of JSON:API
//! [`ApiError`]s — one `422 Unprocessable Entity` per field violation, with
//! `source.pointer` set to `/data/attributes/<field>` (or the wire name via
//! [`from_validation_errors_for`], and nested members as the client sent them
//! via [`from_validation_errors_for_body`]) — so a failed request-body
//! validation renders as a single spec-shaped errors document.

use std::ops::Deref;

use axum::extract::{FromRequest, Request};
use http::StatusCode;
use jsonapi_core::{ApiError, Document, FieldKind, PrimaryData, ResourceObject};
use jsonapi_http::{ApiErrorExt, with_status};
use serde::de::DeserializeOwned;
use serde_json::Value;
use validator::{Validate, ValidationErrors, ValidationErrorsKind};

use crate::extract::read_document;
use crate::{JsonApi, JsonApiError};

/// [`JsonApi<T>`] that also runs [`validator::Validate`] on every primary
/// resource before the handler is called.
///
/// All violations across all primaries are aggregated into one `422` errors
/// document. A single resource reports pointers `/data/attributes/<wire>` (or
/// `/data/relationships/<wire>` for a relationship field); a collection reports
/// `/data/<index>/attributes/<wire>`. `<wire>` is the member name after
/// `rename` / `case`, resolved through [`ResourceObject::wire_member`]. Nested
/// (`#[validate(nested)]`) violations extend the pointer with the nested
/// members (and list indexes), resolved against the submitted body as in
/// [`from_validation_errors_for_body`]: the key the client sent, or the Rust
/// field name when the client sent no matching key. A schema-level error points
/// at the resource (`/data` or `/data/<index>`). Content-type, query parameter
/// and body-shape failures are rejected exactly as by [`JsonApi<T>`]. Documents
/// without primary data (errors, meta-only) are not validated.
///
/// Like [`JsonApi<T>`], it accepts any `ext` in the `Content-Type`: the 415
/// for an extension the server does not support comes only from
/// [`JsonApiLayer`](crate::JsonApiLayer) or
/// [`ContentTypeLayer`](crate::ContentTypeLayer).
///
/// Derefs to [`JsonApi<T>`], so `require_id` / `check_client_id` work unchanged.
///
/// ```no_run
/// use axum::{Router, http::StatusCode, routing::post};
/// use jsonapi_axum::JsonApiValidated;
/// use validator::Validate;
///
/// #[derive(Debug, Clone, jsonapi_core::JsonApi, Validate)]
/// #[jsonapi(type = "notes")]
/// struct Note {
///     #[jsonapi(id)]
///     id: String,
///     #[validate(length(min = 1))]
///     title: String,
/// }
///
/// // An empty `title` never reaches the handler: the client gets a 422 with
/// // `source.pointer` `/data/attributes/title`.
/// async fn create(note: JsonApiValidated<Note>) -> StatusCode {
///     let _document = note.into_inner();
///     StatusCode::CREATED
/// }
///
/// let app: Router = Router::new().route("/notes", post(create));
/// # let _ = app;
/// ```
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
        let (document, bytes) = read_document::<T, S>(req, state).await?;

        // (index in a collection, errors) for each primary that failed.
        let mut failed: Vec<(Option<usize>, ValidationErrors)> = Vec::new();
        if let Document::Data { data, .. } = &document {
            match data {
                PrimaryData::Single(item) => {
                    if let Err(errors) = item.validate() {
                        failed.push((None, errors));
                    }
                }
                PrimaryData::Many(items) => {
                    for (index, item) in items.iter().enumerate() {
                        if let Err(errors) = item.validate() {
                            failed.push((Some(index), errors));
                        }
                    }
                }
                _ => {}
            }
        }

        if failed.is_empty() {
            return Ok(JsonApiValidated(JsonApi(document)));
        }

        // Only the error path pays for a second parse, to recover the member
        // names the client sent.
        let body: Option<Value> = serde_json::from_slice(&bytes).ok();
        let data = body.as_ref().and_then(|body| body.get("data"));
        let mut api_errors = Vec::new();
        for (index, errors) in &failed {
            match index {
                None => api_errors.extend(item_errors::<T>(errors, "/data", data)),
                Some(index) => api_errors.extend(item_errors::<T>(
                    errors,
                    &format!("/data/{index}"),
                    data.and_then(|data| data.get(index)),
                )),
            }
        }
        Err(JsonApiError::from_api_errors(api_errors))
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

    /// Like [`from_validation_errors_for`](Self::from_validation_errors_for),
    /// but also resolves nested members against the submitted request
    /// document `body` (see [`from_validation_errors_for_body`]).
    #[must_use]
    pub fn from_validation_errors_for_body<T: ResourceObject>(
        errors: &ValidationErrors,
        body: &Value,
    ) -> Self {
        Self::from_api_errors(from_validation_errors_for_body::<T>(errors, body))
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
/// Nested (`Struct`/`List`) errors are expanded to
/// `/data/attributes/<field>/<nested>` (list items add `/<index>`), with the
/// nested Rust field names; a schema-level (`__all__`) error points at `/data`.
/// Feed the result to `JsonApiError::from_api_errors` (or collect it into
/// [`ApiErrors`](jsonapi_http::ApiErrors)) to build the response.
#[must_use]
pub fn from_validation_errors(errors: &ValidationErrors) -> Vec<ApiError> {
    build_errors(errors, "/data", None, |field| {
        ("attributes", unraw(field).to_owned())
    })
}

/// Like [`from_validation_errors`], but resolves each top-level field through
/// [`ResourceObject::wire_member`] of `T`, so a `rename` / `case` is reflected
/// and a validated relationship field points under `relationships` rather than
/// `attributes`. Fields `T` does not know fall back to `attributes/<field>`.
///
/// Without the request body there is no source for the wire names of nested
/// members, so nested segments are Rust field names. Use
/// [`from_validation_errors_for_body`] when you have the body.
#[must_use]
pub fn from_validation_errors_for<T: ResourceObject>(errors: &ValidationErrors) -> Vec<ApiError> {
    validation_errors_at::<T>(errors, "/data", None)
}

/// Like [`from_validation_errors_for`], but resolves nested
/// (`#[validate(nested)]`) members against `body`, the request document the
/// client submitted (`{"data": {...}}`).
///
/// At each nested level the segment is the key at that location in the body
/// that equals the Rust field name; else the one key whose ASCII letters and
/// digits, lowercased, equal the Rust name's (so `zip_code` finds `zipCode` or
/// `zip-code`); else the Rust field name itself (for a member the client did
/// not send, or when two keys match). So a nested member that serde renames
/// to an unrelated name falls back to the Rust name. A raw identifier
/// (`r#type`) is matched as `type`. Keys are escaped per RFC 6901 in the
/// pointer.
///
/// It handles a single-resource `data` object; for a collection, call it per
/// item or use [`JsonApiValidated`].
///
/// [`JsonApiValidated`] uses this for every primary it rejects.
#[must_use]
pub fn from_validation_errors_for_body<T: ResourceObject>(
    errors: &ValidationErrors,
    body: &Value,
) -> Vec<ApiError> {
    validation_errors_at::<T>(errors, "/data", body.get("data"))
}

/// Errors for one primary that failed `validate()`. Never empty: when the
/// mapping yields nothing (an empty nested container), emit one 422 at the
/// resource so the extractor cannot return `Ok` for an `Err`.
fn item_errors<T: ResourceObject>(
    errors: &ValidationErrors,
    prefix: &str,
    resource: Option<&Value>,
) -> Vec<ApiError> {
    let mapped = validation_errors_at::<T>(errors, prefix, resource);
    if !mapped.is_empty() {
        return mapped;
    }
    vec![
        with_status(StatusCode::UNPROCESSABLE_ENTITY)
            .pointer(prefix.to_owned())
            .code("validation")
            .detail("resource failed validation"),
    ]
}

/// Typed variant of [`build_errors`] with pointers under `prefix`; `resource`
/// is the submitted resource object, if known.
fn validation_errors_at<T: ResourceObject>(
    errors: &ValidationErrors,
    prefix: &str,
    resource: Option<&Value>,
) -> Vec<ApiError> {
    build_errors(errors, prefix, resource, |field| {
        let field = unraw(field);
        match T::wire_member(field) {
            Some((FieldKind::Relationship, wire)) => ("relationships", wire.to_owned()),
            Some((_, wire)) => ("attributes", wire.to_owned()),
            None => ("attributes", field.to_owned()),
        }
    })
}

/// Build one 422 per violation. `member` yields the section and member name of
/// a top-level field (e.g. `("attributes", "title")`); `resource` is the
/// submitted resource object, used to resolve nested member names. A `__all__`
/// (schema-level) error points at the enclosing object rather than a member.
fn build_errors(
    errors: &ValidationErrors,
    prefix: &str,
    resource: Option<&Value>,
    member: impl Fn(&str) -> (&'static str, String),
) -> Vec<ApiError> {
    let mut api_errors = Vec::new();
    walk_errors(
        errors,
        prefix,
        &|field| {
            let (section, name) = member(field);
            let at = resource
                .and_then(|resource| resource.get(section))
                .and_then(|section| section.get(&name));
            (format!("{prefix}/{section}/{name}"), at)
        },
        &mut api_errors,
    );
    api_errors
}

/// Walk one level of errors. `object` is the pointer of the enclosing object;
/// `member` yields a field's pointer and its value in the submitted body.
fn walk_errors<'v>(
    errors: &ValidationErrors,
    object: &str,
    member: &dyn Fn(&str) -> (String, Option<&'v Value>),
    out: &mut Vec<ApiError>,
) {
    let mut fields: Vec<_> = errors.errors().iter().collect();
    fields.sort_by_key(|(a, _)| *a);

    for (field, kind) in fields {
        let (pointer, at) = if field == "__all__" {
            (object.to_owned(), None)
        } else {
            member(field)
        };
        match kind {
            ValidationErrorsKind::Field(violations) => {
                for violation in violations {
                    let detail = violation
                        .message
                        .as_ref()
                        .map_or_else(|| violation.code.to_string(), |m| m.to_string());
                    out.push(
                        with_status(StatusCode::UNPROCESSABLE_ENTITY)
                            .pointer(pointer.clone())
                            .code(violation.code.to_string())
                            .detail(detail),
                    );
                }
            }
            ValidationErrorsKind::Struct(inner) => {
                walk_nested(inner, &pointer, at, out);
            }
            ValidationErrorsKind::List(items) => {
                for (index, inner) in items {
                    let item = format!("{pointer}/{index}");
                    walk_nested(inner, &item, at.and_then(|list| list.get(index)), out);
                }
            }
        }
    }
}

/// Walk the errors of a nested object at pointer `object`, whose submitted
/// value is `at`.
fn walk_nested(
    errors: &ValidationErrors,
    object: &str,
    at: Option<&Value>,
    out: &mut Vec<ApiError>,
) {
    walk_errors(
        errors,
        object,
        &|field| {
            let key = resolve_segment(field, at);
            let child = at.and_then(|value| value.get(&key));
            (format!("{object}/{}", escape_pointer(&key)), child)
        },
        out,
    );
}

/// The member name for nested Rust field `rust` at body location `at`: the
/// exact key, else the unique key that matches after normalising both sides
/// (ASCII alphanumerics, lowercased), else the (unraw) Rust name.
fn resolve_segment(rust: &str, at: Option<&Value>) -> String {
    let rust = unraw(rust);
    let Some(Value::Object(map)) = at else {
        return rust.to_owned();
    };
    if map.contains_key(rust) || normalised(rust).next().is_none() {
        return rust.to_owned();
    }
    let mut matches = map
        .keys()
        .filter(|key| normalised(key).eq(normalised(rust)));
    match (matches.next(), matches.next()) {
        (Some(key), None) => key.clone(),
        _ => rust.to_owned(),
    }
}

/// ASCII letters and digits of `name`, lowercased.
fn normalised(name: &str) -> impl Iterator<Item = u8> + '_ {
    name.bytes()
        .filter(u8::is_ascii_alphanumeric)
        .map(|byte| byte.to_ascii_lowercase())
}

/// `r#type` → `type`: serde and the derive put raw identifiers on the wire
/// without the `r#` prefix.
fn unraw(field: &str) -> &str {
    field.strip_prefix("r#").unwrap_or(field)
}

/// Escape a member name for use as a JSON Pointer segment (RFC 6901).
fn escape_pointer(key: &str) -> std::borrow::Cow<'_, str> {
    if key.contains(['~', '/']) {
        key.replace('~', "~0").replace('/', "~1").into()
    } else {
        key.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::borrow::Cow;
    use validator::{ValidationError, ValidationErrorsKind};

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
    fn untyped_mapping_expands_nested_and_points_schema_errors_at_data() {
        let mut inner = ValidationErrors::new();
        inner.add("city", field_error("length", None));
        let mut item = ValidationErrors::new();
        item.add("label", field_error("length", None));
        let mut list = std::collections::BTreeMap::new();
        list.insert(1, Box::new(item));

        let mut errors = ValidationErrors::new();
        errors.add("__all__", field_error("nick_taken", None));
        errors.errors_mut().insert(
            "address".into(),
            ValidationErrorsKind::Struct(Box::new(inner)),
        );
        errors
            .errors_mut()
            .insert("tags".into(), ValidationErrorsKind::List(list));

        let mut pointers: Vec<_> = from_validation_errors(&errors)
            .into_iter()
            .map(|e| e.source.unwrap().pointer.unwrap())
            .collect();
        pointers.sort();
        assert_eq!(
            pointers,
            [
                "/data",
                "/data/attributes/address/city",
                "/data/attributes/tags/1/label",
            ]
        );
    }

    #[derive(Debug, Clone, jsonapi_core::JsonApi)]
    #[jsonapi(type = "notes")]
    struct Probe {
        #[jsonapi(id)]
        id: String,
    }

    #[test]
    fn empty_nested_container_still_yields_one_error_at_resource() {
        let mut errors = ValidationErrors::new();
        errors.errors_mut().insert(
            "address".into(),
            ValidationErrorsKind::Struct(Box::new(ValidationErrors::new())),
        );
        assert!(validation_errors_at::<Probe>(&errors, "/data", None).is_empty());

        let api = item_errors::<Probe>(&errors, "/data/2", None);
        assert_eq!(api.len(), 1);
        assert_eq!(api[0].status.as_deref(), Some("422"));
        assert_eq!(
            api[0].source.as_ref().unwrap().pointer.as_deref(),
            Some("/data/2")
        );
    }

    #[derive(Debug, Clone, jsonapi_core::JsonApi)]
    #[jsonapi(type = "articles", case = "camelCase")]
    struct Article {
        #[jsonapi(id)]
        id: String,
        created_at: String,
        r#match: String,
        #[jsonapi(relationship)]
        author: jsonapi_core::Relationship<Probe>,
    }

    fn pointers_of(api: &[ApiError]) -> Vec<String> {
        api.iter()
            .map(|a| a.source.as_ref().unwrap().pointer.clone().unwrap())
            .collect()
    }

    #[test]
    fn from_validation_errors_for_maps_wire_and_relationship() {
        let mut e = ValidationErrors::new();
        e.add("created_at", field_error("x", None));
        e.add("author", field_error("y", None));
        e.add("unknown_field", field_error("z", None));
        // validator names a raw field `r#match`; the wire name is `match`.
        e.add("r#match", field_error("w", None));
        assert_eq!(
            pointers_of(&from_validation_errors_for::<Article>(&e)),
            [
                "/data/relationships/author",
                "/data/attributes/createdAt",
                "/data/attributes/match",
                "/data/attributes/unknown_field",
            ]
        );
    }

    fn nested(field: &str, inner: ValidationErrors) -> ValidationErrors {
        let mut errors = ValidationErrors::new();
        errors.errors_mut().insert(
            field.to_owned().into(),
            ValidationErrorsKind::Struct(Box::new(inner)),
        );
        errors
    }

    #[test]
    fn resolve_segment_prefers_exact_then_unique_normalised_then_rust() {
        let body = serde_json::json!({
            "zip_code": 1, "zipCode": 2,
            "streetName": 3,
            "post-box": 4, "postBox": 5,
            "type": 6,
        });
        assert_eq!(resolve_segment("zip_code", Some(&body)), "zip_code");
        assert_eq!(resolve_segment("street_name", Some(&body)), "streetName");
        // Two keys normalise to `postbox`: ambiguous, keep the Rust name.
        assert_eq!(resolve_segment("post_box", Some(&body)), "post_box");
        assert_eq!(resolve_segment("city", Some(&body)), "city");
        // Raw identifiers go on the wire unraw.
        assert_eq!(resolve_segment("r#type", Some(&body)), "type");
        assert_eq!(resolve_segment("r#type", None), "type");
        assert_eq!(resolve_segment("street_name", None), "street_name");
        assert_eq!(
            resolve_segment("street_name", Some(&serde_json::json!([1]))),
            "street_name"
        );
    }

    #[test]
    fn from_validation_errors_for_body_resolves_nested_members_and_escapes() {
        let mut inner = ValidationErrors::new();
        inner.add("zip_code", field_error("length", None));
        inner.add("street_name", field_error("required", None));
        let mut tag = ValidationErrors::new();
        tag.add("label_text", field_error("length", None));
        let mut list = std::collections::BTreeMap::new();
        list.insert(0, Box::new(tag));
        let mut errors = nested("created_at", inner);
        errors
            .errors_mut()
            .insert("tags".into(), ValidationErrorsKind::List(list));

        let body = serde_json::json!({"data": {"type": "articles", "attributes": {
            "createdAt": {"zip/Code": "1"},
            "tags": [{"labelText": ""}],
        }}});
        let mut pointers = pointers_of(&from_validation_errors_for_body::<Article>(&errors, &body));
        pointers.sort();
        assert_eq!(
            pointers,
            [
                "/data/attributes/createdAt/street_name",
                "/data/attributes/createdAt/zip~1Code",
                "/data/attributes/tags/0/labelText",
            ]
        );

        // Without a body the nested segments stay Rust names.
        let mut plain = pointers_of(&from_validation_errors_for::<Article>(&errors));
        plain.sort();
        assert_eq!(
            plain,
            [
                "/data/attributes/createdAt/street_name",
                "/data/attributes/createdAt/zip_code",
                "/data/attributes/tags/0/label_text",
            ]
        );

        use axum::response::IntoResponse;
        let response = JsonApiError::from_validation_errors_for_body::<Article>(&errors, &body)
            .into_response();
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }

    #[test]
    fn for_body_resolves_two_nested_levels_and_escapes_tilde_and_slash() {
        let mut leaf = ValidationErrors::new();
        leaf.add("zip_code", field_error("length", None));
        let errors = nested("created_at", nested("home_address", leaf));
        let body = serde_json::json!({"data": {"type": "articles", "attributes": {
            "createdAt": {"homeAddress": {"zip~/Code": "1"}},
        }}});
        assert_eq!(
            pointers_of(&from_validation_errors_for_body::<Article>(&errors, &body)),
            ["/data/attributes/createdAt/homeAddress/zip~0~1Code"]
        );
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
