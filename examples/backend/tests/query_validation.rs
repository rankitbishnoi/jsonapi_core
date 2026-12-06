#[path = "support.rs"]
mod support;
use axum::http::StatusCode;
use jsonapi_axum::testing::{RouterTestExt, TestRequest};
use support::ErrorAssertExt;

#[tokio::test]
async fn unknown_include_path_is_rejected_400() {
    let app = support::seeded_app().await;
    let res = app
        .send(
            TestRequest::get("/articles?include=bogus")
                .accept_json_api()
                .build(),
        )
        .await;
    res.assert_api_error_at(StatusCode::BAD_REQUEST, "include");
}

#[tokio::test]
async fn known_include_paths_are_accepted() {
    let app = support::seeded_app().await;
    for path in ["author", "tags", "comments", "comments.author"] {
        let res = app
            .clone()
            .send(
                TestRequest::get(format!("/articles?include={path}"))
                    .accept_json_api()
                    .build(),
            )
            .await;
        res.assert_status(StatusCode::OK);
    }
}

#[tokio::test]
async fn unknown_param_is_400() {
    let app = support::seeded_app().await;
    let res = app
        .send(
            TestRequest::get("/articles?foo=1")
                .accept_json_api()
                .build(),
        )
        .await;
    res.assert_api_error_at(StatusCode::BAD_REQUEST, "foo");
}

/// A route with no JSON:API query extractor still rejects an unknown
/// parameter: the layer checks every request, and nothing is deleted.
#[tokio::test]
async fn unknown_param_on_delete_is_400() {
    let app = support::seeded_app().await;
    app.clone()
        .send(
            TestRequest::delete("/articles/art-01?foo=1")
                .accept_json_api()
                .build(),
        )
        .await
        .assert_api_error_at(StatusCode::BAD_REQUEST, "foo");
    app.send(
        TestRequest::get("/articles/art-01")
            .accept_json_api()
            .build(),
    )
    .await
    .assert_status(StatusCode::OK);
}

/// The same holds for the relationship GETs.
#[tokio::test]
async fn unknown_param_on_relationship_get_is_400() {
    let app = support::seeded_app().await;
    app.send(
        TestRequest::get("/articles/art-01/relationships/tags?foo=1")
            .accept_json_api()
            .build(),
    )
    .await
    .assert_api_error_at(StatusCode::BAD_REQUEST, "foo");
}
