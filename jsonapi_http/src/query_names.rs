//! Rejection of unknown query parameters.
//!
//! JSON:API reserves every query parameter name made up solely of `a`-`z`
//! (after percent-decoding and stripping a `[...]` suffix) for the
//! specification; an implementation must answer `400` to one it does not
//! support. Names containing any other character are implementation-specific
//! and pass through.

use http::Uri;
use jsonapi_core::Error;
use percent_encoding::percent_decode_str;

/// Query parameter families defined by the JSON:API specification.
const SPEC_FAMILIES: [&str; 5] = ["sort", "include", "fields", "page", "filter"];

/// Custom query parameter names allowed for a request, stored as a request
/// extension.
///
/// The guard layers ([`ContentTypeLayer`](crate::ContentTypeLayer),
/// [`AcceptLayer`](crate::AcceptLayer), [`JsonApiLayer`](crate::JsonApiLayer))
/// merge their `allow_query_params` list into any existing value (union) and
/// store the result; the JSON:API extractors (and layers with
/// `reject_unknown_query_params()`) check against it. Inserting it yourself
/// (for example with `axum::Extension`) outside the layers adds names for
/// every check under it.
#[derive(Clone, Debug, Default)]
pub struct AllowedQueryParams(pub Vec<String>);

/// Request extension recording that [`check_query_param_names`] already passed
/// for this request's query string, so later extractors can skip it.
///
/// An enforcing guard layer (`reject_unknown_query_params()`) or the first
/// JSON:API extractor that runs the check inserts it. It carries the raw query
/// string that was checked, and the check is skipped only while the request
/// URI still has exactly that query, so a URI rewritten after the check is
/// checked again.
///
/// Inserting it yourself (for example with `axum::Extension`) disables the
/// extractors' name check for requests whose query matches the recorded one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueryNamesChecked {
    raw: Option<String>,
}

impl QueryNamesChecked {
    /// Record that the raw query string `raw_query` (as returned by
    /// [`Uri::query`], `None` for no query) passed the check.
    #[must_use]
    pub fn new(raw_query: Option<&str>) -> Self {
        Self {
            raw: raw_query.map(str::to_owned),
        }
    }

    /// Record that `uri`'s query string passed the check.
    #[must_use]
    pub fn for_uri(uri: &Uri) -> Self {
        Self::new(uri.query())
    }

    /// The raw query string that was checked.
    #[must_use]
    pub fn raw_query(&self) -> Option<&str> {
        self.raw.as_deref()
    }

    /// Whether this marker covers `uri`: its query string is exactly the one
    /// that was checked.
    #[must_use]
    pub fn covers(&self, uri: &Uri) -> bool {
        self.raw.as_deref() == uri.query()
    }
}

/// Reject any all-lowercase query parameter that is neither a JSON:API family
/// (`sort`, `include`, `fields`, `page`, `filter`) nor listed in
/// `allowed_custom`, and a misused family: a bare `filter`, `page` or `fields`
/// (they need a `[...]` suffix) or a `sort` or `include` with one.
///
/// Names are percent-decoded and a `[...]` suffix is stripped before the check;
/// names containing anything other than `a`-`z` (for example `fooBar`,
/// `foo-bar`, `foo_bar`) are never rejected. Undecodable names are skipped:
/// query parsing reports those.
///
/// # Errors
/// [`Error::QueryParse`] (400, `source.parameter` set to the decoded name) with
/// reason `unknown query parameter`, `missing [...] suffix` or
/// `unexpected [...] suffix`.
pub fn check_query_param_names(uri: &Uri, allowed_custom: &[&str]) -> Result<(), Error> {
    let Some(query) = uri.query() else {
        return Ok(());
    };
    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
        let raw_key = pair.split_once('=').map_or(pair, |(key, _)| key);
        let Ok(name) = percent_decode_str(raw_key).decode_utf8() else {
            continue;
        };
        let (base, bracketed) = name
            .split_once('[')
            .map_or((&*name, false), |(base, _)| (base, true));
        let misuse = match base {
            "filter" | "page" | "fields" if !bracketed => Some("missing [...] suffix"),
            "sort" | "include" if bracketed => Some("unexpected [...] suffix"),
            _ => None,
        };
        if let Some(reason) = misuse {
            return Err(Error::QueryParse {
                param: name.into_owned(),
                reason: reason.to_owned(),
            });
        }
        let reserved = !base.is_empty() && base.bytes().all(|b| b.is_ascii_lowercase());
        if reserved && !SPEC_FAMILIES.contains(&base) && !allowed_custom.contains(&base) {
            return Err(Error::QueryParse {
                param: name.into_owned(),
                reason: "unknown query parameter".to_owned(),
            });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(query: &str, allowed: &[&str]) -> Result<(), Error> {
        let uri: Uri = format!("/articles{query}").parse().unwrap();
        check_query_param_names(&uri, allowed)
    }

    #[test]
    fn spec_families_pass() {
        assert!(
            check(
                "?sort=a&include=b&fields[x]=c&page[size]=1&filter[y]=z",
                &[]
            )
            .is_ok()
        );
    }

    #[test]
    fn encoded_family_passes() {
        assert!(check("?fields%5Barticles%5D=title", &[]).is_ok());
    }

    #[test]
    fn unknown_lowercase_rejected() {
        match check("?foo=1", &[]) {
            Err(Error::QueryParse { param, reason }) => {
                assert_eq!(param, "foo");
                assert_eq!(reason, "unknown query parameter");
            }
            other => panic!("expected QueryParse, got {other:?}"),
        }
    }

    #[test]
    fn non_az_names_pass() {
        assert!(check("?fooBar=1&foo-bar=1&foo_bar=1", &[]).is_ok());
    }

    #[test]
    fn allowlisted_passes() {
        assert!(check("?debug=1", &["debug"]).is_ok());
    }

    fn rejected_param(query: &str) -> String {
        match check(query, &[]) {
            Err(Error::QueryParse { param, .. }) => param,
            other => panic!("expected QueryParse for {query}, got {other:?}"),
        }
    }

    #[test]
    fn bare_bracket_families_rejected() {
        for family in ["filter", "page", "fields"] {
            assert_eq!(rejected_param(&format!("?{family}=x")), family);
        }
    }

    #[test]
    fn bracketed_sort_and_include_rejected() {
        assert_eq!(rejected_param("?sort[x]=title"), "sort[x]");
        assert_eq!(rejected_param("?include%5Bx%5D=author"), "include[x]");
    }

    #[test]
    fn empty_query_passes() {
        assert!(check("", &[]).is_ok());
    }
}
