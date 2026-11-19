//! `JsonApiValidated<T>`: body extraction plus `validator` rules, with pointers.

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use axum::routing::post;
use jsonapi_axum::JsonApiValidated;
use serde_json::Value;
use tower::ServiceExt;
use validator::Validate;

const JSON_API: &str = "application/vnd.api+json";

#[derive(Debug, Clone, jsonapi_core::JsonApi, Validate)]
#[jsonapi(type = "notes")]
struct Note {
    #[jsonapi(id)]
    id: String,
    #[validate(length(min = 1))]
    title: String,
}

async fn handler(_doc: JsonApiValidated<Note>) -> StatusCode {
    StatusCode::OK
}

async fn send(content_type: &str, body: &str) -> (StatusCode, Value) {
    let request = Request::builder()
        .method("POST")
        .uri("/notes")
        .header(header::CONTENT_TYPE, content_type)
        .body(Body::from(body.to_owned()))
        .unwrap();
    let response = Router::new()
        .route("/notes", post(handler))
        .oneshot(request)
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

#[tokio::test]
async fn valid_single_passes() {
    let body = r#"{"data":{"type":"notes","id":"1","attributes":{"title":"hi"}}}"#;
    let (status, _) = send(JSON_API, body).await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn invalid_single_is_422_with_pointer() {
    let body = r#"{"data":{"type":"notes","id":"1","attributes":{"title":""}}}"#;
    let (status, json) = send(JSON_API, body).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        json["errors"][0]["source"]["pointer"],
        "/data/attributes/title"
    );
}

#[tokio::test]
async fn invalid_collection_indexes_pointer() {
    let body = r#"{"data":[
        {"type":"notes","id":"1","attributes":{"title":"ok"}},
        {"type":"notes","id":"2","attributes":{"title":""}}]}"#;
    let (status, json) = send(JSON_API, body).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(json["errors"].as_array().unwrap().len(), 1);
    assert_eq!(
        json["errors"][0]["source"]["pointer"],
        "/data/1/attributes/title"
    );
}

#[tokio::test]
async fn failures_across_primaries_share_one_document() {
    let body = r#"{"data":[
        {"type":"notes","id":"1","attributes":{"title":""}},
        {"type":"notes","id":"2","attributes":{"title":""}}]}"#;
    let (_, json) = send(JSON_API, body).await;
    assert_eq!(json["errors"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn bad_content_type_still_415() {
    let body = r#"{"data":{"type":"notes","id":"1","attributes":{"title":"hi"}}}"#;
    let (status, _) = send("application/json", body).await;
    assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
}

#[derive(Debug, Clone, jsonapi_core::JsonApi, Validate)]
#[jsonapi(type = "posts", case = "camelCase")]
struct Post {
    #[jsonapi(id)]
    id: String,
    #[validate(length(min = 1))]
    created_at: String,
    #[jsonapi(relationship)]
    #[validate(custom(function = "reject_relationship"))]
    best_friend: jsonapi_core::Relationship<Note>,
}

fn reject_relationship(
    _: &jsonapi_core::Relationship<Note>,
) -> Result<(), validator::ValidationError> {
    Err(validator::ValidationError::new("bad_rel"))
}

async fn post_handler(_doc: JsonApiValidated<Post>) -> StatusCode {
    StatusCode::OK
}

#[tokio::test]
async fn pointers_use_wire_names_and_relationships_section() {
    let body = r#"{"data":{"type":"posts","id":"1",
        "attributes":{"createdAt":""},
        "relationships":{"bestFriend":{"data":{"type":"notes","id":"2"}}}}}"#;
    let request = Request::builder()
        .method("POST")
        .uri("/posts")
        .header(header::CONTENT_TYPE, JSON_API)
        .body(Body::from(body.to_owned()))
        .unwrap();
    let response = Router::new()
        .route("/posts", post(post_handler))
        .oneshot(request)
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let json: Value = serde_json::from_slice(&bytes).unwrap();
    let pointers: Vec<&str> = json["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["source"]["pointer"].as_str().unwrap())
        .collect();
    assert!(
        pointers.contains(&"/data/attributes/createdAt"),
        "{pointers:?}"
    );
    assert!(
        pointers.contains(&"/data/relationships/bestFriend"),
        "{pointers:?}"
    );
}
