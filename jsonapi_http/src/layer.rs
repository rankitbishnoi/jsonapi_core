//! `tower` middleware that rejects non-conforming requests before they reach a
//! handler, responding with a JSON:API error document.
//!
//! Because `axum` (and other adapters) are built on `tower`, these layers drop
//! into an adapter's router unchanged — the adapter adds no logic, it just
//! re-exports them.
//!
//! # Body unification
//!
//! A guard either forwards to the inner service (returning its response body) or
//! short-circuits with a synthesized JSON:API error body. Both are unified into
//! a single [`UnsyncBoxBody<Bytes, BoxError>`](UnsyncBoxBody), so the layers
//! compose with any inner service whose response body has `Data = Bytes` and an
//! error convertible to a boxed error (which includes `axum::body::Body`).
//!
//! All three public layers ([`ContentTypeLayer`], [`AcceptLayer`],
//! [`JsonApiLayer`]) are backed by one [`GuardService`] configured differently,
//! so there is a single guard implementation to reason about.
//!
//! # Query parameter names
//!
//! Every layer merges its `allow_query_params` list into any
//! [`AllowedQueryParams`] already on the request (union), so the JSON:API
//! extractors under it, which reject unknown all-lowercase query parameters,
//! misused families and invalid member names, accept those names. By default
//! a layer does not reject unknown parameters itself, so routes without a
//! JSON:API extractor are unaffected.
//!
//! With `reject_unknown_query_params()`, the layer also rejects them with a
//! `400` (via [`check_query_param_names`]) for every request under it, after
//! the `Content-Type` (`415`) and `Accept` (`406`) checks, and records a
//! [`QueryNamesChecked`] marker so extractors can skip their own check.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use bytes::Bytes;
use http::{HeaderValue, Request, Response, header};
use http_body::Body;
use http_body_util::{BodyExt, Full, combinators::UnsyncBoxBody};
use tower::{Layer, Service};

use jsonapi_core::{Error, JsonApiMediaType};

use crate::error::error_response_for;
use crate::marker::ExplicitMediaType;
use crate::query_names::{AllowedQueryParams, QueryNamesChecked, check_query_param_names};
use crate::request::{check_content_type_with_ext, negotiate};
use crate::response::content_type_value;

/// Boxed error type shared by every response body a guard produces.
pub(crate) type BoxError = Box<dyn std::error::Error + Send + Sync>;

/// The unified response body type produced by a [`GuardService`].
pub(crate) type ResponseBody = UnsyncBoxBody<Bytes, BoxError>;

// --- Public layers -------------------------------------------------------

/// Rejects requests whose `Content-Type` is not `application/vnd.api+json` with
/// a `415` JSON:API error document (via
/// [`crate::request::check_content_type_with_ext`]). A `Content-Type` carrying an
/// `ext` URI the server did not advertise with [`ContentTypeLayer::ext`] is
/// rejected too, as JSON:API 1.1 requires.
/// Unknown query parameters are rejected only when opted in (see the
/// [module docs](crate::layer#query-parameter-names)).
#[derive(Clone, Debug, Default)]
pub struct ContentTypeLayer {
    ext: Vec<String>,
    query_params: Vec<String>,
    reject_unknown: bool,
}

impl ContentTypeLayer {
    /// Create a new content-type guard layer.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Allow query parameter names that would otherwise be rejected (see
    /// [`check_query_param_names`]): custom all-lowercase names, a bare
    /// `page`, `filter` or `fields` or a `sort` / `include` with brackets
    /// (all `400` from every extractor unless listed), and names with a
    /// non-`a`-`z` character that are not valid JSON:API member names (for
    /// example `_`). Core does not parse a bare `page` / `filter`, so read its
    /// value from the request `Uri`.
    ///
    /// The list is merged (union) into any [`AllowedQueryParams`] already on
    /// the request, so the JSON:API extractors of every route under the layer
    /// accept these names too.
    #[must_use]
    pub fn allow_query_params(
        mut self,
        names: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        self.query_params.extend(names.into_iter().map(Into::into));
        self
    }

    /// Advertise the extension URIs this server supports. A request whose
    /// `Content-Type` carries an `ext` URI not listed here is rejected with
    /// `415` (JSON:API 1.1). With none advertised, any `ext` is rejected. A
    /// DELETE that carries a JSON:API `Content-Type` gets the same check as a
    /// POST, so an unlisted `ext` or a parameter other than `ext` / `profile`
    /// is `415`.
    #[must_use]
    pub fn ext(mut self, uris: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.ext.extend(uris.into_iter().map(Into::into));
        self
    }

    /// Reject unknown query parameters in the layer itself, for every request
    /// under it, including routes with no JSON:API extractor. Off by default:
    /// without it only the JSON:API extractors reject them.
    ///
    /// The check runs after the `Content-Type` (`415`) check, against the
    /// merged allowlist (see
    /// [`allow_query_params`](Self::allow_query_params)). Applied with
    /// `Router::layer` (which also wraps the fallback), an unknown route that
    /// also carries an unknown parameter answers `400`, not `404`.
    ///
    /// A layer cannot see layers nested inside it: with this enabled, a name
    /// allowed only by an inner layer is rejected by this (enclosing) layer.
    /// List such names on the enforcing layer too.
    #[must_use]
    pub fn reject_unknown_query_params(mut self) -> Self {
        self.reject_unknown = true;
        self
    }
}

impl<S> Layer<S> for ContentTypeLayer {
    type Service = GuardService<S>;

    fn layer(&self, inner: S) -> Self::Service {
        GuardService {
            inner,
            guard: Guard {
                content_type_ext: Some(self.ext.as_slice().into()),
                accept: None,
                allowed_query: self.query_params.as_slice().into(),
                reject_unknown: self.reject_unknown,
            },
        }
    }
}

/// Rejects requests with no acceptable `Accept` media type with a `406` JSON:API
/// error document (via [`crate::request::negotiate`]). Unknown query parameters
/// are rejected only when opted in (see the
/// [module docs](crate::layer#query-parameter-names)).
///
/// On success the negotiated [`JsonApiMediaType`]
/// is inserted into the request's extensions. A handler that wants the response
/// `Content-Type` to reflect negotiated `ext`/`profile` must read it from there
/// (e.g. `axum::Extension<JsonApiMediaType>`) and pass it on — a responder's
/// `IntoResponse` cannot see the request, so it cannot apply it automatically
/// (opt in to profile stamping with [`AcceptLayer::stamp_negotiated_profiles`]).
/// The layer is configured with the server's advertised extensions/profiles via
/// [`AcceptLayer::ext`] / [`AcceptLayer::profile`].
#[derive(Clone, Debug, Default)]
pub struct AcceptLayer {
    ext: Vec<String>,
    profile: Vec<String>,
    query_params: Vec<String>,
    reject_unknown: bool,
    stamp: bool,
}

