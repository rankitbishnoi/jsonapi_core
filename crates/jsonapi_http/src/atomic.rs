//! Atomic Operations extension helpers: body parsing and operation-scoped
//! error pointers.
//!
//! Available with the `atomic-ops` feature.

use std::borrow::Cow;
use std::collections::HashMap;

use jsonapi_core::atomic::{AtomicOperation, AtomicRequest, OperationRef};
use jsonapi_core::{ApiError, Error, Identity, ResourceIdentifier};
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
/// - A `source` that already has `parameter` or `header` is left alone: it
///   names a query parameter or header, not a place in the body.
/// - Any other member, with no `source` or a `source` without `pointer`, gets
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
        if source.contains_key("parameter") || source.contains_key("header") {
            continue;
        }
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

/// Default cap on the number of operations in one Atomic Operations request,
/// used by [`deserialize_atomic_body`].
pub const DEFAULT_MAX_ATOMIC_OPERATIONS: usize = 100;

/// Parse an Atomic Operations request body, allowing at most
/// [`DEFAULT_MAX_ATOMIC_OPERATIONS`] operations.
///
/// Same as [`deserialize_atomic_body_with_limit`] with the default cap. The
/// whole body is parsed as JSON before the cap is checked, so the adapter's
/// request body-size limit is what bounds parsing cost.
///
/// # Errors
///
/// See [`deserialize_atomic_body_with_limit`].
pub fn deserialize_atomic_body(body: &[u8]) -> Result<AtomicRequest, Box<ApiError>> {
    deserialize_atomic_body_with_limit(body, DEFAULT_MAX_ATOMIC_OPERATIONS)
}

/// Parse an Atomic Operations request body holding at most `max_operations`
/// operations.
///
/// Each operation is deserialized once, in order. An empty
/// `atomic:operations` array is accepted.
///
/// The whole body is first parsed into a JSON value, and only then is the
/// operation count checked, so `max_operations` bounds the typed
/// deserialization work but not the JSON parse. The adapter's request
/// body-size limit is what bounds parsing cost and memory.
///
/// # Errors
///
/// Returns a boxed [`ApiError`]:
///
/// - `413` with `source.pointer` `/atomic:operations` and detail
///   `at most {max_operations} operations per request` when the array holds
///   more than `max_operations` operations. This is checked after the body is
///   parsed as JSON but before any operation is deserialized.
/// - `400` with `source.pointer` `/atomic:operations` for a body that is not
///   JSON, or not an object with an `atomic:operations` array.
/// - `400` with `source.pointer` `/atomic:operations/{i}` for the first
///   operation that fails to deserialize or that
///   [`AtomicRequest::validate_lid_refs`] rejects.
pub fn deserialize_atomic_body_with_limit(
    body: &[u8],
    max_operations: usize,
) -> Result<AtomicRequest, Box<ApiError>> {
    let value: Value = serde_json::from_slice(body)
        .map_err(|e| bad_request(ATOMIC_OPERATIONS_POINTER, e.to_string()))?;

    let Value::Object(mut envelope) = value else {
        return Err(bad_envelope());
    };
    let Some(Value::Array(operations)) = envelope.remove("atomic:operations") else {
        return Err(bad_envelope());
    };

    if operations.len() > max_operations {
        return Err(Box::new(
            with_status(http::StatusCode::PAYLOAD_TOO_LARGE)
                .pointer(ATOMIC_OPERATIONS_POINTER)
                .detail(format!("at most {max_operations} operations per request")),
        ));
    }

    let mut parsed = Vec::with_capacity(operations.len());
    for (index, operation) in operations.into_iter().enumerate() {
        let operation = serde_json::from_value::<AtomicOperation>(operation)
            .map_err(|e| bad_request(operation_pointer(index), e.to_string()))?;
        parsed.push(operation);
    }
    let request = AtomicRequest::new(parsed);

    if let Err(err) = request.validate_lid_refs() {
        let pointer = match &err {
            Error::InvalidAtomicOperation { index, .. } => operation_pointer(*index),
            _ => ATOMIC_OPERATIONS_POINTER.to_string(),
        };
        return Err(Box::new(to_api_error(&err).pointer(pointer)));
    }

    Ok(request)
}

fn bad_envelope() -> Box<ApiError> {
    bad_request(
        ATOMIC_OPERATIONS_POINTER,
        "request body must be an object with an `atomic:operations` array",
    )
}

