//! Behaviour of the JSON:API endpoints served by Laravel Rust.

mod common;

use jsonapi_axum::testing::ConformanceCheck;
use laravel::testing::TestRequest;
use laravel::testing::prelude::*;
use serde_json::Value;

use common::{APP_URL, JSON_API, new_article};

/// Send `body` as a JSON:API document. Laravel's `TestRequest::json` sets
/// `application/json`, which a JSON:API server must reject with 415.
fn json_api_body(request: TestRequest, body: &Value) -> TestRequest {
    request
        .header("content-type", JSON_API)
        .header("accept", JSON_API)
        .body(serde_json::to_vec(body).expect("the document serializes"))
}

#[laravel::test(app = common::create)]
async fn conformance_kit_passes(app: Application) {
    let router = app.clone().into_router();

    ConformanceCheck::new(router)
        .collection("/api/articles")
        .resource("/api/articles/{id}", "1")
        .unknown_route("/api/__conformance_no_such_route__")
        .create_body(new_article("Notes", "1"))
        .patch_body(serde_json::json!({
            "data": { "type": "articles", "id": "1", "attributes": { "title": "Renamed" } }
        }))
        .run()
        .await
        .assert_passed();
}

#[laravel::test(app = common::create)]
async fn json_api_error_through_laravel_error_keeps_status_and_body(app: Application) {
    let response = app
        .get("/api/articles/999")
        .header("accept", JSON_API)
        .await;

    response
        .assert_status(404)
        .assert_header("content-type", JSON_API)
        .assert_json_path("errors.0.status", "404");
    // A 4xx JSON:API error is an expected outcome, not a server failure.
    response.assert_not_reported::<jsonapi_axum::JsonApiError>();
}

#[laravel::test(app = common::create)]
async fn server_json_api_error_reaches_laravel_reporters(app: Application) {
    let response = app
        .get("/api/test/internal-error")
        .header("accept", JSON_API)
        .await;

    response
        .assert_status(500)
        .assert_header("content-type", JSON_API)
        .assert_json_path("errors.0.status", "500");
    response.assert_reported::<jsonapi_axum::JsonApiError>();
}

#[laravel::test(app = common::create)]
async fn unknown_api_route_is_json_api_404(app: Application) {
    let response = app.get("/api/nope").header("accept", JSON_API).await;

    response
        .assert_status(404)
        .assert_header("content-type", JSON_API);
    assert!(response.json()["errors"].is_array(), "{}", response.text());
}

// Laravel renders the 405 in its own error handler, outside the `api` group,
// so `NormalizeErrorsLayer` never sees it, and its error type is private, so
// the app can't register a renderer for it.
#[ignore = "needs laravel/rust-framework PR #476 (https://github.com/laravel/rust-framework/pull/476)"]
#[laravel::test(app = common::create)]
async fn wrong_method_is_json_api_405(app: Application) {
    let response = app.put("/api/articles").header("accept", JSON_API).await;

    response
        .assert_status(405)
        .assert_header("content-type", JSON_API);
    assert!(response.json()["errors"].is_array(), "{}", response.text());
}

// `LimitBody` fails the request before the handler runs. Laravel renders that
// error outside the `api` group, as for the 405 above.
#[ignore = "needs laravel/rust-framework PR #476 (https://github.com/laravel/rust-framework/pull/476)"]
#[laravel::test(app = common::create)]
async fn oversized_body_is_json_api_413(app: Application) {
    // 3 MB, over Laravel's default 2 MB `LimitBody`.
    let title = "x".repeat(3 * 1024 * 1024);
    let response = json_api_body(app.post("/api/articles"), &new_article(&title, "1")).await;

    response
        .assert_status(413)
        .assert_header("content-type", JSON_API);
    assert!(response.json()["errors"].is_array(), "{}", response.text());
}

#[laravel::test(app = common::create)]
async fn plain_json_body_is_415(app: Application) {
    app.post("/api/articles")
        .json(new_article("Notes", "1"))
        .await
        .assert_status(415);
}

#[laravel::test(app = common::create)]
async fn unsupported_accept_ext_is_406(app: Application) {
    app.get("/api/articles")
        .header(
            "accept",
            "application/vnd.api+json; ext=\"https://example.com/ext/unknown\"",
        )
        .await
        .assert_status(406)
        .assert_header("content-type", JSON_API);
}

#[laravel::test(app = common::create)]
async fn bracket_query_reaches_extractor(app: Application) {
    // `"ab"` is not the first article, so an ignored filter returns `"a b"`.
    app.get("/api/articles?filter[title]=ab")
        .header("accept", JSON_API)
        .await
        .assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.attributes.title", "ab");

    // A percent-encoded space must arrive decoded.
    app.get("/api/articles?filter[title]=a%20b")
        .header("accept", JSON_API)
        .await
        .assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.attributes.title", "a b");

    // Three articles, one per page: an ignored `page[size]` returns all three.
    let paged = app
        .get("/api/articles?page[size]=1")
        .header("accept", JSON_API)
        .await;
    paged.assert_ok().assert_json_count_at("data", 1);
    let body = paged.json();
    assert!(body["links"]["next"].is_string(), "{body}");
}

