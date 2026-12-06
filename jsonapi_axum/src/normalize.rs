//! JSON:API-shape framework-generated error responses.
//!
//! axum emits plain-text responses for the errors it generates itself —
//! unmatched routes (404), method-not-allowed (405), built-in extractor
//! rejections, and `DefaultBodyLimit` (413). A JSON:API client should never
//! receive a `text/plain` body with no error document. This module closes that
//! gap two ways:
//!
//! - [`not_found`] is a [`Router::fallback`](axum::Router::fallback) handler that
//!   turns an unmatched route into a `404` JSON:API error document.
//! - [`NormalizeErrorsLayer`] is a safety-net tower layer that rewrites *any*
//!   response with a `>= 400` status whose `Content-Type` is not
//!   `application/vnd.api+json` into a JSON:API error document carrying the same
//!   status. Responses that are already JSON:API (that media type exactly,
//!   optionally followed by parameters) pass through untouched, so our own error
//!   docs are never double-wrapped.
//!
//! When the layer rewrites a response it keeps the inner response's headers
//! (for example `Retry-After`, `Allow`, `WWW-Authenticate`, `X-RateLimit-*`,
//! `Content-Security-Policy`, `Content-Security-Policy-Report-Only`, and the
//! `Content-Range: bytes */<length>` a `416` carries), so a client can still
//! act on them. It drops the headers that describe the old
//! body: every other `Content-*` header, `Transfer-Encoding`, `ETag` and
//! `Last-Modified`. The synthesized `Content-Type` wins.
//!
//! For a `4xx`, the error `detail` comes from the first 16 KiB of the inner
//! body. If the body is a JSON object with a non-blank string `message` member
//! (the shape Laravel and many frameworks use), that string is the `detail`.
//! Any other body, including JSON with no non-blank string `message`, becomes
//! the trimmed body text. A body over 16 KiB, a body that fails while streaming,
//! and an empty or non-UTF-8 body give no `detail`.
//!
//! For a `5xx`, the inner body is not read and the document has no `detail`, so
//! internal text such as a SQL error never reaches the client. Enable the
//! `debug-errors` feature to fold 5xx body text into `detail` the same way as a
//! 4xx, for local debugging only.
//!
//! The layer has no timer: a slow inner body holds the request until it ends or
//! hits the size cap. Add `tower_http::timeout::TimeoutLayer` outside (after,
//! in `.layer` order) `NormalizeErrorsLayer`, so the timeout covers the body
//! read; or use `ResponseBodyTimeoutLayer`. The timeout's own `408` has an
//! empty, non-JSON:API body; add a second `NormalizeErrorsLayer` outside the
//! timeout to shape it too.
//!
//! The reusable status→document synthesis lives in
//! [`jsonapi_http::error_response_for_status`]; this module only wires it into
//! axum, mirroring the body-unification approach of `jsonapi_http`'s guard
//! layers.

use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll};

use bytes::Bytes;
use http::{HeaderMap, HeaderName, Request, Response, StatusCode, header};
use http_body::Body;
use http_body_util::{BodyExt, Full, Limited, combinators::UnsyncBoxBody};
use tower::{Layer, Service};

use jsonapi_http::{JSON_API_MEDIA_TYPE, error_response_for_status};

use crate::error::JsonApiError;

/// Boxed error type shared by every response body the layer produces (mirrors
/// `jsonapi_http::layer`).
type BoxError = Box<dyn std::error::Error + Send + Sync>;

/// The unified response body type produced by a [`NormalizeErrorsService`].
type ResponseBody = UnsyncBoxBody<Bytes, BoxError>;

/// The most bytes of an inner error body read for a `detail` (16 KiB).
const DETAIL_BODY_LIMIT: usize = 16 * 1024;

/// A [`Router::fallback`](axum::Router::fallback) handler responding `404 Not
/// Found` as a JSON:API error document for any unmatched route.
///
/// ```no_run
/// use axum::Router;
/// use jsonapi_axum::not_found;
///
/// let app: Router = Router::new().fallback(not_found);
/// ```
pub async fn not_found() -> JsonApiError {
    JsonApiError::from_status(
        StatusCode::NOT_FOUND,
        Some("no route matched the request URI".to_string()),
    )
}

