//! `tower` middleware that bounds the `include` query parameter.
//!
//! [`IncludeLimitLayer`] rejects a request whose `include` names too many
//! paths or a path that is too deep with a `400` JSON:API error whose
//! `source.parameter` is `include`, before any handler or resolver runs. Only
//! the query string is read; the body is never touched.

use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll};

use bytes::Bytes;
use http::{Request, Response, StatusCode};
use http_body::Body;
use percent_encoding::percent_decode_str;
use tower::{Layer, Service};

use crate::error::{ApiErrorExt, error_response, with_status};
use crate::layer::{BoxError, ResponseBody, box_bytes, box_inner};

/// Default maximum depth (non-empty `.`-separated segments) of one `include` path.
const DEFAULT_MAX_DEPTH: usize = 3;
/// Default maximum number of `include` paths in one request.
const DEFAULT_MAX_PATHS: usize = 20;

/// Rejects requests whose `include` exceeds a depth or path-count limit with a
/// `400` JSON:API error (`source.parameter` = `include`).
///
/// Defaults: depth `3`, `20` paths. Paths are counted across every `include`
/// parameter after percent-decoding, duplicates included, and empty
/// comma-separated entries are ignored. A path's depth is its number of
/// non-empty `.`-separated segments (`a..b` is depth 2), and at least 1. A
/// limit of `0` allows no include at all. Invalid UTF-8 after
/// percent-decoding is decoded lossily, so the limits always apply.
///
/// Mount `IncludeLimitLayer` to bound include fan-out; duplicate paths are
/// walked once by [`resolve_includes`](crate::resolve_includes).
///
/// ```
/// use bytes::Bytes;
/// use http::{Request, Response, StatusCode};
/// use http_body_util::Full;
/// use jsonapi_http::IncludeLimitLayer;
/// use tower::{Layer, ServiceExt};
///
/// # pollster::block_on(async {
/// let inner = tower::service_fn(|_req: Request<Full<Bytes>>| async {
///     Ok::<_, std::convert::Infallible>(Response::new(Full::new(Bytes::from_static(b"ok"))))
/// });
/// let service = IncludeLimitLayer::new().max_depth(3).layer(inner);
/// let req = Request::builder()
///     .uri("/articles?include=a.b.c.d")
///     .body(Full::new(Bytes::new()))
///     .unwrap();
/// let res = service.oneshot(req).await.unwrap();
/// assert_eq!(res.status(), StatusCode::BAD_REQUEST);
/// # });
/// ```
#[derive(Debug, Clone, Copy)]
pub struct IncludeLimitLayer {
    max_depth: usize,
    max_paths: usize,
}

impl IncludeLimitLayer {
    /// A layer with the default limits (depth 3, 20 paths).
    #[must_use]
    pub fn new() -> Self {
        Self {
            max_depth: DEFAULT_MAX_DEPTH,
            max_paths: DEFAULT_MAX_PATHS,
        }
    }

    /// Set the maximum number of non-empty `.`-separated segments in one path.
    #[must_use]
    pub fn max_depth(mut self, n: usize) -> Self {
        self.max_depth = n;
        self
    }

    /// Set the maximum number of include paths in one request.
    #[must_use]
    pub fn max_paths(mut self, n: usize) -> Self {
        self.max_paths = n;
        self
    }
}

impl Default for IncludeLimitLayer {
    fn default() -> Self {
        Self::new()
    }
}

impl<S> Layer<S> for IncludeLimitLayer {
    type Service = IncludeLimitService<S>;

    fn layer(&self, inner: S) -> Self::Service {
        IncludeLimitService {
            inner,
            limits: *self,
        }
    }
}

/// The [`Service`] produced by [`IncludeLimitLayer`].
#[derive(Debug, Clone)]
pub struct IncludeLimitService<S> {
    inner: S,
    limits: IncludeLimitLayer,
}

impl<S, ReqBody, ResBody> Service<Request<ReqBody>> for IncludeLimitService<S>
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
        let clone = self.inner.clone();
        let mut inner = std::mem::replace(&mut self.inner, clone);
        let violation = check_include_limits(req.uri().query(), &self.limits);

        Box::pin(async move {
            if let Some(detail) = violation {
                let error = with_status(StatusCode::BAD_REQUEST)
                    .parameter("include")
                    .detail(detail);
                return Ok(error_response([error]).map(box_bytes));
            }
            Ok(inner.call(req).await?.map(box_inner))
        })
    }
}

