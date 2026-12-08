//! Request-URI-aware pagination links.
//!
//! Thin binding over [`jsonapi_core::PaginationLinks`]: it takes the request
//! [`Uri`], uses its path as the link base, and preserves every non-`page` query
//! parameter (`sort`/`filter`/`fields`/`include`, and any custom params) so the
//! generated `first`/`prev`/`next`/`last`/`self` links keep the client's other
//! query state. The pagination math itself lives in `jsonapi_core`.
//!
//! The handler supplies the [`PageStrategy`] it actually applied (the effective
//! offset/limit or number/size — the library never touches the datastore) and an
//! optional total count.

use std::marker::PhantomData;

use axum::extract::{FromRequestParts, OriginalUri};
use http::Uri;
use http::request::Parts;
use percent_encoding::percent_decode_str;

use jsonapi_core::{CursorLinks, CursorPage, Links, PageStrategy, PageWindow, PaginationLinks};

use crate::error::JsonApiError;
use crate::extract::parsed_query;

/// Build top-level pagination [`Links`] for a list response from the request
/// `uri`, the `strategy` the handler paginated with, and an optional `total`.
///
/// The link base is `uri.path()`; every non-`page[...]` query parameter is
/// decoded and preserved into each generated link. See
/// [`jsonapi_core::PaginationLinks`] for which links are emitted (and when
/// `prev`/`next`/`last` are omitted).
///
/// The generated links use `uri.path()` (relative) as their base, so behind a
/// reverse proxy they carry the *internal* host. When the document's other links
/// (e.g. `self`) are built from an app-configured base via
/// [`resource_self`](jsonapi_core::resource_self), use
/// [`pagination_links_with_base`] instead so every link agrees on host.
///
/// ```no_run
/// use http::Uri;
/// use jsonapi_axum::pagination_links;
/// use jsonapi_core::PageStrategy;
///
/// let uri: Uri = "/articles?sort=-created&page[number]=2&page[size]=10".parse().unwrap();
/// let links = pagination_links(&uri, PageStrategy::PageNumber { number: 2, size: 10 }, Some(35));
/// assert!(links.contains("next"));
/// ```
#[must_use]
pub fn pagination_links(uri: &Uri, strategy: PageStrategy, total: Option<u64>) -> Links {
    build_links(uri.path(), uri, strategy, total)
}

/// Like [`pagination_links`], but prefixes the app-configured `base` (e.g. from
/// [`BaseUrl`](crate::BaseUrl)) so the generated `first`/`prev`/`next`/`last`
/// links carry the same host as [`resource_self`](jsonapi_core::resource_self).
///
/// `base` is the same value you give `resource_self`: the origin plus any mount
/// prefix. The link base is `{base}{path}`, except that a prefix already at the
/// start of the request path is not repeated. A trailing slash on `base` is
/// trimmed. Query parameters are preserved exactly as in [`pagination_links`].
///
/// | `base` | request path | link base |
/// |---|---|---|
/// | `https://h` | `/api/articles` | `https://h/api/articles` |
/// | `https://h/api` | `/api/articles` | `https://h/api/articles` |
/// | `https://h/v1` | `/articles` | `https://h/v1/articles` |
/// | `https://h/ap` | `/api/x` | `https://h/ap/api/x` |
///
/// The prefix matches whole path segments only, which is why the last row is
/// not collapsed.
///
/// ```no_run
/// use http::Uri;
/// use jsonapi_axum::pagination_links_with_base;
/// use jsonapi_core::PageStrategy;
///
/// let uri: Uri = "/articles?page[number]=2&page[size]=10".parse().unwrap();
/// let links = pagination_links_with_base(
///     "https://api.example.com",
///     &uri,
///     PageStrategy::PageNumber { number: 2, size: 10 },
///     Some(35),
/// );
/// // next → https://api.example.com/articles?page[number]=3&page[size]=10
/// assert!(links.contains("next"));
/// ```
#[must_use]
pub fn pagination_links_with_base(
    base: &str,
    uri: &Uri,
    strategy: PageStrategy,
    total: Option<u64>,
) -> Links {
    build_links(&base_path(base, uri), uri, strategy, total)
}