/// Tower layer that rewrites non-JSON:API error responses into JSON:API error
/// documents. See the [module docs](self) for the full contract.
#[derive(Clone, Debug, Default)]
pub struct NormalizeErrorsLayer;

impl NormalizeErrorsLayer {
    /// Create a new normalize-errors layer.
    #[must_use]
    pub fn new() -> Self {
        Self
    }
}

impl<S> Layer<S> for NormalizeErrorsLayer {
    type Service = NormalizeErrorsService<S>;

    fn layer(&self, inner: S) -> Self::Service {
        NormalizeErrorsService { inner }
    }
}

/// The [`Service`] backing [`NormalizeErrorsLayer`]. Constructed by the layer's
/// [`Layer::layer`] impl; not created directly.
#[derive(Clone, Debug)]
pub struct NormalizeErrorsService<S> {
    inner: S,
}

impl<S, ReqBody, ResBody> Service<Request<ReqBody>> for NormalizeErrorsService<S>
where
    S: Service<Request<ReqBody>, Response = Response<ResBody>> + Clone + Send + 'static,
    S::Future: Send + 'static,
    S::Error: Send + 'static,
    ReqBody: Send + 'static,
    ResBody: Body<Data = Bytes> + Send + 'static,
    ResBody::Error: Into<BoxError>,
{
    type Response = Response<ResponseBody>;
    type Error = S::Error;
    type Future = Pin<Box<dyn Future<Output = Result<Self::Response, S::Error>> + Send>>;

    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        self.inner.poll_ready(cx)
    }

    fn call(&mut self, req: Request<ReqBody>) -> Self::Future {
        // Take the ready inner service; leave a clone behind (the tower
        // clone-and-replace idiom that preserves readiness).
        let clone = self.inner.clone();
        let mut inner = std::mem::replace(&mut self.inner, clone);

        Box::pin(async move {
            let response = inner.call(req).await?;
            Ok(normalize(response).await)
        })
    }
}

/// Pass a response through unchanged, or — for a non-JSON:API `>= 400` response —
/// rewrite it into a JSON:API error document carrying the same status.
async fn normalize<B>(response: Response<B>) -> Response<ResponseBody>
where
    B: Body<Data = Bytes> + Send + 'static,
    B::Error: Into<BoxError>,
{
    let status = response.status();
    let is_error = status.is_client_error() || status.is_server_error();

    // Success responses and responses already shaped as JSON:API pass through
    // untouched (the latter guard prevents double-wrapping our own error docs).
    if !is_error || is_json_api(response.headers()) {
        return response.map(box_inner);
    }

    // Keep the inner headers (`Retry-After`, `Allow`, ...) and, for a 4xx, read
    // the body for a `detail` so the cause is not lost. A 5xx body can carry
    // internal text (SQL errors, stack traces), so it is not read unless the
    // `debug-errors` feature is on, matching `JsonApiError::internal`.
    let (parts, body) = response.into_parts();
    let detail = if status.is_server_error() && !cfg!(feature = "debug-errors") {
        None
    } else {
        collect_detail(body).await
    };
    let mut rewritten = error_response_for_status(status, detail);
    // Names the synthesized response already sets win over the inner ones.
    let own: Vec<HeaderName> = rewritten.headers().keys().cloned().collect();
    for (name, value) in &parts.headers {
        if !is_representation_header(name) && !own.contains(name) {
            rewritten.headers_mut().append(name.clone(), value.clone());
        }
    }
    rewritten.map(box_bytes)
}

/// Headers that describe the inner response's own body, which the rewrite
/// replaces: `Content-*`, `Transfer-Encoding`, `ETag` and `Last-Modified`.
/// `Content-Security-Policy` and `Content-Security-Policy-Report-Only` describe
/// the response's security policy, not its body, so they are kept.
/// `Content-Range` is kept too: on a `416` it gives the length of the selected
/// resource (RFC 9110 section 15.5.17), not of the error body.
fn is_representation_header(name: &HeaderName) -> bool {
    let name = name.as_str();
    (name.starts_with("content-")
        && name != "content-security-policy"
        && name != "content-security-policy-report-only"
        && name != "content-range")
        || name == "transfer-encoding"
        || name == "etag"
        || name == "last-modified"
}