/// Maps client-local `lid`s to the server ids assigned while executing an
/// Atomic Operations request.
///
/// Entries are keyed by type and `lid`: `("articles", "a")` and
/// `("people", "a")` are different entries. Core's
/// [`AtomicRequest::validate_lid_refs`] also requires a `ref` (and any
/// relationship linkage) to match the `add`'s type, and rejects introducing
/// the same `(type, lid)` twice.
///
/// Record each created resource with [`insert`](Self::insert); later
/// operations then resolve `lid` references with [`resolve`](Self::resolve) or
/// [`resolve_ref`](Self::resolve_ref).
///
/// ```
/// use jsonapi_core::Identity;
/// use jsonapi_core::atomic::OperationRef;
/// use jsonapi_http::atomic::LidMap;
///
/// let mut lids = LidMap::new();
/// lids.insert("articles", "a", "42");
///
/// let target = OperationRef::new("articles", Identity::Lid("a".into()));
/// assert_eq!(lids.resolve_ref(&target).unwrap(), "42");
/// let other = OperationRef::new("people", Identity::Lid("a".into()));
/// assert!(lids.resolve_ref(&other).is_err());
/// ```
#[derive(Debug, Clone, Default)]
pub struct LidMap {
    ids: HashMap<(String, String), String>,
}