/// Join `base` and the request path without repeating a mount prefix.
///
/// A trailing slash on `base` is trimmed (as `resource_self` does). If the
/// path of `base` (everything after the origin) is non-empty and the request
/// path equals it or continues it at a `/`, the result is the origin plus the
/// request path. Otherwise it is `base` plus the request path.
fn base_path(base: &str, uri: &Uri) -> String {
    let base = base.strip_suffix('/').unwrap_or(base);
    let path = uri.path();
    let origin_end = base.find("://").map_or(0, |i| {
        base[i + 3..].find('/').map_or(base.len(), |j| i + 3 + j)
    });
    let (origin, prefix) = base.split_at(origin_end);
    let prefix = prefix.trim_end_matches('/');
    let repeats_prefix = !prefix.is_empty()
        && path
            .strip_prefix(prefix)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'));
    if repeats_prefix {
        format!("{origin}{path}")
    } else {
        format!("{base}{path}")
    }
}

/// Shared body: build the links off `base_path`, preserving `uri`'s non-`page`
/// query parameters.
fn build_links(base_path: &str, uri: &Uri, strategy: PageStrategy, total: Option<u64>) -> Links {
    let preserved = preserved_params(uri.query().unwrap_or(""));
    let preserved_refs: Vec<(&str, &str)> = preserved
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();

    let mut builder = PaginationLinks::new(base_path, strategy).preserve(&preserved_refs);
    if let Some(total) = total {
        builder = builder.total(total);
    }
    builder.build()
}

/// Decode a raw query string into `(key, value)` pairs, dropping every
/// `page[...]` parameter (the builder re-emits those per link). Keys and values
/// are percent-decoded so the core builder — which re-encodes via
/// `QueryBuilder` — does not double-encode them.
fn preserved_params(query: &str) -> Vec<(String, String)> {
    query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .filter_map(|pair| {
            let (raw_key, raw_value) = match pair.split_once('=') {
                Some((k, v)) => (k, v),
                None => (pair, ""),
            };
            let key = decode(raw_key);
            if key.starts_with("page[") {
                return None;
            }
            Some((key, decode(raw_value)))
        })
        .collect()
}

fn decode(raw: &str) -> String {
    percent_decode_str(raw).decode_utf8_lossy().into_owned()
}

/// Private strategy plumbing for [`PageParams`]: how to parse a window out of
/// the query and which [`PageStrategy`] it corresponds to.
mod strategy {
    use jsonapi_core::{OffsetPage, PageNumberPage, PageStrategy, PageWindow, Query};

    pub trait Kind {
        fn window(query: &Query, default: u64, max: u64)
        -> Result<PageWindow, jsonapi_core::Error>;
        fn strategy(window: PageWindow) -> PageStrategy;
    }

    #[derive(Debug, Clone, Copy)]
    pub struct Number;

    #[derive(Debug, Clone, Copy)]
    pub struct Offset;

    impl Kind for Number {
        fn window(
            query: &Query,
            default: u64,
            max: u64,
        ) -> Result<PageWindow, jsonapi_core::Error> {
            Ok(PageNumberPage::from_query(query)?.resolve(default, max))
        }

        fn strategy(window: PageWindow) -> PageStrategy {
            PageStrategy::PageNumber {
                number: window.number,
                size: window.limit,
            }
        }
    }

    impl Kind for Offset {
        fn window(
            query: &Query,
            default: u64,
            max: u64,
        ) -> Result<PageWindow, jsonapi_core::Error> {
            Ok(OffsetPage::from_query(query)?.resolve(default, max))
        }

        fn strategy(window: PageWindow) -> PageStrategy {
            PageStrategy::Offset {
                offset: window.offset,
                limit: window.limit,
            }
        }
    }
}

/// The URI the client requested. `Router::nest` strips the mount prefix from
/// `parts.uri`, so prefer [`OriginalUri`] (inserted by axum's `original-uri`
/// feature) and fall back to `parts.uri`.
fn request_uri(parts: &Parts) -> Uri {
    parts
        .extensions
        .get::<OriginalUri>()
        .map_or_else(|| parts.uri.clone(), |original| original.0.clone())
}

/// Shared implementation behind [`PageNumberParams`] and [`OffsetParams`];
/// name those aliases, not this type.
#[derive(Debug, Clone)]
pub struct PageParams<K, const DEFAULT: u64, const MAX: u64> {
    window: PageWindow,
    uri: Uri,
    _kind: PhantomData<K>,
}