/// Whether a response is already a JSON:API document: the essence of its
/// `Content-Type` (the part before any `;`, trimmed) is
/// `application/vnd.api+json`, compared ASCII case-insensitively. `ext` and
/// `profile` parameters are tolerated; a lookalike such as
/// `application/vnd.api+jsonx` is not. Shared with
/// [`RequestIdLayer`](crate::RequestIdLayer).
pub(crate) fn is_json_api(headers: &HeaderMap) -> bool {
    headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|content_type| content_type.split(';').next())
        .is_some_and(|essence| essence.trim().eq_ignore_ascii_case(JSON_API_MEDIA_TYPE))
}

/// Buffer at most [`DETAIL_BODY_LIMIT`] bytes of a response body and return an
/// error `detail` from it, if any.
///
/// A JSON object with a non-blank string `message` member yields that string.
/// Any other body yields its trimmed text. A body over the limit, a failure to
/// read the body, an empty body, or a non-UTF-8 body yields `None` rather than
/// a misleading or truncated detail: the synthesized error still carries the
/// correct status and title.
async fn collect_detail<B>(body: B) -> Option<String>
where
    B: Body<Data = Bytes> + Send + 'static,
    B::Error: Into<BoxError>,
{
    let bytes = Limited::new(body, DETAIL_BODY_LIMIT)
        .collect()
        .await
        .ok()?
        .to_bytes();
    let text = std::str::from_utf8(&bytes).ok()?.trim();
    if text.is_empty() {
        return None;
    }
    if let Ok(serde_json::Value::Object(object)) = serde_json::from_str(text)
        && let Some(serde_json::Value::String(message)) = object.get("message")
        && !message.trim().is_empty()
    {
        return Some(message.clone());
    }
    Some(text.to_string())
}

/// Box a `Bytes` payload into the unified response body. `Full`'s error is
/// [`Infallible`](std::convert::Infallible), so the map closure is unreachable.
fn box_bytes(bytes: Bytes) -> ResponseBody {
    Full::new(bytes)
        .map_err(|never| match never {})
        .boxed_unsync()
}

