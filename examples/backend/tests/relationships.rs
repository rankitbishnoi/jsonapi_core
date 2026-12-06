#[path = "support.rs"]
mod support;
use axum::http::StatusCode;
use jsonapi_axum::testing::{RouterTestExt, TestRequest};
use serde_json::json;
use support::ErrorAssertExt;

#[tokio::test]
async fn get_tags_returns_linkage_with_links() {
    let app = support::seeded_app().await;
    let res = app
        .send(
            TestRequest::get("/articles/art-01/relationships/tags")
                .accept_json_api()
                .build(),
        )
        .await;
    let res = res.assert_status(StatusCode::OK);
    let data = res.json()["data"].as_array().unwrap().clone();
    assert!(!data.is_empty());
    assert_eq!(data[0]["type"], "tags");
    assert_eq!(
        res.json()["links"]["self"],
        "http://api.test/articles/art-01/relationships/tags"
    );
    assert_eq!(
        res.json()["links"]["related"],
        "http://api.test/articles/art-01/tags"
    );
}

#[tokio::test]
async fn replace_tags_sets_linkage() {
    let app = support::seeded_app().await;
    let res = app
        .send(
            TestRequest::patch("/articles/art-01/relationships/tags")
                .content_type_json_api()
                .body_json(&json!({ "data": [{ "type": "tags", "id": "t-web" }] }))
                .build(),
        )
        .await;
    let res = res.assert_status(StatusCode::OK);
    let data = res.json()["data"].as_array().unwrap().clone();
    assert_eq!(data.len(), 1);
    assert_eq!(data[0]["id"], "t-web");
}

#[tokio::test]
async fn set_author_updates_to_one_linkage() {
    let app = support::seeded_app().await;
    let res = app
        .send(
            TestRequest::patch("/articles/art-01/relationships/author")
                .content_type_json_api()
                .body_json(&json!({ "data": { "type": "authors", "id": "a2" } }))
                .build(),
        )
        .await;
    let res = res.assert_status(StatusCode::OK);
    assert_eq!(res.json()["data"]["id"], "a2");
    assert_eq!(res.json()["data"]["type"], "authors");
}

#[tokio::test]
async fn to_one_endpoint_rejects_array_payload_400() {
    let app = support::seeded_app().await;
    let res = app
        .send(
            TestRequest::patch("/articles/art-01/relationships/author")
                .content_type_json_api()
                .body_json(&json!({ "data": [{ "type": "authors", "id": "a2" }] }))
                .build(),
        )
        .await;
    res.assert_api_error(StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn add_and_remove_tags_adjust_linkage() {
    let app = support::seeded_app().await;
    // art-01 is odd (i=1) so it has t-rust + t-api
    let add = app
        .clone()
        .send(
            TestRequest::post("/articles/art-01/relationships/tags")
                .content_type_json_api()
                .body_json(&json!({ "data": [{ "type": "tags", "id": "t-web" }] }))
                .build(),
        )
        .await;
    let add = add.assert_status(StatusCode::OK);
    assert_eq!(add.json()["data"].as_array().unwrap().len(), 3);
    // remove t-api
    let rm = app
        .send(
            TestRequest::delete("/articles/art-01/relationships/tags")
                .content_type_json_api()
                .body_json(&json!({ "data": [{ "type": "tags", "id": "t-api" }] }))
                .build(),
        )
        .await;
    let rm = rm.assert_status(StatusCode::OK);
    let ids: Vec<&str> = rm.json()["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_str().unwrap())
        .collect();
    assert!(ids.contains(&"t-rust") && ids.contains(&"t-web") && !ids.contains(&"t-api"));
}

#[tokio::test]
async fn set_author_rejects_null_data_400() {
    let app = support::seeded_app().await;
    let res = app
        .send(
            TestRequest::patch("/articles/art-01/relationships/author")
                .content_type_json_api()
                .body_json(&json!({ "data": null }))
                .build(),
        )
        .await;
    res.assert_api_error(StatusCode::BAD_REQUEST);
}

// A relationship payload that uses a client `lid` where a server `id` is
// required is rejected with a 400 whose detail names the offending lid, via
// `ResourceIdentifier::require_id` (the richer `LidNotAllowed` error).
#[tokio::test]
async fn tag_relationship_rejects_lid_with_actionable_detail() {
    let app = support::seeded_app().await;
    let res = app
        .send(
            TestRequest::patch("/articles/art-01/relationships/tags")
                .content_type_json_api()
                .body_json(&json!({ "data": [{ "type": "tags", "lid": "local-tag" }] }))
                .build(),
        )
        .await;
    let res = res.assert_status(StatusCode::BAD_REQUEST);
    let detail = res.errors().as_array().expect("errors array")[0]["detail"]
        .as_str()
        .unwrap_or_default();
    assert!(
        detail.contains("local-tag"),
        "lid-rejection detail should name the offending lid, got: {detail}"
    );
}

#[tokio::test]
async fn replace_tags_rejects_wrong_type() {
    let app = support::seeded_app().await;
    let res = app
        .send(
            TestRequest::patch("/articles/art-01/relationships/tags")
                .content_type_json_api()
                .body_json(&json!({ "data": [{ "type": "authors", "id": "t-web" }] }))
                .build(),
        )
        .await;
    res.assert_status(StatusCode::CONFLICT);
}

#[tokio::test]
async fn set_author_to_unknown_author_is_404() {
    let app = support::seeded_app().await;
    app.send(
        TestRequest::patch("/articles/art-01/relationships/author")
            .content_type_json_api()
            .body_json(&json!({ "data": { "type": "authors", "id": "no-such-author" } }))
            .build(),
    )
    .await
    .assert_status(StatusCode::NOT_FOUND)
    .assert_api_error(404);
}

#[tokio::test]
async fn replace_and_add_tags_with_unknown_tag_are_404() {
    let app = support::seeded_app().await;
    for request in [
        TestRequest::patch("/articles/art-01/relationships/tags"),
        TestRequest::post("/articles/art-01/relationships/tags"),
    ] {
        app.clone()
            .send(
                request
                    .content_type_json_api()
                    .body_json(&json!({ "data": [{ "type": "tags", "id": "no-such-tag" }] }))
                    .build(),
            )
            .await
            .assert_status(StatusCode::NOT_FOUND)
            .assert_api_error(404);
    }
}
