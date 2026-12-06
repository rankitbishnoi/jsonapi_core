//! Pagination extractors: per-route default/max, clamping, and link building.

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use axum::routing::get;
use serde_json::{Value, json};
use tower::ServiceExt;

use jsonapi_axum::{CursorParams, OffsetParams, PageNumberParams};

async fn number(p: PageNumberParams<5, 50>) -> axum::Json<Value> {
    let w = p.window();
    axum::Json(json!({
        "limit": w.limit, "offset": w.offset, "number": w.number,
        "links": p.links(Some(35)),
    }))
}

async fn offset(p: OffsetParams<5, 50>) -> axum::Json<Value> {
    let w = p.window();
    axum::Json(json!({
        "limit": w.limit, "offset": w.offset,
        "links": p.links(Some(35)),
    }))
}

async fn cursor(p: CursorParams<5, 50>) -> axum::Json<Value> {
    axum::Json(json!({
        "size": p.size(),
        "page_size": p.page().size,
        "links": p.links(Some("c".into()), None),
        "based": p.links_with_base("https://api.x", Some("c".into()), None),
    }))
}

async fn cursor_prev(p: CursorParams<5, 50>) -> axum::Json<Value> {
    axum::Json(json!({ "links": p.links(None, Some("p".into())) }))
}

fn app() -> Router {
    Router::new()
        .route("/things", get(number))
        .route("/things/offset", get(offset))
        .route("/things/cursor", get(cursor))
        .route("/things/cursor-prev", get(cursor_prev))
}

async fn fetch(uri: &str) -> (StatusCode, Value) {
    let request = Request::builder().uri(uri).body(Body::empty()).unwrap();
    let response = app().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

fn href<'a>(json: &'a Value, key: &str, rel: &str) -> &'a str {
    json[key][rel]
        .as_str()
        .unwrap_or_else(|| panic!("{rel}: {json}"))
}

#[tokio::test]
async fn page_number_defaults() {
    let (status, json) = fetch("/things").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json["limit"], 5);
}

#[tokio::test]
async fn page_number_clamps_zero_and_max() {
    let (_, json) = fetch("/things?page[size]=0").await;
    assert_eq!(json["limit"], 1);
    let (_, json) = fetch("/things?page[size]=10000").await;
    assert_eq!(json["limit"], 50);
}

#[tokio::test]
async fn page_number_bad_size_400() {
    let (status, json) = fetch("/things?page[size]=abc").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(json["errors"][0]["source"]["parameter"], "page[size]");
}

#[tokio::test]
async fn page_number_links_preserve_sort() {
    let (status, json) = fetch("/things?sort=-title&page[number]=2&page[size]=10").await;
    assert_eq!(status, StatusCode::OK);
    let next = href(&json, "links", "next");
    assert!(next.contains("sort=-title"), "{next}");
    assert!(next.contains("page[number]=3"), "{next}");
}

#[tokio::test]
async fn offset_clamps() {
    let (_, json) = fetch("/things/offset").await;
    assert_eq!(json["limit"], 5);
    let (_, json) = fetch("/things/offset?page[limit]=0").await;
    assert_eq!(json["limit"], 1);
    let (_, json) = fetch("/things/offset?page[limit]=10000&page[offset]=7").await;
    assert_eq!(json["limit"], 50);
    assert_eq!(json["offset"], 7);
    let (status, json) = fetch("/things/offset?page[limit]=abc").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(json["errors"][0]["source"]["parameter"], "page[limit]");
}

#[tokio::test]
async fn cursor_links_use_request_path_and_params() {
    let (status, json) = fetch("/things/cursor?sort=title&page[size]=2").await;
    assert_eq!(status, StatusCode::OK);
    let next = href(&json, "links", "next");
    assert!(next.starts_with("/things/cursor?"), "{next}");
    assert!(next.contains("sort=title"), "{next}");
    assert!(next.contains("page[after]=c"), "{next}");
}

