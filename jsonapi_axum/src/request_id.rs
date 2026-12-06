//! Request-id / error-id correlation.
//!
//! When a client reports "I got an error", an operator must be able to find it
//! in the logs. [`RequestIdLayer`] resolves a correlation id per request, echoes
//! it back as a response header, and stamps it onto every `errors[].id` of a
//! JSON:API error document — so every error response is traceable with zero
//! handler boilerplate.
//!
//! # Id source
//!
//! The layer does **not** reinvent request-id generation. It resolves the id in
//! order:
//!
//! 1. the configured request header (default `x-request-id`) — this is what
//!    `tower-http`'s `SetRequestIdLayer` / `PropagateRequestIdLayer` set, and
//!    what a client or proxy sends;
//! 2. a [`RequestId`] request extension (e.g. set by an outer copy of this
//!    layer);
//! 3. a freshly generated UUID — **only** when the `uuid` feature is enabled and
//!    `RequestIdLayer::generate` was called.
//!
//! If none of these yield an id, the layer is a graceful no-op: it never
//! fabricates a non-unique id, sets no header, and leaves the body untouched.
//!
//! A header id is trimmed and then used only if it is 1 to 128 characters of
//! visible ASCII (`!` to `~`, so no spaces or control characters). Any other
//! value is ignored, as if the header were absent, so the layer falls through
//! to the extension or a generated id. This keeps a client from echoing an
//! oversized or odd value into every response and `errors[].id`.
//!
//! # Layer order
//!
//! Install [`RequestIdLayer`] **outermost** relative to
//! [`NormalizeErrorsLayer`](crate::NormalizeErrorsLayer) so it stamps both
//! handler-produced and normalized/synthesized error documents:
//!
//! ```no_run
//! use axum::Router;
//! use jsonapi_axum::{JsonApiLayer, NormalizeErrorsLayer, RequestIdLayer};
//!
//! let app: Router = Router::new()
//!     // ... routes ...
//!     .layer(JsonApiLayer::new())
//!     .layer(NormalizeErrorsLayer::new())
//!     .layer(RequestIdLayer::new()); // outermost
//! ```
//!
//! # Cost
//!
//! Only **error** responses (`status >= 400`) whose `Content-Type` is
//! `application/vnd.api+json` (any case, optionally with parameters) are
//! buffered and re-serialized to inject the id, and only up to 16 KiB. A longer
//! error body, or one whose stream fails, passes through unstamped.
//! Success responses (`< 400`) pass through untouched and are never buffered —
//! they may be large or streaming. The response header is always set (cheap).

use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll};

use axum::extract::FromRequestParts;
use bytes::Bytes;
use http::request::Parts;
use http::{HeaderMap, HeaderName, HeaderValue, Request, Response, header};
use http_body::Body;
use http_body_util::{BodyExt, Full, combinators::UnsyncBoxBody};
use tower::{Layer, Service};

use jsonapi_http::stamp_error_ids_in_bytes;

use crate::normalize::is_json_api;

/// The default request/response header carrying the correlation id.
const DEFAULT_HEADER: HeaderName = HeaderName::from_static("x-request-id");

/// Boxed error type shared by every response body the layer produces (mirrors
/// `jsonapi_http::layer` and [`NormalizeErrorsLayer`](crate::NormalizeErrorsLayer)).
type BoxError = Box<dyn std::error::Error + Send + Sync>;

/// The unified response body type produced by a [`RequestIdService`].
type ResponseBody = UnsyncBoxBody<Bytes, BoxError>;

/// The resolved correlation id.
///
/// [`RequestIdLayer`] inserts this into the request's extensions once resolved,
/// and it doubles as a [`FromRequestParts`] extractor so a handler can read the
/// id — to log it, or to set it explicitly on an [`ApiError`](jsonapi_core::ApiError)
/// via the `.id(..)` setter.
///
/// ```no_run
/// use jsonapi_axum::RequestId;
///
/// async fn handler(RequestId(id): RequestId) -> String {
///     format!("handling {id}")
/// }
/// ```
#[derive(Debug, Clone)]
pub struct RequestId(pub String);

