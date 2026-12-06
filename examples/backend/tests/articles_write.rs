#[path = "support.rs"]
mod support;
use support::ErrorAssertExt;

use axum::http::StatusCode;
use jsonapi_axum::testing::{JsonApiTestResponse, RouterTestExt, TestRequest};
use serde_json::json;

/// POST /articles returns 201 with a Location header pointing at the new resource.
#[tokio::test]
async fn create_returns_201_with_location() {
    let app = support::seeded_app().await;

    let body = json!({
        "data": {
            "type": "articles",
            "attributes": {
                "title": "New Article",
                "body": "Some body text."
            },
            "relationships": {
                "author": {
                    "data": { "type": "authors", "id": "a1" }
                }
            }
        }
    });

    let res = app
        .send(TestRequest::post("/articles").body_json(&body).build())
        .await;

    res.clone().assert_status(StatusCode::CREATED);

    let location = res.header("location").expect("Location header present");
    assert!(
        location.contains("/articles/"),
        "Location should contain /articles/, got: {location}"
    );

    assert_eq!(res.json()["data"]["type"], "articles");
    assert_eq!(res.json()["data"]["attributes"]["title"], "New Article");
}

/// PATCH /articles/art-01 with only `title` must leave `body` unchanged.
#[tokio::test]
async fn patch_partial_update_changes_only_supplied_fields() {
    let app = support::seeded_app().await;

    // art-01 body is "Body of article 1." from the seed fixture
    let original_body = "Body of article 1.";

    let patch_body = json!({
        "data": {
            "type": "articles",
            "id": "art-01",
            "attributes": {
                "title": "Updated Title"
            }
        }
    });

    let res = app
        .send(
            TestRequest::patch("/articles/art-01")
                .body_json(&patch_body)
                .build(),
        )
        .await;

    res.clone().assert_status(StatusCode::OK);
    assert_eq!(res.json()["data"]["attributes"]["title"], "Updated Title");
    // body must not have changed
    assert_eq!(res.json()["data"]["attributes"]["body"], original_body);
}

/// PATCH with a body `id` that differs from the URL id must return 409 Conflict.
#[tokio::test]
async fn patch_with_mismatched_id_is_409() {
    let app = support::seeded_app().await;

    let patch_body = json!({
        "data": {
            "type": "articles",
            "id": "art-99",
            "attributes": {
                "title": "Mismatched"
            }
        }
    });

    let res = app
        .send(
            TestRequest::patch("/articles/art-01")
                .body_json(&patch_body)
                .build(),
        )
        .await;

    res.assert_status(StatusCode::CONFLICT)
        .assert_api_error(409);
}

/// POST /articles with both title and body empty returns 422 with >=2 aggregated errors.
#[tokio::test]
async fn create_with_multiple_invalid_fields_returns_aggregated_422() {
    let app = support::seeded_app().await;
    let res = app
        .send(
            TestRequest::post("/articles")
                .body_json(&json!({
                    "data": {
                        "type": "articles",
                        "attributes": { "title": "", "body": "" },
                        "relationships": {
                            "author": { "data": { "type": "authors", "id": "a1" } }
                        }
                    }
                }))
                .build(),
        )
        .await;

    let res = res.assert_status(StatusCode::UNPROCESSABLE_ENTITY);
    let errors = res.errors().as_array().expect("errors array");
    assert!(
        errors.len() >= 2,
        "expected >=2 aggregated errors, got {}",
        errors.len()
    );
    // Each error must carry a source.pointer to the offending attribute.
    assert!(
        errors.iter().all(|e| e["source"]["pointer"].is_string()),
        "every error must have source.pointer"
    );
}

/// DELETE /articles/art-01 returns 204; subsequent GET returns 404.
#[tokio::test]
async fn delete_returns_204_then_404() {
    let app = support::seeded_app().await;

    let res = app
        .clone()
        .send(TestRequest::delete("/articles/art-01").build())
        .await;
    res.assert_status(StatusCode::NO_CONTENT);

    let res = app
        .send(
            TestRequest::get("/articles/art-01")
                .accept_json_api()
                .build(),
        )
        .await;
    res.assert_status(StatusCode::NOT_FOUND)
        .assert_api_error(404);
}