impl AcceptLayer {
    /// Create a new accept-negotiation layer advertising no extensions or
    /// profiles (plain `application/vnd.api+json`).
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Advertise the extension URIs this server supports.
    #[must_use]
    pub fn ext(mut self, uris: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.ext.extend(uris.into_iter().map(Into::into));
        self
    }

    /// Advertise the profile URIs this server supports.
    #[must_use]
    pub fn profile(mut self, uris: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.profile.extend(uris.into_iter().map(Into::into));
        self
    }

    /// Stamp the negotiated profiles onto JSON:API responses.
    ///
    /// When enabled, a response whose `Content-Type` is
    /// `application/vnd.api+json` and whose responder did not choose a media
    /// type explicitly (see [`ExplicitMediaType`]) is rewritten to carry the
    /// negotiated `profile` parameter. Only profiles are stamped, never `ext`.
    /// Off by default.
    ///
    /// Enable this only when every route under the layer actually applies the
    /// profiles it advertises: stamping asserts the response conforms to them.
    /// Non-explicit JSON:API error responses are stamped too. Only a
    /// `Content-Type` that is exactly the bare media type (no parameters) is
    /// rewritten.
    #[must_use]
    pub fn stamp_negotiated_profiles(mut self) -> Self {
        self.stamp = true;
        self
    }

    /// Allow query parameter names that would otherwise be rejected (see
    /// [`check_query_param_names`]): custom all-lowercase names, a bare
    /// `page`, `filter` or `fields` or a `sort` / `include` with brackets
    /// (all `400` from every extractor unless listed), and names with a
    /// non-`a`-`z` character that are not valid JSON:API member names (for
    /// example `_`). Core does not parse a bare `page` / `filter`, so read its
    /// value from the request `Uri`.
    ///
    /// The list is merged (union) into any [`AllowedQueryParams`] already on
    /// the request, so the JSON:API extractors of every route under the layer
    /// accept these names too.
    #[must_use]
    pub fn allow_query_params(
        mut self,
        names: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        self.query_params.extend(names.into_iter().map(Into::into));
        self
    }

    /// Reject unknown query parameters in the layer itself, for every request
    /// under it, including routes with no JSON:API extractor. Off by default:
    /// without it only the JSON:API extractors reject them.
    ///
    /// The check runs after the `Content-Type` (`415`) and `Accept` (`406`)
    /// checks, against the merged allowlist (see
    /// [`allow_query_params`](Self::allow_query_params)). Applied with
    /// `Router::layer` (which also wraps the fallback), an unknown route that
    /// also carries an unknown parameter answers `400`, not `404`.
    ///
    /// A layer cannot see layers nested inside it: with this enabled, a name
    /// allowed only by an inner layer is rejected by this (enclosing) layer.
    /// List such names on the enforcing layer too.
    #[must_use]
    pub fn reject_unknown_query_params(mut self) -> Self {
        self.reject_unknown = true;
        self
    }
}

impl<S> Layer<S> for AcceptLayer {
    type Service = GuardService<S>;

    fn layer(&self, inner: S) -> Self::Service {
        GuardService {
            inner,
            guard: Guard {
                content_type_ext: None,
                accept: Some(AcceptConfig {
                    ext: self.ext.as_slice().into(),
                    profile: self.profile.as_slice().into(),
                    stamp: self.stamp,
                }),
                allowed_query: self.query_params.as_slice().into(),
                reject_unknown: self.reject_unknown,
            },
        }
    }
}

/// Combined guard applying both [`ContentTypeLayer`] and [`AcceptLayer`] in one
/// pass: content type is checked first, then `Accept` is negotiated, then (when
/// opted in) query parameter names (see the
/// [module docs](crate::layer#query-parameter-names)).
#[derive(Clone, Debug, Default)]
pub struct JsonApiLayer {
    ext: Vec<String>,
    profile: Vec<String>,
    query_params: Vec<String>,
    reject_unknown: bool,
    stamp: bool,
}

impl JsonApiLayer {
    /// Create a new combined guard advertising no extensions or profiles.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Advertise the extension URIs this server supports. They feed both the
    /// `Accept` negotiation and the `Content-Type` check: a request whose
    /// `Content-Type` carries an `ext` URI not listed here gets `415`. A server
    /// handling atomic operations must advertise `ATOMIC_EXT_URI` here. A
    /// DELETE that carries a JSON:API `Content-Type` gets the same
    /// `Content-Type` check as a POST.
    #[must_use]
    pub fn ext(mut self, uris: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.ext.extend(uris.into_iter().map(Into::into));
        self
    }

    /// Advertise the profile URIs this server supports.
    #[must_use]
    pub fn profile(mut self, uris: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.profile.extend(uris.into_iter().map(Into::into));
        self
    }

    /// Stamp the negotiated profiles onto JSON:API responses.
    ///
    /// When enabled, a response whose `Content-Type` is
    /// `application/vnd.api+json` and whose responder did not choose a media
    /// type explicitly (see [`ExplicitMediaType`]) is rewritten to carry the
    /// negotiated `profile` parameter. Only profiles are stamped, never `ext`.
    /// Off by default.
    ///
    /// Enable this only when every route under the layer actually applies the
    /// profiles it advertises: stamping asserts the response conforms to them.
    /// Non-explicit JSON:API error responses are stamped too. Only a
    /// `Content-Type` that is exactly the bare media type (no parameters) is
    /// rewritten.
    #[must_use]
    pub fn stamp_negotiated_profiles(mut self) -> Self {
        self.stamp = true;
        self
    }

    /// Allow query parameter names that would otherwise be rejected (see
    /// [`check_query_param_names`]): custom all-lowercase names, a bare
    /// `page`, `filter` or `fields` or a `sort` / `include` with brackets
    /// (all `400` from every extractor unless listed), and names with a
    /// non-`a`-`z` character that are not valid JSON:API member names (for
    /// example `_`). Core does not parse a bare `page` / `filter`, so read its
    /// value from the request `Uri`.
    ///
    /// The list is merged (union) into any [`AllowedQueryParams`] already on
    /// the request, so the JSON:API extractors of every route under the layer
    /// accept these names too.
    #[must_use]
    pub fn allow_query_params(
        mut self,
        names: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        self.query_params.extend(names.into_iter().map(Into::into));
        self
    }