/// Returns the error detail when `query` breaks a limit, `None` otherwise.
fn check_include_limits(query: Option<&str>, limits: &IncludeLimitLayer) -> Option<String> {
    // Mirror the core query parser, which strips one leading `?`.
    let query = query?;
    let query = query.strip_prefix('?').unwrap_or(query);
    let mut count = 0usize;
    // The first path that is too deep; reported only when the count is fine.
    let mut too_deep: Option<(String, usize)> = None;
    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
        let (raw_key, raw_value) = pair.split_once('=').unwrap_or((pair, ""));
        if percent_decode_str(raw_key).decode_utf8_lossy() != "include" {
            continue;
        }
        let value = percent_decode_str(raw_value).decode_utf8_lossy();
        for path in value.split(',').filter(|segment| !segment.is_empty()) {
            count += 1;
            if too_deep.is_none() {
                // Empty `.` segments (`a..b`) do not add depth; a path still
                // counts as at least one level.
                let depth = path.split('.').filter(|s| !s.is_empty()).count().max(1);
                if depth > limits.max_depth {
                    too_deep = Some((path.to_owned(), depth));
                }
            }
        }
    }

    if count > limits.max_paths {
        return Some(format!(
            "include lists {count} paths; at most {} allowed",
            limits.max_paths
        ));
    }
    too_deep.map(|(path, depth)| {
        format!(
            "include path `{path}` is {depth} levels deep; at most {} allowed",
            limits.max_depth
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use http_body_util::{BodyExt, Full};
    use std::convert::Infallible;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use tower::ServiceExt;

    async fn run(layer: IncludeLimitLayer, query: &str) -> (StatusCode, String, bool) {
        let called = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&called);
        let inner = tower::service_fn(move |_req: Request<Full<Bytes>>| {
            let flag = Arc::clone(&flag);
            async move {
                flag.store(true, Ordering::SeqCst);
                Ok::<_, Infallible>(Response::new(Full::new(Bytes::from_static(b"ok"))))
            }
        });
        let req = Request::builder()
            .uri(format!("/articles?{query}"))
            .body(Full::new(Bytes::new()))
            .unwrap();
        let res = layer.layer(inner).oneshot(req).await.unwrap();
        let status = res.status();
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        (
            status,
            String::from_utf8(bytes.to_vec()).unwrap(),
            called.load(Ordering::SeqCst),
        )
    }

    #[test]
    fn default_limits_are_3_and_20() {
        let layer = IncludeLimitLayer::default();
        assert_eq!(layer.max_depth, 3);
        assert_eq!(layer.max_paths, 20);
        assert_eq!(IncludeLimitLayer::new().max_depth, 3);
    }

    #[test]
    fn depth_over_limit_is_400_with_parameter() {
        pollster::block_on(async {
            let (status, body, called) = run(IncludeLimitLayer::new(), "include=a.b.c.d").await;
            assert_eq!(status, StatusCode::BAD_REQUEST);
            assert!(!called);
            let json: serde_json::Value = serde_json::from_str(&body).unwrap();
            assert_eq!(json["errors"][0]["source"]["parameter"], "include");
            assert_eq!(
                json["errors"][0]["detail"],
                "include path `a.b.c.d` is 4 levels deep; at most 3 allowed"
            );
        });
    }

    #[test]
    fn paths_over_limit_is_400() {
        pollster::block_on(async {
            let list: Vec<String> = (0..21).map(|i| format!("p{i}")).collect();
            let (status, body, called) = run(
                IncludeLimitLayer::new(),
                &format!("include={}", list.join(",")),
            )
            .await;
            assert_eq!(status, StatusCode::BAD_REQUEST);
            assert!(!called);
            assert!(body.contains("include lists 21 paths; at most 20 allowed"));
        });
    }

    #[test]
    fn paths_count_across_repeated_include() {
        pollster::block_on(async {
            let layer = IncludeLimitLayer::new().max_paths(1);
            let (status, _, _) = run(layer, "include=a&include=b").await;
            assert_eq!(status, StatusCode::BAD_REQUEST);
        });
    }

    #[test]
    fn percent_encoded_include_is_checked() {
        pollster::block_on(async {
            let (status, _, _) = run(IncludeLimitLayer::new(), "%69nclude=a%2Eb%2Ec%2Ed").await;
            assert_eq!(status, StatusCode::BAD_REQUEST);
        });
    }

    #[test]
    fn empty_segments_are_ignored() {
        pollster::block_on(async {
            let layer = IncludeLimitLayer::new().max_paths(2);
            let (status, _, called) = run(layer, "include=a,,b,").await;
            assert_eq!(status, StatusCode::OK);
            assert!(called);
        });
    }

    #[test]
    fn within_limits_passes() {
        pollster::block_on(async {
            let (status, body, called) =
                run(IncludeLimitLayer::new(), "include=a.b.c,d&sort=x").await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(body, "ok");
            assert!(called);
        });
    }

    #[test]
    fn undecodable_include_is_still_limited() {
        pollster::block_on(async {
            let (status, _, called) =
                run(IncludeLimitLayer::new(), "include=%FF&include=a.b.c.d").await;
            assert_eq!(status, StatusCode::BAD_REQUEST);
            assert!(!called);
        });
    }

    #[test]
    fn lone_undecodable_include_within_limits_passes() {
        pollster::block_on(async {
            let (status, _, called) = run(IncludeLimitLayer::new(), "include=%FF").await;
            assert_eq!(status, StatusCode::OK);
            assert!(called);
        });
    }

    #[test]
    fn double_question_mark_include_is_limited() {
        pollster::block_on(async {
            let (status, body, called) = run(IncludeLimitLayer::new(), "?include=a.b.c.d").await;
            assert_eq!(status, StatusCode::BAD_REQUEST);
            assert!(!called);
            let json: serde_json::Value = serde_json::from_str(&body).unwrap();
            assert_eq!(json["errors"][0]["source"]["parameter"], "include");
        });
    }

    #[test]
    fn undecodable_other_param_does_not_bypass_limit() {
        pollster::block_on(async {
            let (status, _, _) = run(IncludeLimitLayer::new(), "include=a.b.c.d&x=%FF&%FF=1").await;
            assert_eq!(status, StatusCode::BAD_REQUEST);
        });
    }

    #[test]
    fn zero_depth_rejects_any_include() {
        pollster::block_on(async {
            let layer = IncludeLimitLayer::new().max_depth(0);
            let (status, _, _) = run(layer, "include=a").await;
            assert_eq!(status, StatusCode::BAD_REQUEST);
            let (status, _, called) = run(layer, "sort=x").await;
            assert_eq!(status, StatusCode::OK);
            assert!(called);
        });
    }

    #[test]
    fn depth_ignores_empty_dot_segments() {
        let l = IncludeLimitLayer::new().max_depth(2);
        for path in ["a..b", ".a.b", "a.b.", "a...b"] {
            assert_eq!(
                check_include_limits(Some(&format!("include={path}")), &l),
                None,
                "{path}"
            );
        }
        assert_eq!(
            check_include_limits(Some("include=a..b.c"), &l).as_deref(),
            Some("include path `a..b.c` is 3 levels deep; at most 2 allowed")
        );
        // A path of only dots still counts as one level.
        let zero = IncludeLimitLayer::new().max_depth(0);
        assert!(check_include_limits(Some("include=."), &zero).is_some());
    }

    proptest::proptest! {
        #[test]
        fn verdict_invariant_under_encoding(p in "[a-z]{1,4}(\\.[a-z]{1,4}){0,4}") {
            let l = IncludeLimitLayer::new().max_depth(3).max_paths(20);
            let enc = p.replace('.', "%2E");
            proptest::prop_assert_eq!(
                check_include_limits(Some(&format!("include={p}")), &l),
                check_include_limits(Some(&format!("include={enc}")), &l)
            );
        }

        #[test]
        fn split_values_equal_comma_list(
            a in "[a-z]{1,4}",
            b in "[a-z]{1,4}(\\.[a-z]{1,4}){0,4}",
        ) {
            let l = IncludeLimitLayer::new().max_depth(3).max_paths(1);
            proptest::prop_assert_eq!(
                check_include_limits(Some(&format!("include={a},{b}")), &l),
                check_include_limits(Some(&format!("include={a}&include={b}")), &l)
            );
            // An encoded comma separates paths too.
            proptest::prop_assert_eq!(
                check_include_limits(Some(&format!("include={a}%2C{b}")), &l),
                check_include_limits(Some(&format!("include={a}&include={b}")), &l)
            );
        }
    }
}