impl<S> FromRequestParts<S> for RequestId
where
    S: Send + Sync,
{
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        // The layer stores the resolved id here; prefer it.
        if let Some(id) = parts.extensions.get::<RequestId>() {
            return Ok(id.clone());
        }
        // Fallback so the extractor still works without the layer: read the
        // default `x-request-id` header directly.
        let from_header = header_id(&parts.headers, &DEFAULT_HEADER).unwrap_or_default();
        Ok(RequestId(from_header))
    }
}

/// Tower layer that resolves a correlation id, echoes it as a response header,
/// and stamps it onto JSON:API error documents. See the [module docs](self).
///
/// A client-supplied id is used only if, once trimmed, it is 1 to 128
/// characters of visible ASCII (no spaces or control characters); otherwise it
/// is ignored and the layer falls back to a [`RequestId`] extension, a
/// generated id (`generate()`, feature `uuid`), or no id.
#[derive(Clone, Debug)]
pub struct RequestIdLayer {
    header_name: HeaderName,
    generate: bool,
}

impl RequestIdLayer {
    /// A layer reading/echoing the default `x-request-id` header, with id
    /// generation off (a no-op when no upstream id is present).
    #[must_use]
    pub fn new() -> Self {
        Self {
            header_name: DEFAULT_HEADER,
            generate: false,
        }
    }

    /// Use a custom header name for both reading the incoming id and echoing it
    /// on the response (instead of `x-request-id`).
    #[must_use]
    pub fn header_name(mut self, name: HeaderName) -> Self {
        self.header_name = name;
        self
    }

    /// Generate a fresh UUID when no upstream id is present (header/extension).
    ///
    /// Requires the `uuid` feature. Without it, a missing id leaves the layer a
    /// no-op.
    #[cfg(feature = "uuid")]
    #[cfg_attr(docsrs, doc(cfg(feature = "uuid")))]
    #[must_use]
    pub fn generate(mut self) -> Self {
        self.generate = true;
        self
    }
}

impl Default for RequestIdLayer {
    fn default() -> Self {
        Self::new()
    }
}

impl<S> Layer<S> for RequestIdLayer {
    type Service = RequestIdService<S>;

    fn layer(&self, inner: S) -> Self::Service {
        RequestIdService {
            inner,
            header_name: self.header_name.clone(),
            generate: self.generate,
        }
    }
}

/// The [`Service`] backing [`RequestIdLayer`]. Constructed by the layer's
/// [`Layer::layer`] impl; not created directly.
#[derive(Clone, Debug)]
pub struct RequestIdService<S> {
    inner: S,
    header_name: HeaderName,
    generate: bool,
}

impl<S, ReqBody, ResBody> Service<Request<ReqBody>> for RequestIdService<S>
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

    fn call(&mut self, mut req: Request<ReqBody>) -> Self::Future {
        // Take the ready inner service; leave a clone behind (the tower
        // clone-and-replace idiom that preserves readiness).
        let clone = self.inner.clone();
        let mut inner = std::mem::replace(&mut self.inner, clone);
        let header_name = self.header_name.clone();
        let generate = self.generate;

        Box::pin(async move {
            let id = resolve_id(&req, &header_name, generate);
            // Expose the resolved id to extractors/handlers.
            if let Some(ref id) = id {
                req.extensions_mut().insert(RequestId(id.clone()));
            }

            let response = inner.call(req).await?;
            Ok(apply_id(response, id, &header_name).await)
        })
    }
}

/// Resolve the correlation id: request header → [`RequestId`] extension →
/// optional generated UUID. `None` when no source yields one.
fn resolve_id<B>(req: &Request<B>, header_name: &HeaderName, generate: bool) -> Option<String> {
    if let Some(id) = header_id(req.headers(), header_name) {
        return Some(id);
    }
    if let Some(RequestId(id)) = req.extensions().get::<RequestId>()
        && !id.is_empty()
    {
        return Some(id.clone());
    }
    generate.then(generated_id).flatten()
}