#[laravel::test(app = common::create)]
async fn body_strings_are_not_trimmed(app: Application) {
    let created = json_api_body(app.post("/api/articles"), &new_article("  padded  ", "1")).await;
    created.assert_status(201);
    let id = created.json()["data"]["id"]
        .as_str()
        .expect("a created article has an id")
        .to_owned();

    app.get(format!("/api/articles/{id}"))
        .header("accept", JSON_API)
        .await
        .assert_ok()
        .assert_json_path("data.attributes.title", "  padded  ");

    // The query is not trimmed either: the padded value matches the stored
    // title only if its spaces arrive. A trimmed `padded` would match nothing.
    app.get("/api/articles?filter[title]=%20%20padded%20%20")
        .header("accept", JSON_API)
        .await
        .assert_ok()
        .assert_json_count_at("data", 1);
}

#[laravel::test(app = common::create)]
async fn unknown_include_is_400(app: Application) {
    let response = app
        .get("/api/articles?include=bogus")
        .header("accept", JSON_API)
        .await;

    response
        .assert_status(400)
        .assert_header("content-type", JSON_API);
    let body = response.json();
    assert!(body["errors"].is_array(), "{body}");
    let detail = body["errors"][0]["detail"].as_str().unwrap_or_default();
    assert!(detail.contains("bogus"), "{body}");
    assert_eq!(
        body["errors"][0]["source"]["parameter"], "include",
        "{body}"
    );
}

#[laravel::test(app = common::create)]
async fn include_author_returns_compound_document(app: Application) {
    let response = app
        .get("/api/articles/1?include=author")
        .header("accept", JSON_API)
        .await;

    response
        .assert_ok()
        .assert_json_path("included.0.type", "people");
    let body = response.json();
    assert_eq!(
        body["data"]["relationships"]["author"]["data"]["id"], body["included"][0]["id"],
        "{body}"
    );
}

#[laravel::test(app = common::create)]
async fn pagination_links_use_app_url(app: Application) {
    let response = app
        .get("/api/articles?page[size]=1")
        .header("accept", JSON_API)
        .await;

    response.assert_ok().assert_json_count_at("data", 1);
    let body = response.json();
    let next = body["links"]["next"].as_str().unwrap_or_default();
    assert!(
        next.starts_with(&format!("{APP_URL}/api/articles?")),
        "{body}"
    );
}

#[laravel::test(app = common::create)]
async fn validation_failure_points_at_attribute(app: Application) {
    let response = json_api_body(app.post("/api/articles"), &new_article("", "1")).await;

    response
        .assert_status(422)
        .assert_header("content-type", JSON_API)
        .assert_json_path("errors.0.source.pointer", "/data/attributes/title");
}

#[laravel::test(app = common::create)]
async fn create_returns_201_with_location(app: Application) {
    let response = json_api_body(app.post("/api/articles"), &new_article("Notes", "2")).await;

    response.assert_status(201);
    let body = response.json();
    let id = body["data"]["id"]
        .as_str()
        .expect("a created article has an id");
    let self_link = body["data"]["links"]["self"].as_str().unwrap_or_default();
    assert_eq!(self_link, format!("{APP_URL}/api/articles/{id}"), "{body}");
    assert_eq!(response.header("location"), Some(self_link), "{body}");
}

#[laravel::test(app = common::create)]
async fn create_without_author_is_422(app: Application) {
    let body = serde_json::json!({
        "data": { "type": "articles", "attributes": { "title": "Notes" } }
    });
    let response = json_api_body(app.post("/api/articles"), &body).await;

    response
        .assert_status(422)
        .assert_header("content-type", JSON_API)
        .assert_json_path("errors.0.source.pointer", "/data/relationships/author/data");
}

#[laravel::test(app = common::create)]
async fn unknown_author_is_404(app: Application) {
    let response = json_api_body(app.post("/api/articles"), &new_article("t", "999999")).await;

    response
        .assert_status(404)
        .assert_header("content-type", JSON_API)
        .assert_json_path(
            "errors.0.source.pointer",
            "/data/relationships/author/data/id",
        );
}

#[laravel::test(app = common::create)]
async fn wrong_author_type_is_409(app: Application) {
    let body = serde_json::json!({
        "data": {
            "type": "articles",
            "attributes": { "title": "Notes" },
            "relationships": { "author": { "data": { "type": "tags", "id": "1" } } }
        }
    });
    let response = json_api_body(app.post("/api/articles"), &body).await;

    response
        .assert_status(409)
        .assert_header("content-type", JSON_API)
        .assert_json_path(
            "errors.0.source.pointer",
            "/data/relationships/author/data/type",
        );
}

#[laravel::test(app = common::create)]
async fn unknown_filter_is_400(app: Application) {
    let response = app
        .get("/api/articles?filter[foo]=x")
        .header("accept", JSON_API)
        .await;

    response
        .assert_status(400)
        .assert_header("content-type", JSON_API);
}