/// Page-number pagination extractor (`page[number]` / `page[size]`) with a
/// per-route default and maximum page size. A size of `0` clamps to `1`.
///
/// Rejects unknown query parameters and a non-integer `page[number]` /
/// `page[size]` with a 400 naming the parameter.
pub type PageNumberParams<const DEFAULT: u64 = 20, const MAX: u64 = 100> =
    PageParams<strategy::Number, DEFAULT, MAX>;

/// Offset pagination extractor (`page[offset]` / `page[limit]`) with a
/// per-route default and maximum limit. A limit of `0` clamps to `1`.
///
/// Rejects unknown query parameters and a non-integer `page[offset]` /
/// `page[limit]` with a 400 naming the parameter.
pub type OffsetParams<const DEFAULT: u64 = 20, const MAX: u64 = 100> =
    PageParams<strategy::Offset, DEFAULT, MAX>;

impl<K: strategy::Kind, const DEFAULT: u64, const MAX: u64> PageParams<K, DEFAULT, MAX> {
    /// The clamped, datastore-ready window.
    #[must_use]
    pub fn window(&self) -> PageWindow {
        self.window
    }

    /// Pagination links based on the request path, preserving non-`page` params.
    /// Under `Router::nest` the path is the original one, mount prefix included.
    #[must_use]
    pub fn links(&self, total: Option<u64>) -> Links {
        build_links(self.uri.path(), &self.uri, K::strategy(self.window), total)
    }

    /// Like [`links`](Self::links), prefixing the app-configured `base`. Pass
    /// the same value you give `resource_self`: origin plus mount prefix. A
    /// prefix that the base and the request path both carry is not repeated, so
    /// `https://h/api` with `/api/articles` gives `https://h/api/articles`.
    /// See [`pagination_links_with_base`].
    #[must_use]
    pub fn links_with_base(&self, base: &str, total: Option<u64>) -> Links {
        pagination_links_with_base(base, &self.uri, K::strategy(self.window), total)
    }
}

impl<S, K, const DEFAULT: u64, const MAX: u64> FromRequestParts<S> for PageParams<K, DEFAULT, MAX>
where
    S: Send + Sync,
    K: strategy::Kind + Send + Sync,
{
    type Rejection = JsonApiError;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        let query = parsed_query(parts)?;
        let window =
            K::window(&query, DEFAULT, MAX).map_err(|err| JsonApiError::from_core(&err))?;
        Ok(Self {
            window,
            uri: request_uri(parts),
            _kind: PhantomData,
        })
    }
}

/// Cursor pagination extractor (`page[size]` / `page[after]` / `page[before]`)
/// with a per-route default and maximum size. The size is clamped to `1..=MAX`.
///
/// Stateless: it does not set the cursor-profile media type; the handler does.
#[derive(Debug, Clone)]
pub struct CursorParams<const DEFAULT: u64 = 20, const MAX: u64 = 100> {
    page: CursorPage,
    size: u64,
    uri: Uri,
}

impl<const DEFAULT: u64, const MAX: u64> CursorParams<DEFAULT, MAX> {
    /// The parsed page, with `size` already clamped to `1..=MAX`.
    #[must_use]
    pub fn page(&self) -> &CursorPage {
        &self.page
    }

    /// The clamped page size.
    #[must_use]
    pub fn size(&self) -> u64 {
        self.size
    }

    /// Cursor links based on the request path: `first`, plus `next` / `prev`
    /// when given. Non-`page` query params are preserved. Under `Router::nest`
    /// the path is the original one, mount prefix included.
    #[must_use]
    pub fn links(&self, next: Option<String>, prev: Option<String>) -> Links {
        self.build(self.uri.path(), next, prev)
    }

    /// Like [`links`](Self::links), prefixing the app-configured `base`. Pass
    /// the same value you give `resource_self`: origin plus mount prefix. A
    /// prefix that the base and the request path both carry is not repeated, so
    /// `https://h/api` with `/api/articles` gives `https://h/api/articles`.
    /// See [`pagination_links_with_base`].
    #[must_use]
    pub fn links_with_base(&self, base: &str, next: Option<String>, prev: Option<String>) -> Links {
        self.build(&base_path(base, &self.uri), next, prev)
    }

