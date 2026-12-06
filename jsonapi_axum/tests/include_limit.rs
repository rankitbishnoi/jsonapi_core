//! `IncludeLimitLayer` rejects an over-limit `include` on a router.

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use axum::routing::get;
use serde_json::Value;
use tower::ServiceExt;

use jsonapi_axum::IncludeLimitLayer;

async fn list() -> StatusCode {
    StatusCode::OK
}

async fn get_json(uri: &str) -> (StatusCode, Value) {
    let app = Router::new()
        .route("/articles", get(list))
        .layer(IncludeLimitLayer::new());
    let response = app
        .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, json)
}

#[tokio::test]
async fn include_limit_layer_rejects_on_router() {
    let (status, json) = get_json("/articles?include=a.b.c.d").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(json["errors"][0]["source"]["parameter"], "include");

    let (status, _) = get_json("/articles?include=a.b.c").await;
    assert_eq!(status, StatusCode::OK);
}
