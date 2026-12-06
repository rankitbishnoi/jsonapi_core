//! Acceptance: one test per user-visible behaviour change in the CHANGELOG's
//! "Upgrading from http 0.4 / core 1.0" notes, driven through routers built
//! from public API only.

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use tower::ServiceExt;

use jsonapi_axum::testing::RouterTestExt;
use jsonapi_axum::{
    AtomicJsonApiResponse, ContentTypeLayer, JsonApi, JsonApiAtomic, JsonApiError, JsonApiLayer,
    JsonApiQuery, LidMap, NormalizeErrorsLayer, OffsetParams, PageNumberParams,
};
use jsonapi_core::atomic::AtomicOperation;
use jsonapi_core::{ATOMIC_EXT_URI, AtomicResponse, AtomicResult, PrimaryData};
use serde_json::{Value, json};

fn atomic_content_type() -> String {
    format!(r#"application/vnd.api+json; ext="{ATOMIC_EXT_URI}""#)
}

async fn list(_query: JsonApiQuery) -> StatusCode {
    StatusCode::OK
}

#[derive(Debug, Clone, jsonapi_core::JsonApi)]
#[jsonapi(type = "articles")]
struct Article {
    #[jsonapi(id)]
    id: String,
    title: String,
}

async fn write(_doc: JsonApi<Article>) -> StatusCode {
    StatusCode::OK
}

async fn paged(page: PageNumberParams<1, 50>) -> Response {
    let links = page.links_with_base("https://h/api", Some(3));
    let body = json!({"data": [], "links": serde_json::to_value(&links).unwrap()});
    (StatusCode::OK, body.to_string()).into_response()
}

async fn offset(page: OffsetParams<10, 50>) -> Response {
    let links = page.links(Some(10));
    let body = json!({"links": serde_json::to_value(&links).unwrap()});
    (StatusCode::OK, body.to_string()).into_response()
}

async fn nested_page(page: PageNumberParams<1, 50>) -> Response {
    let links = page.links(Some(3));
    let body = json!({"links": serde_json::to_value(&links).unwrap()});
    (StatusCode::OK, body.to_string()).into_response()
}

async fn atomic(
    JsonApiAtomic(request): JsonApiAtomic,
) -> Result<AtomicJsonApiResponse, JsonApiError> {
    let mut lids = LidMap::new();
    let mut results = Vec::new();
    for op in &request.operations {
        match op {
            AtomicOperation::Add { data, .. } => {
                if let PrimaryData::Single(resource) = data
                    && let Some(lid) = &resource.lid
                {
                    lids.insert(resource.r#type.clone(), lid.clone(), "42");
                }
            }
            AtomicOperation::Update { target, .. } => {
                if let Some(target_ref) = &target.r#ref {
                    lids.resolve_ref(target_ref)?;
                }
            }
            _ => {}
        }
        results.push(AtomicResult::default());
    }
    Ok(AtomicJsonApiResponse(AtomicResponse::new(results)))
}

fn app(layer: JsonApiLayer) -> Router {
    Router::new()
        .route("/articles", get(list).post(write).patch(write))
        .route("/pages", get(paged))
        .route("/offset", get(offset))
        .route("/api/articles", get(paged))
        .route("/ops", post(atomic))
        .layer(layer)
}

async fn send(router: Router, request: Request<Body>) -> (StatusCode, header::HeaderMap, Value) {
    let response = router.oneshot(request).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, headers, json)
}

fn get_status(router: Router, uri: &str) -> StatusCode {
    pollster::block_on(send(router, Request::get(uri).body(Body::empty()).unwrap())).0
}

fn post_atomic(router: Router, body: Value) -> (StatusCode, header::HeaderMap, Value) {
    pollster::block_on(send(
        router,
        Request::post("/ops")
            .header(header::CONTENT_TYPE, atomic_content_type())
            .body(Body::from(body.to_string()))
            .unwrap(),
    ))
}

fn atomic_layer() -> JsonApiLayer {
    JsonApiLayer::new().ext([ATOMIC_EXT_URI])
}

fn add_op(n: usize) -> Value {
    json!({"op": "add", "data": {"type": "people", "attributes": {"name": format!("p{n}")}}})
}

#[test]
fn unknown_query_param_is_400_and_allowlist_admits_it() {
    assert_eq!(
        get_status(app(JsonApiLayer::new()), "/articles?foo=1"),
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        get_status(
            app(JsonApiLayer::new().allow_query_params(["foo"])),
            "/articles?foo=1"
        ),
        StatusCode::OK
    );
}