impl LidMap {
    /// An empty map.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Record that the resource of `type` with `lid` was assigned `id`. A
    /// later insert of the same `(type, lid)` replaces the earlier one.
    pub fn insert(
        &mut self,
        r#type: impl Into<String>,
        lid: impl Into<String>,
        id: impl Into<String>,
    ) {
        self.ids.insert((r#type.into(), lid.into()), id.into());
    }

    /// The id recorded for `lid` of resource `type`, if any.
    #[must_use]
    pub fn get(&self, r#type: &str, lid: &str) -> Option<&str> {
        self.ids
            .get(&(r#type.to_owned(), lid.to_owned()))
            .map(String::as_str)
    }

    /// Resolve an identifier to a server id: an `id` is returned as is, a
    /// `lid` is looked up.
    ///
    /// # Errors
    ///
    /// A `lid` with no recorded id is a `400` naming the lid, with no
    /// `source.pointer` (the caller knows where the identifier sat).
    pub fn resolve(&self, identifier: &ResourceIdentifier) -> Result<String, Box<ApiError>> {
        self.resolve_identity(&identifier.r#type, &identifier.identity, None)
    }

    /// Like [`resolve`](Self::resolve) for an operation `ref`. The error's
    /// `source.pointer` is `/ref/lid`, relative to the operation, so
    /// [`scope_error_pointers`] turns it into
    /// `/atomic:operations/{i}/ref/lid`.
    ///
    /// # Errors
    ///
    /// A `lid` with no recorded id is a `400` as described above.
    pub fn resolve_ref(&self, target: &OperationRef) -> Result<String, Box<ApiError>> {
        self.resolve_identity(&target.r#type, &target.identity, Some("/ref/lid"))
    }

    fn resolve_identity(
        &self,
        r#type: &str,
        identity: &Identity,
        pointer: Option<&str>,
    ) -> Result<String, Box<ApiError>> {
        if let Some(id) = identity.as_id() {
            return Ok(id.to_owned());
        }
        let lid = identity.as_lid();
        if let Some(id) = lid.and_then(|lid| self.get(r#type, lid)) {
            return Ok(id.to_owned());
        }
        let detail = match lid {
            Some(lid) => format!("unknown `lid` `{lid}`"),
            None => "unknown `lid`".to_owned(),
        };
        let error = with_status(http::StatusCode::BAD_REQUEST).detail(detail);
        Err(Box::new(match pointer {
            Some(p) => error.pointer(p),
            None => error,
        }))
    }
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
            {"source":{"meta":"x"}}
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
        assert_eq!(doc["errors"][1]["source"]["meta"], "x");
    }

    #[test]
    fn scope_leaves_parameter_and_header_sources_alone() {
        let mut doc = json!({"errors":[{"source":{"parameter":"include"}},{"source":{"header":"Accept"}},{}]});
        assert!(scope_error_pointers(&mut doc, 2));
        assert!(doc["errors"][0]["source"].get("pointer").is_none());
        assert!(doc["errors"][1]["source"].get("pointer").is_none());
        assert_eq!(
            doc["errors"][2]["source"]["pointer"],
            "/atomic:operations/2"
        );
    }

    #[test]
    fn lid_map_type_mismatch_is_unknown_lid() {
        let mut m = LidMap::new();
        m.insert("articles", "a", "7");
        assert_eq!(
            m.resolve(&ResourceIdentifier::with_lid("articles", "a"))
                .unwrap(),
            "7"
        );
        let err = m
            .resolve(&ResourceIdentifier::with_lid("people", "a"))
            .unwrap_err();
        assert_eq!(err.status.as_deref(), Some("400"));
        assert_eq!(m.get("people", "a"), None);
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

    fn ops(n: usize) -> Vec<u8> {
        serde_json::to_vec(&json!({"atomic:operations":
            (0..n)
                .map(|i| json!({"op":"remove","ref":{"type":"a","id":i.to_string()}}))
                .collect::<Vec<_>>()}))
        .unwrap()
    }

    #[test]
    fn atomic_operation_limit_boundary() {
        assert!(deserialize_atomic_body_with_limit(&ops(3), 3).is_ok());
        let err = deserialize_atomic_body_with_limit(&ops(4), 3).unwrap_err();
        assert_eq!(err.status.as_deref(), Some("413"));
        assert_eq!(pointer_of(&err), Some("/atomic:operations"));
        assert_eq!(
            err.detail.as_deref(),
            Some("at most 3 operations per request")
        );
        assert!(deserialize_atomic_body_with_limit(&ops(0), 3).is_ok());
    }

    #[test]
    fn operation_cap_fires_before_operations_are_parsed() {
        // Operation 0 is invalid, but the array is over the cap, so the answer
        // is 413 and nothing was parsed.
        let mut body: Value = serde_json::from_slice(&ops(4)).unwrap();
        body["atomic:operations"][0] = json!({"op": "bogus"});
        let err =
            deserialize_atomic_body_with_limit(&serde_json::to_vec(&body).unwrap(), 3).unwrap_err();
        assert_eq!(err.status.as_deref(), Some("413"));
        assert_eq!(pointer_of(&err), Some("/atomic:operations"));
    }

    #[test]
    fn lid_map_keeps_the_same_lid_under_two_types_apart() {
        let mut map = LidMap::new();
        map.insert("articles", "a", "1");
        map.insert("people", "a", "2");
        assert_eq!(map.get("articles", "a"), Some("1"));
        assert_eq!(map.get("people", "a"), Some("2"));
        let article = jsonapi_core::ResourceIdentifier::with_lid("articles", "a");
        let person = jsonapi_core::ResourceIdentifier::with_lid("people", "a");
        assert_eq!(map.resolve(&article).unwrap(), "1");
        assert_eq!(map.resolve(&person).unwrap(), "2");
    }

    #[test]
    fn scope_leaves_a_source_with_parameter_and_pointer_alone() {
        let mut doc = json!({"errors":[{"source":{"parameter":"include","pointer":"/data"}}]});
        let before = doc.clone();
        scope_error_pointers(&mut doc, 1);
        assert_eq!(doc, before);
    }

    #[test]
    fn default_limit_is_100() {
        assert_eq!(DEFAULT_MAX_ATOMIC_OPERATIONS, 100);
        assert!(deserialize_atomic_body(&ops(100)).is_ok());
        let err = deserialize_atomic_body(&ops(101)).unwrap_err();
        assert_eq!(err.status.as_deref(), Some("413"));
    }

    #[test]
    fn lid_map_resolves_id_without_lookup() {
        let map = LidMap::new();
        let ident = jsonapi_core::ResourceIdentifier::new("people", "7");
        assert_eq!(map.resolve(&ident).unwrap(), "7");
    }

    #[test]
    fn lid_map_resolves_known_lid() {
        let mut map = LidMap::new();
        map.insert("people", "a", "42");
        assert_eq!(map.get("people", "a"), Some("42"));
        let ident = jsonapi_core::ResourceIdentifier::with_lid("people", "a");
        assert_eq!(map.resolve(&ident).unwrap(), "42");
    }

    #[test]
    fn lid_map_unknown_lid_is_400_without_pointer() {
        let map = LidMap::new();
        let ident = jsonapi_core::ResourceIdentifier::with_lid("people", "ghost");
        let err = map.resolve(&ident).unwrap_err();
        assert_eq!(err.status.as_deref(), Some("400"));
        assert!(err.detail.as_deref().unwrap().contains("ghost"));
        assert_eq!(pointer_of(&err), None);
    }

    #[test]
    fn lid_map_resolve_ref_unknown_lid_points_at_ref_lid() {
        let map = LidMap::new();
        let target = jsonapi_core::atomic::OperationRef::new(
            "people",
            jsonapi_core::Identity::Lid("ghost".into()),
        );
        let err = map.resolve_ref(&target).unwrap_err();
        assert_eq!(err.status.as_deref(), Some("400"));
        assert!(err.detail.as_deref().unwrap().contains("ghost"));
        assert_eq!(pointer_of(&err), Some("/ref/lid"));

        let known = jsonapi_core::atomic::OperationRef::new(
            "people",
            jsonapi_core::Identity::Id("9".into()),
        );
        assert_eq!(map.resolve_ref(&known).unwrap(), "9");
    }

    #[test]
    fn lid_map_later_insert_replaces() {
        let mut map = LidMap::new();
        map.insert("people", "a", "1");
        map.insert("people", "a", "2");
        assert_eq!(map.get("people", "a"), Some("2"));
    }
}
