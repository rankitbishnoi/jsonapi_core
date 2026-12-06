//! `Vary: Accept` and opt-in negotiated profile stamping through real responders.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use axum::routing::get;
use tower::ServiceExt;

use jsonapi_axum::{JsonApiLayer, JsonApiMediaType, JsonApiResponse, RelationshipResponse};
use jsonapi_core::{Document, RelationshipData, Resource};

const PROFILE: &str = "https://example.com/profile";

fn document() -> Document<Resource> {
    serde_json::from_str(r#"{"data":{"type":"articles","id":"1"}}"#).unwrap()
}

async fn implicit() -> JsonApiResponse<Resource> {
    JsonApiResponse::new(document())
}

async fn explicit() -> JsonApiResponse<Resource> {
    JsonApiResponse::new(document()).media_type(JsonApiMediaType::plain())
}

async fn relationship() -> RelationshipResponse {
    RelationshipResponse::new(RelationshipData::ToOne(None))
}

async fn explicit_relationship() -> RelationshipResponse {
    RelationshipResponse::new(RelationshipData::ToOne(None)).media_type(JsonApiMediaType::plain())
}

fn app() -> Router {
    Router::new()
        .route("/implicit", get(implicit))
        .route("/explicit", get(explicit))
        .route("/rel", get(relationship))
        .route("/rel-explicit", get(explicit_relationship))
        .layer(
            JsonApiLayer::new()
                .profile([PROFILE])
                .stamp_negotiated_profiles(),
        )
}

async fn content_type(uri: &str) -> (StatusCode, String, Vec<String>) {
    let accept = format!("application/vnd.api+json; profile=\"{PROFILE}\"");
    let request = Request::builder()
        .uri(uri)
        .header(header::ACCEPT, accept)
        .body(Body::empty())
        .unwrap();
    let response = app().oneshot(request).await.unwrap();
    let ct = response.headers()[header::CONTENT_TYPE]
        .to_str()
        .unwrap()
        .to_string();
    let vary = response
        .headers()
        .get_all(header::VARY)
        .iter()
        .map(|v| v.to_str().unwrap().to_string())
        .collect();
    (response.status(), ct, vary)
}

#[tokio::test]
async fn implicit_media_type_is_stamped() {
    let (status, ct, vary) = content_type("/implicit").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        ct,
        format!("application/vnd.api+json; profile=\"{PROFILE}\"")
    );
    assert_eq!(vary, ["Accept"]);
}

#[tokio::test]
async fn explicit_media_type_is_not_stamped() {
    let (_, ct, vary) = content_type("/explicit").await;
    assert_eq!(ct, "application/vnd.api+json");
    assert_eq!(vary, ["Accept"]);
}

#[tokio::test]
async fn relationship_response_stamping_respects_explicit() {
    let (_, stamped, _) = content_type("/rel").await;
    assert!(stamped.contains("profile="), "{stamped}");
    let (_, plain, _) = content_type("/rel-explicit").await;
    assert_eq!(plain, "application/vnd.api+json");
}

#[test]
fn unsupported_accept_ext_is_406() {
    pollster::block_on(async {
        let request = Request::builder()
            .uri("/implicit")
            .header(
                header::ACCEPT,
                "application/vnd.api+json; ext=\"https://example.com/ext/unknown\"",
            )
            .body(Body::empty())
            .unwrap();
        let response = app().oneshot(request).await.unwrap();

        assert_eq!(response.status(), StatusCode::NOT_ACCEPTABLE);
        assert_eq!(
            response.headers()[header::CONTENT_TYPE],
            "application/vnd.api+json"
        );
    });
}