#[test]
fn bare_page_needs_allowlist() {
    assert_eq!(
        get_status(app(JsonApiLayer::new()), "/articles?page=2"),
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        get_status(
            app(JsonApiLayer::new().allow_query_params(["page"])),
            "/articles?page=2"
        ),
        StatusCode::OK
    );
}

#[test]
fn atomic_content_type_without_ext_is_415() {
    let body = json!({"atomic:operations": [add_op(0)]});
    let (status, _, _) = post_atomic(app(JsonApiLayer::new()), body.clone());
    assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
    let (status, _, _) = post_atomic(app(atomic_layer()), body);
    assert_eq!(status, StatusCode::OK);
}

#[test]
fn vary_accept_is_set() {
    let (_, headers, _) = pollster::block_on(send(
        app(JsonApiLayer::new()),
        Request::get("/articles").body(Body::empty()).unwrap(),
    ));
    assert_eq!(headers[header::VARY], "Accept");
}

#[test]
fn json_api_atomic_end_to_end() {
    let body = json!({"atomic:operations": [
        {"op": "add", "data": {"type": "articles", "lid": "a", "attributes": {"title": "T"}}},
        {"op": "update",
         "ref": {"type": "articles", "lid": "a"},
         "data": {"type": "articles", "lid": "a", "attributes": {"title": "U"}}},
    ]});
    let (status, headers, doc) = post_atomic(app(atomic_layer()), body);
    assert_eq!(status, StatusCode::OK, "{doc}");
    assert!(
        headers[header::CONTENT_TYPE]
            .to_str()
            .unwrap()
            .contains(ATOMIC_EXT_URI)
    );
    assert_eq!(doc["atomic:results"].as_array().unwrap().len(), 2);

    // A lid that was never added is a 400, not a pass-through.
    let dangling = json!({"atomic:operations": [
        {"op": "update", "ref": {"type": "articles", "lid": "nope"},
         "data": {"type": "articles", "lid": "nope", "attributes": {}}},
    ]});
    let (status, _, _) = post_atomic(app(atomic_layer()), dangling);
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // A lid recorded under another type does not resolve.
    let wrong_type = json!({"atomic:operations": [
        {"op": "add", "data": {"type": "articles", "lid": "a", "attributes": {}}},
        {"op": "update", "ref": {"type": "people", "lid": "a"},
         "data": {"type": "people", "lid": "a", "attributes": {}}},
    ]});
    let (status, _, _) = post_atomic(app(atomic_layer()), wrong_type);
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[test]
fn atomic_operation_cap_is_413() {
    let at_cap = json!({"atomic:operations": (0..100).map(add_op).collect::<Vec<_>>()});
    let (status, _, _) = post_atomic(app(atomic_layer()), at_cap);
    assert_eq!(status, StatusCode::OK);

    let over = json!({"atomic:operations": (0..101).map(add_op).collect::<Vec<_>>()});
    let (status, _, doc) = post_atomic(app(atomic_layer()), over);
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE, "{doc}");
    assert_eq!(doc["errors"][0]["source"]["pointer"], "/atomic:operations");
}

#[test]
fn normalize_hides_500_body() {
    async fn boom() -> (StatusCode, &'static str) {
        (StatusCode::INTERNAL_SERVER_ERROR, "secret")
    }
    // `debug-errors` may be unified on by another workspace member; detect it
    // through the public error type instead of assuming the default build.
    let debug_errors = pollster::block_on(send(
        Router::new().route(
            "/",
            get(|| async { JsonApiError::internal("probe").into_response() }),
        ),
        Request::get("/").body(Body::empty()).unwrap(),
    ))
    .2["errors"][0]
        .get("detail")
        .is_some();

    let router = Router::new()
        .route("/boom", get(boom))
        .layer(NormalizeErrorsLayer::new());
    let (status, _, doc) = pollster::block_on(send(
        router,
        Request::get("/boom").body(Body::empty()).unwrap(),
    ));
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(doc["errors"][0]["status"], "500");
    if debug_errors {
        assert_eq!(doc["errors"][0]["detail"], "secret");
    } else {
        assert!(doc["errors"][0].get("detail").is_none(), "{doc}");
        assert!(!doc.to_string().contains("secret"), "{doc}");
    }
}

fn get_json(router: Router, uri: &str) -> (StatusCode, header::HeaderMap, Value) {
    pollster::block_on(send(router, Request::get(uri).body(Body::empty()).unwrap()))
}

fn body_for(method: &str, uri: &str) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/vnd.api+json")
        .body(Body::from(
            r#"{"data":{"type":"articles","id":"1","attributes":{"title":"t"}}}"#,
        ))
        .unwrap()
}