    /// Reject unknown query parameters in the layer itself, for every request
    /// under it, including routes with no JSON:API extractor. Off by default:
    /// without it only the JSON:API extractors reject them.
    ///
    /// The check runs after the `Content-Type` (`415`) and `Accept` (`406`)
    /// checks, against the merged allowlist (see
    /// [`allow_query_params`](Self::allow_query_params)). Applied with
    /// `Router::layer` (which also wraps the fallback), an unknown route that
    /// also carries an unknown parameter answers `400`, not `404`.
    ///
    /// A layer cannot see layers nested inside it: with this enabled, a name
    /// allowed only by an inner layer is rejected by this (enclosing) layer.
    /// List such names on the enforcing layer too.
    #[must_use]
    pub fn reject_unknown_query_params(mut self) -> Self {
        self.reject_unknown = true;
        self
    }
}

impl<S> Layer<S> for JsonApiLayer {
    type Service = GuardService<S>;

    fn layer(&self, inner: S) -> Self::Service {
        GuardService {
            inner,
            guard: Guard {
                content_type_ext: Some(self.ext.as_slice().into()),
                accept: Some(AcceptConfig {
                    ext: self.ext.as_slice().into(),
                    profile: self.profile.as_slice().into(),
                    stamp: self.stamp,
                }),
                allowed_query: self.query_params.as_slice().into(),
                reject_unknown: self.reject_unknown,
            },
        }
    }
}

// --- The shared guard service -------------------------------------------

#[derive(Clone, Debug)]
struct AcceptConfig {
    ext: Arc<[String]>,
    profile: Arc<[String]>,
    stamp: bool,
}

#[derive(Clone, Debug)]
struct Guard {
    /// `Some` when the `Content-Type` is checked: the `ext` URIs it may carry.
    content_type_ext: Option<Arc<[String]>>,
    accept: Option<AcceptConfig>,
    /// This layer's custom query parameter names, merged into any
    /// [`AllowedQueryParams`] already on the request.
    allowed_query: Arc<[String]>,
    /// Whether the guard itself rejects unknown query parameters.
    reject_unknown: bool,
}

/// The [`Service`] backing all three JSON:API guard layers. Constructed by the
/// layers' [`Layer::layer`] impls; not created directly.
#[derive(Clone, Debug)]
pub struct GuardService<S> {
    inner: S,
    guard: Guard,
}

impl<S, ReqBody, ResBody> Service<Request<ReqBody>> for GuardService<S>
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
        let guard = self.guard.clone();
        let vary_accept = guard.accept.is_some();

        Box::pin(async move {
            // Content-Type describes a request body: POST/PUT/PATCH always get
            // the check, DELETE only when it carries a JSON:API Content-Type
            // (its essence), and everything else is skipped.
            if let Some(server_ext) = &guard.content_type_ext
                && content_type_check_applies(req.method(), req.headers())
            {
                let server_ext: Vec<&str> = server_ext.iter().map(String::as_str).collect();
                if let Err(err) = check_content_type_with_ext(req.headers(), &server_ext) {
                    return Ok(reject(&err, vary_accept));
                }
            }

            let mut negotiated = None;
            if let Some(accept) = guard.accept {
                let ext: Vec<&str> = accept.ext.iter().map(String::as_str).collect();
                let profile: Vec<&str> = accept.profile.iter().map(String::as_str).collect();
                match negotiate(req.headers(), &ext, &profile) {
                    Ok(media) => {
                        if accept.stamp && !media.profile.is_empty() {
                            negotiated = Some(media.clone());
                        }
                        req.extensions_mut().insert(media);
                    }
                    Err(err) => return Ok(reject(&err, vary_accept)),
                }
            }

            // Merge this layer's allowlist into any outer one (union). A
            // missing extension already means "empty", so an empty layer list
            // leaves the request untouched.
            if !guard.allowed_query.is_empty() {
                let extensions = req.extensions_mut();
                let mut allowed = extensions
                    .remove::<AllowedQueryParams>()
                    .map(|existing| existing.0)
                    .unwrap_or_default();
                for name in guard.allowed_query.iter() {
                    if !allowed.contains(name) {
                        allowed.push(name.clone());
                    }
                }
                extensions.insert(AllowedQueryParams(allowed));
            }

            // With no query there is nothing to check, so skip building the
            // allowlist view; the marker still records the (absent) query.
            if guard.reject_unknown && req.uri().query().is_some() {
                let names: Vec<&str> = req
                    .extensions()
                    .get::<AllowedQueryParams>()
                    .map(|allowed| allowed.0.iter().map(String::as_str).collect())
                    .unwrap_or_default();
                if let Err(err) = check_query_param_names(req.uri(), &names) {
                    return Ok(reject(&err, vary_accept));
                }
            }
            if guard.reject_unknown {
                let checked = QueryNamesChecked::for_uri(req.uri());
                req.extensions_mut().insert(checked);
            }

            let mut response = inner.call(req).await?;
            if vary_accept {
                append_vary_accept(response.headers_mut());
            }
            if let Some(media) = negotiated {
                stamp_profiles(&mut response, &media);
            }
            Ok(response.map(box_inner))
        })
    }
}

// --- Body helpers --------------------------------------------------------

/// Whether the `Content-Type` check applies: always for POST/PUT/PATCH, and
/// for a DELETE whose `Content-Type` essence (the part before any `;`,
/// trimmed) is `application/vnd.api+json` in any case. That DELETE then gets
/// the same check as a POST, so an `ext` the server does not advertise, or a
/// parameter other than `ext` / `profile`, is `415`.
fn content_type_check_applies(method: &http::Method, headers: &http::HeaderMap) -> bool {
    match *method {
        http::Method::POST | http::Method::PUT | http::Method::PATCH => true,
        http::Method::DELETE => headers
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.split(';').next())
            .is_some_and(|essence| {
                essence
                    .trim()
                    .eq_ignore_ascii_case(crate::JSON_API_MEDIA_TYPE)
            }),
        _ => false,
    }
}

/// Build a rejection response, boxing its `Bytes` body into [`ResponseBody`].
fn reject(err: &Error, vary_accept: bool) -> Response<ResponseBody> {
    let mut response = error_response_for(err).map(box_bytes);
    if vary_accept {
        append_vary_accept(response.headers_mut());
    }
    response
}

