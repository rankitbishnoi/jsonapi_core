//! Rejection of unknown and invalid query parameter names.
//!
//! Each name is percent-decoded (invalid UTF-8 is decoded lossily) and a
//! `[...]` suffix is stripped to get its base name. Then:
//!
//! - JSON:API reserves every base name made up solely of `a`-`z` for the
//!   specification, and an implementation must answer `400` to one it does not
//!   support. Only the spec families (`sort`, `include`, `fields`, `page`,
//!   `filter`) and names listed in the allowlist pass. A family must also be
//!   used in its spec form: `fields`, `page` and `filter` need a `[...]`
//!   suffix, and `sort` and `include` must not have one.
//! - Any other base name is implementation-specific, and must be a valid
//!   JSON:API member name (`fooBar`, `foo_bar` and `foo-bar` are; `_`, `-x`,
//!   `a$b` and an empty name such as `[x]` are not).
//!
//! The allowlist ([`AllowedQueryParams`], filled by `allow_query_params` on the
//! guard layers) is the escape hatch for both rules: a listed name passes even
//! when it is not a valid member name (for example jQuery's `_` cache-buster),
//! and a listed family name skips the suffix rule, so listing `page` accepts a
//! bare `?page=2`.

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

/// Reject a query parameter name that JSON:API does not allow here: an
/// unknown all-lowercase name, a misused family, or an invalid member name.
///
/// Names are percent-decoded (lossily, so an undecodable name is still
/// checked by its base name) and a `[...]` suffix is stripped to get the base
/// name. One leading `?` in the query string is ignored. A base name is
/// rejected when it:
///
/// - is all `a`-`z` and neither a JSON:API family (`sort`, `include`, `fields`,
///   `page`, `filter`) nor listed in `allowed_custom`;
/// - is a family used out of its spec form: a bare `filter`, `page` or
///   `fields` (they need a `[...]` suffix) or a `sort` or `include` with one,
///   unless the family name is listed in `allowed_custom`;
/// - contains any other character and is not a valid JSON:API member name
///   ([`jsonapi_core::validate_member_name`]), unless it is listed in
///   `allowed_custom` (for example `_`).
///
/// Listing a bare family such as `page` only lets the name through this check:
/// `jsonapi_core`'s query parser does not read a bare `page` or `filter`, so
/// read its value from the request [`Uri`] yourself.
///
/// # Examples
///
/// ```
/// use http::Uri;
/// use jsonapi_http::check_query_param_names;
///
/// let uri: Uri = "/articles?foo=1".parse().unwrap();
/// assert!(check_query_param_names(&uri, &[]).is_err());
///
/// let uri: Uri = "/articles?page[number]=2".parse().unwrap();
/// assert!(check_query_param_names(&uri, &[]).is_ok());
///
/// let uri: Uri = "/articles?page=2".parse().unwrap();
/// assert!(check_query_param_names(&uri, &[]).is_err());
/// assert!(check_query_param_names(&uri, &["page"]).is_ok());
/// ```
///
/// # Errors
/// [`Error::QueryParse`] (400, `source.parameter` set to the decoded name) with
/// reason `unknown query parameter`, `missing [...] suffix`,
/// `unexpected [...] suffix` or `invalid query parameter name`.
pub fn check_query_param_names(uri: &Uri, allowed_custom: &[&str]) -> Result<(), Error> {
    let Some(query) = uri.query() else {
        return Ok(());
    };
    let query = query.strip_prefix('?').unwrap_or(query);
    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
        let raw_key = pair.split_once('=').map_or(pair, |(key, _)| key);
        let name = percent_decode_str(raw_key).decode_utf8_lossy();
        let (base, bracketed) = name
            .split_once('[')
            .map_or((&*name, false), |(base, _)| (base, true));
        let allowed = allowed_custom.contains(&base);
        if base.is_empty() && !name.is_empty() && !allowed {
            return Err(Error::QueryParse {
                param: name.into_owned(),
                reason: "invalid query parameter name".to_owned(),
            });
        }
        let misuse = match base {
            _ if allowed => None,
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
        let all_lowercase = base.bytes().all(|b| b.is_ascii_lowercase());
        let reserved = all_lowercase && !base.is_empty();
        if reserved && !SPEC_FAMILIES.contains(&base) && !allowed {
            return Err(Error::QueryParse {
                param: name.into_owned(),
                reason: "unknown query parameter".to_owned(),
            });
        }
        if !all_lowercase && !allowed && jsonapi_core::validate_member_name(base).is_err() {
            return Err(Error::QueryParse {
                param: name.into_owned(),
                reason: "invalid query parameter name".to_owned(),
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

    #[test]
    fn doubled_question_mark_is_checked() {
        assert!(check("??foo=1", &[]).is_err());
        assert!(check("??filter=x", &[]).is_err());
    }

    #[test]
    fn allowlisted_bare_family_passes() {
        assert!(check("?page=2", &["page"]).is_ok());
        assert!(check("?filter=term", &["filter"]).is_ok());
        assert!(check("?page=2", &[]).is_err());
    }

    #[test]
    fn undecodable_bracket_keeps_base_name() {
        assert!(check("?foo[%FF]=1", &[]).is_err());
    }

    #[test]
    fn invalid_member_names_are_rejected_unless_allowed() {
        for q in ["?_=1", "?a$b=1", "?-x=1"] {
            assert!(check(q, &[]).is_err(), "{q}");
        }
        assert!(check("?_=1", &["_"]).is_ok());
        assert!(check("?fooBar=1&foo_bar=2&foo-bar=3", &[]).is_ok());
    }

    #[test]
    fn invalid_member_name_reason() {
        match check("?_=1", &[]) {
            Err(Error::QueryParse { param, reason }) => {
                assert_eq!(param, "_");
                assert_eq!(reason, "invalid query parameter name");
            }
            other => panic!("expected QueryParse, got {other:?}"),
        }
    }

    #[test]
    fn allowlisting_a_family_admits_its_misuse() {
        assert!(check("?sort[x]=1", &["sort"]).is_ok());
        assert!(check("?include[x]=1", &["include"]).is_ok());
        // Listing one family does not admit another.
        assert!(check("?filter=x", &["page"]).is_err());
    }

    #[test]
    fn double_question_mark_strips_one() {
        // The URI query is `?foo=1`; one leading `?` is stripped, as core does.
        match check("??foo=1", &[]) {
            Err(Error::QueryParse { param, .. }) => assert_eq!(param, "foo"),
            other => panic!("expected QueryParse, got {other:?}"),
        }
    }

    #[test]
    fn empty_base_name_is_invalid() {
        for query in ["?[x]=1", "?%5Bx%5D=1"] {
            match check(query, &[]) {
                Err(Error::QueryParse { param, reason }) => {
                    assert_eq!(param, "[x]", "{query}");
                    assert_eq!(reason, "invalid query parameter name", "{query}");
                }
                other => panic!("{query}: expected QueryParse, got {other:?}"),
            }
        }
    }

    mod props {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            #[test]
            fn verdict_invariant_under_key_encoding(name in "[a-z]{1,8}") {
                let plain = check(&format!("?{name}=1"), &[]).is_ok();
                let enc: String = name.bytes().map(|b| format!("%{b:02X}")).collect();
                prop_assert_eq!(plain, check(&format!("?{enc}=1"), &[]).is_ok());
            }

            #[test]
            fn lowercase_rejected_iff_unknown(
                name in prop_oneof![
                    prop::sample::select(SPEC_FAMILIES.to_vec()).prop_map(String::from),
                    "[a-z]{1,8}",
                ],
            ) {
                let family = SPEC_FAMILIES.contains(&name.as_str());
                let ok = check(&format!("?{name}[x]=1"), &[]).is_ok()
                    || check(&format!("?{name}=1"), &[]).is_ok();
                prop_assert_eq!(ok, family);
                let bare = format!("?{name}=1");
                prop_assert!(check(&bare, &[name.as_str()]).is_ok(), "{}", bare);
            }

            #[test]
            fn valid_mixed_names_pass(name in "[a-z][a-zA-Z0-9]{0,6}[A-Z0-9]") {
                let query = format!("?{name}=1");
                prop_assert!(check(&query, &[]).is_ok(), "{}", query);
            }

            #[test]
            fn bracketed_families_pass(
                f in prop::sample::select(vec!["filter", "page", "fields"]),
                k in "[a-z]{1,5}",
            ) {
                let query = format!("?{f}[{k}]=1");
                prop_assert!(check(&query, &[]).is_ok(), "{}", query);
            }

            #[test]
            fn never_panics(q in "[ -~]{0,40}") {
                if let Ok(uri) = format!("/a?{q}").parse::<Uri>() {
                    let _ = check_query_param_names(&uri, &[]);
                }
            }
        }
    }
}
