//! Unknown query parameters are rejected by the JSON:API extractors (using the
//! allowlist the guard layers merge onto the request), and by the guard layers
//! themselves only when `reject_unknown_query_params()` is set.

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use axum::routing::{get, patch, post};
use tower::ServiceExt;

use jsonapi_axum::{
    AcceptLayer, ContentTypeLayer, JsonApi, JsonApiLayer, JsonApiQuery, JsonApiToMany,
    QueryNamesChecked,
};
use serde_json::{Value, json};

async fn list(JsonApiQuery(_query): JsonApiQuery) -> StatusCode {
    StatusCode::OK
}

async fn health() -> StatusCode {
    StatusCode::OK
}

#[derive(Debug, Clone, jsonapi_core::JsonApi)]
#[jsonapi(type = "articles")]
struct Article {
    #[jsonapi(id)]
    id: Option<String>,
    #[allow(dead_code)]
    title: String,
}

async fn create(JsonApi(_doc): JsonApi<Article>) -> StatusCode {
    StatusCode::CREATED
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
async fn allowlisted_bare_page_reaches_handler() {
    let router = app().layer(JsonApiLayer::new().allow_query_params(["page"]));
    let (status, _) = get_status(router, "/articles?page=2").await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn default_layer_leaves_route_without_extractor_alone() {
    let router = app().layer(JsonApiLayer::new());
    let (status, _) = get_status(router, "/health?foo=1").await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn default_layer_extractor_still_rejects_unknown() {
    let router = app().layer(JsonApiLayer::new());
    let (status, json) = get_status(router, "/articles?foo=1").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(json["errors"][0]["source"]["parameter"], "foo");
}

#[tokio::test]
async fn enforcing_layer_rejects_unknown_on_route_without_extractor() {
    let router = app().layer(JsonApiLayer::new().reject_unknown_query_params());
    let request = Request::builder()
        .uri("/health?foo=1")
        .body(Body::empty())
        .unwrap();
    let response = router.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(response.headers()[header::VARY], "Accept");
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let json: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(json["errors"][0]["source"]["parameter"], "foo");
}

#[tokio::test]
async fn every_layer_has_reject_unknown_query_params() {
    let router = app().layer(AcceptLayer::new().reject_unknown_query_params());
    let (status, _) = get_status(router, "/health?foo=1").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let router = app().layer(ContentTypeLayer::new().reject_unknown_query_params());
    let (status, _) = get_status(router, "/health?foo=1").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn route_level_inner_allowlist_works_under_default_outer_layer() {
    let inner = Router::new()
        .route("/articles", get(list))
        .route_layer(JsonApiLayer::new().allow_query_params(["q"]));
    let router = Router::new().nest("/v1", inner).layer(JsonApiLayer::new());
    let (status, _) = get_status(router.clone(), "/v1/articles?q=x").await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = get_status(router, "/v1/articles?foo=1").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn route_outside_layer_without_extractor_unaffected() {
    let router = Router::new()
        .route("/articles", get(list))
        .layer(JsonApiLayer::new())
        .route("/health", get(health));
    let (status, _) = get_status(router.clone(), "/health?foo=1").await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = get_status(router, "/articles?foo=1").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn accept_and_content_type_layers_allow_query_params() {
    let router = app().layer(AcceptLayer::new().allow_query_params(["foo"]));
    let (status, _) = get_status(router, "/articles?foo=1").await;
    assert_eq!(status, StatusCode::OK);
    let router = app().layer(ContentTypeLayer::new().allow_query_params(["foo"]));
    let (status, _) = get_status(router, "/articles?foo=1").await;
    assert_eq!(status, StatusCode::OK);
}

/// Outer layer allows `outer`; an inner sub-router's layer allows `inner`.
fn nested(outer: &[&str], inner: &[&str]) -> Router {
    nested_with(JsonApiLayer::new(), outer, inner)
}

/// Like [`nested`], with the outer layer starting from `outer_layer`.
fn nested_with(outer_layer: JsonApiLayer, outer: &[&str], inner: &[&str]) -> Router {
    let inner_router = Router::new()
        .route("/articles", get(list))
        .route("/health", get(health))
        .layer(JsonApiLayer::new().allow_query_params(inner.iter().copied()));
    Router::new()
        .nest("/v1", inner_router)
        .layer(outer_layer.allow_query_params(outer.iter().copied()))
}

#[tokio::test]
async fn nested_inner_layer_keeps_outer_allowlist() {
    let (status, _) = get_status(nested(&["debug"], &["dryrun"]), "/v1/articles?debug=1").await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = get_status(nested(&["debug"], &["dryrun"]), "/v1/health?debug=1").await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn nested_name_allowed_only_by_inner_layer_passes_by_default() {
    let (status, _) = get_status(nested(&["debug"], &["dryrun"]), "/v1/articles?dryrun=1").await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn nested_name_allowed_only_by_inner_layer_is_rejected_by_enforcing_outer() {
    let router = nested_with(
        JsonApiLayer::new().reject_unknown_query_params(),
        &["debug"],
        &["dryrun"],
    );
    let (status, json) = get_status(router, "/v1/articles?dryrun=1").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(json["errors"][0]["source"]["parameter"], "dryrun");
}

#[tokio::test]
async fn nested_layers_listing_name_on_outer_merge() {
    let (status, _) = get_status(
        nested(&["debug", "dryrun"], &["dryrun"]),
        "/v1/articles?debug=1&dryrun=1",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn extractor_skips_check_when_layer_marked_request() {
    // No guard layer, but the marker says this exact query was checked.
    let router = app().layer(axum::Extension(QueryNamesChecked::new(Some("foo=1"))));
    let (status, _) = get_status(router, "/articles?foo=1").await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn extractor_rechecks_when_marker_is_for_another_query() {
    let router = app().layer(axum::Extension(QueryNamesChecked::new(Some("sort=x"))));
    let (status, json) = get_status(router, "/articles?bogus=1").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(json["errors"][0]["source"]["parameter"], "bogus");
}

#[tokio::test]
async fn body_extractor_checks_content_type_before_query_names() {
    let router = Router::new().route("/articles", post(create));
    let request = Request::builder()
        .method("POST")
        .uri("/articles?foo=1")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({"data": {"type": "articles", "attributes": {"title": "x"}}}).to_string(),
        ))
        .unwrap();
    let response = router.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
}

#[tokio::test]
async fn relationship_extractor_checks_content_type_before_query_names() {
    let request = Request::builder()
        .method("PATCH")
        .uri("/articles/1/relationships/tags?foo=1")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(json!({"data": []}).to_string()))
        .unwrap();
    let response = app().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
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