#[test]
fn content_type_layer_is_built_with_new() {
    let router = Router::new()
        .route("/articles", get(list))
        .layer(ContentTypeLayer::new());
    assert_eq!(get_status(router, "/articles"), StatusCode::OK);
}

#[test]
fn unknown_query_param_is_400_on_post_and_patch() {
    for method in ["POST", "PATCH"] {
        let (status, _, doc) = pollster::block_on(send(
            app(JsonApiLayer::new()),
            body_for(method, "/articles?foo=1"),
        ));
        assert_eq!(status, StatusCode::BAD_REQUEST, "{method}: {doc}");
        assert_eq!(doc["errors"][0]["source"]["parameter"], "foo");
        // Control: the same request without the parameter is accepted.
        let (status, _, _) = pollster::block_on(send(
            app(JsonApiLayer::new()),
            body_for(method, "/articles"),
        ));
        assert_eq!(status, StatusCode::OK, "{method}");
    }
}

#[test]
fn misused_query_families_are_400_without_allowlist() {
    for query in [
        "filter=x",
        "fields=x",
        "sort[x]=1",
        "include[x]=a",
        "page=1",
    ] {
        assert_eq!(
            get_status(app(JsonApiLayer::new()), &format!("/articles?{query}")),
            StatusCode::BAD_REQUEST,
            "{query}"
        );
    }
    // The bracketed, spec-defined forms stay accepted.
    for query in [
        "filter[x]=1",
        "fields[articles]=title",
        "sort=-a",
        "include=a",
    ] {
        assert_eq!(
            get_status(app(JsonApiLayer::new()), &format!("/articles?{query}")),
            StatusCode::OK,
            "{query}"
        );
    }
}

