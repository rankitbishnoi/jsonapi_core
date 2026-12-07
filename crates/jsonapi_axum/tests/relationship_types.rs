//! Relationship linkage type checks (`ids_of` / `id_of`) through the
//! `jsonapi_axum` extractors, driven with `oneshot`.

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use axum::routing::patch;
use tower::ServiceExt;

use jsonapi_axum::{JsonApiError, JsonApiToMany, JsonApiToOne};
use serde_json::{Value, json};

const JSON_API: &str = "application/vnd.api+json";

async fn replace_tags(incoming: JsonApiToMany) -> Result<String, JsonApiError> {
    Ok(incoming.ids_of("tags")?.len().to_string())
}

async fn set_author(incoming: JsonApiToOne) -> Result<String, JsonApiError> {
    Ok(format!("{:?}", incoming.id_of("authors")?))
}

fn app() -> Router {
    Router::new()
        .route("/articles/{id}/relationships/tags", patch(replace_tags))
        .route("/articles/{id}/relationships/author", patch(set_author))
}

async fn send(uri: &str, body: Value) -> (StatusCode, Vec<u8>) {
    let request = Request::builder()
        .method("PATCH")
        .uri(uri)
        .header(header::CONTENT_TYPE, JSON_API)
        .body(Body::from(body.to_string()))
        .unwrap();
    let response = app().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, bytes.to_vec())
}

#[tokio::test]
async fn to_many_wrong_type_is_409() {
    let (status, bytes) = send(
        "/articles/1/relationships/tags",
        json!({"data": [{"type": "authors", "id": "1"}]}),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    let json: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(json["errors"][0]["source"]["pointer"], "/data/0/type");
}

#[tokio::test]
async fn to_many_empty_clears() {
    let (status, bytes) = send("/articles/1/relationships/tags", json!({"data": []})).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(bytes, b"0");
}

#[tokio::test]
async fn to_one_null_is_none() {
    let (status, bytes) = send("/articles/1/relationships/author", json!({"data": null})).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(bytes, b"None");
}

#[tokio::test]
async fn to_one_wrong_type_is_409() {
    let (status, bytes) = send(
        "/articles/1/relationships/author",
        json!({"data": {"type": "tags", "id": "1"}}),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    let json: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(json["errors"][0]["source"]["pointer"], "/data/type");
}
