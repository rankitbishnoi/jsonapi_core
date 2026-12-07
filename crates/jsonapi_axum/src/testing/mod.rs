//! In-process test utilities, behind the `testing` feature.
//!
//! These cut the `oneshot` + build-request + collect-body + parse-JSON
//! boilerplate that every JSON:API server test repeats, without hiding intent:
//!
//! 1. [`TestRequest`] builds an `axum` [`Request`] with JSON:API defaults
//!    (POST/PATCH/PUT get the `application/vnd.api+json` `Content-Type` unless
//!    you override it);
//! 2. [`RouterTestExt::send`] drives a [`Router`] with `oneshot` and collects the
//!    response into a [`JsonApiTestResponse`];
//! 3. [`JsonApiTestResponse`]'s `assert_*` methods chain, each panicking with a
//!    clear message, and its accessors (`json`/`data`/`errors`/`header`) drop you
//!    down to raw values for anything bespoke.
//!
//! Helpers are **async** — bring your own runtime (`#[tokio::test]`); nothing
//! blocks internally.
//!
//! ```no_run
//! use axum::Router;
//! use jsonapi_axum::testing::{RouterTestExt, TestRequest};
//! use http::StatusCode;
//!
//! # async fn run(app: Router) {
//! app.send(TestRequest::get("/articles/404").build())
//!     .await
//!     .assert_status(StatusCode::NOT_FOUND)
//!     .assert_json_api_content_type()
//!     .assert_error(404);
//! # }
//! ```

use std::future::Future;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::response::Response;
use bytes::Bytes;
use http::header::{self, HeaderName, HeaderValue};
use http::{HeaderMap, Method, Request, StatusCode};
use serde::Serialize;
use serde_json::Value;
use tower::ServiceExt;

use jsonapi_http::JSON_API_MEDIA_TYPE;

pub mod conformance;

pub use conformance::{Check, ConformanceCheck, ConformanceReport};

/// Builder for an `axum` request with JSON:API defaults. Start from a method
/// constructor ([`get`](Self::get) / [`post`](Self::post) / [`patch`](Self::patch)
/// / [`delete`](Self::delete)), set body/headers, then [`build`](Self::build).
///
/// A body-bearing method (POST/PATCH/PUT) is given the JSON:API `Content-Type`
/// automatically — unless you set one yourself (e.g. to construct a deliberately
/// wrong request alongside [`raw_body`](Self::raw_body)).
#[must_use = "call `.build()` to produce the request"]
pub struct TestRequest {
    method: Method,
    uri: String,
    headers: HeaderMap,
    body: Body,
}

impl TestRequest {
    fn new(method: Method, uri: impl Into<String>) -> Self {
        Self {
            method,
            uri: uri.into(),
            headers: HeaderMap::new(),
            body: Body::empty(),
        }
    }

    /// A `GET` request.
    pub fn get(uri: impl Into<String>) -> Self {
        Self::new(Method::GET, uri)
    }

    /// A `POST` request (JSON:API `Content-Type` defaulted at build time).
    pub fn post(uri: impl Into<String>) -> Self {
        Self::new(Method::POST, uri)
    }

    /// A `PATCH` request (JSON:API `Content-Type` defaulted at build time).
    pub fn patch(uri: impl Into<String>) -> Self {
        Self::new(Method::PATCH, uri)
    }

    /// A `DELETE` request.
    pub fn delete(uri: impl Into<String>) -> Self {
        Self::new(Method::DELETE, uri)
    }

    /// Set an arbitrary header (overriding any default for that name).
    pub fn header(mut self, name: HeaderName, value: &str) -> Self {
        self.headers.insert(
            name,
            HeaderValue::from_str(value).expect("valid header value"),
        );
        self
    }