/// The longest client-supplied id accepted, in bytes (all ASCII).
const MAX_ID_LEN: usize = 128;

/// Read a header value as a trimmed id: accepted only when it is 1 to
/// [`MAX_ID_LEN`] bytes of visible ASCII (`!` to `~`), otherwise `None`.
fn header_id(headers: &HeaderMap, header_name: &HeaderName) -> Option<String> {
    headers
        .get(header_name)
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| {
            (1..=MAX_ID_LEN).contains(&value.len()) && value.bytes().all(|b| b.is_ascii_graphic())
        })
        .map(str::to_string)
}

/// Generate a fresh id, or `None` when the `uuid` feature is off.
fn generated_id() -> Option<String> {
    #[cfg(feature = "uuid")]
    {
        Some(uuid::Uuid::new_v4().to_string())
    }
    #[cfg(not(feature = "uuid"))]
    {
        None
    }
}

/// Echo the id as a response header and — only for JSON:API error responses —
/// stamp it onto `errors[].id`. A `None` id is a graceful no-op.
async fn apply_id<B>(
    mut response: Response<B>,
    id: Option<String>,
    header_name: &HeaderName,
) -> Response<ResponseBody>
where
    B: Body<Data = Bytes> + Send + 'static,
    B::Error: Into<BoxError>,
{
    let Some(id) = id else {
        return response.map(box_inner);
    };

    // Always echo the id (cheap; header only).
    if let Ok(value) = HeaderValue::from_str(&id) {
        response.headers_mut().insert(header_name.clone(), value);
    }

    // Only buffer/re-serialize JSON:API error responses. Success responses
    // (< 400) pass through untouched — never buffered.
    let status = response.status();
    let is_error = status.is_client_error() || status.is_server_error();
    if !is_error || !is_json_api(response.headers()) {
        return response.map(box_inner);
    }

    let (mut parts, body) = response.into_parts();
    let mut body = box_inner(body);
    let mut buffered = Vec::new();
    loop {
        match body.frame().await {
            None => break,
            Some(Ok(frame)) => {
                // Trailers are dropped, as `collect().to_bytes()` would.
                if let Ok(data) = frame.into_data() {
                    buffered.extend_from_slice(&data);
                    if buffered.len() > STAMP_BODY_LIMIT {
                        let replay = Replay::new(buffered, Some(body), None);
                        return Response::from_parts(parts, replay.boxed_unsync());
                    }
                }
            }
            Some(Err(error)) => {
                let replay = Replay::new(buffered, None, Some(error));
                return Response::from_parts(parts, replay.boxed_unsync());
            }
        }
    }
    let stamped = stamp_error_ids_in_bytes(&buffered, &id).into_owned();
    // The stamped body is longer than the inner one; a stale length would make
    // the server abort the response.
    parts.headers.remove(header::CONTENT_LENGTH);
    Response::from_parts(parts, box_bytes(Bytes::from(stamped)))
}

/// The most bytes of an error body the layer buffers to stamp an id. A longer
/// body, or one whose stream fails, passes through unstamped.
const STAMP_BODY_LIMIT: usize = 16 * 1024;

/// A body that replays the bytes already read, then either the stream error
/// that stopped the read or the rest of the inner body.
struct Replay {
    prefix: Option<Bytes>,
    error: Option<BoxError>,
    rest: Option<ResponseBody>,
}

impl Replay {
    fn new(prefix: Vec<u8>, rest: Option<ResponseBody>, error: Option<BoxError>) -> Self {
        Self {
            prefix: (!prefix.is_empty()).then(|| Bytes::from(prefix)),
            error,
            rest,
        }
    }
}

impl Body for Replay {
    type Data = Bytes;
    type Error = BoxError;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<http_body::Frame<Bytes>, Self::Error>>> {
        if let Some(prefix) = self.prefix.take() {
            return Poll::Ready(Some(Ok(http_body::Frame::data(prefix))));
        }
        if let Some(error) = self.error.take() {
            return Poll::Ready(Some(Err(error)));
        }
        match self.rest.as_mut() {
            Some(rest) => Pin::new(rest).poll_frame(cx),
            None => Poll::Ready(None),
        }
    }

