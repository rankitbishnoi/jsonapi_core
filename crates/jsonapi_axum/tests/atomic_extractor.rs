//! `JsonApiAtomic` extractor and `JsonApiError::at_operation`.
#![cfg(feature = "atomic-ops")]

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::DefaultBodyLimit;
use axum::http::{Request, StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::post;
use tower::ServiceExt;

use jsonapi_axum::{JsonApiAtomic, JsonApiError, LidMap};
use jsonapi_core::{Identity, OperationRef};
use serde_json::{Value, json};

const ATOMIC: &str = r#"application/vnd.api+json; ext="https://jsonapi.org/ext/atomic""#;

async fn ops(JsonApiAtomic(request): JsonApiAtomic) -> String {
    request.operations.len().to_string()
}

fn router() -> Router {
    Router::new().route("/ops", post(ops))
}

fn valid_body() -> String {
    json!({"atomic:operations": [
        {"op": "add", "data": {"type": "people", "attributes": {"name": "A"}}}
    ]})
    .to_string()
}

async fn send(
    router: Router,
    uri: &str,
    content_type: &str,
    body: String,
) -> (StatusCode, Value, String) {
    let response = router
        .oneshot(
            Request::post(uri)
                .header(header::CONTENT_TYPE, content_type)
                .body(Body::from(body))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, json, text)
}

fn pointer(doc: &Value) -> &str {
    doc["errors"][0]["source"]["pointer"].as_str().unwrap()
}

#[tokio::test]
async fn atomic_extractor_accepts_atomic_content_type() {
    let (status, _, text) = send(router(), "/ops", ATOMIC, valid_body()).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(text, "1");
}

#[tokio::test]
async fn atomic_extractor_accepts_atomic_ext_with_profile() {
    let ct = r#"application/vnd.api+json; ext="https://jsonapi.org/ext/atomic"; profile="https://example.com/p""#;
    let (status, _, _) = send(router(), "/ops", ct, valid_body()).await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn atomic_extractor_rejects_plain_json_api_with_415() {
    let (status, doc, text) =
        send(router(), "/ops", "application/vnd.api+json", valid_body()).await;
    assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
    assert_eq!(doc["errors"][0]["status"], "415");
    assert!(text.contains("https://jsonapi.org/ext/atomic"), "{text}");
}

#[tokio::test]
async fn atomic_extractor_accepts_unquoted_atomic_ext() {
    // Intentional leniency: an unquoted ext value is accepted although the
    // spec requires a quoted string.
    let ct = "application/vnd.api+json; ext=https://jsonapi.org/ext/atomic";
    let (status, _, text) = send(router(), "/ops", ct, valid_body()).await;
    assert_eq!(status, StatusCode::OK, "{text}");
}

#[tokio::test]
async fn atomic_extractor_rejects_atomic_with_unsupported_ext_415() {
    let ct = r#"application/vnd.api+json; ext="https://example.com/other https://jsonapi.org/ext/atomic""#;
    let (status, doc, text) = send(router(), "/ops", ct, valid_body()).await;
    assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE, "{text}");
    assert_eq!(doc["errors"][0]["status"], "415");
}

#[tokio::test]
async fn atomic_extractor_missing_content_type_is_415_expecting_atomic() {
    let response = router()
        .oneshot(
            Request::post("/ops")
                .body(Body::from(valid_body()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let text = String::from_utf8_lossy(&bytes);
    assert!(text.contains("https://jsonapi.org/ext/atomic"), "{text}");
}

#[tokio::test]
async fn atomic_extractor_rejects_other_ext_with_415() {
    let ct = r#"application/vnd.api+json; ext="https://example.com/other""#;
    let (status, doc, text) = send(router(), "/ops", ct, valid_body()).await;
    assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
    assert_eq!(doc["errors"][0]["status"], "415");
    assert!(text.contains("https://jsonapi.org/ext/atomic"), "{text}");
}

#[tokio::test]
async fn atomic_extractor_bad_operation_is_400_at_index() {
    let body = json!({"atomic:operations": [
        {"op": "add", "data": {"type": "people", "attributes": {"name": "A"}}},
        {"op": "bogus"}
    ]})
    .to_string();
    let (status, doc, _) = send(router(), "/ops", ATOMIC, body).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(pointer(&doc), "/atomic:operations/1");
}

#[tokio::test]
async fn atomic_extractor_unknown_query_param_is_400() {
    let (status, doc, _) = send(router(), "/ops?foo=1", ATOMIC, valid_body()).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(doc["errors"][0]["source"]["parameter"], "foo");
}

#[tokio::test]
async fn atomic_extractor_body_limit_is_413() {
    let app = router().layer(DefaultBodyLimit::max(8));
    let (status, _, _) = send(app, "/ops", ATOMIC, valid_body()).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
}

async fn body_of(error: JsonApiError) -> (StatusCode, Value) {
    let response = error.into_response();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

#[tokio::test]
async fn at_operation_prefixes_pointer_and_keeps_status() {
    let error =
        JsonApiError::unprocessable_with_pointer("/data/attributes/name", "bad").at_operation(3);
    let (status, doc) = body_of(error).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(pointer(&doc), "/atomic:operations/3/data/attributes/name");
}

#[tokio::test]
async fn at_operation_twice_does_not_double_prefix() {
    let error = JsonApiError::unprocessable_with_pointer("/data/attributes/name", "bad")
        .at_operation(3)
        .at_operation(3);
    let (_, doc) = body_of(error).await;
    assert_eq!(pointer(&doc), "/atomic:operations/3/data/attributes/name");
}

#[tokio::test]
async fn lid_map_ref_error_scoped_by_at_operation() {
    let op_ref = OperationRef::new("people", Identity::Lid("nope".into()));
    let error = LidMap::new().resolve_ref(&op_ref).unwrap_err();
    let (status, doc) = body_of(JsonApiError::from(error).at_operation(2)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(pointer(&doc), "/atomic:operations/2/ref/lid");
}

#[tokio::test]
async fn plain_json_content_type_415_names_atomic_type() {
    let (status, doc, _) = send(router(), "/ops", "application/json", valid_body()).await;
    assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
    let detail = doc["errors"][0]["detail"].as_str().unwrap();
    assert!(
        detail.contains(r#"ext="https://jsonapi.org/ext/atomic""#),
        "{detail}"
    );
}

async fn capped_ops(JsonApiAtomic(request): JsonApiAtomic<2>) -> String {
    request.operations.len().to_string()
}

fn remove_ops(n: usize) -> String {
    json!({"atomic:operations": (0..n)
        .map(|i| json!({"op": "remove", "ref": {"type": "people", "id": i.to_string()}}))
        .collect::<Vec<_>>()})
    .to_string()
}

#[tokio::test]
async fn route_level_operation_cap() {
    let app = Router::new().route("/ops", post(capped_ops));
    let (status, _, text) = send(app.clone(), "/ops", ATOMIC, remove_ops(2)).await;
    assert_eq!(status, StatusCode::OK, "{text}");
    let (status, doc, _) = send(app, "/ops", ATOMIC, remove_ops(3)).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(pointer(&doc), "/atomic:operations");
}

#[tokio::test]
async fn default_operation_cap_is_100() {
    let (status, _, text) = send(router(), "/ops", ATOMIC, remove_ops(100)).await;
    assert_eq!(status, StatusCode::OK, "{text}");
    let (status, _, _) = send(router(), "/ops", ATOMIC, remove_ops(101)).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
}

/// A malformed or non-UTF-8 `Content-Type` is a 400 parse error from both
/// `JsonApi<T>` and `JsonApiAtomic`; only a well-formed wrong media type is 415.
#[tokio::test]
async fn malformed_content_type_matches_json_api_extractor() {
    async fn plain(_doc: jsonapi_axum::JsonApi<jsonapi_core::Resource>) -> StatusCode {
        StatusCode::OK
    }
    let both = || {
        Router::new()
            .route("/ops", post(ops))
            .route("/plain", post(plain))
    };
    let send_raw = |uri: &'static str, value: header::HeaderValue| async move {
        let response = both()
            .oneshot(
                Request::post(uri)
                    .header(header::CONTENT_TYPE, value)
                    .body(Body::from(valid_body()))
                    .unwrap(),
            )
            .await
            .unwrap();
        response.status()
    };
    for value in [
        header::HeaderValue::from_static("application/vnd.api+json; ext=\"unterminated"),
        header::HeaderValue::from_bytes(b"application/vnd.api+json; ext=\"\xff\"").unwrap(),
    ] {
        let plain_status = send_raw("/plain", value.clone()).await;
        let atomic_status = send_raw("/ops", value.clone()).await;
        assert_eq!(plain_status, StatusCode::BAD_REQUEST, "{value:?}");
        assert_eq!(atomic_status, plain_status, "{value:?}");
    }
}

/// Create a resource by `lid`, then link it to an existing resource through a
/// relationship `add` whose linkage names that `lid`. The linkage `lid` is a
/// reference to the earlier `add`, not a second introduction.
#[tokio::test]
async fn relationship_add_referencing_earlier_lid_reaches_handler() {
    let body = json!({"atomic:operations": [
        {"op": "add", "data": {"type": "people", "lid": "p1", "attributes": {"name": "A"}}},
        {"op": "add",
         "ref": {"type": "articles", "id": "1", "relationship": "authors"},
         "data": [{"type": "people", "lid": "p1"}]}
    ]})
    .to_string();
    let (status, _, text) = send(router(), "/ops", ATOMIC, body).await;
    assert_eq!(status, StatusCode::OK, "{text}");
    assert_eq!(text, "2");
}

/// A relationship `add` whose linkage names a `lid` no earlier operation
/// introduced is rejected at that operation's index.
#[tokio::test]
async fn relationship_add_referencing_unknown_lid_is_400_at_index() {
    let body = json!({"atomic:operations": [
        {"op": "add", "data": {"type": "people", "lid": "p1", "attributes": {"name": "A"}}},
        {"op": "add",
         "ref": {"type": "articles", "id": "1", "relationship": "authors"},
         "data": [{"type": "people", "lid": "nope"}]}
    ]})
    .to_string();
    let (status, doc, text) = send(router(), "/ops", ATOMIC, body).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{text}");
    assert_eq!(pointer(&doc), "/atomic:operations/1", "{text}");
}