    /// Set `Content-Type: application/vnd.api+json` explicitly. Rarely needed —
    /// body-bearing methods default to it — but handy on a `GET`.
    pub fn content_type_json_api(self) -> Self {
        self.header(header::CONTENT_TYPE, JSON_API_MEDIA_TYPE)
    }

    /// Set `Accept: application/vnd.api+json`.
    pub fn accept_json_api(self) -> Self {
        self.header(header::ACCEPT, JSON_API_MEDIA_TYPE)
    }

    /// Serialize a JSON:API document (typed or dynamic) as the request body.
    pub fn body_document<D: Serialize>(mut self, document: &D) -> Self {
        let bytes = serde_json::to_vec(document).expect("document serializes to JSON");
        self.body = Body::from(bytes);
        self
    }

    /// Set the body from a `serde_json::Value`.
    pub fn body_json(mut self, value: &Value) -> Self {
        self.body = Body::from(value.to_string());
        self
    }

    /// Set the body from raw bytes — for malformed-input tests (invalid JSON,
    /// wrong shape). Pair with [`header`](Self::header) to override the
    /// `Content-Type` when you need a deliberately non-conforming request.
    pub fn raw_body(mut self, body: impl Into<Bytes>) -> Self {
        self.body = Body::from(body.into());
        self
    }

    /// Finish building. Body-bearing methods without an explicit `Content-Type`
    /// get the JSON:API media type.
    #[must_use]
    pub fn build(self) -> Request<Body> {
        let mut headers = self.headers;
        let is_body_method = matches!(self.method, Method::POST | Method::PATCH | Method::PUT);
        if is_body_method && !headers.contains_key(header::CONTENT_TYPE) {
            headers.insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static(JSON_API_MEDIA_TYPE),
            );
        }

        let mut builder = Request::builder().method(self.method).uri(self.uri);
        for (name, value) in &headers {
            builder = builder.header(name, value);
        }
        builder.body(self.body).expect("valid request")
    }
}

/// Drive a [`Router`] in-process and collect the response. Implemented for
/// [`Router`]; call [`send`](Self::send) with a built [`TestRequest`].
pub trait RouterTestExt {
    /// Run `request` against this router via `oneshot` and collect the response.
    fn send(self, request: Request<Body>) -> impl Future<Output = JsonApiTestResponse> + Send;
}

impl RouterTestExt for Router {
    async fn send(self, request: Request<Body>) -> JsonApiTestResponse {
        let response = self
            .oneshot(request)
            .await
            .expect("router response is infallible");
        JsonApiTestResponse::collect(response).await
    }
}

/// Lets the status assertions accept either a bare `u16` or a typed
/// [`StatusCode`], so `assert_status(404)` and `assert_status(StatusCode::NOT_FOUND)`
/// both work. (`u16` only implements `TryFrom<StatusCode>`, not `Into`, hence the
/// dedicated trait.)
pub trait IntoStatusCode {
    /// Convert into a [`StatusCode`], panicking only if a `u16` is out of the
    /// valid `100..=999` range — a test-authoring mistake, surfaced eagerly.
    fn into_status_code(self) -> StatusCode;
}

impl IntoStatusCode for StatusCode {
    fn into_status_code(self) -> StatusCode {
        self
    }
}

impl IntoStatusCode for u16 {
    fn into_status_code(self) -> StatusCode {
        StatusCode::from_u16(self).expect("invalid HTTP status code in test assertion")
    }
}

/// A collected response: status, headers, and the parsed JSON body (`None` for
/// an empty body such as a `204`, or a non-JSON body).
#[derive(Debug, Clone)]
pub struct JsonApiTestResponse {
    /// The response status.
    pub status: StatusCode,
    /// The response headers.
    pub headers: HeaderMap,
    /// The parsed JSON body, or `None` when the body was empty / not JSON.
    pub body: Option<Value>,
}

impl JsonApiTestResponse {
    async fn collect(response: Response) -> Self {
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("collect response body");
        let body = if bytes.is_empty() {
            None
        } else {
            serde_json::from_slice(&bytes).ok()
        };
        Self {
            status,
            headers,
            body,
        }
    }