    fn build(&self, base_path: &str, next: Option<String>, prev: Option<String>) -> Links {
        let preserved = preserved_params(self.uri.query().unwrap_or(""));
        let refs: Vec<(&str, &str)> = preserved
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        let mut builder = CursorLinks::new(base_path)
            .preserve(&refs)
            .size(self.size())
            .first();
        if let Some(cursor) = next {
            builder = builder.next(cursor);
        }
        if let Some(cursor) = prev {
            builder = builder.prev(cursor);
        }
        builder.links()
    }
}

impl<S, const DEFAULT: u64, const MAX: u64> FromRequestParts<S> for CursorParams<DEFAULT, MAX>
where
    S: Send + Sync,
{
    type Rejection = JsonApiError;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        let query = parsed_query(parts)?;
        let mut page =
            CursorPage::from_query(&query).map_err(|err| JsonApiError::from_core(&err))?;
        let size = page.resolve_size(DEFAULT, MAX);
        page.size = Some(size);
        Ok(Self {
            page,
            size,
            uri: request_uri(parts),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn base_path_never_doubles_prefix(
            prefix in "(/[a-z]{1,5}){1,3}",
            rest in "(/[a-z]{1,5}){1,3}",
        ) {
            prop_assume!(!rest.starts_with(&prefix));
            let uri: Uri = format!("{prefix}{rest}").parse().unwrap();
            let out = base_path(&format!("https://host.test{prefix}"), &uri);
            prop_assert_eq!(out, format!("https://host.test{prefix}{rest}"));
        }

        #[test]
        fn origin_only_base_appends_path(path in "(/[a-z]{1,5}){1,3}") {
            let uri: Uri = path.parse().unwrap();
            prop_assert_eq!(
                base_path("https://host.test", &uri),
                format!("https://host.test{path}")
            );
        }
    }

    fn link_str(links: &Links, rel: &str) -> String {
        match links.get(rel).unwrap() {
            jsonapi_core::Link::String(s) => s.clone(),
            _ => panic!("expected string link for {rel}"),
        }
    }

    #[test]
    fn preserves_non_page_params_and_drops_page_params() {
        let uri: Uri = "/articles?sort=-created&page%5Bnumber%5D=2&page%5Bsize%5D=10&filter%5Bstatus%5D=published"
            .parse()
            .unwrap();
        let links = pagination_links(
            &uri,
            PageStrategy::PageNumber {
                number: 2,
                size: 10,
            },
            Some(35),
        );

        let next = link_str(&links, "next");
        // Base path preserved, page params rebuilt, non-page params carried over.
        assert!(next.starts_with("/articles?"), "{next}");
        assert!(next.contains("sort=-created"), "{next}");
        assert!(next.contains("filter[status]=published"), "{next}");
        assert!(next.contains("page[number]=3"), "{next}");
        assert!(next.contains("page[size]=10"), "{next}");
        // The client's original page params must not leak in duplicated.
        assert!(!next.contains("page[number]=2"), "{next}");
    }

    #[test]
    fn offset_strategy_over_request_uri() {
        let uri: Uri = "/articles?page[offset]=0&page[limit]=10".parse().unwrap();
        let links = pagination_links(
            &uri,
            PageStrategy::Offset {
                offset: 0,
                limit: 10,
            },
            Some(25),
        );
        assert!(!links.contains("prev"), "first page omits prev");
        assert!(link_str(&links, "next").contains("page[offset]=10"));
        // last offset = floor((25-1)/10)*10 = 20.
        assert!(link_str(&links, "last").contains("page[offset]=20"));
    }

    #[test]
    fn with_base_prefixes_configured_host_on_every_link() {
        let uri: Uri = "/articles?sort=-created&page[number]=2&page[size]=10"
            .parse()
            .unwrap();
        let links = pagination_links_with_base(
            "https://api.example.com",
            &uri,
            PageStrategy::PageNumber {
                number: 2,
                size: 10,
            },
            Some(35),
        );

        for rel in ["first", "prev", "next", "self"] {
            let link = link_str(&links, rel);
            assert!(
                link.starts_with("https://api.example.com/articles?"),
                "{rel}: {link}"
            );
        }
        let next = link_str(&links, "next");
        assert!(next.contains("sort=-created"), "{next}");
        assert!(next.contains("page[number]=3"), "{next}");
    }

    #[test]
    fn with_base_trims_trailing_slash() {
        let uri: Uri = "/articles".parse().unwrap();
        let links = pagination_links_with_base(
            "https://api.example.com/",
            &uri,
            PageStrategy::Offset {
                offset: 0,
                limit: 5,
            },
            None,
        );
        assert!(
            link_str(&links, "self").starts_with("https://api.example.com/articles?"),
            "no double slash before path"
        );
    }

    #[test]
    fn no_query_string_still_builds_links() {
        let uri: Uri = "/articles".parse().unwrap();
        let links = pagination_links(
            &uri,
            PageStrategy::Offset {
                offset: 0,
                limit: 5,
            },
            None,
        );
        assert!(link_str(&links, "self").starts_with("/articles?page[offset]=0"));
    }

    fn next_with_base(base: &str, uri: &str) -> String {
        let uri: Uri = uri.parse().unwrap();
        let links = pagination_links_with_base(
            base,
            &uri,
            PageStrategy::PageNumber { number: 1, size: 1 },
            Some(3),
        );
        link_str(&links, "next")
    }

    #[test]
    fn base_with_mount_prefix_is_not_doubled() {
        let next = next_with_base("https://h/api", "/api/articles?page[number]=1&page[size]=2");
        assert!(next.starts_with("https://h/api/articles?"), "{next}");
        assert!(!next.contains("/api/api"), "{next}");
    }

    #[test]
    fn base_with_trailing_slash_and_prefix() {
        let next = next_with_base(
            "https://h/api/",
            "/api/articles?page[number]=1&page[size]=2",
        );
        assert!(next.starts_with("https://h/api/articles?"), "{next}");
        assert!(!next.contains("/api/api"), "{next}");
    }

    #[test]
    fn base_prefix_matches_whole_segments_only() {
        let next = next_with_base("https://h/ap", "/api/x?page[number]=1&page[size]=1");
        assert!(next.starts_with("https://h/ap/api/x?"), "{next}");
    }

    #[test]
    fn base_path_for_proxy_stripped_prefix() {
        let next = next_with_base("https://h/v1", "/articles?page[number]=1&page[size]=1");
        assert!(next.starts_with("https://h/v1/articles?"), "{next}");
    }

    #[test]
    fn origin_only_base_unchanged() {
        let next = next_with_base("https://h", "/api/articles?page[number]=1&page[size]=1");
        assert!(next.starts_with("https://h/api/articles?"), "{next}");
    }

    #[test]
    fn base_with_port_keeps_port() {
        let next = next_with_base(
            "http://localhost:8080",
            "/articles?page[number]=1&page[size]=1",
        );
        assert!(
            next.starts_with("http://localhost:8080/articles?"),
            "{next}"
        );
        let next = next_with_base(
            "http://localhost:8080/api",
            "/api/articles?page[number]=1&page[size]=1",
        );
        assert!(
            next.starts_with("http://localhost:8080/api/articles?"),
            "{next}"
        );
        assert!(!next.contains("/api/api"), "{next}");
    }

    #[test]
    fn base_with_several_segments() {
        let next = next_with_base(
            "https://h/a/b/api",
            "/a/b/api/articles?page[number]=1&page[size]=1",
        );
        assert!(next.starts_with("https://h/a/b/api/articles?"), "{next}");
        let next = next_with_base("https://h/a/b/api", "/articles?page[number]=1&page[size]=1");
        assert!(next.starts_with("https://h/a/b/api/articles?"), "{next}");
    }

    #[test]
    fn path_only_base_is_not_doubled() {
        let next = next_with_base("/api", "/api/articles?page[number]=1&page[size]=1");
        assert!(next.starts_with("/api/articles?"), "{next}");
        assert!(!next.contains("/api/api"), "{next}");
    }

    #[test]
    fn base_equal_to_path() {
        let next = next_with_base("https://h/api", "/api?page[number]=1&page[size]=1");
        assert!(next.starts_with("https://h/api?"), "{next}");
    }

    #[test]
    fn cursor_links_with_base_do_not_double_prefix() {
        let params = CursorParams::<20, 100> {
            page: CursorPage::default(),
            size: 5,
            uri: "/api/articles?page[size]=5".parse().unwrap(),
        };
        let links = params.links_with_base("https://h/api", Some("abc".into()), None);
        let next = link_str(&links, "next");
        assert!(next.starts_with("https://h/api/articles?"), "{next}");
        assert!(!next.contains("/api/api"), "{next}");
    }
}