/// Box an inner service's response body into the unified response body.
fn box_inner<B>(body: B) -> ResponseBody
where
    B: Body<Data = Bytes> + Send + 'static,
    B::Error: Into<BoxError>,
{
    body.map_err(Into::into).boxed_unsync()
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::Router;
    use axum::body::Body as AxumBody;
    use axum::routing::get;
    use serde_json::Value;
    use tower::ServiceExt;

    /// Build the router-under-test: one `GET /articles` route, a `not_found`
    /// fallback, and the normalize layer on top.
    fn app() -> Router {
        async fn list() -> &'static str {
            "ok"
        }
        async fn boom() -> (StatusCode, &'static str) {
            (StatusCode::INTERNAL_SERVER_ERROR, "kaboom")
        }
        async fn already_json_api() -> JsonApiError {
            JsonApiError::from_status(StatusCode::CONFLICT, Some("dup".into()))
        }
        Router::new()
            .route("/articles", get(list))
            .route("/boom", get(boom))
            .route("/conflict", get(already_json_api))
            .fallback(not_found)
            .layer(NormalizeErrorsLayer::new())
    }

    fn get_request(uri: &str) -> Request<AxumBody> {
        Request::builder().uri(uri).body(AxumBody::empty()).unwrap()
    }

    fn post_request(uri: &str) -> Request<AxumBody> {
        Request::builder()
            .method("POST")
            .uri(uri)
            .body(AxumBody::empty())
            .unwrap()
    }

    async fn read(response: Response<AxumBody>) -> (StatusCode, String, Value) {
        let status = response.status();
        let content_type = response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        (status, content_type, value)
    }

    #[test]
    fn unmatched_route_yields_404_json_api_document() {
        pollster::block_on(async {
            let response = app().oneshot(get_request("/nope")).await.unwrap();
            let (status, content_type, json) = read(response).await;
            assert_eq!(status, StatusCode::NOT_FOUND);
            assert_eq!(content_type, JSON_API_MEDIA_TYPE);
            assert_eq!(json["errors"][0]["status"], "404");
        });
    }

    #[test]
    fn wrong_method_yields_405_json_api_document() {
        pollster::block_on(async {
            // `/articles` exists for GET; a POST is 405, which axum emits as
            // plain text and the layer normalizes.
            let response = app().oneshot(post_request("/articles")).await.unwrap();
            let (status, content_type, json) = read(response).await;
            assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
            assert_eq!(content_type, JSON_API_MEDIA_TYPE);
            assert_eq!(json["errors"][0]["status"], "405");
        });
    }

    #[test]
    fn plain_text_500_is_normalized_without_echoing_body() {
        pollster::block_on(async {
            let response = app().oneshot(get_request("/boom")).await.unwrap();
            let (status, content_type, json) = read(response).await;
            assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
            assert_eq!(content_type, JSON_API_MEDIA_TYPE);
            assert_eq!(json["errors"][0]["status"], "500");
            #[cfg(not(feature = "debug-errors"))]
            assert!(json["errors"][0].get("detail").is_none());
            #[cfg(feature = "debug-errors")]
            assert_eq!(json["errors"][0]["detail"], "kaboom");
        });
    }

    #[test]
    fn existing_json_api_error_passes_through_unchanged() {
        pollster::block_on(async {
            // A handler-produced JSON:API error must not be re-wrapped: it keeps
            // its single error object (with the original detail), not a synthesized
            // one derived from the serialized body.
            let response = app().oneshot(get_request("/conflict")).await.unwrap();
            let (status, content_type, json) = read(response).await;
            assert_eq!(status, StatusCode::CONFLICT);
            assert_eq!(content_type, JSON_API_MEDIA_TYPE);
            assert_eq!(json["errors"].as_array().unwrap().len(), 1);
            assert_eq!(json["errors"][0]["status"], "409");
            assert_eq!(json["errors"][0]["detail"], "dup");
        });
    }

    #[test]
    fn success_response_passes_through_untouched() {
        pollster::block_on(async {
            let response = app().oneshot(get_request("/articles")).await.unwrap();
            let status = response.status();
            let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
                .await
                .unwrap();
            assert_eq!(status, StatusCode::OK);
            assert_eq!(&bytes[..], b"ok");
        });
    }

    /// Run one inner response through the layer.
    async fn through_layer(inner: Response<AxumBody>) -> Response<ResponseBody> {
        let inner = std::sync::Arc::new(std::sync::Mutex::new(Some(inner)));
        let svc = tower::service_fn(move |_req: Request<AxumBody>| {
            let inner = inner.clone();
            async move { Ok::<_, std::convert::Infallible>(inner.lock().unwrap().take().unwrap()) }
        });
        NormalizeErrorsLayer::new()
            .layer(svc)
            .oneshot(get_request("/x"))
            .await
            .unwrap()
    }

    async fn body_json(response: Response<ResponseBody>) -> Value {
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        serde_json::from_slice(&bytes).unwrap()
    }

    #[test]
    fn normalize_keeps_retry_after_and_rate_limit_headers() {
        pollster::block_on(async {
            let inner = Response::builder()
                .status(StatusCode::TOO_MANY_REQUESTS)
                .header("content-type", "application/json")
                .header("retry-after", "30")
                .header("x-ratelimit-limit", "60")
                .body(AxumBody::from(r#"{"message":"Too Many Attempts."}"#))
                .unwrap();
            let response = through_layer(inner).await;
            assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
            let headers = response.headers().clone();
            assert!(
                headers["content-type"]
                    .to_str()
                    .unwrap()
                    .starts_with(JSON_API_MEDIA_TYPE)
            );
            assert_eq!(headers["retry-after"], "30");
            assert_eq!(headers["x-ratelimit-limit"], "60");
            let json = body_json(response).await;
            assert_eq!(json["errors"][0]["detail"], "Too Many Attempts.");
        });
    }

    #[test]
    fn normalize_keeps_allow_and_www_authenticate() {
        pollster::block_on(async {
            let inner = Response::builder()
                .status(StatusCode::METHOD_NOT_ALLOWED)
                .header("allow", "GET, POST")
                .body(AxumBody::empty())
                .unwrap();
            let response = through_layer(inner).await;
            assert_eq!(response.headers()["allow"], "GET, POST");

            let inner = Response::builder()
                .status(StatusCode::UNAUTHORIZED)
                .header("www-authenticate", "Bearer")
                .body(AxumBody::empty())
                .unwrap();
            let response = through_layer(inner).await;
            assert_eq!(response.headers()["www-authenticate"], "Bearer");
        });
    }

    #[test]
    fn normalize_keeps_repeated_headers() {
        pollster::block_on(async {
            let inner = Response::builder()
                .status(StatusCode::UNAUTHORIZED)
                .header("www-authenticate", "Bearer")
                .header("www-authenticate", "Basic")
                .body(AxumBody::empty())
                .unwrap();
            let response = through_layer(inner).await;
            assert_eq!(
                response
                    .headers()
                    .get_all("www-authenticate")
                    .iter()
                    .count(),
                2
            );
        });
    }

    #[test]
    fn normalize_drops_representation_headers() {
        pollster::block_on(async {
            let inner = Response::builder()
                .status(StatusCode::INTERNAL_SERVER_ERROR)
                .header("content-type", "text/plain")
                .header("content-encoding", "gzip")
                .header("content-length", "3")
                .header("etag", "\"x\"")
                .header("last-modified", "Wed, 21 Oct 2015 07:28:00 GMT")
                .header("transfer-encoding", "chunked")
                .body(AxumBody::from("abc"))
                .unwrap();
            let response = through_layer(inner).await;
            let headers = response.headers().clone();
            assert!(headers.get("content-encoding").is_none());
            assert!(headers.get("etag").is_none());
            assert!(headers.get("last-modified").is_none());
            assert!(headers.get("transfer-encoding").is_none());
            assert!(
                headers["content-type"]
                    .to_str()
                    .unwrap()
                    .starts_with(JSON_API_MEDIA_TYPE)
            );
            let bytes = response.into_body().collect().await.unwrap().to_bytes();
            if let Some(len) = headers.get("content-length") {
                assert_eq!(len.to_str().unwrap(), bytes.len().to_string());
            }
        });
    }

    #[test]
    fn normalize_keeps_content_range_on_416() {
        pollster::block_on(async {
            let inner = Response::builder()
                .status(StatusCode::RANGE_NOT_SATISFIABLE)
                .header("content-type", "text/plain")
                .header("content-range", "bytes */1234")
                .header("content-length", "5")
                .body(AxumBody::from("range"))
                .unwrap();
            let response = through_layer(inner).await;
            assert_eq!(response.status(), StatusCode::RANGE_NOT_SATISFIABLE);
            assert_eq!(response.headers()["content-range"], "bytes */1234");
            assert!(
                response.headers()["content-type"]
                    .to_str()
                    .unwrap()
                    .starts_with(JSON_API_MEDIA_TYPE)
            );
            let json = body_json(response).await;
            assert_eq!(json["errors"][0]["status"], "416");
        });
    }

    #[test]
    fn normalize_keeps_raw_text_without_string_message() {
        pollster::block_on(async {
            for raw in [r#"[1,2]"#, r#"{"message":5}"#, r#"{"error":"x"}"#] {
                let inner = Response::builder()
                    .status(StatusCode::BAD_REQUEST)
                    .header("content-type", "application/json")
                    .body(AxumBody::from(format!("  {raw}\n")))
                    .unwrap();
                let json = body_json(through_layer(inner).await).await;
                assert_eq!(json["errors"][0]["detail"], raw, "body {raw}");
            }
        });
    }

    #[test]
    fn normalize_ignores_empty_message() {
        pollster::block_on(async {
            for raw in [r#"{"message":""}"#, r#"{"message":"   "}"#] {
                let inner = Response::builder()
                    .status(StatusCode::BAD_REQUEST)
                    .header("content-type", "application/json")
                    .body(AxumBody::from(format!("  {raw}\n")))
                    .unwrap();
                let json = body_json(through_layer(inner).await).await;
                assert_eq!(json["errors"][0]["detail"], raw, "body {raw}");
            }
        });
    }

    #[test]
    fn normalize_plain_text_detail_unchanged() {
        pollster::block_on(async {
            let inner = Response::builder()
                .status(StatusCode::NOT_FOUND)
                .header("content-type", "text/plain")
                .body(AxumBody::from(" nope "))
                .unwrap();
            let json = body_json(through_layer(inner).await).await;
            assert_eq!(json["errors"][0]["detail"], "nope");
        });
    }

    /// An inner response with `status`, an optional `Content-Type` and `body`.
    fn inner(status: StatusCode, content_type: Option<&str>, body: AxumBody) -> Response<AxumBody> {
        let mut builder = Response::builder().status(status);
        if let Some(content_type) = content_type {
            builder = builder.header(header::CONTENT_TYPE, content_type);
        }
        builder.body(body).unwrap()
    }

    /// The status and `errors[0].detail` of the layer's rewrite of `inner`.
    async fn status_and_detail(inner: Response<AxumBody>) -> (StatusCode, Option<String>) {
        let response = through_layer(inner).await;
        let status = response.status();
        let json = body_json(response).await;
        let detail = json["errors"][0]
            .get("detail")
            .and_then(Value::as_str)
            .map(str::to_string);
        (status, detail)
    }

    /// A body that yields one chunk and then fails.
    struct FailsAfterOneChunk {
        sent: bool,
    }

    impl Body for FailsAfterOneChunk {
        type Data = Bytes;
        type Error = std::io::Error;

        fn poll_frame(
            mut self: Pin<&mut Self>,
            _cx: &mut Context<'_>,
        ) -> Poll<Option<Result<http_body::Frame<Bytes>, Self::Error>>> {
            if self.sent {
                Poll::Ready(Some(Err(std::io::Error::other("stream broke"))))
            } else {
                self.sent = true;
                Poll::Ready(Some(Ok(http_body::Frame::data(Bytes::from_static(
                    b"partial",
                )))))
            }
        }
    }

    #[test]
    fn server_error_body_is_not_copied_into_detail() {
        pollster::block_on(async {
            let body = "SQLSTATE[23505] users_email_key";
            for content_type in [Some("text/plain"), None] {
                let (status, detail) = status_and_detail(inner(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    content_type,
                    AxumBody::from(body),
                ))
                .await;
                assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
                #[cfg(not(feature = "debug-errors"))]
                assert_eq!(detail, None);
                #[cfg(feature = "debug-errors")]
                assert_eq!(detail.as_deref(), Some(body));
            }
            // A JSON `message` on a 5xx is held back the same way.
            let (status, detail) = status_and_detail(inner(
                StatusCode::BAD_GATEWAY,
                Some("application/json"),
                AxumBody::from(r#"{"message":"upstream db-7 refused"}"#),
            ))
            .await;
            assert_eq!(status, StatusCode::BAD_GATEWAY);
            #[cfg(not(feature = "debug-errors"))]
            assert_eq!(detail, None);
            #[cfg(feature = "debug-errors")]
            assert_eq!(detail.as_deref(), Some("upstream db-7 refused"));
        });
    }

    /// A body that panics if it is ever polled.
    #[cfg(not(feature = "debug-errors"))]
    struct PanicsWhenPolled;

    #[cfg(not(feature = "debug-errors"))]
    impl Body for PanicsWhenPolled {
        type Data = Bytes;
        type Error = std::io::Error;

        fn poll_frame(
            self: Pin<&mut Self>,
            _cx: &mut Context<'_>,
        ) -> Poll<Option<Result<http_body::Frame<Bytes>, Self::Error>>> {
            panic!("a 5xx body must not be read without debug-errors");
        }
    }

    #[cfg(not(feature = "debug-errors"))]
    #[test]
    fn server_error_body_is_never_polled() {
        pollster::block_on(async {
            let response = through_layer(inner(
                StatusCode::INTERNAL_SERVER_ERROR,
                Some("text/plain"),
                AxumBody::new(PanicsWhenPolled),
            ))
            .await;
            assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
            let json = body_json(response).await;
            assert!(json["errors"][0].get("detail").is_none());
        });
    }

    #[test]
    fn detail_cap_boundary_and_stream_error() {
        pollster::block_on(async {
            let at = "x".repeat(16 * 1024);
            let (status, detail) = status_and_detail(inner(
                StatusCode::BAD_REQUEST,
                Some("text/plain"),
                AxumBody::from(at.clone()),
            ))
            .await;
            assert_eq!(status, StatusCode::BAD_REQUEST);
            assert_eq!(detail.map(|d| d.len()), Some(at.len()));

            let (status, detail) = status_and_detail(inner(
                StatusCode::BAD_REQUEST,
                Some("text/plain"),
                AxumBody::from("x".repeat(16 * 1024 + 1)),
            ))
            .await;
            assert_eq!(status, StatusCode::BAD_REQUEST);
            assert!(detail.is_none(), "over-cap body must give no detail");

            let (status, detail) = status_and_detail(inner(
                StatusCode::BAD_REQUEST,
                Some("text/plain"),
                AxumBody::new(FailsAfterOneChunk { sent: false }),
            ))
            .await;
            assert_eq!((status, detail), (StatusCode::BAD_REQUEST, None));
        });
    }

    #[test]
    fn csp_headers_survive_rewrite() {
        pollster::block_on(async {
            let inner = Response::builder()
                .status(StatusCode::FORBIDDEN)
                .header("content-type", "text/html")
                .header("content-language", "en")
                .header("content-security-policy", "default-src 'none'")
                .header("content-security-policy-report-only", "img-src 'self'")
                .body(AxumBody::from("<p>no</p>"))
                .unwrap();
            let response = through_layer(inner).await;
            let headers = response.headers();
            assert_eq!(headers["content-security-policy"], "default-src 'none'");
            assert_eq!(
                headers["content-security-policy-report-only"],
                "img-src 'self'"
            );
            assert!(headers.get("content-language").is_none());
            assert_eq!(headers[header::CONTENT_TYPE], JSON_API_MEDIA_TYPE);
        });
    }

    #[test]
    fn lookalike_media_type_is_rewritten() {
        pollster::block_on(async {
            for lookalike in ["application/vnd.api+jsonx", "application/vnd.api+json-seq"] {
                let response = through_layer(inner(
                    StatusCode::BAD_REQUEST,
                    Some(lookalike),
                    AxumBody::from("bad"),
                ))
                .await;
                assert_eq!(
                    response.headers()[header::CONTENT_TYPE],
                    JSON_API_MEDIA_TYPE,
                    "{lookalike}"
                );
                let json = body_json(response).await;
                assert_eq!(json["errors"][0]["detail"], "bad", "{lookalike}");
            }
        });
    }

    #[test]
    fn upper_case_json_api_media_type_passes_through() {
        pollster::block_on(async {
            for content_type in [
                "APPLICATION/VND.API+JSON",
                "Application/Vnd.Api+Json; ext=x",
            ] {
                let response = through_layer(inner(
                    StatusCode::CONFLICT,
                    Some(content_type),
                    AxumBody::from(r#"{"errors":[{"status":"409"}]}"#),
                ))
                .await;
                assert_eq!(response.headers()[header::CONTENT_TYPE], content_type);
                let json = body_json(response).await;
                assert_eq!(json, serde_json::json!({"errors":[{"status":"409"}]}));
            }
        });
    }

    #[test]
    fn json_api_media_type_with_parameters_passes_through() {
        pollster::block_on(async {
            for content_type in [
                "application/vnd.api+json;ext=\"https://jsonapi.org/ext/atomic\"",
                "application/vnd.api+json ; profile=\"https://example.com/p\"",
                "application/vnd.api+json\t;ext=x",
            ] {
                let response = through_layer(inner(
                    StatusCode::CONFLICT,
                    Some(content_type),
                    AxumBody::from(r#"{"errors":[{"status":"409"}]}"#),
                ))
                .await;
                assert_eq!(response.headers()[header::CONTENT_TYPE], content_type);
                let json = body_json(response).await;
                assert_eq!(json, serde_json::json!({"errors":[{"status":"409"}]}));
            }
        });
    }
}
