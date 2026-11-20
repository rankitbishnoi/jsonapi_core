//! Atomic Operations extension helpers: body parsing and operation-scoped
//! error pointers.
//!
//! Available with the `atomic-ops` feature.

use std::borrow::Cow;

use jsonapi_core::atomic::{AtomicOperation, AtomicRequest};
use jsonapi_core::{ApiError, Error};
use serde::Deserialize;
use serde_json::Value;

use crate::error::{ApiErrorExt, to_api_error, with_status};

/// JSON pointer to the `atomic:operations` array of a request body.
pub const ATOMIC_OPERATIONS_POINTER: &str = "/atomic:operations";

/// JSON pointer to the operation at `idx`: `/atomic:operations/{idx}`.
#[must_use]
pub fn operation_pointer(idx: usize) -> String {
    format!("{ATOMIC_OPERATIONS_POINTER}/{idx}")
}

fn is_scoped(pointer: &str) -> bool {
    pointer == ATOMIC_OPERATIONS_POINTER
        || pointer.starts_with(&format!("{ATOMIC_OPERATIONS_POINTER}/"))
}

/// Scope every `errors[].source.pointer` in an error document to the
/// operation at `idx`.
///
/// - `""` becomes [`operation_pointer`]`(idx)`.
/// - A pointer starting with `/` gets [`operation_pointer`]`(idx)` prepended.
/// - A pointer already at or under `/atomic:operations` is left alone.
/// - A member with no `source`, or a `source` without `pointer`, gets
///   `source.pointer` set to [`operation_pointer`]`(idx)`; other `source`
///   members are kept.
///
/// Returns `true` if anything changed, so calling it twice with the same `idx`
/// is a no-op the second time. A non-object document, or one without an
/// `errors` array, is untouched.
pub fn scope_error_pointers(document: &mut Value, idx: usize) -> bool {
    let Some(errors) = document.get_mut("errors").and_then(|e| e.as_array_mut()) else {
        return false;
    };

    let op = operation_pointer(idx);
    let mut changed = false;
    for error in errors {
        let Some(object) = error.as_object_mut() else {
            continue;
        };
        let source = object
            .entry("source")
            .or_insert_with(|| Value::Object(serde_json::Map::new()));
        let Some(source) = source.as_object_mut() else {
            continue;
        };
        let scoped = match source.get("pointer").and_then(Value::as_str) {
            None => Some(op.clone()),
            Some("") => Some(op.clone()),
            Some(p) if is_scoped(p) => None,
            Some(p) if p.starts_with('/') => Some(format!("{op}{p}")),
            Some(_) => None,
        };
        if let Some(pointer) = scoped {
            source.insert("pointer".to_string(), Value::String(pointer));
            changed = true;
        }
    }
    changed
}

/// Byte-oriented [`scope_error_pointers`]: parse `body` as JSON, scope its
/// error pointers to operation `idx`, and re-serialize.
///
/// Returns the input unchanged (a borrowed [`Cow`]) when the body is not JSON
/// or nothing changed.
#[must_use]
pub fn scope_error_pointers_in_bytes(body: &[u8], idx: usize) -> Cow<'_, [u8]> {
    let Ok(mut document) = serde_json::from_slice::<Value>(body) else {
        return Cow::Borrowed(body);
    };
    if scope_error_pointers(&mut document, idx) {
        match serde_json::to_vec(&document) {
            Ok(bytes) => Cow::Owned(bytes),
            Err(_) => Cow::Borrowed(body),
        }
    } else {
        Cow::Borrowed(body)
    }
}

fn bad_request(pointer: impl Into<String>, detail: impl Into<String>) -> Box<ApiError> {
    Box::new(
        with_status(http::StatusCode::BAD_REQUEST)
            .pointer(pointer)
            .detail(detail),
    )
}

