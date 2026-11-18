//! Unknown query parameters are rejected by the JSON:API extractors.

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use axum::routing::{get, patch};
use tower::ServiceExt;

use jsonapi_axum::{JsonApiLayer, JsonApiQuery, JsonApiToMany};
use serde_json::{Value, json};

async fn list(JsonApiQuery(_query): JsonApiQuery) -> StatusCode {
    StatusCode::OK
}

async fn health() -> StatusCode {
    StatusCode::OK
}

async fn replace_tags(_incoming: JsonApiToMany) -> StatusCode {
    StatusCode::OK
}

fn app() -> Router {
    Router::new()
        .route("/articles", get(list))
        .route("/health", get(health))
        .route("/articles/{id}/relationships/tags", patch(replace_tags))
}

async fn get_status(router: Router, uri: &str) -> (StatusCode, Value) {
    let request = Request::builder().uri(uri).body(Body::empty()).unwrap();
    let response = router.oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

#[tokio::test]
async fn json_api_query_rejects_unknown() {
    let (status, json) = get_status(app(), "/articles?foo=1").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(json["errors"][0]["source"]["parameter"], "foo");
}

#[tokio::test]
async fn layer_allowlist_permits() {
    let router = app().layer(JsonApiLayer::new().allow_query_params(["foo"]));
    let (status, _) = get_status(router, "/articles?foo=1").await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn route_without_extractor_unaffected() {
    let router = app().layer(JsonApiLayer::new());
    let (status, _) = get_status(router, "/health?foo=1").await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn to_many_extractor_rejects_unknown() {
    let request = Request::builder()
        .method("PATCH")
        .uri("/articles/1/relationships/tags?foo=1")
        .header(header::CONTENT_TYPE, "application/vnd.api+json")
        .body(Body::from(json!({"data": []}).to_string()))
        .unwrap();
    let response = app().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn layer_without_allowlist_keeps_outer_allowlist() {
    let router =
        app()
            .layer(JsonApiLayer::new())
            .layer(axum::Extension(jsonapi_http::AllowedQueryParams(vec![
                "foo".into(),
            ])));
    let (status, _) = get_status(router, "/articles?foo=1").await;
    assert_eq!(status, StatusCode::OK);
}
