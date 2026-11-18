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

use axum::extract::FromRequestParts;
use http::Uri;
use http::request::Parts;
use percent_encoding::percent_decode_str;

use jsonapi_core::{
    CursorLinks, CursorPage, Links, OffsetPage, PageNumberPage, PageStrategy, PageWindow,
    PaginationLinks,
};

use crate::error::JsonApiError;
use crate::extract::check_names;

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
/// The link base becomes `{base}{path}` (a trailing slash on `base` is trimmed,
/// matching `resource_self`). Query parameters are preserved exactly as in
/// [`pagination_links`].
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
    let base = base.strip_suffix('/').unwrap_or(base);
    let full_base = format!("{base}{}", uri.path());
    build_links(&full_base, uri, strategy, total)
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

/// Run the unknown-parameter check, then parse the request query.
fn parse(parts: &Parts) -> Result<jsonapi_core::Query, JsonApiError> {
    check_names(&parts.uri, &parts.extensions)?;
    jsonapi_http::parse_query(&parts.uri).map_err(|err| JsonApiError::from_core(&err))
}

/// Page-number pagination extractor (`page[number]` / `page[size]`) with a
/// per-route default and maximum page size. A size of `0` clamps to `1`.
///
/// Rejects unknown query parameters and a non-integer `page[number]` /
/// `page[size]` with a 400 naming the parameter.
#[derive(Debug, Clone)]
pub struct PageNumberParams<const DEFAULT: u64 = 20, const MAX: u64 = 100> {
    window: PageWindow,
    uri: Uri,
}

impl<const DEFAULT: u64, const MAX: u64> PageNumberParams<DEFAULT, MAX> {
    /// The clamped, datastore-ready window.
    #[must_use]
    pub fn window(&self) -> PageWindow {
        self.window
    }

    /// Pagination links based on the request path, preserving non-`page` params.
    #[must_use]
    pub fn links(&self, total: Option<u64>) -> Links {
        build_links(self.uri.path(), &self.uri, self.strategy(), total)
    }

    /// Like [`links`](Self::links), prefixing the app-configured `base`.
    #[must_use]
    pub fn links_with_base(&self, base: &str, total: Option<u64>) -> Links {
        pagination_links_with_base(base, &self.uri, self.strategy(), total)
    }

    fn strategy(&self) -> PageStrategy {
        PageStrategy::PageNumber {
            number: self.window.number,
            size: self.window.limit,
        }
    }
}

impl<S, const DEFAULT: u64, const MAX: u64> FromRequestParts<S> for PageNumberParams<DEFAULT, MAX>
where
    S: Send + Sync,
{
    type Rejection = JsonApiError;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        let query = parse(parts)?;
        let window = PageNumberPage::from_query(&query)
            .map_err(|err| JsonApiError::from_core(&err))?
            .resolve(DEFAULT, MAX);
        Ok(Self {
            window,
            uri: parts.uri.clone(),
        })
    }
}

/// Offset pagination extractor (`page[offset]` / `page[limit]`) with a
/// per-route default and maximum limit. A limit of `0` clamps to `1`.
///
/// Rejects unknown query parameters and a non-integer `page[offset]` /
/// `page[limit]` with a 400 naming the parameter.
#[derive(Debug, Clone)]
pub struct OffsetParams<const DEFAULT: u64 = 20, const MAX: u64 = 100> {
    window: PageWindow,
    uri: Uri,
}

impl<const DEFAULT: u64, const MAX: u64> OffsetParams<DEFAULT, MAX> {
    /// The clamped, datastore-ready window.
    #[must_use]
    pub fn window(&self) -> PageWindow {
        self.window
    }

    /// Pagination links based on the request path, preserving non-`page` params.
    #[must_use]
    pub fn links(&self, total: Option<u64>) -> Links {
        build_links(self.uri.path(), &self.uri, self.strategy(), total)
    }

    /// Like [`links`](Self::links), prefixing the app-configured `base`.
    #[must_use]
    pub fn links_with_base(&self, base: &str, total: Option<u64>) -> Links {
        pagination_links_with_base(base, &self.uri, self.strategy(), total)
    }

    fn strategy(&self) -> PageStrategy {
        PageStrategy::Offset {
            offset: self.window.offset,
            limit: self.window.limit,
        }
    }
}

impl<S, const DEFAULT: u64, const MAX: u64> FromRequestParts<S> for OffsetParams<DEFAULT, MAX>
where
    S: Send + Sync,
{
    type Rejection = JsonApiError;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        let query = parse(parts)?;
        let window = OffsetPage::from_query(&query)
            .map_err(|err| JsonApiError::from_core(&err))?
            .resolve(DEFAULT, MAX);
        Ok(Self {
            window,
            uri: parts.uri.clone(),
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
    /// when given. Non-`page` query params are preserved.
    #[must_use]
    pub fn links(&self, next: Option<String>, prev: Option<String>) -> Links {
        self.build(self.uri.path(), next, prev)
    }

    /// Like [`links`](Self::links), prefixing the app-configured `base`.
    #[must_use]
    pub fn links_with_base(&self, base: &str, next: Option<String>, prev: Option<String>) -> Links {
        let base = base.strip_suffix('/').unwrap_or(base);
        self.build(&format!("{base}{}", self.uri.path()), next, prev)
    }

    fn build(&self, base_path: &str, next: Option<String>, prev: Option<String>) -> Links {
        let preserved = preserved_params(self.uri.query().unwrap_or(""));
        let refs: Vec<(&str, &str)> = preserved
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        let mut builder = CursorLinks::new(base_path)
            .preserve(&refs)
            .size(self.size)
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
        let query = parse(parts)?;
        let mut page =
            CursorPage::from_query(&query).map_err(|err| JsonApiError::from_core(&err))?;
        let size = page.size.unwrap_or(DEFAULT).clamp(1, MAX.max(1));
        page.size = Some(size);
        Ok(Self {
            page,
            size,
            uri: parts.uri.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
