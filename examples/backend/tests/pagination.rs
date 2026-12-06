#[path = "support.rs"]
mod support;
use axum::http::StatusCode;
use jsonapi_axum::testing::{RouterTestExt, TestRequest};
use support::ErrorAssertExt;

#[tokio::test]
async fn page_number_first_page_has_next_and_last_no_prev() {
    let app = support::seeded_app().await;
    let res = app
        .send(
            TestRequest::get("/articles?page[number]=1&page[size]=5")
                .accept_json_api()
                .build(),
        )
        .await;
    let res = res
        .assert_status(StatusCode::OK)
        .assert_collection_len(5)
        .assert_link("next")
        .assert_link("last");
    assert!(res.json()["links"].get("prev").is_none());
}

#[tokio::test]
async fn offset_pagination_returns_window() {
    let app = support::seeded_app().await;
    let res = app
        .send(
            TestRequest::get("/articles/offset?page[offset]=10&page[limit]=5")
                .accept_json_api()
                .build(),
        )
        .await;
    let res = res.assert_status(StatusCode::OK);
    // 12 total articles, offset 10 -> 2 remaining
    assert_eq!(res.json()["data"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn cursor_pagination_advances_and_sets_profile() {
    let app = support::seeded_app().await;
    let first = app
        .clone()
        .send(
            TestRequest::get("/articles/cursor?page[size]=5")
                .accept_json_api()
                .build(),
        )
        .await;
    let first = first.assert_status(StatusCode::OK);
    let ct = first
        .header("content-type")
        .expect("content-type header must be present");
    assert!(
        ct.contains("ethanresnick/cursor-pagination"),
        "content-type was {ct}"
    );
    assert_eq!(first.json()["data"].as_array().unwrap().len(), 5);

    // Cursor links are absolute; follow the path part.
    let next = first.json()["links"]["next"]
        .as_str()
        .expect("next link must be present")
        .strip_prefix("http://api.test")
        .expect("next link must be absolute")
        .to_string();
    let second = app
        .send(TestRequest::get(&next).accept_json_api().build())
        .await;
    let second = second.assert_status(StatusCode::OK);
    assert_eq!(second.json()["data"][0]["id"], "art-06");
}

#[tokio::test]
async fn cursor_pagination_last_page_omits_next() {
    let app = support::seeded_app().await;
    let res = app
        .send(
            TestRequest::get("/articles/cursor?page[after]=art-10&page[size]=5")
                .accept_json_api()
                .build(),
        )
        .await;
    let res = res.assert_status(StatusCode::OK);
    // art-11 and art-12 are the only remaining articles after art-10
    assert_eq!(res.json()["data"].as_array().unwrap().len(), 2);
    assert!(
        res.json()["links"].get("next").is_none(),
        "last page must omit next"
    );
}

#[tokio::test]
async fn cursor_links_are_absolute_and_keep_params() {
    let app = support::seeded_app().await;
    let res = app
        .send(
            TestRequest::get("/articles/cursor?page[size]=5&fields[articles]=title")
                .accept_json_api()
                .build(),
        )
        .await;
    let res = res.assert_status(StatusCode::OK);
    // The fieldset echoed in the links is also applied to the body.
    let attrs = &res.json()["data"][0]["attributes"];
    assert_eq!(attrs["title"], "Article 1", "{attrs}");
    assert!(attrs.get("body").is_none(), "{attrs}");
    let next = res.json()["links"]["next"].as_str().unwrap();
    assert!(
        next.starts_with("http://api.test/articles/cursor?"),
        "{next}"
    );
    assert!(next.contains("fields[articles]=title"), "{next}");
    assert!(next.contains("page[after]=art-05"), "{next}");
}

#[tokio::test]
async fn offset_applies_fields() {
    let app = support::seeded_app().await;
    let res = app
        .send(
            TestRequest::get("/articles/offset?fields[articles]=title")
                .accept_json_api()
                .build(),
        )
        .await;
    let res = res.assert_status(StatusCode::OK);
    let attrs = &res.json()["data"][0]["attributes"];
    assert!(attrs["title"].is_string(), "{attrs}");
    assert!(attrs.get("body").is_none(), "{attrs}");
}

#[tokio::test]
async fn offset_and_cursor_reject_sort() {
    let app = support::seeded_app().await;
    for path in ["/articles/offset?sort=title", "/articles/cursor?sort=title"] {
        let res = app
            .clone()
            .send(TestRequest::get(path).accept_json_api().build())
            .await;
        let res = res.assert_api_error(StatusCode::BAD_REQUEST);
        assert_eq!(res.errors()[0]["source"]["parameter"], "sort", "{path}");
    }
}

/// A `page[number]` whose offset saturates past `i64::MAX` is a 400, not a
/// wrapped negative SQL `OFFSET` that serves the first page.
#[tokio::test]
async fn huge_page_number_is_400() {
    let app = support::seeded_app().await;
    app.send(
        TestRequest::get("/articles?page[number]=18446744073709551615")
            .accept_json_api()
            .build(),
    )
    .await
    .assert_api_error_at(StatusCode::BAD_REQUEST, "page[number]");
}

/// A `page[offset]` past `i64::MAX` is a 400 at `page[offset]`.
#[tokio::test]
async fn huge_page_offset_is_400() {
    let app = support::seeded_app().await;
    for offset in ["9223372036854775808", "18446744073709551615"] {
        app.clone()
            .send(
                TestRequest::get(format!("/articles/offset?page[offset]={offset}"))
                    .accept_json_api()
                    .build(),
            )
            .await
            .assert_api_error_at(StatusCode::BAD_REQUEST, "page[offset]");
    }
}