/// Append `Accept` to `Vary`, keeping existing values, unless a `Vary` value
/// already lists `accept` (case-insensitively) or is `*`.
fn append_vary_accept(headers: &mut http::HeaderMap) {
    let already = headers
        .get_all(header::VARY)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .map(str::trim)
        .any(|token| token == "*" || token.eq_ignore_ascii_case("accept"));
    if !already {
        headers.append(header::VARY, HeaderValue::from_static("Accept"));
    }
}

/// Rewrite a JSON:API response's `Content-Type` to carry the negotiated
/// profiles only (no `ext`), unless the responder marked its media type as
/// explicit.
fn stamp_profiles<B>(response: &mut Response<B>, negotiated: &JsonApiMediaType) {
    if response.extensions().get::<ExplicitMediaType>().is_some() {
        return;
    }
    let is_json_api = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| {
            value
                .trim()
                .eq_ignore_ascii_case(crate::JSON_API_MEDIA_TYPE)
        });
    if is_json_api {
        let media = JsonApiMediaType::with_profile(negotiated.profile.iter().cloned());
        response
            .headers_mut()
            .insert(header::CONTENT_TYPE, content_type_value(&media));
    }
}

/// Box a `Bytes` payload into the unified response body. `Full`'s error is
/// [`Infallible`](std::convert::Infallible), so the map closure is unreachable.
pub(crate) fn box_bytes(bytes: Bytes) -> ResponseBody {
    Full::new(bytes)
        .map_err(|never| match never {})
        .boxed_unsync()
}

