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

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, Validate)]
struct Address {
    #[validate(length(min = 1))]
    city: String,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, Validate)]
struct Tag {
    #[validate(length(min = 1))]
    label: String,
}

fn schema_check(profile: &Profile) -> Result<(), validator::ValidationError> {
    if profile.nick == "taken" {
        Err(validator::ValidationError::new("nick_taken"))
    } else {
        Ok(())
    }
}

#[derive(Debug, Clone, jsonapi_core::JsonApi, Validate)]
#[jsonapi(type = "profiles", case = "camelCase")]
#[validate(schema(function = "schema_check"))]
struct Profile {
    #[jsonapi(id)]
    id: String,
    nick: String,
    #[validate(nested)]
    home_address: Address,
    #[validate(nested)]
    tags: Vec<Tag>,
}

async fn profile_handler(_doc: JsonApiValidated<Profile>) -> StatusCode {
    StatusCode::OK
}

async fn send_profile(body: &str) -> (StatusCode, Value) {
    let request = Request::builder()
        .method("POST")
        .uri("/profiles")
        .header(header::CONTENT_TYPE, JSON_API)
        .body(Body::from(body.to_owned()))
        .unwrap();
    let response = Router::new()
        .route("/profiles", post(profile_handler))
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

fn pointers(json: &Value) -> Vec<&str> {
    json["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["source"]["pointer"].as_str().unwrap())
        .collect()
}

#[tokio::test]
async fn nested_struct_violation_is_422_with_nested_pointer() {
    let body = r#"{"data":{"type":"profiles","id":"1","attributes":{
        "nick":"ok","homeAddress":{"city":""},"tags":[{"label":"x"}]}}}"#;
    let (status, json) = send_profile(body).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(pointers(&json), ["/data/attributes/homeAddress/city"]);
}

#[tokio::test]
async fn nested_list_item_violation_includes_index() {
    let body = r#"{"data":{"type":"profiles","id":"1","attributes":{
        "nick":"ok","homeAddress":{"city":"c"},"tags":[{"label":"x"},{"label":""}]}}}"#;
    let (status, json) = send_profile(body).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(pointers(&json), ["/data/attributes/tags/1/label"]);
}

#[tokio::test]
async fn schema_level_error_points_at_the_resource() {
    let body = r#"{"data":{"type":"profiles","id":"1","attributes":{
        "nick":"taken","homeAddress":{"city":"c"},"tags":[]}}}"#;
    let (status, json) = send_profile(body).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(pointers(&json), ["/data"]);
    assert_eq!(json["errors"][0]["code"], "nick_taken");
}

#[tokio::test]
async fn schema_level_error_in_collection_points_at_the_item() {
    let body = r#"{"data":[
        {"type":"profiles","id":"1","attributes":{"nick":"ok","homeAddress":{"city":"c"},"tags":[]}},
        {"type":"profiles","id":"2","attributes":{"nick":"taken","homeAddress":{"city":"c"},"tags":[]}}]}"#;
    let (status, json) = send_profile(body).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(pointers(&json), ["/data/1"]);
}

/// `validate()` fails with an error that maps to no pointer (an empty nested
/// container); the extractor must still reject with 422 at the resource.
#[derive(Debug, Clone, jsonapi_core::JsonApi)]
#[jsonapi(type = "opaque")]
struct Opaque {
    #[jsonapi(id)]
    id: String,
    title: String,
}

impl Validate for Opaque {
    fn validate(&self) -> Result<(), validator::ValidationErrors> {
        let mut errors = validator::ValidationErrors::new();
        errors.errors_mut().insert(
            "title".into(),
            validator::ValidationErrorsKind::Struct(Box::new(validator::ValidationErrors::new())),
        );
        Err(errors)
    }
}

async fn opaque_handler(_doc: JsonApiValidated<Opaque>) -> StatusCode {
    StatusCode::OK
}

