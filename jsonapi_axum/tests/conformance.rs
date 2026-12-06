//! The conformance kit against a compliant and a non-compliant router.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{get, patch};
use jsonapi_axum::testing::{Check, ConformanceCheck};
use jsonapi_axum::{
    JsonApi, JsonApiError, JsonApiLayer, JsonApiQuery, NormalizeErrorsLayer, not_found,
};
use serde_json::json;

#[derive(Debug, Clone, jsonapi_core::JsonApi)]
#[jsonapi(type = "articles")]
struct Article {
    #[jsonapi(id)]
    id: String,
    title: String,
}

#[derive(Debug, Clone, jsonapi_core::JsonApi)]
#[jsonapi(type = "articles")]
struct NewArticle {
    #[jsonapi(id)]
    id: Option<String>,
    title: String,
}

type Store = Arc<Mutex<BTreeMap<String, String>>>;

async fn list(_query: JsonApiQuery, State(_): State<Store>) -> Result<StatusCode, JsonApiError> {
    Ok(StatusCode::NO_CONTENT)
}

async fn create(_doc: JsonApi<NewArticle>) -> StatusCode {
    StatusCode::CREATED
}

async fn update(Path(id): Path<String>, doc: JsonApi<Article>) -> Result<StatusCode, JsonApiError> {
    doc.require_id(&id)?;
    Ok(StatusCode::NO_CONTENT)
}

/// Accepts any body regardless of `Content-Type`, as a hand-rolled handler would.
async fn create_unchecked(_body: Bytes) -> StatusCode {
    StatusCode::CREATED
}

/// Lists without a `JsonApiQuery` extractor, so `?foo=1` is silently ignored.
async fn list_ignoring_query() -> StatusCode {
    StatusCode::NO_CONTENT
}

/// Accepts the PATCH body without comparing its `id` to the path.
async fn update_unchecked(_doc: JsonApi<Article>) -> StatusCode {
    StatusCode::NO_CONTENT
}

fn base() -> Router {
    router(get(list).post(create), patch(update))
}

fn router(
    collection: axum::routing::MethodRouter<Store>,
    member: axum::routing::MethodRouter<Store>,
) -> Router {
    Router::new()
        .route("/articles", collection)
        .route("/articles/{id}", member)
        .with_state(Store::default())
        .fallback(not_found)
}

fn compliant() -> Router {
    base()
        .layer(JsonApiLayer::new())
        .layer(NormalizeErrorsLayer::new())
}

fn non_compliant() -> Router {
    router(
        get(list_ignoring_query).post(create_unchecked),
        patch(update_unchecked),
    )
    .layer(NormalizeErrorsLayer::new())
}

fn check(router: Router) -> ConformanceCheck {
    ConformanceCheck::new(router)
        .collection("/articles")
        .resource("/articles/{id}", "1")
        .create_body(json!({"data": {"type": "articles", "attributes": {"title": "x"}}}))
        .patch_body(json!({"data": {"type": "articles", "id": "1", "attributes": {"title": "y"}}}))
        // The in-memory list handler answers 204, which has no Content-Type.
        .skip(Check::SuccessContentType)
}

fn failed(report: &jsonapi_axum::testing::ConformanceReport) -> Vec<Check> {
    report.failures.iter().map(|(check, _)| *check).collect()
}

#[tokio::test]
async fn compliant_router_passes() {
    check(compliant()).run().await.assert_passed();
}

#[tokio::test]
async fn non_compliant_router_reports() {
    let report = check(non_compliant()).run().await;
    let failures = failed(&report);
    for c in [
        Check::BadContentType,
        Check::VaryAccept,
        Check::UnacceptableAccept,
        Check::MalformedBody,
        Check::UnknownQueryParam,
        Check::PatchIdMismatch,
    ] {
        assert!(failures.contains(&c), "{c:?} missing from {failures:?}");
    }
    assert!(!report.is_ok());
}

#[tokio::test]
async fn skip_is_honoured() {
    let report = check(non_compliant()).skip(Check::VaryAccept).run().await;
    let failures = failed(&report);
    assert!(!failures.contains(&Check::VaryAccept), "{failures:?}");
    assert!(failures.contains(&Check::BadContentType), "{failures:?}");
}

#[tokio::test]
async fn missing_inputs_are_skipped_not_failed() {
    let report = ConformanceCheck::new(compliant()).run().await;
    assert!(report.is_ok(), "{:?}", report.failures);
    assert!(
        report
            .skipped
            .iter()
            .any(|(check, _)| *check == Check::PatchIdMismatch)
    );
}

async fn list_lookalike_media_type() -> axum::response::Response {
    axum::response::Response::builder()
        .status(StatusCode::OK)
        .header("content-type", "application/vnd.api+jsonx")
        .body(axum::body::Body::from("{}"))
        .unwrap()
}

#[tokio::test]
async fn success_content_type_requires_exact_media_type() {
    let router = Router::new()
        .route("/articles", get(list_lookalike_media_type).post(create))
        .fallback(not_found)
        .layer(JsonApiLayer::new())
        .layer(NormalizeErrorsLayer::new());
    let report = ConformanceCheck::new(router)
        .collection("/articles")
        .run()
        .await;
    assert!(
        failed(&report).contains(&Check::SuccessContentType),
        "{:?}",
        report.failures
    );
    assert!(
        failed(&report).contains(&Check::UnknownQueryParam),
        "{:?}",
        report.failures
    );
}

#[tokio::test]
async fn resource_path_without_id_placeholder_is_skipped_not_failed() {
    let report = check(compliant())
        .resource("/articles/:id", "1")
        .run()
        .await;
    assert!(report.is_ok(), "{:?}", report.failures);
    let reason = report
        .skipped
        .iter()
        .find(|(check, _)| *check == Check::PatchIdMismatch)
        .map(|(_, reason)| reason.as_str())
        .expect("PatchIdMismatch skipped");
    assert!(reason.contains("{id}"), "{reason}");
}

fn prefixed_only() -> Router {
    Router::new().nest(
        "/api",
        Router::new()
            .route("/articles", get(list))
            .with_state(Store::default())
            .fallback(not_found),
    )
}

#[tokio::test]
async fn unknown_route_probe_uses_configured_path() {
    let report = ConformanceCheck::new(prefixed_only()).run().await;
    assert!(
        failed(&report).contains(&Check::UnknownRoute),
        "{:?}",
        report.failures
    );

    let report = ConformanceCheck::new(prefixed_only())
        .unknown_route("/api/__nope__")
        .run()
        .await;
    assert!(report.is_ok(), "{:?}", report.failures);
}