    /// Assert the response status. Accepts a `u16` or a [`StatusCode`].
    pub fn assert_status(self, expected: impl IntoStatusCode) -> Self {
        let expected = expected.into_status_code();
        assert_eq!(
            self.status, expected,
            "expected status {expected}, got {} (body: {:?})",
            self.status, self.body
        );
        self
    }

    /// Assert the response `Content-Type` is `application/vnd.api+json`: the
    /// media-type essence must match exactly (case-insensitively), and any
    /// `ext`/`profile` parameters are ignored. `application/vnd.api+jsonx`
    /// fails.
    pub fn assert_json_api_content_type(self) -> Self {
        let content_type = self
            .headers
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("");
        assert!(
            is_json_api_media_type(content_type),
            "expected `Content-Type` {JSON_API_MEDIA_TYPE}, got {content_type:?}"
        );
        self
    }

    /// Assert `errors[0].status` equals `status` (compared as the JSON:API
    /// string it is serialized as). Accepts a `u16` or a [`StatusCode`].
    pub fn assert_error(self, status: impl IntoStatusCode) -> Self {
        let status = status.into_status_code();
        let expected = status.as_u16().to_string();
        let got = self.first_error().get("status").and_then(Value::as_str);
        assert_eq!(
            got,
            Some(expected.as_str()),
            "expected errors[0].status {expected:?}, got {got:?}"
        );
        self
    }

    /// Assert `errors[0].source.pointer` equals `pointer`.
    pub fn assert_error_pointer(self, pointer: &str) -> Self {
        let got = self
            .first_error()
            .pointer("/source/pointer")
            .and_then(Value::as_str);
        assert_eq!(
            got,
            Some(pointer),
            "expected errors[0].source.pointer {pointer:?}, got {got:?}"
        );
        self
    }

    /// Assert `errors[0].source.parameter` equals `parameter`.
    pub fn assert_error_parameter(self, parameter: &str) -> Self {
        let got = self
            .first_error()
            .pointer("/source/parameter")
            .and_then(Value::as_str);
        assert_eq!(
            got,
            Some(parameter),
            "expected errors[0].source.parameter {parameter:?}, got {got:?}"
        );
        self
    }

    /// Assert the number of members in the `errors` array.
    pub fn assert_error_count(self, count: usize) -> Self {
        let got = self.errors().as_array().map_or(0, std::vec::Vec::len);
        assert_eq!(got, count, "expected {count} error(s), got {got}");
        self
    }

    /// Assert `data` is a single resource object with this `type` and `id`.
    pub fn assert_resource(self, type_: &str, id: &str) -> Self {
        let data = self.data();
        assert!(
            data.is_object() && has_identity(data, type_, id),
            "expected `data` to be resource {type_}/{id}, got {data}"
        );
        self
    }

    /// Assert `data` is an array of exactly `n` members.
    pub fn assert_collection_len(self, n: usize) -> Self {
        let data = self.data();
        assert!(
            data.as_array().is_some_and(|members| members.len() == n),
            "expected `data` to be an array of length {n}, got {data}"
        );
        self
    }

    /// Assert `data` is an array containing a resource with this `type` and `id`.
    pub fn assert_contains_resource(self, type_: &str, id: &str) -> Self {
        let data = self.data();
        assert!(
            data.as_array()
                .is_some_and(|members| members.iter().any(|m| has_identity(m, type_, id))),
            "expected `data` to contain resource {type_}/{id}, got {data}"
        );
        self
    }

    /// Assert the top-level `included` array contains a resource with this
    /// `type` and `id`.
    pub fn assert_included(self, type_: &str, id: &str) -> Self {
        let included = self.json().get("included");
        assert!(
            included
                .and_then(Value::as_array)
                .is_some_and(|members| members.iter().any(|m| has_identity(m, type_, id))),
            "expected `included` to contain resource {type_}/{id}, got {included:?}"
        );
        self
    }