/// Box an inner service's response body into the unified response body.
pub(crate) fn box_inner<B>(body: B) -> ResponseBody
where
    B: Body<Data = Bytes> + Send + 'static,
    B::Error: Into<BoxError>,
{
    body.map_err(Into::into).boxed_unsync()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::JSON_API_MEDIA_TYPE;
    use http::{StatusCode, header};
    use jsonapi_core::JsonApiMediaType;
    use std::convert::Infallible;
    use tower::ServiceExt;

    /// A `200 OK` inner service. A macro (not a function returning `impl Trait`)
    /// so the concrete closure type — and thus its `Send`/`'static`/`Future:
    /// Send` auto-traits — is visible at each call site, which
    /// [`GuardService`]'s `Service` impl requires.
    macro_rules! ok_service {
        () => {
            tower::service_fn(|_req: Request<Full<Bytes>>| async {
                Ok::<_, Infallible>(Response::new(Full::new(Bytes::from_static(b"ok"))))
            })
        };
    }

    fn request_with(method: &str, headers: &[(header::HeaderName, &str)]) -> Request<Full<Bytes>> {
        let mut builder = Request::builder().method(method).uri("/articles");
        for (name, value) in headers {
            builder = builder.header(name.clone(), *value);
        }
        builder.body(Full::new(Bytes::new())).unwrap()
    }

    async fn body_string(response: Response<ResponseBody>) -> String {
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        String::from_utf8(bytes.to_vec()).unwrap()
    }

    #[test]
    fn content_type_layer_passes_conforming_post() {
        pollster::block_on(async {
            let svc = ContentTypeLayer::new().layer(ok_service!());
            let req = request_with("POST", &[(header::CONTENT_TYPE, JSON_API_MEDIA_TYPE)]);
            let res = svc.oneshot(req).await.unwrap();

            assert_eq!(res.status(), StatusCode::OK);
            assert_eq!(body_string(res).await, "ok");
        });
    }

    #[test]
    fn content_type_layer_rejects_wrong_type_post_with_415() {
        pollster::block_on(async {
            let svc = ContentTypeLayer::new().layer(ok_service!());
            let req = request_with("POST", &[(header::CONTENT_TYPE, "application/json")]);
            let res = svc.oneshot(req).await.unwrap();

            assert_eq!(res.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
            let body = body_string(res).await;
            assert!(body.contains("\"errors\""), "body: {body}");
        });
    }

    #[test]
    fn content_type_layer_skips_bodyless_get() {
        pollster::block_on(async {
            // A GET with no Content-Type must reach the handler, not 415.
            let svc = ContentTypeLayer::new().layer(ok_service!());
            let req = request_with("GET", &[]);
            let res = svc.oneshot(req).await.unwrap();

            assert_eq!(res.status(), StatusCode::OK);
        });
    }

    const CT_ATOMIC: &str = "application/vnd.api+json; ext=\"https://jsonapi.org/ext/atomic\"";

    #[test]
    fn content_type_layer_rejects_unadvertised_ext_with_415() {
        pollster::block_on(async {
            let svc = ContentTypeLayer::new().layer(ok_service!());
            let req = request_with("POST", &[(header::CONTENT_TYPE, CT_ATOMIC)]);
            let res = svc.oneshot(req).await.unwrap();
            assert_eq!(res.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);

            // Advertising it lets the same request through.
            let svc = ContentTypeLayer::new()
                .ext(["https://jsonapi.org/ext/atomic"])
                .layer(ok_service!());
            let req = request_with("POST", &[(header::CONTENT_TYPE, CT_ATOMIC)]);
            let res = svc.oneshot(req).await.unwrap();
            assert_eq!(res.status(), StatusCode::OK);
        });
    }

    #[test]
    fn json_api_layer_with_atomic_ext_accepts_atomic_content_type() {
        pollster::block_on(async {
            let svc = JsonApiLayer::new()
                .ext(["https://jsonapi.org/ext/atomic"])
                .layer(ok_service!());
            let req = request_with("POST", &[(header::CONTENT_TYPE, CT_ATOMIC)]);
            let res = svc.oneshot(req).await.unwrap();
            assert_eq!(res.status(), StatusCode::OK);
        });
    }

    #[test]
    fn json_api_layer_without_ext_rejects_atomic_content_type() {
        pollster::block_on(async {
            let svc = JsonApiLayer::new().layer(ok_service!());
            let req = request_with("POST", &[(header::CONTENT_TYPE, CT_ATOMIC)]);
            let res = svc.oneshot(req).await.unwrap();
            assert_eq!(res.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
        });
    }

    #[test]
    fn accept_layer_rejects_unacceptable_with_406() {
        pollster::block_on(async {
            let svc = AcceptLayer::new().layer(ok_service!());
            let req = request_with("GET", &[(header::ACCEPT, "text/html")]);
            let res = svc.oneshot(req).await.unwrap();

            assert_eq!(res.status(), StatusCode::NOT_ACCEPTABLE);
        });
    }

    #[test]
    fn accept_layer_inserts_negotiated_media_type_into_extensions() {
        pollster::block_on(async {
            // Inner service reflects whether the layer inserted the media type.
            let inner = tower::service_fn(|req: Request<Full<Bytes>>| async move {
                let body = if req.extensions().get::<JsonApiMediaType>().is_some() {
                    "present"
                } else {
                    "absent"
                };
                Ok::<_, Infallible>(Response::new(Full::new(Bytes::from_static(
                    body.as_bytes(),
                ))))
            });
            let svc = AcceptLayer::new().layer(inner);
            let req = request_with("GET", &[(header::ACCEPT, JSON_API_MEDIA_TYPE)]);
            let res = svc.oneshot(req).await.unwrap();

            assert_eq!(res.status(), StatusCode::OK);
            assert_eq!(body_string(res).await, "present");
        });
    }

    #[test]
    fn accept_layer_negotiates_advertised_ext_into_extensions() {
        pollster::block_on(async {
            const EXT: &str = "https://jsonapi.org/ext/atomic";
            // Inner service reflects the *negotiated ext* the layer stored, not
            // merely whether some media type is present.
            let inner = tower::service_fn(|req: Request<Full<Bytes>>| async move {
                let ext = req
                    .extensions()
                    .get::<JsonApiMediaType>()
                    .map(|m| m.ext.join(","))
                    .unwrap_or_default();
                Ok::<_, Infallible>(Response::new(Full::new(Bytes::from(ext))))
            });
            let svc = AcceptLayer::new().ext([EXT]).layer(inner);
            let req = request_with(
                "GET",
                &[(
                    header::ACCEPT,
                    &format!("{JSON_API_MEDIA_TYPE}; ext=\"{EXT}\""),
                )],
            );
            let res = svc.oneshot(req).await.unwrap();

            assert_eq!(res.status(), StatusCode::OK);
            assert_eq!(body_string(res).await, EXT);
        });
    }

    #[test]
    fn accept_layer_rejects_unadvertised_ext_with_406() {
        pollster::block_on(async {
            // Server advertises nothing; a requested ext is not acceptable.
            let svc = AcceptLayer::new().layer(ok_service!());
            let req = request_with(
                "GET",
                &[(
                    header::ACCEPT,
                    &format!("{JSON_API_MEDIA_TYPE}; ext=\"https://unadvertised\""),
                )],
            );
            let res = svc.oneshot(req).await.unwrap();

            assert_eq!(res.status(), StatusCode::NOT_ACCEPTABLE);
            assert_eq!(
                res.headers().get(header::CONTENT_TYPE).unwrap(),
                JSON_API_MEDIA_TYPE
            );
            let body = body_string(res).await;
            let doc: serde_json::Value = serde_json::from_str(&body).unwrap();
            assert_eq!(doc["errors"][0]["status"], "406");
        });
    }

    #[test]
    fn content_type_layer_enforces_on_put_and_patch() {
        pollster::block_on(async {
            // The full check covers POST/PUT/PATCH; guard each here.
            for method in ["PUT", "PATCH"] {
                let svc = ContentTypeLayer::new().layer(ok_service!());
                let req = request_with(method, &[(header::CONTENT_TYPE, "application/json")]);
                let res = svc.oneshot(req).await.unwrap();
                assert_eq!(
                    res.status(),
                    StatusCode::UNSUPPORTED_MEDIA_TYPE,
                    "{method} with wrong content-type must 415"
                );
            }
        });
    }

    #[test]
    fn accept_layer_passes_json_api() {
        pollster::block_on(async {
            let svc = AcceptLayer::new().layer(ok_service!());
            let req = request_with("GET", &[(header::ACCEPT, JSON_API_MEDIA_TYPE)]);
            let res = svc.oneshot(req).await.unwrap();

            assert_eq!(res.status(), StatusCode::OK);
        });
    }

    #[test]
    fn json_api_layer_checks_content_type_before_accept() {
        pollster::block_on(async {
            // Bad content type + bad accept on a POST: content-type is checked first, so 415.
            let svc = JsonApiLayer::new().layer(ok_service!());
            let req = request_with(
                "POST",
                &[
                    (header::CONTENT_TYPE, "application/json"),
                    (header::ACCEPT, "text/html"),
                ],
            );
            let res = svc.oneshot(req).await.unwrap();

            assert_eq!(res.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
        });
    }

    #[test]
    fn json_api_layer_passes_fully_conforming_post() {
        pollster::block_on(async {
            let svc = JsonApiLayer::new().layer(ok_service!());
            let req = request_with(
                "POST",
                &[
                    (header::CONTENT_TYPE, JSON_API_MEDIA_TYPE),
                    (header::ACCEPT, JSON_API_MEDIA_TYPE),
                ],
            );
            let res = svc.oneshot(req).await.unwrap();

            assert_eq!(res.status(), StatusCode::OK);
            assert_eq!(body_string(res).await, "ok");
        });
    }

    const PROFILE: &str = "https://example.com/profile";
    const ATOMIC: &str = "https://jsonapi.org/ext/atomic";

    fn vary_values(res: &Response<ResponseBody>) -> Vec<String> {
        res.headers()
            .get_all(header::VARY)
            .iter()
            .map(|v| v.to_str().unwrap().to_string())
            .collect()
    }

    fn json_api_service(
        content_type: &'static str,
        vary: Option<&'static str>,
        explicit: bool,
    ) -> impl Service<
        Request<Full<Bytes>>,
        Response = Response<Full<Bytes>>,
        Error = Infallible,
        Future: Send,
    > + Clone
    + Send
    + 'static {
        tower::service_fn(move |_req: Request<Full<Bytes>>| async move {
            let mut res = Response::new(Full::new(Bytes::from_static(b"ok")));
            res.headers_mut()
                .insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
            if let Some(vary) = vary {
                res.headers_mut()
                    .append(header::VARY, HeaderValue::from_static(vary));
            }
            if explicit {
                res.extensions_mut().insert(ExplicitMediaType);
            }
            Ok::<_, Infallible>(res)
        })
    }

    fn content_type_of(res: &Response<ResponseBody>) -> String {
        res.headers()
            .get(header::CONTENT_TYPE)
            .unwrap()
            .to_str()
            .unwrap()
            .to_string()
    }

    #[test]
    fn vary_added_on_success() {
        pollster::block_on(async {
            let svc = AcceptLayer::new().layer(ok_service!());
            let res = svc
                .oneshot(request_with(
                    "GET",
                    &[(header::ACCEPT, JSON_API_MEDIA_TYPE)],
                ))
                .await
                .unwrap();
            assert_eq!(vary_values(&res), ["Accept"]);
        });
    }

    #[test]
    fn vary_added_on_406() {
        pollster::block_on(async {
            let svc = AcceptLayer::new().layer(ok_service!());
            let res = svc
                .oneshot(request_with("GET", &[(header::ACCEPT, "text/html")]))
                .await
                .unwrap();
            assert_eq!(res.status(), StatusCode::NOT_ACCEPTABLE);
            assert_eq!(vary_values(&res), ["Accept"]);
        });
    }

    #[test]
    fn vary_added_on_415() {
        pollster::block_on(async {
            let svc = JsonApiLayer::new().layer(ok_service!());
            let res = svc
                .oneshot(request_with(
                    "POST",
                    &[(header::CONTENT_TYPE, "application/json")],
                ))
                .await
                .unwrap();
            assert_eq!(res.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
            assert_eq!(vary_values(&res), ["Accept"]);
        });
    }

    #[test]
    fn vary_appends_to_existing() {
        pollster::block_on(async {
            let svc = AcceptLayer::new().layer(json_api_service(
                JSON_API_MEDIA_TYPE,
                Some("Origin"),
                false,
            ));
            let res = svc.oneshot(request_with("GET", &[])).await.unwrap();
            assert_eq!(vary_values(&res), ["Origin", "Accept"]);
        });
    }

    #[test]
    fn vary_not_duplicated() {
        pollster::block_on(async {
            for existing in ["Accept", "origin, ACCEPT", "*"] {
                let svc = AcceptLayer::new().layer(json_api_service(
                    JSON_API_MEDIA_TYPE,
                    Some(existing),
                    false,
                ));
                let res = svc.oneshot(request_with("GET", &[])).await.unwrap();
                assert_eq!(vary_values(&res), [existing], "existing: {existing}");
            }
        });
    }

    #[test]
    fn no_vary_without_accept_negotiation() {
        pollster::block_on(async {
            let svc = ContentTypeLayer::new().layer(ok_service!());
            let ok = svc.clone().oneshot(request_with("GET", &[])).await.unwrap();
            assert!(vary_values(&ok).is_empty());
            let bad = svc
                .oneshot(request_with(
                    "POST",
                    &[(header::CONTENT_TYPE, "application/json")],
                ))
                .await
                .unwrap();
            assert_eq!(bad.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
            assert!(vary_values(&bad).is_empty());
        });
    }

    fn profile_accept() -> String {
        format!("{JSON_API_MEDIA_TYPE}; profile=\"{PROFILE}\"")
    }

    #[test]
    fn stamp_off_by_default() {
        pollster::block_on(async {
            let svc = AcceptLayer::new()
                .profile([PROFILE])
                .layer(json_api_service(JSON_API_MEDIA_TYPE, None, false));
            let res = svc
                .oneshot(request_with("GET", &[(header::ACCEPT, &profile_accept())]))
                .await
                .unwrap();
            assert_eq!(content_type_of(&res), JSON_API_MEDIA_TYPE);
        });
    }

    #[test]
    fn stamp_profiles_only() {
        pollster::block_on(async {
            let svc = JsonApiLayer::new()
                .ext([ATOMIC])
                .profile([PROFILE])
                .stamp_negotiated_profiles()
                .layer(json_api_service(JSON_API_MEDIA_TYPE, None, false));
            let accept = format!("{JSON_API_MEDIA_TYPE}; ext=\"{ATOMIC}\"; profile=\"{PROFILE}\"");
            let res = svc
                .oneshot(request_with("GET", &[(header::ACCEPT, &accept)]))
                .await
                .unwrap();
            let ct = content_type_of(&res);
            assert!(ct.contains(&format!("profile=\"{PROFILE}\"")), "{ct}");
            assert!(!ct.contains("ext="), "{ct}");
        });
    }

    #[test]
    fn explicit_media_type_wins() {
        pollster::block_on(async {
            let svc = AcceptLayer::new()
                .profile([PROFILE])
                .stamp_negotiated_profiles()
                .layer(json_api_service(JSON_API_MEDIA_TYPE, None, true));
            let res = svc
                .oneshot(request_with("GET", &[(header::ACCEPT, &profile_accept())]))
                .await
                .unwrap();
            assert_eq!(content_type_of(&res), JSON_API_MEDIA_TYPE);
        });
    }

    #[test]
    fn non_json_api_untouched() {
        pollster::block_on(async {
            let svc = AcceptLayer::new()
                .profile([PROFILE])
                .stamp_negotiated_profiles()
                .layer(json_api_service("text/plain", None, false));
            let res = svc
                .oneshot(request_with("GET", &[(header::ACCEPT, &profile_accept())]))
                .await
                .unwrap();
            assert_eq!(content_type_of(&res), "text/plain");
        });
    }

    #[test]
    fn stamp_leaves_parameterised_content_type_alone() {
        pollster::block_on(async {
            for ct in [
                "application/vnd.api+json; ext=\"https://jsonapi.org/ext/atomic\"",
                "application/vnd.api+json; profile=\"https://other.example/p\"",
                "application/vnd.api+jsonfoo",
            ] {
                let svc = AcceptLayer::new()
                    .profile([PROFILE])
                    .stamp_negotiated_profiles()
                    .layer(json_api_service(ct, None, false));
                let res = svc
                    .oneshot(request_with("GET", &[(header::ACCEPT, &profile_accept())]))
                    .await
                    .unwrap();
                assert_eq!(content_type_of(&res), ct);
            }
        });
    }

    // --- Query-parameter enforcement ---

    fn request_to(
        method: &str,
        uri: &str,
        headers: &[(header::HeaderName, &str)],
    ) -> Request<Full<Bytes>> {
        let mut builder = Request::builder().method(method).uri(uri);
        for (name, value) in headers {
            builder = builder.header(name.clone(), *value);
        }
        builder.body(Full::new(Bytes::new())).unwrap()
    }

    /// An inner service that echoes the effective allowlist (sorted, comma
    /// separated) and whether the checked marker is present.
    macro_rules! echo_service {
        () => {
            tower::service_fn(|req: Request<Full<Bytes>>| async move {
                let mut names = req
                    .extensions()
                    .get::<AllowedQueryParams>()
                    .map(|allowed| allowed.0.clone())
                    .unwrap_or_default();
                names.sort();
                let checked = req
                    .extensions()
                    .get::<QueryNamesChecked>()
                    .is_some_and(|marker| marker.covers(req.uri()));
                let body = format!("{}|{checked}", names.join(","));
                Ok::<_, Infallible>(Response::new(Full::new(Bytes::from(body))))
            })
        };
    }

    const CT_UNKNOWN_EXT: &str = r#"application/vnd.api+json; ext="https://example.com/unknown""#;

    /// The status from both `ContentTypeLayer` and `JsonApiLayer` (with the
    /// same advertised ext), asserting they agree.
    async fn status_for_ct(method: &str, content_type: Option<&str>) -> StatusCode {
        let headers: Vec<(header::HeaderName, &str)> = content_type
            .map(|ct| (header::CONTENT_TYPE, ct))
            .into_iter()
            .collect();
        let content_type_layer = ContentTypeLayer::new()
            .ext(["https://a"])
            .layer(ok_service!())
            .oneshot(request_to(method, "/articles/1", &headers))
            .await
            .unwrap()
            .status();
        let json_api_layer = JsonApiLayer::new()
            .ext(["https://a"])
            .layer(ok_service!())
            .oneshot(request_to(method, "/articles/1", &headers))
            .await
            .unwrap()
            .status();
        assert_eq!(
            content_type_layer, json_api_layer,
            "{method} {content_type:?}: ContentTypeLayer vs JsonApiLayer"
        );
        content_type_layer
    }

    #[test]
    fn repeated_accept_lines_are_negotiated_together() {
        pollster::block_on(async {
            let headers = [
                (header::ACCEPT, "text/html"),
                (header::ACCEPT, JSON_API_MEDIA_TYPE),
            ];
            let res = AcceptLayer::new()
                .layer(ok_service!())
                .oneshot(request_with("GET", &headers))
                .await
                .unwrap();
            assert_eq!(res.status(), StatusCode::OK);
            let res = JsonApiLayer::new()
                .layer(ok_service!())
                .oneshot(request_with("GET", &headers))
                .await
                .unwrap();
            assert_eq!(res.status(), StatusCode::OK);
        });
    }

    #[test]
    fn content_type_layer_skips_ext_check_for_get_and_bodiless_delete() {
        pollster::block_on(async {
            // GET never carries a body, so its Content-Type is not checked.
            assert_eq!(
                status_for_ct("GET", Some(CT_UNKNOWN_EXT)).await,
                StatusCode::OK
            );
            // DELETE without a Content-Type has no body to check.
            assert_eq!(status_for_ct("DELETE", None).await, StatusCode::OK);
            // Neither OPTIONS nor HEAD carries a JSON:API body.
            for method in ["OPTIONS", "HEAD"] {
                assert_eq!(
                    status_for_ct(method, Some(CT_UNKNOWN_EXT)).await,
                    StatusCode::OK,
                    "{method}"
                );
            }
        });
    }

    #[test]
    fn delete_with_json_api_media_type_and_other_parameter_is_415() {
        pollster::block_on(async {
            for content_type in [
                "application/vnd.api+json; charset=utf-8",
                "APPLICATION/VND.API+JSON; charset=utf-8",
                "application/vnd.api+json; ext=\"https://example.com/unknown\"; foo=bar",
            ] {
                assert_eq!(
                    status_for_ct("DELETE", Some(content_type)).await,
                    StatusCode::UNSUPPORTED_MEDIA_TYPE,
                    "{content_type}"
                );
            }
            // `profile` alone is allowed, as on POST/PATCH.
            assert_eq!(
                status_for_ct(
                    "DELETE",
                    Some("application/vnd.api+json; profile=\"https://example.com/p\"")
                )
                .await,
                StatusCode::OK
            );
            // A lookalike is not a JSON:API media type, so DELETE skips it.
            assert_eq!(
                status_for_ct("DELETE", Some("application/vnd.api+jsonx; charset=utf-8")).await,
                StatusCode::OK
            );
        });
    }

    #[test]
    fn delete_with_unknown_ext_is_415() {
        pollster::block_on(async {
            assert_eq!(
                status_for_ct("DELETE", Some(CT_UNKNOWN_EXT)).await,
                StatusCode::UNSUPPORTED_MEDIA_TYPE
            );
            // An advertised ext passes.
            let res = ContentTypeLayer::new()
                .ext(["https://example.com/unknown"])
                .layer(ok_service!())
                .oneshot(request_to(
                    "DELETE",
                    "/articles/1",
                    &[(header::CONTENT_TYPE, CT_UNKNOWN_EXT)],
                ))
                .await
                .unwrap();
            assert_eq!(res.status(), StatusCode::OK);
        });
    }

    #[test]
    fn delete_with_plain_non_jsonapi_content_type_passes() {
        pollster::block_on(async {
            assert_eq!(
                status_for_ct("DELETE", Some("text/plain")).await,
                StatusCode::OK
            );
            assert_eq!(
                status_for_ct("DELETE", Some(JSON_API_MEDIA_TYPE)).await,
                StatusCode::OK
            );
        });
    }

    #[test]
    fn delete_without_content_type_passes_ext_layer() {
        pollster::block_on(async {
            assert_eq!(status_for_ct("DELETE", None).await, StatusCode::OK);
        });
    }

    #[test]
    fn stamp_applies_to_non_explicit_error_responses() {
        pollster::block_on(async {
            let svc = AcceptLayer::new()
                .profile([PROFILE])
                .stamp_negotiated_profiles()
                .layer(tower::service_fn(|_req: Request<Full<Bytes>>| async {
                    let mut res = Response::new(Full::new(Bytes::from_static(b"{}")));
                    *res.status_mut() = StatusCode::NOT_FOUND;
                    res.headers_mut().insert(
                        header::CONTENT_TYPE,
                        HeaderValue::from_static(JSON_API_MEDIA_TYPE),
                    );
                    Ok::<_, Infallible>(res)
                }));
            let res = svc
                .oneshot(request_with("GET", &[(header::ACCEPT, &profile_accept())]))
                .await
                .unwrap();
            assert_eq!(res.status(), StatusCode::NOT_FOUND);
            assert!(content_type_of(&res).contains(PROFILE));
        });
    }

    #[test]
    fn layers_pass_unknown_query_param_by_default() {
        pollster::block_on(async {
            for res in [
                ContentTypeLayer::new()
                    .layer(echo_service!())
                    .oneshot(request_to("GET", "/articles?foo=1", &[]))
                    .await
                    .unwrap(),
                AcceptLayer::new()
                    .layer(echo_service!())
                    .oneshot(request_to("GET", "/articles?foo=1", &[]))
                    .await
                    .unwrap(),
                JsonApiLayer::new()
                    .layer(echo_service!())
                    .oneshot(request_to("GET", "/articles?foo=1", &[]))
                    .await
                    .unwrap(),
            ] {
                assert_eq!(res.status(), StatusCode::OK);
                // Not checked, so extractors still run the check.
                assert_eq!(body_string(res).await, "|false");
            }
        });
    }

    #[test]
    fn every_enforcing_layer_rejects_unknown_query_param_with_400() {
        pollster::block_on(async {
            let res = ContentTypeLayer::new()
                .reject_unknown_query_params()
                .layer(ok_service!())
                .oneshot(request_to("GET", "/articles?foo=1", &[]))
                .await
                .unwrap();
            assert_eq!(res.status(), StatusCode::BAD_REQUEST);
            let body = body_string(res).await;
            assert!(body.contains("\"parameter\":\"foo\""), "body: {body}");

            let res = AcceptLayer::new()
                .reject_unknown_query_params()
                .layer(ok_service!())
                .oneshot(request_to("GET", "/articles?foo=1", &[]))
                .await
                .unwrap();
            assert_eq!(res.status(), StatusCode::BAD_REQUEST);
            assert_eq!(vary_values(&res), ["Accept"]);

            let res = JsonApiLayer::new()
                .reject_unknown_query_params()
                .layer(ok_service!())
                .oneshot(request_to("GET", "/articles?foo=1", &[]))
                .await
                .unwrap();
            assert_eq!(res.status(), StatusCode::BAD_REQUEST);
            assert_eq!(vary_values(&res), ["Accept"]);
        });
    }

    #[test]
    fn content_type_layer_query_rejection_has_no_vary() {
        pollster::block_on(async {
            let res = ContentTypeLayer::new()
                .reject_unknown_query_params()
                .layer(ok_service!())
                .oneshot(request_to("GET", "/articles?foo=1", &[]))
                .await
                .unwrap();
            assert_eq!(res.status(), StatusCode::BAD_REQUEST);
            assert!(vary_values(&res).is_empty());
        });
    }

    #[test]
    fn query_check_runs_after_content_type_and_accept() {
        pollster::block_on(async {
            let res = JsonApiLayer::new()
                .reject_unknown_query_params()
                .layer(ok_service!())
                .oneshot(request_to(
                    "POST",
                    "/articles?foo=1",
                    &[
                        (header::CONTENT_TYPE, "application/json"),
                        (header::ACCEPT, "text/html"),
                    ],
                ))
                .await
                .unwrap();
            assert_eq!(res.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);

            let res = JsonApiLayer::new()
                .reject_unknown_query_params()
                .layer(ok_service!())
                .oneshot(request_to(
                    "GET",
                    "/articles?foo=1",
                    &[(header::ACCEPT, "text/html")],
                ))
                .await
                .unwrap();
            assert_eq!(res.status(), StatusCode::NOT_ACCEPTABLE);
        });
    }

    #[test]
    fn allow_query_params_on_every_layer() {
        pollster::block_on(async {
            let res = ContentTypeLayer::new()
                .allow_query_params(["foo"])
                .layer(echo_service!())
                .oneshot(request_to("GET", "/articles?foo=1", &[]))
                .await
                .unwrap();
            assert_eq!(res.status(), StatusCode::OK);
            assert_eq!(body_string(res).await, "foo|false");

            let res = AcceptLayer::new()
                .allow_query_params(["foo"])
                .layer(echo_service!())
                .oneshot(request_to("GET", "/articles?foo=1", &[]))
                .await
                .unwrap();
            assert_eq!(res.status(), StatusCode::OK);
            assert_eq!(body_string(res).await, "foo|false");

            let res = JsonApiLayer::new()
                .allow_query_params(["foo"])
                .layer(echo_service!())
                .oneshot(request_to("GET", "/articles?foo=1", &[]))
                .await
                .unwrap();
            assert_eq!(res.status(), StatusCode::OK);
            assert_eq!(body_string(res).await, "foo|false");
        });
    }

    #[test]
    fn enforcing_guard_marks_request_checked_without_allowlist() {
        pollster::block_on(async {
            let res = JsonApiLayer::new()
                .reject_unknown_query_params()
                .layer(echo_service!())
                .oneshot(request_to("GET", "/articles?sort=a", &[]))
                .await
                .unwrap();
            assert_eq!(res.status(), StatusCode::OK);
            assert_eq!(body_string(res).await, "|true");
        });
    }

    #[test]
    fn guard_merges_into_existing_allowlist() {
        pollster::block_on(async {
            let mut req = request_to("GET", "/articles?debug=1&dryrun=1", &[]);
            req.extensions_mut()
                .insert(AllowedQueryParams(vec!["debug".into()]));
            let res = JsonApiLayer::new()
                .allow_query_params(["dryrun"])
                .layer(echo_service!())
                .oneshot(req)
                .await
                .unwrap();
            assert_eq!(res.status(), StatusCode::OK);
            assert_eq!(body_string(res).await, "debug,dryrun|false");
        });
    }

    #[test]
    fn enforcing_guard_checks_against_merged_allowlist() {
        pollster::block_on(async {
            let mut req = request_to("GET", "/articles?debug=1&dryrun=1", &[]);
            req.extensions_mut()
                .insert(AllowedQueryParams(vec!["debug".into()]));
            let res = JsonApiLayer::new()
                .allow_query_params(["dryrun"])
                .reject_unknown_query_params()
                .layer(echo_service!())
                .oneshot(req)
                .await
                .unwrap();
            assert_eq!(res.status(), StatusCode::OK);
            assert_eq!(body_string(res).await, "debug,dryrun|true");
        });
    }

    #[test]
    fn guard_without_allowlist_keeps_existing_one() {
        pollster::block_on(async {
            let mut req = request_to("GET", "/articles", &[]);
            req.extensions_mut()
                .insert(AllowedQueryParams(vec!["debug".into()]));
            let res = JsonApiLayer::new()
                .layer(echo_service!())
                .oneshot(req)
                .await
                .unwrap();
            assert_eq!(body_string(res).await, "debug|false");
        });
    }
}
