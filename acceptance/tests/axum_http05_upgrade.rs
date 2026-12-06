//! Acceptance: one test per user-visible behaviour change in the CHANGELOG's
//! "Upgrading from http 0.4 / core 1.0" notes, driven through routers built
//! from public API only.

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use tower::ServiceExt;

use jsonapi_axum::{
    AtomicJsonApiResponse, JsonApiAtomic, JsonApiError, JsonApiLayer, JsonApiQuery, LidMap,
    NormalizeErrorsLayer, PageNumberParams,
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

async fn paged(page: PageNumberParams<10, 50>) -> Response {
    let links = page.links(Some(30));
    let body = json!({"data": [], "links": serde_json::to_value(&links).unwrap()});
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
        .route("/articles", get(list))
        .route("/pages", get(paged))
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
}

#[test]
fn pagination_extractors_build_links() {
    let (status, _, doc) = pollster::block_on(send(
        app(JsonApiLayer::new()),
        Request::get("/pages?page[number]=2")
            .body(Body::empty())
            .unwrap(),
    ));
    assert_eq!(status, StatusCode::OK, "{doc}");
    assert!(doc["links"]["prev"].is_string(), "{doc}");
    assert!(doc["links"]["next"].is_string(), "{doc}");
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