#[tokio::test]
async fn cursor_with_base() {
    let (_, json) = fetch("/things/cursor?page[size]=2").await;
    let next = href(&json, "based", "next");
    assert!(next.starts_with("https://api.x/things/cursor"), "{next}");
}

#[tokio::test]
async fn cursor_size_clamped() {
    let (_, json) = fetch("/things/cursor?page[size]=0").await;
    assert_eq!(json["size"], 1);
    assert_eq!(json["page_size"], 1);
    let (_, json) = fetch("/things/cursor").await;
    assert_eq!(json["size"], 5);
    let (_, json) = fetch("/things/cursor?page[size]=999").await;
    assert_eq!(json["size"], 50);
}

#[tokio::test]
async fn negative_and_non_numeric_sizes_are_400() {
    for uri in [
        "/things?page[size]=-1",
        "/things/cursor?page[size]=abc",
        "/things/cursor?page[size]=-1",
    ] {
        let (status, json) = fetch(uri).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}");
        assert_eq!(
            json["errors"][0]["source"]["parameter"], "page[size]",
            "{uri}"
        );
    }
}

#[tokio::test]
async fn cursor_prev_link_emitted_without_next() {
    let (status, json) = fetch("/things/cursor-prev?sort=title&page[size]=2").await;
    assert_eq!(status, StatusCode::OK);
    let prev = href(&json, "links", "prev");
    assert!(prev.starts_with("/things/cursor-prev?"), "{prev}");
    assert!(prev.contains("sort=title"), "{prev}");
    assert!(prev.contains("page[before]=p"), "{prev}");
    assert!(json["links"].get("next").is_none(), "{json}");
}

#[tokio::test]
async fn unknown_param_rejected() {
    let (status, json) = fetch("/things/cursor?foo=1").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(json["errors"][0]["source"]["parameter"], "foo");
}

async fn nested_fetch(uri: &str) -> Value {
    let request = Request::builder().uri(uri).body(Body::empty()).unwrap();
    let inner = Router::new()
        .route("/articles", get(number))
        .route("/articles/cursor", get(cursor));
    let response = Router::new()
        .nest("/api", inner)
        .oneshot(request)
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

#[tokio::test]
async fn page_number_links_keep_the_nest_prefix() {
    let json = nested_fetch("/api/articles?page[number]=2&page[size]=10").await;
    let next = href(&json, "links", "next");
    assert!(next.starts_with("/api/articles?"), "{next}");
    assert!(next.contains("page[number]=3"), "{next}");
    assert!(next.contains("page[size]=10"), "{next}");
}

#[tokio::test]
async fn cursor_links_keep_the_nest_prefix() {
    let json = nested_fetch("/api/articles/cursor?page[size]=10").await;
    let next = href(&json, "links", "next");
    assert!(next.starts_with("/api/articles/cursor?"), "{next}");
    assert!(next.contains("page[size]=10"), "{next}");
}

#[tokio::test]
async fn offset_u64_max_is_not_a_panic() {
    let (status, json) =
        fetch("/things/offset?page[offset]=18446744073709551615&page[limit]=1").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json["limit"], 1);
}

#[tokio::test]
async fn page_number_u64_max_has_no_next() {
    let (status, json) = fetch("/things?page[number]=18446744073709551615").await;
    assert_eq!(status, StatusCode::OK);
    assert!(json["links"].get("next").is_none(), "{json}");
}

#[tokio::test]
async fn offset_links_keep_nest_prefix() {
    let request = Request::builder()
        .uri("/api/articles?page[offset]=5&page[limit]=5")
        .body(Body::empty())
        .unwrap();
    let response = Router::new()
        .nest("/api", Router::new().route("/articles", get(offset)))
        .oneshot(request)
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let json: Value = serde_json::from_slice(&bytes).unwrap();
    let next = href(&json, "links", "next");
    assert!(next.starts_with("/api/articles?"), "{next}");
}