#[laravel::test(app = common::create)]
async fn update_returns_204_and_persists(app: Application) {
    let body = serde_json::json!({
        "data": { "type": "articles", "id": "1", "attributes": { "title": "Renamed" } }
    });
    json_api_body(app.patch("/api/articles/1"), &body)
        .await
        .assert_status(204);

    app.get("/api/articles/1")
        .header("accept", JSON_API)
        .await
        .assert_ok()
        .assert_json_path("data.attributes.title", "Renamed");
}

#[laravel::test(app = common::create)]
async fn update_with_author_is_403(app: Application) {
    let body = serde_json::json!({
        "data": {
            "type": "articles",
            "id": "1",
            "attributes": { "title": "Renamed" },
            "relationships": { "author": { "data": { "type": "people", "id": "2" } } }
        }
    });
    json_api_body(app.patch("/api/articles/1"), &body)
        .await
        .assert_status(403)
        .assert_header("content-type", JSON_API)
        .assert_json_path("errors.0.source.pointer", "/data/relationships/author");

    // Nothing was applied.
    app.get("/api/articles/1")
        .header("accept", JSON_API)
        .await
        .assert_json_path("data.attributes.title", "a b");
}

#[laravel::test(app = common::create)]
async fn delete_returns_204(app: Application) {
    app.delete("/api/articles/3")
        .header("accept", JSON_API)
        .await
        .assert_status(204);

    app.get("/api/articles/3")
        .header("accept", JSON_API)
        .await
        .assert_status(404);
}

#[laravel::test(app = common::create)]
async fn person_self_link_uses_canonical_id(app: Application) {
    let response = app.get("/api/people/01").header("accept", JSON_API).await;

    response.assert_ok().assert_json_path("data.id", "1");
    let body = response.json();
    let self_link = body["data"]["links"]["self"].as_str().unwrap_or_default();
    assert!(self_link.ends_with("/people/1"), "{body}");
}

#[laravel::test(app = common::create)]
async fn index_applies_sparse_fieldsets(app: Application) {
    let response = app
        .get("/api/articles?fields[articles]=title")
        .header("accept", JSON_API)
        .await;

    response.assert_ok().assert_json_count_at("data", 3);
    let body = response.json();
    for article in body["data"].as_array().expect("data is an array") {
        assert!(article["attributes"]["title"].is_string(), "{body}");
        assert!(article.get("relationships").is_none(), "{body}");
    }
}

#[laravel::test(app = common::create)]
async fn show_applies_sparse_fieldsets(app: Application) {
    let response = app
        .get("/api/articles/1?include=author&fields[articles]=author&fields[people]=")
        .header("accept", JSON_API)
        .await;

    response.assert_ok();
    let body = response.json();
    assert!(body["data"].get("attributes").is_none(), "{body}");
    assert_eq!(
        body["data"]["relationships"]["author"]["data"]["id"], "1",
        "{body}"
    );
    assert_eq!(body["included"][0]["type"], "people", "{body}");
    assert!(body["included"][0].get("attributes").is_none(), "{body}");
}

#[laravel::test(app = common::create)]
async fn person_show_applies_sparse_fieldsets(app: Application) {
    let response = app
        .get("/api/people/1?fields[people]=")
        .header("accept", JSON_API)
        .await;

    response.assert_ok().assert_json_path("data.id", "1");
    let body = response.json();
    assert!(body["data"].get("attributes").is_none(), "{body}");
}

#[laravel::test(app = common::create)]
async fn person_show_rejects_unknown_query_parameters(app: Application) {
    for (path, parameter) in [
        ("/api/people/1?foo=1", "foo"),
        ("/api/people/1?include=articles", "include"),
    ] {
        let response = app.get(path).header("accept", JSON_API).await;
        response
            .assert_status(400)
            .assert_header("content-type", JSON_API);
        let body = response.json();
        assert_eq!(
            body["errors"][0]["source"]["parameter"], parameter,
            "{path}: {body}"
        );
    }
}

/// The titles of `GET path`, in response order.
async fn titles(app: &Application, path: &str) -> Vec<String> {
    let response = app.get(path).header("accept", JSON_API).await;
    response.assert_ok();
    response.json()["data"]
        .as_array()
        .expect("data is an array")
        .iter()
        .map(|article| {
            article["attributes"]["title"]
                .as_str()
                .unwrap_or_default()
                .to_owned()
        })
        .collect()
}

#[laravel::test(app = common::create)]
async fn index_sorts_by_title_and_id(app: Application) {
    // SQLite compares bytes, so `Engines` sorts before the lowercase titles.
    assert_eq!(
        titles(&app, "/api/articles?sort=title").await,
        ["Engines", "a b", "ab"]
    );
    assert_eq!(
        titles(&app, "/api/articles?sort=-title").await,
        ["ab", "a b", "Engines"]
    );
    assert_eq!(
        titles(&app, "/api/articles?sort=-id").await,
        ["Engines", "ab", "a b"]
    );
}

#[laravel::test(app = common::create)]
async fn unknown_sort_field_is_400(app: Application) {
    let response = app
        .get("/api/articles?sort=author")
        .header("accept", JSON_API)
        .await;

    response
        .assert_status(400)
        .assert_header("content-type", JSON_API)
        .assert_json_path("errors.0.source.parameter", "sort");
}
