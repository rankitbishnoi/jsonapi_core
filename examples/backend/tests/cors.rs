#[path = "support.rs"]
mod support;
use axum::body::Body;
use axum::http::{Method, Request, header};
use jsonapi_axum::testing::{RouterTestExt, TestRequest};
use support::ErrorAssertExt;

#[tokio::test]
async fn cors_exposes_inspector_headers() {
    let app = support::seeded_app().await;
    let res = app
        .send(
            TestRequest::get("/articles")
                .accept_json_api()
                .header(header::ORIGIN, "http://localhost:8081")
                .build(),
        )
        .await;
    let exposed = res
        .header("access-control-expose-headers")
        .expect("access-control-expose-headers")
        .to_ascii_lowercase();
    for h in ["x-request-id", "location", "vary"] {
        assert!(exposed.contains(h), "{h} missing from {exposed}");
    }
}

#[tokio::test]
async fn put_is_json_api_405_with_allow() {
    let app = support::seeded_app().await;
    let req = Request::builder()
        .method(Method::PUT)
        .uri("/articles")
        .header(header::ACCEPT, "application/vnd.api+json")
        .header(header::CONTENT_TYPE, "application/vnd.api+json")
        .body(Body::from("{}"))
        .unwrap();
    let res = app.send(req).await;
    let res = res.assert_api_error(405).assert_json_api_content_type();
    assert!(res.header("allow").is_some());
}

#[tokio::test]
async fn preflight_does_not_allow_put() {
    let app = support::seeded_app().await;
    let req = Request::builder()
        .method(Method::OPTIONS)
        .uri("/articles")
        .header(header::ORIGIN, "http://localhost:8081")
        .header(header::ACCESS_CONTROL_REQUEST_METHOD, "PATCH")
        .body(Body::empty())
        .unwrap();
    let res = app.send(req).await;
    let allowed = res
        .header("access-control-allow-methods")
        .expect("allow-methods")
        .to_ascii_uppercase();
    assert!(
        allowed.contains("PATCH") && !allowed.contains("PUT"),
        "{allowed}"
    );
}
