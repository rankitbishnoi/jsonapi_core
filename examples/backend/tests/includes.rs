#[path = "support.rs"]
mod support;
use axum::http::{StatusCode, header};
use jsonapi_axum::testing::{RouterTestExt, TestRequest};

#[tokio::test]
async fn include_author_and_tags_produces_compound_document() {
    let app = support::seeded_app().await;
    let res = app
        .send(
            TestRequest::get("/articles/art-01?include=author,tags")
                .accept_json_api()
                .build(),
        )
        .await;
    let res = res.assert_status(StatusCode::OK);
    let included = res.json()["included"]
        .as_array()
        .expect("included array")
        .clone();
    let types: Vec<&str> = included
        .iter()
        .map(|r| r["type"].as_str().unwrap())
        .collect();
    assert!(types.contains(&"authors"));
    assert!(types.contains(&"tags"));
    // art-01: 1 author + 2 tags = 3 unique included resources, deduped by (type, id)
    assert_eq!(included.len(), 3);
}

#[tokio::test]
async fn transitive_include_comments_author_resolves() {
    let app = support::seeded_app().await;
    let res = app
        .send(
            TestRequest::get("/articles/art-01?include=comments.author")
                .accept_json_api()
                .build(),
        )
        .await;
    let res = res.assert_status(StatusCode::OK);
    let types: Vec<String> = res.json()["included"]
        .as_array()
        .expect("included array")
        .iter()
        .map(|r| r["type"].as_str().unwrap().to_string())
        .collect();
    assert!(types.contains(&"comments".to_string()));
    assert!(types.contains(&"authors".to_string()));
}

#[tokio::test]
async fn no_include_has_linkage_but_no_included() {
    let app = support::seeded_app().await;
    let res = app
        .send(
            TestRequest::get("/articles/art-01")
                .accept_json_api()
                .build(),
        )
        .await;
    let res = res.assert_status(StatusCode::OK);
    // Relationship linkage is present even without ?include (linkage is independent
    // of inclusion).
    assert_eq!(
        res.json()["data"]["relationships"]["author"]["data"]["type"],
        "authors"
    );
    assert!(
        !res.json()["data"]["relationships"]["tags"]["data"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    // No `included` key when nothing was requested.
    assert!(res.json().get("included").is_none());
}

#[tokio::test]
async fn include_deeper_than_limit_is_400() {
    let app = support::seeded_app().await;
    let res = app
        .send(
            TestRequest::get("/articles?include=comments.author.articles.tags")
                .accept_json_api()
                .build(),
        )
        .await;
    let res = res.assert_error(StatusCode::BAD_REQUEST);
    assert_eq!(res.errors()[0]["source"]["parameter"], "include");
}

#[tokio::test]
async fn include_limit_runs_after_content_negotiation() {
    let app = support::seeded_app().await;
    let res = app
        .send(
            TestRequest::get("/articles?include=comments.author.articles.tags")
                .header(header::ACCEPT, "text/html")
                .build(),
        )
        .await;
    res.assert_error(StatusCode::NOT_ACCEPTABLE);
}

#[tokio::test]
async fn list_resolves_include() {
    let app = support::seeded_app().await;
    let res = app
        .send(
            TestRequest::get("/articles?include=author,tags")
                .accept_json_api()
                .build(),
        )
        .await;
    let res = res.assert_status(StatusCode::OK);
    let body = res.json();
    let types: Vec<&str> = body["included"]
        .as_array()
        .expect("included array")
        .iter()
        .map(|r| r["type"].as_str().unwrap())
        .collect();
    assert!(types.contains(&"authors"), "{types:?}");
    assert!(types.contains(&"tags"), "{types:?}");
    // List primaries carry their real to-many linkage, not empty arrays.
    assert!(
        !body["data"][0]["relationships"]["tags"]["data"]
            .as_array()
            .expect("tags linkage array")
            .is_empty()
    );
}

#[tokio::test]
async fn offset_and_cursor_resolve_include() {
    let app = support::seeded_app().await;
    for path in [
        "/articles/offset?include=author",
        "/articles/cursor?include=author",
    ] {
        let res = app
            .clone()
            .send(TestRequest::get(path).accept_json_api().build())
            .await;
        let res = res.assert_status(StatusCode::OK);
        let included = res.json()["included"]
            .as_array()
            .unwrap_or_else(|| panic!("{path}: included array"))
            .clone();
        assert!(
            included.iter().all(|r| r["type"] == "authors") && !included.is_empty(),
            "{path}: {included:?}"
        );
    }
}

#[tokio::test]
async fn offset_and_cursor_resolve_to_many_include() {
    let app = support::seeded_app().await;
    for path in [
        "/articles/offset?include=tags",
        "/articles/cursor?include=tags",
    ] {
        let res = app
            .clone()
            .send(TestRequest::get(path).accept_json_api().build())
            .await;
        let res = res.assert_status(StatusCode::OK);
        let included = res.json()["included"]
            .as_array()
            .unwrap_or_else(|| panic!("{path}: included array"))
            .clone();
        assert!(
            !included.is_empty() && included.iter().all(|r| r["type"] == "tags"),
            "{path}: {included:?}"
        );
    }
}

#[tokio::test]
async fn list_include_applies_fieldset_to_included() {
    let app = support::seeded_app().await;
    let res = app
        .send(
            TestRequest::get("/articles?include=author&fields[authors]=name")
                .accept_json_api()
                .build(),
        )
        .await;
    let res = res.assert_status(StatusCode::OK);
    let included = res.json()["included"]
        .as_array()
        .expect("included array")
        .clone();
    assert!(!included.is_empty());
    for author in &included {
        assert_eq!(author["type"], "authors");
        let attrs = author["attributes"].as_object().expect("attributes");
        let keys: Vec<&str> = attrs.keys().map(String::as_str).collect();
        assert_eq!(keys, ["name"], "{author}");
    }
}