/// POST /articles naming an author that does not exist is a 404 (the
/// foreign-key violation is mapped with `fk_as_not_found`).
#[tokio::test]
async fn create_with_unknown_author_is_404() {
    let app = support::seeded_app().await;

    let body = json!({
        "data": {
            "type": "articles",
            "attributes": { "title": "Orphan", "body": "No such author." },
            "relationships": {
                "author": { "data": { "type": "authors", "id": "no-such-author" } }
            }
        }
    });

    app.send(TestRequest::post("/articles").body_json(&body).build())
        .await
        .assert_status(StatusCode::NOT_FOUND)
        .assert_api_error(404);
}

/// POST /articles whose author linkage names an existing id under the wrong
/// type is a 409 pointing at the linkage type, not a silent author match.
#[tokio::test]
async fn create_with_wrong_author_type_is_409() {
    let app = support::seeded_app().await;

    let body = json!({
        "data": {
            "type": "articles",
            "attributes": { "title": "Wrong", "body": "Wrong linkage type." },
            "relationships": {
                "author": { "data": { "type": "tags", "id": "a1" } }
            }
        }
    });

    app.send(TestRequest::post("/articles").body_json(&body).build())
        .await
        .assert_status(StatusCode::CONFLICT)
        .assert_error_pointer("/data/relationships/author/data/type");
}

async fn patch_attrs(id: &str, attributes: serde_json::Value) -> JsonApiTestResponse {
    let app = support::seeded_app().await;
    app.send(
        TestRequest::patch(format!("/articles/{id}"))
            .body_json(&json!({
                "data": { "type": "articles", "id": id, "attributes": attributes }
            }))
            .build(),
    )
    .await
}

async fn patch_title(title: serde_json::Value) -> JsonApiTestResponse {
    patch_attrs("art-01", json!({ "title": title })).await
}

/// PATCH with an empty `title` is rejected like POST would reject it.
#[tokio::test]
async fn patch_empty_title_is_422() {
    patch_title(json!(""))
        .await
        .assert_status(StatusCode::UNPROCESSABLE_ENTITY)
        .assert_error_pointer("/data/attributes/title");
}

/// PATCH with a `null` title cannot clear the required column.
#[tokio::test]
async fn patch_null_title_is_422() {
    patch_title(serde_json::Value::Null)
        .await
        .assert_status(StatusCode::UNPROCESSABLE_ENTITY)
        .assert_error_pointer("/data/attributes/title");
}

/// PATCH applies POST's length rule: 201 characters is too long.
#[tokio::test]
async fn patch_title_over_200_chars_is_422() {
    let res = patch_title(json!("é".repeat(201)))
        .await
        .assert_status(StatusCode::UNPROCESSABLE_ENTITY)
        .assert_error_pointer("/data/attributes/title");
    assert_eq!(res.errors()[0]["detail"], "title must be 1..=200 chars");
}

/// The limit counts characters, not bytes: 200 two-byte characters pass.
#[tokio::test]
async fn patch_title_of_200_chars_is_accepted() {
    let title = "é".repeat(200);
    let res = patch_title(json!(title))
        .await
        .assert_status(StatusCode::OK);
    assert_eq!(res.json()["data"]["attributes"]["title"], title);
}

#[tokio::test]
async fn patch_empty_body_is_422() {
    let res = patch_attrs("art-01", json!({ "body": "" }))
        .await
        .assert_status(StatusCode::UNPROCESSABLE_ENTITY)
        .assert_error_pointer("/data/attributes/body");
    assert_eq!(res.errors()[0]["detail"], "body must not be empty");
}

/// A `null` body cannot clear the required column; before the check the
/// repo silently ignored it.
#[tokio::test]
async fn patch_null_body_is_422() {
    patch_attrs("art-01", json!({ "body": null }))
        .await
        .assert_status(StatusCode::UNPROCESSABLE_ENTITY)
        .assert_error_pointer("/data/attributes/body");
}

/// A missing article is a 404 whatever the body holds, as on GET.
#[tokio::test]
async fn patch_missing_article_with_invalid_title_is_404() {
    patch_attrs("no-such-article", json!({ "title": "" }))
        .await
        .assert_status(StatusCode::NOT_FOUND)
        .assert_api_error(404);
}
