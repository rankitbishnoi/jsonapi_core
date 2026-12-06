//! Tests demonstrating that `NegotiatedMediaType` flows from the `AcceptLayer`
//! through the handler and into the response `Content-Type`.
#[path = "support.rs"]
mod support;

use axum::http::StatusCode;
use axum::http::header;
use jsonapi_axum::testing::{RouterTestExt, TestRequest};

/// A plain `Accept: application/vnd.api+json` request negotiates to the plain
/// media type, so the response `Content-Type` is exactly
/// `application/vnd.api+json`.
#[tokio::test]
async fn get_article_with_plain_accept_returns_plain_content_type() {
    let app = support::seeded_app().await;
    let res = app
        .send(
            TestRequest::get("/articles/art-01")
                .header(header::ACCEPT, "application/vnd.api+json")
                .build(),
        )
        .await;
    let res = res.assert_status(StatusCode::OK);
    let ct = res
        .header("content-type")
        .expect("content-type header present");
    assert_eq!(ct, "application/vnd.api+json");
}

/// The atomic extension is advertised for `/operations`, but a single article
/// is not an atomic document: an `Accept` naming only the atomic `ext` gets
/// the plain media type back, not a `Content-Type` claiming the extension.
#[tokio::test]
async fn get_article_with_atomic_accept_returns_plain_content_type() {
    let app = support::seeded_app().await;
    let res = app
        .send(
            TestRequest::get("/articles/art-01")
                .header(
                    header::ACCEPT,
                    "application/vnd.api+json; ext=\"https://jsonapi.org/ext/atomic\"",
                )
                .build(),
        )
        .await;
    let res = res.assert_status(StatusCode::OK);
    let ct = res
        .header("content-type")
        .expect("content-type header present");
    assert_eq!(ct, "application/vnd.api+json");
}

/// Success responses vary on `Accept` so caches key on it.
#[tokio::test]
async fn responses_vary_on_accept() {
    let app = support::seeded_app().await;
    let res = app
        .send(
            TestRequest::get("/articles/art-01")
                .header(header::ACCEPT, "application/vnd.api+json")
                .build(),
        )
        .await;
    let res = res.assert_status(StatusCode::OK);
    let vary = res.header("vary").expect("vary header present");
    assert!(
        vary.to_ascii_lowercase().contains("accept"),
        "expected Vary to list Accept, got: {vary}"
    );
}