/// Parse an Atomic Operations request body.
///
/// Every failure is a `400` whose `source.pointer` locates the problem:
/// `/atomic:operations` for a body that is not JSON, not an object with an
/// `atomic:operations` array, or fails whole-request deserialization, and
/// `/atomic:operations/{i}` for the first operation that fails to deserialize
/// or that [`AtomicRequest::validate_lid_refs`] rejects.
///
/// # Errors
///
/// Returns the boxed [`ApiError`] described above.
pub fn deserialize_atomic_body(body: &[u8]) -> Result<AtomicRequest, Box<ApiError>> {
    let value: Value = serde_json::from_slice(body)
        .map_err(|e| bad_request(ATOMIC_OPERATIONS_POINTER, e.to_string()))?;

    let operations = value
        .get("atomic:operations")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            bad_request(
                ATOMIC_OPERATIONS_POINTER,
                "request body must be an object with an `atomic:operations` array",
            )
        })?;

    for (index, operation) in operations.iter().enumerate() {
        if let Err(e) = AtomicOperation::deserialize(operation) {
            return Err(bad_request(operation_pointer(index), e.to_string()));
        }
    }

    let request: AtomicRequest = serde_json::from_value(value)
        .map_err(|e| bad_request(ATOMIC_OPERATIONS_POINTER, e.to_string()))?;

    if let Err(err) = request.validate_lid_refs() {
        let pointer = match &err {
            Error::InvalidAtomicOperation { index, .. } => operation_pointer(*index),
            _ => ATOMIC_OPERATIONS_POINTER.to_string(),
        };
        return Err(Box::new(to_api_error(&err).pointer(pointer)));
    }

    Ok(request)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use std::borrow::Cow;

    fn pointer_of(err: &jsonapi_core::ApiError) -> Option<&str> {
        err.source.as_ref().and_then(|s| s.pointer.as_deref())
    }

    fn add_op(lid: &str) -> Value {
        json!({"op":"add","data":{"type":"people","lid":lid,"attributes":{"name":"X"}}})
    }

    fn body(ops: Value) -> Vec<u8> {
        serde_json::to_vec(&json!({ "atomic:operations": ops })).unwrap()
    }

    #[test]
    fn scope_prefixes_relative_pointer() {
        let mut doc = json!({"errors":[{"source":{"pointer":"/data/attributes/name"}}]});
        assert!(scope_error_pointers(&mut doc, 2));
        assert_eq!(
            doc["errors"][0]["source"]["pointer"],
            "/atomic:operations/2/data/attributes/name"
        );
    }

    #[test]
    fn scope_sets_pointer_when_missing() {
        let mut doc = json!({"errors":[
            {"status":"422"},
            {"source":{"parameter":"include"}}
        ]});
        assert!(scope_error_pointers(&mut doc, 0));
        assert_eq!(
            doc["errors"][0]["source"]["pointer"],
            "/atomic:operations/0"
        );
        assert_eq!(
            doc["errors"][1]["source"]["pointer"],
            "/atomic:operations/0"
        );
        assert_eq!(doc["errors"][1]["source"]["parameter"], "include");
    }

    #[test]
    fn scope_root_pointer_becomes_operation() {
        let mut doc = json!({"errors":[{"source":{"pointer":""}}]});
        assert!(scope_error_pointers(&mut doc, 1));
        assert_eq!(
            doc["errors"][0]["source"]["pointer"],
            "/atomic:operations/1"
        );
    }

    #[test]
    fn scope_is_idempotent() {
        let mut once = json!({"errors":[
            {"source":{"pointer":"/data/type"}},
            {"source":{"pointer":""}},
            {"status":"400"}
        ]});
        assert!(scope_error_pointers(&mut once, 2));
        let mut twice = once.clone();
        assert!(!scope_error_pointers(&mut twice, 2));
        assert_eq!(once, twice);
    }

    #[test]
    fn scope_leaves_atomic_operations_pointers_alone() {
        let mut doc = json!({"errors":[
            {"source":{"pointer":"/atomic:operations"}},
            {"source":{"pointer":"/atomic:operations/4/data"}}
        ]});
        assert!(!scope_error_pointers(&mut doc, 0));
        assert_eq!(doc["errors"][0]["source"]["pointer"], "/atomic:operations");
        assert_eq!(
            doc["errors"][1]["source"]["pointer"],
            "/atomic:operations/4/data"
        );
    }

    #[test]
    fn scope_ignores_non_error_documents() {
        let mut doc = json!({"data":null});
        assert!(!scope_error_pointers(&mut doc, 0));
        assert_eq!(doc, json!({"data":null}));
    }

    #[test]
    fn scope_in_bytes_borrows_when_unchanged() {
        assert!(matches!(
            scope_error_pointers_in_bytes(b"not json", 0),
            Cow::Borrowed(_)
        ));
        assert!(matches!(
            scope_error_pointers_in_bytes(br#"{"data":null}"#, 0),
            Cow::Borrowed(_)
        ));
    }

    #[test]
    fn scope_in_bytes_rewrites_error_documents() {
        let out = scope_error_pointers_in_bytes(br#"{"errors":[{"status":"422"}]}"#, 3);
        let json: Value = serde_json::from_slice(&out).unwrap();
        assert_eq!(
            json["errors"][0]["source"]["pointer"],
            "/atomic:operations/3"
        );
    }

    #[test]
    fn operation_pointer_formats_index() {
        assert_eq!(operation_pointer(7), "/atomic:operations/7");
    }

    #[test]
    fn atomic_body_parses_valid_request() {
        let req = deserialize_atomic_body(&body(json!([add_op("a"), add_op("b")]))).unwrap();
        assert_eq!(req.operations.len(), 2);
    }

    #[test]
    fn atomic_body_not_json_points_at_operations() {
        let err = deserialize_atomic_body(b"nope").unwrap_err();
        assert_eq!(err.status.as_deref(), Some("400"));
        assert_eq!(pointer_of(&err), Some("/atomic:operations"));
    }

    #[test]
    fn atomic_body_bad_envelope_points_at_operations() {
        for raw in [&b"[]"[..], b"{}", br#"{"atomic:operations":{}}"#] {
            let err = deserialize_atomic_body(raw).unwrap_err();
            assert_eq!(err.status.as_deref(), Some("400"));
            assert_eq!(pointer_of(&err), Some("/atomic:operations"));
        }
    }

    #[test]
    fn atomic_body_bad_operation_points_at_index() {
        let err =
            deserialize_atomic_body(&body(json!([add_op("a"), {"op":"explode"}]))).unwrap_err();
        assert_eq!(err.status.as_deref(), Some("400"));
        assert_eq!(pointer_of(&err), Some("/atomic:operations/1"));
    }

    #[test]
    fn atomic_body_forward_lid_points_at_index() {
        let update = json!({
            "op":"update",
            "ref":{"type":"people","lid":"x"},
            "data":{"type":"people","lid":"x","attributes":{"name":"Y"}}
        });
        let err = deserialize_atomic_body(&body(json!([update, add_op("x")]))).unwrap_err();
        assert_eq!(err.status.as_deref(), Some("400"));
        assert_eq!(pointer_of(&err), Some("/atomic:operations/0"));
    }
}