#[tokio::test]
async fn failed_validate_with_no_mapped_errors_is_never_ok() {
    let request = Request::builder()
        .method("POST")
        .uri("/opaque")
        .header(header::CONTENT_TYPE, JSON_API)
        .body(Body::from(
            r#"{"data":{"type":"opaque","id":"1","attributes":{"title":"t"}}}"#,
        ))
        .unwrap();
    let response = Router::new()
        .route("/opaque", post(opaque_handler))
        .oneshot(request)
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let json: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(pointers(&json), ["/data"]);
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, Validate)]
#[serde(rename_all = "camelCase")]
struct PersonAddress {
    #[validate(length(min = 5))]
    zip_code: String,
    #[validate(required)]
    street_name: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, Validate)]
struct Contact {
    #[validate(length(min = 3))]
    r#type: String,
}

#[derive(Debug, Clone, jsonapi_core::JsonApi, Validate)]
#[jsonapi(type = "people", case = "camelCase")]
struct Person {
    #[jsonapi(id)]
    id: String,
    #[validate(nested)]
    home_address: PersonAddress,
    #[validate(nested)]
    contacts: Vec<Contact>,
}

async fn person_handler(_doc: JsonApiValidated<Person>) -> StatusCode {
    StatusCode::OK
}

async fn post_person(mut attributes: Value) -> (StatusCode, Value) {
    if attributes.get("contacts").is_none() {
        attributes["contacts"] = serde_json::json!([]);
    }
    let body = serde_json::json!({
        "data": {"type": "people", "id": "1", "attributes": attributes}
    });
    let request = Request::builder()
        .method("POST")
        .uri("/people")
        .header(header::CONTENT_TYPE, JSON_API)
        .body(Body::from(body.to_string()))
        .unwrap();
    let response = Router::new()
        .route("/people", post(person_handler))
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
async fn nested_pointer_uses_wire_name() {
    let (status, json) = post_person(serde_json::json!({
        "homeAddress": {"zipCode": "1", "streetName": "x"}
    }))
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(pointers(&json), ["/data/attributes/homeAddress/zipCode"]);
}

#[tokio::test]
async fn nested_pointer_falls_back_and_prefers_exact_key() {
    // `street_name` is absent from the body: fall back to the Rust name.
    let (status, json) = post_person(serde_json::json!({
        "homeAddress": {"zipCode": "12345"}
    }))
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        pointers(&json),
        ["/data/attributes/homeAddress/street_name"]
    );

    // Both spellings present: the exact Rust name wins.
    let (_, json) = post_person(serde_json::json!({
        "homeAddress": {"zip_code": "1", "zipCode": "1"}
    }))
    .await;
    assert!(
        pointers(&json).contains(&"/data/attributes/homeAddress/zip_code"),
        "{:?}",
        pointers(&json)
    );
}

#[tokio::test]
async fn nested_list_pointer_uses_unraw_wire_name() {
    let (status, json) = post_person(serde_json::json!({
        "homeAddress": {"zipCode": "12345", "streetName": "x"},
        "contacts": [{"type": "email"}, {"type": "x"}]
    }))
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(pointers(&json), ["/data/attributes/contacts/1/type"]);
}

#[tokio::test]
async fn collection_nested_pointer_uses_wire_name_per_item() {
    let body = r#"{"data":[
        {"type":"people","id":"1","attributes":{"homeAddress":{"zipCode":"12345","streetName":"x"},"contacts":[]}},
        {"type":"people","id":"2","attributes":{"homeAddress":{"zipCode":"1","streetName":"x"},"contacts":[]}}]}"#;
    let request = Request::builder()
        .method("POST")
        .uri("/people")
        .header(header::CONTENT_TYPE, JSON_API)
        .body(Body::from(body))
        .unwrap();
    let response = Router::new()
        .route("/people", post(person_handler))
        .oneshot(request)
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let json: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(pointers(&json), ["/data/1/attributes/homeAddress/zipCode"]);
}