    fn is_end_stream(&self) -> bool {
        self.prefix.is_none()
            && self.error.is_none()
            && self.rest.as_ref().is_none_or(Body::is_end_stream)
    }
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
    use crate::error::JsonApiError;
    use axum::Router;
    use axum::body::Body as AxumBody;
    use axum::routing::get;
    use http::StatusCode;
    use jsonapi_http::JSON_API_MEDIA_TYPE;
    use serde_json::Value;
    use tower::ServiceExt;

    fn app() -> Router {
        async fn ok() -> &'static str {
            "ok-body"
        }
        async fn boom() -> JsonApiError {
            JsonApiError::not_found("missing")
        }
        Router::new()
            .route("/ok", get(ok))
            .route("/boom", get(boom))
            .layer(RequestIdLayer::new())
    }

    #[test]
    fn error_response_gets_id_in_header_and_error_document() {
        pollster::block_on(async {
            let request = Request::builder()
                .uri("/boom")
                .header("x-request-id", "req-abc")
                .body(AxumBody::empty())
                .unwrap();
            let response = app().oneshot(request).await.unwrap();

            assert_eq!(
                response
                    .headers()
                    .get("x-request-id")
                    .and_then(|v| v.to_str().ok()),
                Some("req-abc")
            );
            let status = response.status();
            let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
                .await
                .unwrap();
            let json: Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(status, StatusCode::NOT_FOUND);
            assert_eq!(json["errors"][0]["id"], "req-abc");
        });
    }

    #[test]
    fn success_response_is_unchanged_but_carries_the_header() {
        pollster::block_on(async {
            let request = Request::builder()
                .uri("/ok")
                .header("x-request-id", "req-ok")
                .body(AxumBody::empty())
                .unwrap();
            let response = app().oneshot(request).await.unwrap();

            assert_eq!(
                response
                    .headers()
                    .get("x-request-id")
                    .and_then(|v| v.to_str().ok()),
                Some("req-ok")
            );
            let status = response.status();
            let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
                .await
                .unwrap();
            // Byte-for-byte unchanged: not buffered/re-serialized.
            assert_eq!(status, StatusCode::OK);
            assert_eq!(&bytes[..], b"ok-body");
        });
    }

    #[test]
    fn no_id_source_with_generation_off_is_a_noop() {
        pollster::block_on(async {
            let request = Request::builder()
                .uri("/boom")
                .body(AxumBody::empty())
                .unwrap();
            let response = app().oneshot(request).await.unwrap();

            assert!(response.headers().get("x-request-id").is_none());
            let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
                .await
                .unwrap();
            let json: Value = serde_json::from_slice(&bytes).unwrap();
            // No id was fabricated onto the error document.
            assert!(json["errors"][0].get("id").is_none());
        });
    }

    #[test]
    fn custom_header_name_is_read_and_echoed() {
        pollster::block_on(async {
            let router = Router::new()
                .route(
                    "/boom",
                    get(|| async { JsonApiError::not_found("missing") }),
                )
                .layer(
                    RequestIdLayer::new().header_name(HeaderName::from_static("x-correlation-id")),
                );
            let request = Request::builder()
                .uri("/boom")
                .header("x-correlation-id", "corr-1")
                .body(AxumBody::empty())
                .unwrap();
            let response = router.oneshot(request).await.unwrap();

            assert_eq!(
                response
                    .headers()
                    .get("x-correlation-id")
                    .and_then(|v| v.to_str().ok()),
                Some("corr-1")
            );
            let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
                .await
                .unwrap();
            let json: Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(json["errors"][0]["id"], "corr-1");
        });
    }

    #[test]
    fn request_id_extractor_reads_the_resolved_id() {
        pollster::block_on(async {
            async fn echo(RequestId(id): RequestId) -> String {
                id
            }
            let router = Router::new()
                .route("/whoami", get(echo))
                .layer(RequestIdLayer::new());
            let request = Request::builder()
                .uri("/whoami")
                .header("x-request-id", "req-xyz")
                .body(AxumBody::empty())
                .unwrap();
            let response = router.oneshot(request).await.unwrap();
            let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
                .await
                .unwrap();
            assert_eq!(&bytes[..], b"req-xyz");
        });
    }

    /// Run one inner response through `RequestIdLayer` with id `req-1`.
    async fn through_layer(inner: Response<AxumBody>) -> Response<ResponseBody> {
        let inner = std::sync::Arc::new(std::sync::Mutex::new(Some(inner)));
        let svc = tower::service_fn(move |_req: Request<AxumBody>| {
            let inner = inner.clone();
            async move { Ok::<_, std::convert::Infallible>(inner.lock().unwrap().take().unwrap()) }
        });
        let request = Request::builder()
            .uri("/x")
            .header("x-request-id", "req-1")
            .body(AxumBody::empty())
            .unwrap();
        RequestIdLayer::new()
            .layer(svc)
            .oneshot(request)
            .await
            .unwrap()
    }

    fn error_inner(content_type: &str, body: impl Into<AxumBody>) -> Response<AxumBody> {
        Response::builder()
            .status(StatusCode::CONFLICT)
            .header(header::CONTENT_TYPE, content_type)
            .body(body.into())
            .unwrap()
    }

    const ERROR_DOC: &str = r#"{"errors":[{"status":"409"}]}"#;

    #[test]
    fn lookalike_media_type_is_not_stamped() {
        pollster::block_on(async {
            for lookalike in ["application/vnd.api+jsonx", "application/vnd.api+json-seq"] {
                let response = through_layer(error_inner(lookalike, ERROR_DOC)).await;
                let bytes = response.into_body().collect().await.unwrap().to_bytes();
                assert_eq!(&bytes[..], ERROR_DOC.as_bytes(), "{lookalike}");
            }
        });
    }

    #[test]
    fn media_type_match_ignores_case() {
        pollster::block_on(async {
            let response =
                through_layer(error_inner("APPLICATION/VND.API+JSON; ext=x", ERROR_DOC)).await;
            let bytes = response.into_body().collect().await.unwrap().to_bytes();
            let json: Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(json["errors"][0]["id"], "req-1");
        });
    }

    #[test]
    fn over_cap_body_passes_through_unstamped() {
        pollster::block_on(async {
            // A valid error document just over the 16 KiB read cap.
            let detail = "x".repeat(16 * 1024);
            let doc = format!(r#"{{"errors":[{{"status":"409","detail":"{detail}"}}]}}"#);
            let response = through_layer(error_inner(JSON_API_MEDIA_TYPE, doc.clone())).await;
            assert_eq!(response.status(), StatusCode::CONFLICT);
            let bytes = response.into_body().collect().await.unwrap().to_bytes();
            assert_eq!(&bytes[..], doc.as_bytes());
        });
    }

    #[test]
    fn stream_error_is_passed_through_unstamped() {
        pollster::block_on(async {
            let response = through_layer(error_inner(
                JSON_API_MEDIA_TYPE,
                AxumBody::new(FailsAfterOneChunk { sent: false }),
            ))
            .await;
            assert_eq!(response.status(), StatusCode::CONFLICT);
            // The bytes read so far are replayed, then the stream error.
            let mut body = response.into_body();
            let first = body.frame().await.unwrap().unwrap().into_data().unwrap();
            assert_eq!(&first[..], b"partial");
            assert!(body.frame().await.unwrap().is_err());
        });
    }

    #[test]
    fn stamping_drops_stale_content_length() {
        pollster::block_on(async {
            let mut inner = error_inner(JSON_API_MEDIA_TYPE, ERROR_DOC);
            inner
                .headers_mut()
                .insert(header::CONTENT_LENGTH, HeaderValue::from(ERROR_DOC.len()));
            let response = through_layer(inner).await;
            let declared = response
                .headers()
                .get(header::CONTENT_LENGTH)
                .map(|v| v.to_str().unwrap().parse::<u64>().unwrap());
            let hint = response.body().size_hint().exact();
            let bytes = response.into_body().collect().await.unwrap().to_bytes();
            assert!(bytes.len() > ERROR_DOC.len(), "the id was stamped");
            assert!(
                declared.is_none() || declared == Some(bytes.len() as u64),
                "Content-Length {declared:?} must match the {} byte body",
                bytes.len()
            );
            assert_eq!(hint, Some(bytes.len() as u64));
        });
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
    fn header_id_accepts_only_bounded_visible_ascii() {
        let id = |value: &str| {
            let mut headers = HeaderMap::new();
            headers.insert(DEFAULT_HEADER, HeaderValue::from_str(value).unwrap());
            header_id(&headers, &DEFAULT_HEADER)
        };
        assert_eq!(id("  req-1:a.b_c/~  ").as_deref(), Some("req-1:a.b_c/~"));
        let max = "a".repeat(MAX_ID_LEN);
        assert_eq!(id(&max), Some(max.clone()));
        assert_eq!(id(&format!("{max}a")), None);
        assert_eq!(id(""), None);
        assert_eq!(id("   "), None);
        assert_eq!(id("two words"), None);
        assert_eq!(id("tab\there"), None);
        let mut headers = HeaderMap::new();
        headers.insert(
            DEFAULT_HEADER,
            HeaderValue::from_bytes(b"caf\xc3\xa9").unwrap(),
        );
        assert_eq!(header_id(&headers, &DEFAULT_HEADER), None);
    }

    #[test]
    fn invalid_header_id_is_ignored() {
        pollster::block_on(async {
            for bad in ["x".repeat(129), "has space".to_string()] {
                let request = Request::builder()
                    .uri("/boom")
                    .header("x-request-id", bad.as_str())
                    .body(AxumBody::empty())
                    .unwrap();
                let response = app().oneshot(request).await.unwrap();
                assert!(response.headers().get("x-request-id").is_none(), "{bad}");
                let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
                    .await
                    .unwrap();
                let json: Value = serde_json::from_slice(&bytes).unwrap();
                assert!(json["errors"][0].get("id").is_none(), "{bad}");
            }
        });
    }

    #[cfg(feature = "uuid")]
    #[test]
    fn invalid_header_id_falls_back_to_generated() {
        pollster::block_on(async {
            let router = Router::new()
                .route(
                    "/boom",
                    get(|| async { JsonApiError::not_found("missing") }),
                )
                .layer(RequestIdLayer::new().generate());
            let bad = "x".repeat(129);
            let request = Request::builder()
                .uri("/boom")
                .header("x-request-id", bad.as_str())
                .body(AxumBody::empty())
                .unwrap();
            let response = router.oneshot(request).await.unwrap();
            let echoed = response.headers()["x-request-id"].to_str().unwrap();
            assert_ne!(echoed, bad);
            assert!(uuid::Uuid::parse_str(echoed).is_ok(), "{echoed}");
        });
    }

    #[cfg(feature = "uuid")]
    #[test]
    fn generation_stamps_a_uuid_when_no_upstream_id() {
        pollster::block_on(async {
            let router = Router::new()
                .route(
                    "/boom",
                    get(|| async { JsonApiError::not_found("missing") }),
                )
                .layer(RequestIdLayer::new().generate());
            let request = Request::builder()
                .uri("/boom")
                .body(AxumBody::empty())
                .unwrap();
            let response = router.oneshot(request).await.unwrap();

            let header_id = response
                .headers()
                .get("x-request-id")
                .and_then(|v| v.to_str().ok())
                .map(str::to_string);
            assert!(header_id.is_some());
            let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
                .await
                .unwrap();
            let json: Value = serde_json::from_slice(&bytes).unwrap();
            // The generated id is echoed in the header and stamped on the error.
            assert_eq!(json["errors"][0]["id"], header_id.unwrap());
        });
    }
}