    /// Assert the document has a top-level link `name` (a string or a link
    /// object). A JSON `null` value means "no link" and fails.
    pub fn assert_link(self, name: &str) -> Self {
        let links = self.json().get("links");
        assert!(
            links
                .and_then(|links| links.get(name))
                .is_some_and(|link| !link.is_null()),
            "expected top-level link `{name}`, got links {links:?}"
        );
        self
    }

    /// Assert top-level link `name` points at `href`, whether it is serialized
    /// as a string or as an object with an `href` member.
    pub fn assert_link_eq(self, name: &str, href: &str) -> Self {
        let link = self.json().get("links").and_then(|links| links.get(name));
        let got = link.and_then(|link| link.as_str().or_else(|| link.get("href")?.as_str()));
        assert_eq!(
            got,
            Some(href),
            "expected top-level link `{name}` to be {href:?}, got {link:?}"
        );
        self
    }

    /// Assert any value of header `name` equals `value`.
    pub fn assert_header(self, name: &str, value: &str) -> Self {
        let matched = self
            .headers
            .get_all(name)
            .iter()
            .any(|candidate| candidate.to_str().is_ok_and(|got| got == value));
        assert!(
            matched,
            "expected header `{name}` to have value {value:?}, got {:?}",
            self.headers.get_all(name).iter().collect::<Vec<_>>()
        );
        self
    }

    /// The parsed JSON body. Panics if the response had no JSON body.
    #[must_use]
    pub fn json(&self) -> &Value {
        self.body
            .as_ref()
            .expect("response had no JSON body to inspect")
    }

    /// The document's `data` member. Panics if absent.
    #[must_use]
    pub fn data(&self) -> &Value {
        self.json()
            .get("data")
            .expect("response document has no `data` member")
    }

    /// The document's `errors` member. Panics if absent.
    #[must_use]
    pub fn errors(&self) -> &Value {
        self.json()
            .get("errors")
            .expect("response document has no `errors` member")
    }

    /// A response header value as a string, if present and valid UTF-8.
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).and_then(|value| value.to_str().ok())
    }

    /// The first member of `errors`, panicking if the array is absent or empty.
    fn first_error(&self) -> &Value {
        self.errors()
            .as_array()
            .expect("`errors` is an array")
            .first()
            .expect("`errors` array is empty")
    }
}

/// Whether a `Content-Type` value's media-type essence (before any `;`
/// parameters, trimmed) is `application/vnd.api+json`, ignoring case.
fn is_json_api_media_type(content_type: &str) -> bool {
    let essence = content_type.split(';').next().unwrap_or("").trim();
    essence.eq_ignore_ascii_case(JSON_API_MEDIA_TYPE)
}