#[test]
fn atomic_accept_without_ext_is_406() {
    let accept = format!(r#"application/vnd.api+json; ext="{ATOMIC_EXT_URI}""#);
    let request = || {
        Request::get("/articles")
            .header(header::ACCEPT, accept.clone())
            .body(Body::empty())
            .unwrap()
    };
    let (status, _, _) = pollster::block_on(send(app(JsonApiLayer::new()), request()));
    assert_eq!(status, StatusCode::NOT_ACCEPTABLE);
    let (status, _, _) = pollster::block_on(send(app(atomic_layer()), request()));
    assert_eq!(status, StatusCode::OK);
}

#[test]
fn normalize_keeps_4xx_headers_and_json_message_detail() {
    async fn limited() -> Response {
        (
            StatusCode::TOO_MANY_REQUESTS,
            [
                (header::RETRY_AFTER, "30"),
                (header::CONTENT_TYPE, "application/json"),
            ],
            r#"{"message":"slow down"}"#,
        )
            .into_response()
    }
    let router = Router::new()
        .route("/limited", get(limited))
        .layer(NormalizeErrorsLayer::new());
    let (status, headers, doc) = get_json(router, "/limited");
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(headers[header::RETRY_AFTER], "30");
    assert_eq!(doc["errors"][0]["detail"], "slow down", "{doc}");
}

#[test]
fn pagination_links_with_base_does_not_repeat_mount_prefix() {
    let (status, _, doc) = get_json(
        app(JsonApiLayer::new()),
        "/api/articles?page[number]=1&page[size]=1",
    );
    assert_eq!(status, StatusCode::OK, "{doc}");
    let next = doc["links"]["next"].as_str().unwrap();
    assert!(next.starts_with("https://h/api/articles?"), "{next}");
    assert!(!next.contains("/api/api"), "{next}");
}

/// Regression pin, not an Upgrading item: pagination links built under
/// `Router::nest` keep the mount prefix.
#[test]
fn regression_nested_router_pagination_links_keep_mount_prefix() {
    let router = Router::new().nest("/api", Router::new().route("/articles", get(nested_page)));
    let (status, _, doc) = get_json(router, "/api/articles?page[number]=1&page[size]=1");
    assert_eq!(status, StatusCode::OK, "{doc}");
    let next = doc["links"]["next"].as_str().unwrap();
    assert!(next.starts_with("/api/articles?"), "{next}");
}

#[test]
fn page_offset_of_u64_max_does_not_panic() {
    let (status, _, doc) = get_json(
        app(JsonApiLayer::new()),
        "/offset?page[offset]=18446744073709551615&page[limit]=5",
    );
    assert_eq!(status, StatusCode::OK, "{doc}");
}

#[test]
#[should_panic(expected = "Content-Type")]
fn assert_json_api_content_type_rejects_lookalike() {
    async fn lookalike() -> Response {
        ([(header::CONTENT_TYPE, "application/vnd.api+jsonx")], "{}").into_response()
    }
    let router = Router::new().route("/", get(lookalike));
    pollster::block_on(router.send(Request::get("/").body(Body::empty()).unwrap()))
        .assert_json_api_content_type();
}

#[test]
fn raw_identifier_field_serializes_unraw_and_old_spelling_parses() {
    #[derive(Debug, Clone, PartialEq, jsonapi_core::JsonApi)]
    #[jsonapi(type = "games")]
    struct Game {
        #[jsonapi(id)]
        id: String,
        r#match: String,
    }
    let value = serde_json::to_value(Game {
        id: "1".into(),
        r#match: "x".into(),
    })
    .unwrap();
    assert_eq!(value["attributes"]["match"], "x");
    assert!(value["attributes"].get("r#match").is_none(), "{value}");

    let old = br#"{"data":{"type":"games","id":"1","attributes":{"r#match":"x"}}}"#;
    let doc = jsonapi_core::Document::<Game>::from_slice(old).unwrap();
    let jsonapi_core::Document::Data {
        data: jsonapi_core::PrimaryData::Single(game),
        ..
    } = doc
    else {
        panic!("expected a single resource");
    };
    assert_eq!(game.r#match, "x");
}

#[test]
fn validate_lid_refs_rejects_wrong_type_ref() {
    let parse = |ref_type: &str| -> jsonapi_core::atomic::AtomicRequest {
        serde_json::from_value(json!({"atomic:operations": [
            {"op": "add", "data": {"type": "articles", "lid": "a", "attributes": {}}},
            {"op": "update", "ref": {"type": ref_type, "lid": "a"},
             "data": {"type": ref_type, "lid": "a", "attributes": {}}},
        ]}))
        .unwrap()
    };
    assert!(parse("articles").validate_lid_refs().is_ok());
    assert!(parse("people").validate_lid_refs().is_err());
}

#[test]
fn normalize_rewrites_lookalike_and_passes_upper_case_through() {
    async fn lookalike() -> Response {
        (
            StatusCode::CONFLICT,
            [(header::CONTENT_TYPE, "application/vnd.api+jsonx")],
            "taken",
        )
            .into_response()
    }
    async fn upper() -> Response {
        (
            StatusCode::CONFLICT,
            [(header::CONTENT_TYPE, "APPLICATION/VND.API+JSON")],
            r#"{"errors":[{"status":"409","title":"mine"}]}"#,
        )
            .into_response()
    }
    let router = || {
        Router::new()
            .route("/lookalike", get(lookalike))
            .route("/upper", get(upper))
            .layer(NormalizeErrorsLayer::new())
    };
    let (status, headers, doc) = get_json(router(), "/lookalike");
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(headers[header::CONTENT_TYPE], "application/vnd.api+json");
    assert_eq!(doc["errors"][0]["detail"], "taken", "{doc}");

    let (status, headers, doc) = get_json(router(), "/upper");
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(headers[header::CONTENT_TYPE], "APPLICATION/VND.API+JSON");
    assert_eq!(doc["errors"][0]["title"], "mine", "{doc}");
}

#[test]
fn unadvertised_non_atomic_ext_is_415_on_post_and_delete() {
    async fn gone() -> StatusCode {
        StatusCode::NO_CONTENT
    }
    let router = |layer: JsonApiLayer| {
        Router::new()
            .route("/articles", post(write).delete(gone))
            .layer(layer)
    };
    let ext = r#"application/vnd.api+json; ext="https://example.com/ext/version""#;
    for method in ["POST", "DELETE"] {
        let request = || {
            Request::builder()
                .method(method)
                .uri("/articles")
                .header(header::CONTENT_TYPE, ext)
                .body(Body::from(
                    r#"{"data":{"type":"articles","id":"1","attributes":{"title":"t"}}}"#,
                ))
                .unwrap()
        };
        let (status, _, doc) = pollster::block_on(send(router(JsonApiLayer::new()), request()));
        assert_eq!(
            status,
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "{method}: {doc}"
        );
        // Advertising the extension admits it.
        let advertised = JsonApiLayer::new().ext(["https://example.com/ext/version"]);
        let (status, _, doc) = pollster::block_on(send(router(advertised), request()));
        assert!(status.is_success(), "{method}: {status} {doc}");
    }
}

#[test]
fn normalize_gives_no_detail_for_a_4xx_body_over_16_kib() {
    async fn big() -> Response {
        (StatusCode::BAD_REQUEST, "x".repeat(16 * 1024 + 1)).into_response()
    }
    let router = Router::new()
        .route("/big", get(big))
        .layer(NormalizeErrorsLayer::new());
    let (status, _, doc) = get_json(router, "/big");
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(doc["errors"][0].get("detail").is_none(), "{doc}");
}

#[test]
fn json_api_atomic_const_parameter_raises_the_cap() {
    async fn bulk(JsonApiAtomic(request): JsonApiAtomic<150>) -> String {
        request.operations.len().to_string()
    }
    let router = || {
        Router::new()
            .route("/ops", post(bulk))
            .layer(atomic_layer())
    };
    let over_default = json!({"atomic:operations": (0..120).map(add_op).collect::<Vec<_>>()});
    let (status, _, _) = post_atomic(router(), over_default);
    assert_eq!(status, StatusCode::OK);
    let over_cap = json!({"atomic:operations": (0..151).map(add_op).collect::<Vec<_>>()});
    let (status, _, doc) = post_atomic(router(), over_cap);
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE, "{doc}");
}

#[test]
fn existing_vary_is_kept_next_to_accept() {
    async fn varies() -> Response {
        ([(header::VARY, "Origin")], "ok").into_response()
    }
    let router = Router::new()
        .route("/v", get(varies))
        .layer(JsonApiLayer::new());
    let (_, headers, _) = get_json(router, "/v");
    let vary: Vec<&str> = headers
        .get_all(header::VARY)
        .iter()
        .map(|v| v.to_str().unwrap())
        .collect();
    assert!(vary.contains(&"Origin"), "{vary:?}");
    assert!(vary.iter().any(|v| v.contains("Accept")), "{vary:?}");
}

#[test]
fn links_with_origin_only_base_are_unchanged() {
    async fn origin(page: PageNumberParams<1, 50>) -> Response {
        let links = page.links_with_base("https://h", Some(3));
        let body = json!({"links": serde_json::to_value(&links).unwrap()});
        (StatusCode::OK, body.to_string()).into_response()
    }
    let router = Router::new().route("/api/articles", get(origin));
    let (status, _, doc) = get_json(router, "/api/articles?page[number]=1&page[size]=1");
    assert_eq!(status, StatusCode::OK, "{doc}");
    let next = doc["links"]["next"].as_str().unwrap();
    assert!(next.starts_with("https://h/api/articles?"), "{next}");
}

#[derive(Debug, Clone, jsonapi_core::JsonApi)]
#[jsonapi(type = "games")]
struct Game {
    #[jsonapi(id)]
    id: String,
    r#match: String,
}

#[test]
fn omitted_raw_identifier_field_is_422() {
    // A missing raw-identifier attribute is `MissingAttribute` (422), as in
    // core 1.0.
    async fn create(_doc: JsonApi<Game>) -> StatusCode {
        StatusCode::OK
    }
    let router = Router::new()
        .route("/games", post(create))
        .layer(JsonApiLayer::new());
    let request = Request::post("/games")
        .header(header::CONTENT_TYPE, "application/vnd.api+json")
        .body(Body::from(
            r#"{"data":{"type":"games","id":"1","attributes":{}}}"#,
        ))
        .unwrap();
    let (status, _, doc) = pollster::block_on(send(router, request));
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{doc}");
}

#[test]
fn allowlist_admits_bare_filter_and_fields() {
    let layer = || JsonApiLayer::new().allow_query_params(["filter", "fields"]);
    for query in ["filter=x", "fields=title"] {
        assert_eq!(
            get_status(app(layer()), &format!("/articles?{query}")),
            StatusCode::OK,
            "{query}"
        );
    }
}

#[test]
fn page_number_next_is_omitted_at_u64_max() {
    async fn open(page: PageNumberParams<1, 50>) -> Response {
        let links = page.links(None);
        let body = json!({"links": serde_json::to_value(&links).unwrap()});
        (StatusCode::OK, body.to_string()).into_response()
    }
    let router = Router::new().route("/open", get(open));
    let (status, _, doc) = get_json(
        router,
        "/open?page[number]=18446744073709551615&page[size]=1",
    );
    assert_eq!(status, StatusCode::OK, "{doc}");
    assert!(doc["links"].get("prev").is_some(), "{doc}");
    assert!(doc["links"].get("next").is_none(), "{doc}");
}

#[test]
fn misused_query_family_is_400_on_post_and_patch() {
    for method in ["POST", "PATCH"] {
        let (status, _, doc) = pollster::block_on(send(
            app(JsonApiLayer::new()),
            body_for(method, "/articles?filter=x"),
        ));
        assert_eq!(status, StatusCode::BAD_REQUEST, "{method}: {doc}");
        assert_eq!(doc["errors"][0]["source"]["parameter"], "filter");
    }
}