/// Whether a JSON value is a resource (or identifier) object with this
/// `type` and `id`.
fn has_identity(value: &Value, type_: &str, id: &str) -> bool {
    value.get("type").and_then(Value::as_str) == Some(type_)
        && value.get("id").and_then(Value::as_str) == Some(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ApiErrorExt;
    use axum::routing::{get, post};
    use serde_json::json;

    /// A tiny router: `GET /ok` → a data document; `POST /boom` → a JSON:API
    /// error via our own error responder; `GET /empty` → `204`.
    fn app() -> Router {
        async fn ok() -> crate::JsonApiResponse<jsonapi_core::Resource> {
            let resource = jsonapi_core::Resource::new("articles")
                .with_id("1")
                .with_attributes(json!({"title": "Hi"}));
            crate::JsonApiResponse::new(jsonapi_core::DocumentBuilder::single(resource).build())
        }
        async fn boom() -> crate::JsonApiError {
            crate::JsonApiError::from_api_error(
                crate::with_status(StatusCode::UNPROCESSABLE_ENTITY)
                    .pointer("/data/attributes/title")
                    .detail("must not be empty"),
            )
        }
        async fn empty() -> StatusCode {
            StatusCode::NO_CONTENT
        }
        Router::new()
            .route("/ok", get(ok))
            .route("/boom", post(boom))
            .route("/empty", get(empty))
    }

    #[test]
    fn build_defaults_content_type_for_body_methods_only() {
        let post = TestRequest::post("/x").body_json(&json!({"a": 1})).build();
        assert_eq!(
            post.headers().get(header::CONTENT_TYPE).unwrap(),
            JSON_API_MEDIA_TYPE
        );

        let get = TestRequest::get("/x").build();
        assert!(get.headers().get(header::CONTENT_TYPE).is_none());
    }

    #[test]
    fn explicit_header_overrides_the_content_type_default() {
        let request = TestRequest::post("/x")
            .header(header::CONTENT_TYPE, "text/plain")
            .raw_body("not json")
            .build();
        assert_eq!(
            request.headers().get(header::CONTENT_TYPE).unwrap(),
            "text/plain"
        );
    }

    #[test]
    #[should_panic(expected = "expected `Content-Type`")]
    fn json_api_content_type_assertion_rejects_lookalike_media_type() {
        async fn lookalike() -> ([(HeaderName, &'static str); 1], &'static str) {
            ([(header::CONTENT_TYPE, "application/vnd.api+jsonx")], "{}")
        }
        pollster::block_on(async {
            Router::new()
                .route("/x", get(lookalike))
                .send(TestRequest::get("/x").build())
                .await
                .assert_json_api_content_type();
        });
    }

    #[test]
    fn json_api_content_type_assertion_ignores_parameters_and_case() {
        async fn with_params() -> ([(HeaderName, &'static str); 1], &'static str) {
            (
                [(header::CONTENT_TYPE, "Application/VND.API+JSON ; ext=\"x\"")],
                "{}",
            )
        }
        pollster::block_on(async {
            Router::new()
                .route("/x", get(with_params))
                .send(TestRequest::get("/x").build())
                .await
                .assert_json_api_content_type();
        });
    }

    #[test]
    fn send_collects_a_data_document() {
        pollster::block_on(async {
            let response = app().send(TestRequest::get("/ok").build()).await;
            response
                .clone()
                .assert_status(StatusCode::OK)
                .assert_json_api_content_type();
            assert_eq!(response.data()["attributes"]["title"], "Hi");
        });
    }

    #[test]
    fn send_collects_and_asserts_an_error_document() {
        pollster::block_on(async {
            app()
                .send(TestRequest::post("/boom").body_json(&json!({})).build())
                .await
                .assert_status(StatusCode::UNPROCESSABLE_ENTITY)
                .assert_json_api_content_type()
                .assert_error_count(1)
                .assert_error(422)
                .assert_error_pointer("/data/attributes/title");
        });
    }

    #[test]
    fn status_assertions_accept_both_u16_and_statuscode() {
        pollster::block_on(async {
            // `assert_status`/`assert_error` accept a bare u16 ...
            app()
                .send(TestRequest::post("/boom").body_json(&json!({})).build())
                .await
                .assert_status(422u16)
                .assert_error(422u16);
            // ... and a typed StatusCode, interchangeably.
            app()
                .send(TestRequest::post("/boom").body_json(&json!({})).build())
                .await
                .assert_status(StatusCode::UNPROCESSABLE_ENTITY)
                .assert_error(StatusCode::UNPROCESSABLE_ENTITY);
        });
    }

    #[test]
    fn empty_body_parses_to_none() {
        pollster::block_on(async {
            let response = app().send(TestRequest::get("/empty").build()).await;
            response.clone().assert_status(StatusCode::NO_CONTENT);
            assert!(response.body.is_none());
        });
    }

    #[test]
    #[should_panic(expected = "expected status")]
    fn assert_status_panics_with_a_clear_message_on_mismatch() {
        pollster::block_on(async {
            app()
                .send(TestRequest::get("/ok").build())
                .await
                .assert_status(StatusCode::IM_A_TEAPOT);
        });
    }

    #[test]
    #[should_panic(expected = "expected errors[0].source.pointer")]
    fn assert_error_pointer_panics_on_mismatch() {
        pollster::block_on(async {
            app()
                .send(TestRequest::post("/boom").body_json(&json!({})).build())
                .await
                .assert_error_pointer("/data/attributes/body");
        });
    }

    fn response(body: Value) -> JsonApiTestResponse {
        JsonApiTestResponse {
            status: StatusCode::OK,
            headers: HeaderMap::new(),
            body: Some(body),
        }
    }

    fn doc() -> JsonApiTestResponse {
        let mut r = response(json!({
            "data": [
                {"type": "articles", "id": "1"},
                {"type": "articles", "id": "2"}
            ],
            "included": [{"type": "people", "id": "9"}],
            "links": {
                "self": "/articles",
                "next": {"href": "/articles?page=2"}
            }
        }));
        r.headers.append("x-tag", HeaderValue::from_static("alpha"));
        r.headers.append("x-tag", HeaderValue::from_static("beta"));
        r
    }

    #[test]
    fn assert_resource_passes_on_matching_identity() {
        response(json!({"data": {"type": "articles", "id": "1"}})).assert_resource("articles", "1");
    }

    #[test]
    #[should_panic(expected = "expected `data` to be resource articles/2")]
    fn assert_resource_panics_on_mismatch() {
        response(json!({"data": {"type": "articles", "id": "1"}})).assert_resource("articles", "2");
    }

    #[test]
    fn assert_collection_len_passes_on_matching_length() {
        doc().assert_collection_len(2);
    }

    #[test]
    #[should_panic(expected = "expected `data` to be an array of length 3")]
    fn assert_collection_len_panics_on_mismatch() {
        doc().assert_collection_len(3);
    }

    #[test]
    fn assert_contains_resource_passes_when_present() {
        doc().assert_contains_resource("articles", "2");
    }

    #[test]
    #[should_panic(expected = "expected `data` to contain resource articles/3")]
    fn assert_contains_resource_panics_when_absent() {
        doc().assert_contains_resource("articles", "3");
    }

    #[test]
    fn assert_included_passes_when_present() {
        doc().assert_included("people", "9");
    }

    #[test]
    #[should_panic(expected = "expected `included` to contain resource people/1")]
    fn assert_included_panics_when_absent() {
        doc().assert_included("people", "1");
    }

    #[test]
    fn assert_link_accepts_string_and_href_object() {
        doc().assert_link("self").assert_link("next");
    }

    #[test]
    #[should_panic(expected = "expected top-level link `null_link`")]
    fn assert_link_panics_when_null() {
        response(json!({"links": {"null_link": null}})).assert_link("null_link");
    }

    #[test]
    #[should_panic(expected = "expected top-level link `prev`")]
    fn assert_link_panics_when_absent() {
        doc().assert_link("prev");
    }

    #[test]
    fn assert_link_eq_accepts_string_and_href_object() {
        doc()
            .assert_link_eq("self", "/articles")
            .assert_link_eq("next", "/articles?page=2");
    }

    #[test]
    #[should_panic(expected = "expected top-level link `self` to be \"/other\"")]
    fn assert_link_eq_panics_on_mismatch() {
        doc().assert_link_eq("self", "/other");
    }

    #[test]
    fn assert_header_matches_any_value() {
        doc().assert_header("x-tag", "beta");
    }

    #[test]
    #[should_panic(expected = "expected header `x-tag` to have value \"gamma\"")]
    fn assert_header_panics_when_no_value_matches() {
        doc().assert_header("x-tag", "gamma");
    }
}
