use std::fmt;

use super::parser::parse_media_type_params;

const JSONAPI_MEDIA_TYPE: &str = "application/vnd.api+json";

/// Parsed JSON:API media type with extension and profile parameters.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct JsonApiMediaType {
    /// Extension URIs.
    pub ext: Vec<String>,
    /// Profile URIs.
    pub profile: Vec<String>,
}

/// Shared parser. When `reject_unknown_params` is true, returns an error
/// for any parameter other than `ext` or `profile`.
fn parse_jsonapi(header: &str, reject_unknown_params: bool) -> crate::Result<JsonApiMediaType> {
    let (base, params) = parse_media_type_params(header)?;
    if !base.eq_ignore_ascii_case(JSONAPI_MEDIA_TYPE) {
        return Err(crate::Error::MediaTypeMismatch {
            expected: JSONAPI_MEDIA_TYPE.to_string(),
            got: base.to_string(),
        });
    }

    let mut ext = Vec::new();
    let mut profile = Vec::new();

    // Parameter names are case-insensitive (RFC 9110 §8.3.1).
    for (key, value) in params {
        if key.eq_ignore_ascii_case("ext") {
            ext.extend(value.split_whitespace().map(String::from));
        } else if key.eq_ignore_ascii_case("profile") {
            profile.extend(value.split_whitespace().map(String::from));
        } else if reject_unknown_params {
            return Err(crate::Error::UnsupportedMediaTypeParam {
                param: key.to_string(),
            });
        }
    }

    Ok(JsonApiMediaType { ext, profile })
}

impl JsonApiMediaType {
    /// Parse from a header value. Validates base type is `application/vnd.api+json`.
    /// Unknown parameters are silently ignored.
    #[must_use = "parsing result should be used"]
    pub fn parse(header: &str) -> crate::Result<Self> {
        parse_jsonapi(header, false)
    }

    /// Check if this media type is compatible with another.
    /// Compatible when all of self's ext URIs appear in other's ext,
    /// and all of self's profile URIs appear in other's profile.
    #[must_use]
    pub fn is_compatible_with(&self, other: &JsonApiMediaType) -> bool {
        self.ext.iter().all(|e| other.ext.contains(e))
            && self.profile.iter().all(|p| other.profile.contains(p))
    }

    /// Construct a plain `application/vnd.api+json` media type with no
    /// extensions or profiles.
    ///
    /// ```
    /// # use jsonapi_core::JsonApiMediaType;
    /// let mt = JsonApiMediaType::plain();
    /// assert_eq!(mt.to_header_value(), "application/vnd.api+json");
    /// ```
    #[must_use]
    pub fn plain() -> Self {
        Self {
            ext: Vec::new(),
            profile: Vec::new(),
        }
    }

    /// Construct an `application/vnd.api+json` media type declaring one or
    /// more extension URIs.
    ///
    /// URIs that cannot be represented in an HTTP header value (they contain a
    /// control character or `DEL`) are dropped, so the result is always safe to
    /// emit as a `Content-Type`.
    ///
    /// ```
    /// # use jsonapi_core::JsonApiMediaType;
    /// let mt = JsonApiMediaType::with_ext(["https://jsonapi.org/ext/atomic"]);
    /// assert_eq!(mt.ext, vec!["https://jsonapi.org/ext/atomic".to_string()]);
    /// ```
    #[must_use]
    pub fn with_ext<S, I>(ext: I) -> Self
    where
        S: Into<String>,
        I: IntoIterator<Item = S>,
    {
        Self {
            ext: ext
                .into_iter()
                .map(Into::into)
                .filter(|uri| is_header_safe(uri))
                .collect(),
            profile: Vec::new(),
        }
    }

    /// Construct an `application/vnd.api+json` media type declaring one or
    /// more profile URIs.
    ///
    /// URIs that cannot be represented in an HTTP header value (they contain a
    /// control character or `DEL`) are dropped, so the result is always safe to
    /// emit as a `Content-Type`.
    ///
    /// ```
    /// # use jsonapi_core::{JsonApiMediaType, CURSOR_PAGINATION_PROFILE};
    /// let mt = JsonApiMediaType::with_profile([CURSOR_PAGINATION_PROFILE]);
    /// assert_eq!(mt.profile, vec![CURSOR_PAGINATION_PROFILE.to_string()]);
    /// ```
    #[must_use]
    pub fn with_profile<S, I>(profile: I) -> Self
    where
        S: Into<String>,
        I: IntoIterator<Item = S>,
    {
        Self {
            ext: Vec::new(),
            profile: profile
                .into_iter()
                .map(Into::into)
                .filter(|uri| is_header_safe(uri))
                .collect(),
        }
    }

    /// Format as a header value string (usable for both Content-Type and Accept).
    ///
    /// Equivalent to the [`Display`](std::fmt::Display) impl; kept as a named,
    /// discoverable method for header-building call sites.
    #[must_use]
    pub fn to_header_value(&self) -> String {
        self.to_string()
    }
}

impl fmt::Display for JsonApiMediaType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(JSONAPI_MEDIA_TYPE)?;
        write_param(f, "ext", &self.ext)?;
        write_param(f, "profile", &self.profile)
    }
}

/// Whether `uri` can appear in an HTTP header value without corrupting it.
///
/// Mirrors the byte rule the `http` crate enforces for `HeaderValue` (visible
/// ASCII plus horizontal tab; no control characters or `DEL`). `jsonapi_core`
/// does not depend on `http`, so the rule is replicated here. Applied when
/// `ext`/`profile` URIs enter a [`JsonApiMediaType`] so that
/// [`JsonApiMediaType::to_header_value`] is always representable as a header.
fn is_header_safe(uri: &str) -> bool {
    uri.bytes()
        .all(|b| b == b'\t' || (b'\x20'..=b'\x7e').contains(&b))
}

/// Append `; key="v1 v2"` to `out`, escaping any `"` in values. No-op if `values`
/// is empty. Writes directly into `out` — no intermediate allocations. Generic
/// over `fmt::Write` so it serves both `Display` and `to_header_value`.
fn write_param<W: fmt::Write>(out: &mut W, key: &str, values: &[String]) -> fmt::Result {
    if values.is_empty() {
        return Ok(());
    }
    out.write_str("; ")?;
    out.write_str(key)?;
    out.write_str("=\"")?;
    for (i, v) in values.iter().enumerate() {
        if i > 0 {
            out.write_char(' ')?;
        }
        for c in v.chars() {
            if c == '"' {
                out.write_char('\\')?;
            }
            out.write_char(c)?;
        }
    }
    out.write_char('"')
}

/// Validate a Content-Type header per JSON:API 1.1 rules.
/// Rejects if any parameters other than `ext` and `profile` are present.
#[must_use = "validation result should be used"]
pub fn validate_content_type(header: &str) -> crate::Result<JsonApiMediaType> {
    parse_jsonapi(header, true)
}

/// Choose a response media type from an `Accept` header, honoring `q` weights.
///
/// Parses comma-separated entries, each optionally carrying an HTTP quality
/// weight (`; q=0.8`; missing or malformed weights default to `1.0`). Among the
/// acceptable entries — explicit `application/vnd.api+json` entries plus `*/*`
/// and `application/*` wildcards — the highest-weighted one is chosen. Ties are
/// broken in favor of an explicit JSON:API entry over a wildcard, then by
/// document order.
///
/// The returned media type reflects the *chosen* entry's requested `ext` and
/// `profile`. Every requested `ext` must be advertised in `server_ext`, while
/// requested `profile` URIs are intersected with `server_profile`. A bare
/// entry or a wildcard requests no extensions or profiles, so it yields an
/// empty result (a plain response).
///
/// A JSON:API entry that requests any `ext` URI the server does not advertise
/// (or that cannot be written into a header) is not acceptable, and is skipped
/// like an entry with an unsupported parameter. Another acceptable JSON:API
/// entry in the same header can still win. Requested `profile` URIs the server
/// does not support are dropped, because servers may ignore profiles.
///
/// **Wildcard leniency.** A `*/*` or `application/*` entry still yields the
/// plain media type even when every JSON:API entry in the header is
/// disqualified (by an unadvertised `ext` or an unknown parameter). This is a
/// deliberate leniency kept from core 1.0. JSON:API 1.1 itself makes no
/// wildcard exception: a server MUST answer `406 Not Acceptable` when every
/// instance of the JSON:API media type in `Accept` carries a parameter other
/// than `ext` or `profile`, or an unsupported `ext`. A server that wants the
/// strict reading must check for that case itself.
///
/// Parameter names (`ext`, `profile`, `q`) are matched case-insensitively
/// (RFC 9110).
///
/// An entry with `q=0` (or lower) is treated as "not acceptable" and ignored
/// (RFC 7231 §5.3.1).
///
/// Returns an error if:
/// - Every JSON:API entry is modified with a parameter other than `ext`,
///   `profile`, or `q`, or asks for an `ext` the server does not advertise
///   (`Error::AllMediaTypesUnsupportedParams`, 406 semantics), and no
///   acceptable wildcard is present (see the leniency above), or
/// - No JSON:API media type or acceptable wildcard is present
///   (`Error::NoAcceptableMediaType`).
#[must_use = "negotiation result should be used"]
pub fn negotiate_accept(
    accept_header: &str,
    server_ext: &[&str],
    server_profile: &[&str],
) -> crate::Result<JsonApiMediaType> {
    // An entry the client is willing to accept, with its quality weight.
    struct Candidate {
        q: f32,
        specific: bool,
        ext: Vec<String>,
        profile: Vec<String>,
    }

    let mut candidates: Vec<Candidate> = Vec::new();
    let mut saw_disqualified_jsonapi = false;

    for entry in accept_header.split(',') {
        let entry = entry.trim();
        if entry.is_empty() {
            continue;
        }

        let base = entry.split(';').next().unwrap_or("").trim();

        // Wildcards express no ext/profile preference. One still yields a
        // plain response when every JSON:API entry is disqualified: a
        // leniency kept from 1.0 (JSON:API 1.1 makes no wildcard exception).
        if base == "*/*" || base.eq_ignore_ascii_case("application/*") {
            let q = parse_q(entry);
            if q <= 0.0 {
                continue;
            }
            candidates.push(Candidate {
                q,
                specific: false,
                ext: Vec::new(),
                profile: Vec::new(),
            });
            continue;
        }

        let Ok((parsed_base, params)) = parse_media_type_params(entry) else {
            continue;
        };
        if !parsed_base.eq_ignore_ascii_case(JSONAPI_MEDIA_TYPE) {
            continue;
        }

        let mut ext = Vec::new();
        let mut profile = Vec::new();
        let mut q = 1.0_f32;
        let mut has_unsupported_param = false;
        // Parameter names are case-insensitive (RFC 9110 §8.3.1).
        for (key, value) in &params {
            if key.eq_ignore_ascii_case("ext") {
                ext.extend(value.split_whitespace().map(String::from));
            } else if key.eq_ignore_ascii_case("profile") {
                profile.extend(value.split_whitespace().map(String::from));
            } else if key.eq_ignore_ascii_case("q") {
                q = value.parse::<f32>().unwrap_or(1.0);
            } else {
                has_unsupported_param = true;
            }
        }

        let ext_unsupported = ext
            .iter()
            .any(|e| !server_ext.contains(&e.as_str()) || !is_header_safe(e));

        if has_unsupported_param || ext_unsupported {
            saw_disqualified_jsonapi = true;
            continue;
        }

        if q <= 0.0 {
            continue;
        }

        candidates.push(Candidate {
            q,
            specific: true,
            ext,
            profile,
        });
    }

    // Highest q wins; on a tie prefer a specific entry over a wildcard, then
    // earliest document order (reduce keeps `acc` on ties).
    let best = candidates.into_iter().reduce(|acc, c| {
        if c.q > acc.q || (c.q == acc.q && c.specific && !acc.specific) {
            c
        } else {
            acc
        }
    });

    match best {
        Some(c) => {
            let ext = c.ext;
            let profile = c
                .profile
                .into_iter()
                .filter(|p| server_profile.contains(&p.as_str()) && is_header_safe(p))
                .collect();
            Ok(JsonApiMediaType { ext, profile })
        }
        None if saw_disqualified_jsonapi => Err(crate::Error::AllMediaTypesUnsupportedParams),
        None => Err(crate::Error::NoAcceptableMediaType),
    }
}

/// Parse the `q` weight from an `Accept` entry, defaulting to `1.0` when absent
/// or malformed.
fn parse_q(entry: &str) -> f32 {
    parse_media_type_params(entry)
        .ok()
        .and_then(|(_, params)| {
            params
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case("q"))
                .map(|(_, v)| v.parse::<f32>().unwrap_or(1.0))
        })
        .unwrap_or(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    // --- parse ---

    #[test]
    fn parse_bare() {
        let mt = JsonApiMediaType::parse("application/vnd.api+json").unwrap();
        assert!(mt.ext.is_empty());
        assert!(mt.profile.is_empty());
    }

    #[test]
    fn parse_with_ext() {
        let mt =
            JsonApiMediaType::parse("application/vnd.api+json; ext=\"https://example.com/ext1\"")
                .unwrap();
        assert_eq!(mt.ext, vec!["https://example.com/ext1"]);
        assert!(mt.profile.is_empty());
    }

    #[test]
    fn parse_with_profile() {
        let mt =
            JsonApiMediaType::parse("application/vnd.api+json; profile=\"https://example.com/p1\"")
                .unwrap();
        assert!(mt.ext.is_empty());
        assert_eq!(mt.profile, vec!["https://example.com/p1"]);
    }

    #[test]
    fn parse_with_both() {
        let mt = JsonApiMediaType::parse(
            "application/vnd.api+json; ext=\"https://e1 https://e2\"; profile=\"https://p1\"",
        )
        .unwrap();
        assert_eq!(mt.ext, vec!["https://e1", "https://e2"]);
        assert_eq!(mt.profile, vec!["https://p1"]);
    }

    #[test]
    fn parse_ignores_unknown_params() {
        let mt =
            JsonApiMediaType::parse("application/vnd.api+json; charset=utf-8; ext=\"https://e1\"")
                .unwrap();
        assert_eq!(mt.ext, vec!["https://e1"]);
    }

    #[test]
    fn parse_case_insensitive_base() {
        let mt = JsonApiMediaType::parse("Application/Vnd.Api+JSON").unwrap();
        assert!(mt.ext.is_empty());
    }

    #[test]
    fn parse_wrong_base_type() {
        let err = JsonApiMediaType::parse("text/html").unwrap_err();
        assert!(matches!(err, crate::Error::MediaTypeMismatch { .. }));
    }

    // --- to_header_value ---

    #[test]
    fn to_header_value_bare() {
        let mt = JsonApiMediaType {
            ext: vec![],
            profile: vec![],
        };
        assert_eq!(mt.to_header_value(), "application/vnd.api+json");
    }

    #[test]
    fn to_header_value_with_ext() {
        let mt = JsonApiMediaType {
            ext: vec!["https://e1".into(), "https://e2".into()],
            profile: vec![],
        };
        assert_eq!(
            mt.to_header_value(),
            "application/vnd.api+json; ext=\"https://e1 https://e2\""
        );
    }

    #[test]
    fn to_header_value_with_both() {
        let mt = JsonApiMediaType {
            ext: vec!["https://e1".into()],
            profile: vec!["https://p1".into()],
        };
        assert_eq!(
            mt.to_header_value(),
            "application/vnd.api+json; ext=\"https://e1\"; profile=\"https://p1\""
        );
    }

    // --- validate_content_type ---

    #[test]
    fn validate_ct_bare() {
        let mt = validate_content_type("application/vnd.api+json").unwrap();
        assert!(mt.ext.is_empty());
        assert!(mt.profile.is_empty());
    }

    #[test]
    fn validate_ct_with_ext_and_profile() {
        let mt = validate_content_type(
            "application/vnd.api+json; ext=\"https://e1\"; profile=\"https://p1\"",
        )
        .unwrap();
        assert_eq!(mt.ext, vec!["https://e1"]);
        assert_eq!(mt.profile, vec!["https://p1"]);
    }

    #[test]
    fn validate_ct_rejects_unknown_param() {
        let err = validate_content_type("application/vnd.api+json; charset=utf-8").unwrap_err();
        assert!(matches!(
            err,
            crate::Error::UnsupportedMediaTypeParam { .. }
        ));
    }

    #[test]
    fn validate_ct_rejects_wrong_base() {
        let err = validate_content_type("text/html").unwrap_err();
        assert!(matches!(err, crate::Error::MediaTypeMismatch { .. }));
    }

    #[test]
    fn validate_ct_rejects_unknown_mixed_with_known() {
        let err =
            validate_content_type("application/vnd.api+json; ext=\"https://e1\"; charset=utf-8")
                .unwrap_err();
        assert!(matches!(
            err,
            crate::Error::UnsupportedMediaTypeParam { .. }
        ));
    }

    // --- is_compatible_with ---

    #[test]
    fn compatible_both_empty() {
        let a = JsonApiMediaType {
            ext: vec![],
            profile: vec![],
        };
        let b = JsonApiMediaType {
            ext: vec![],
            profile: vec![],
        };
        assert!(a.is_compatible_with(&b));
    }

    #[test]
    fn compatible_subset_ext() {
        let requested = JsonApiMediaType {
            ext: vec!["https://e1".into()],
            profile: vec![],
        };
        let server = JsonApiMediaType {
            ext: vec!["https://e1".into(), "https://e2".into()],
            profile: vec![],
        };
        assert!(requested.is_compatible_with(&server));
    }

    #[test]
    fn incompatible_ext_not_in_server() {
        let requested = JsonApiMediaType {
            ext: vec!["https://e3".into()],
            profile: vec![],
        };
        let server = JsonApiMediaType {
            ext: vec!["https://e1".into()],
            profile: vec![],
        };
        assert!(!requested.is_compatible_with(&server));
    }

    #[test]
    fn compatible_subset_profile() {
        let requested = JsonApiMediaType {
            ext: vec![],
            profile: vec!["https://p1".into()],
        };
        let server = JsonApiMediaType {
            ext: vec![],
            profile: vec!["https://p1".into(), "https://p2".into()],
        };
        assert!(requested.is_compatible_with(&server));
    }

    #[test]
    fn compatible_empty_requested_ext() {
        let requested = JsonApiMediaType {
            ext: vec![],
            profile: vec![],
        };
        let server = JsonApiMediaType {
            ext: vec!["https://e1".into()],
            profile: vec![],
        };
        assert!(requested.is_compatible_with(&server));
    }

    // --- negotiate_accept ---

    #[test]
    fn negotiate_bare_accept() {
        let mt = negotiate_accept("application/vnd.api+json", &[], &[]).unwrap();
        assert!(mt.ext.is_empty());
        assert!(mt.profile.is_empty());
    }

    #[test]
    fn negotiate_with_server_capabilities() {
        // New contract: a bare request advertises nothing; the server does not
        // unilaterally apply its ext/profile.
        let mt =
            negotiate_accept("application/vnd.api+json", &["https://e1"], &["https://p1"]).unwrap();
        assert!(mt.ext.is_empty());
        assert!(mt.profile.is_empty());
    }

    #[test]
    fn negotiate_wildcard_accepts() {
        // A wildcard requests nothing specific -> empty result, but still Ok.
        let mt = negotiate_accept("*/*", &["https://e1"], &[]).unwrap();
        assert!(mt.ext.is_empty());
    }

    #[test]
    fn negotiate_application_wildcard() {
        let mt = negotiate_accept("application/*", &[], &["https://p1"]).unwrap();
        assert!(mt.profile.is_empty());
    }

    #[test]
    fn negotiate_equal_q_picks_first_in_document_order() {
        let mt = negotiate_accept(
            "text/html, application/vnd.api+json; ext=\"https://e1\"",
            &["https://e1"],
            &[],
        )
        .unwrap();
        assert_eq!(mt.ext, vec!["https://e1"]);
    }

    #[test]
    fn negotiate_skips_entries_with_unknown_params() {
        let mt = negotiate_accept(
            "application/vnd.api+json; charset=utf-8, application/vnd.api+json",
            &[],
            &[],
        )
        .unwrap();
        assert!(mt.ext.is_empty());
    }

    #[test]
    fn negotiate_all_jsonapi_have_unknown_params_is_406() {
        let err =
            negotiate_accept("application/vnd.api+json; charset=utf-8", &[], &[]).unwrap_err();
        assert!(matches!(err, crate::Error::AllMediaTypesUnsupportedParams));
    }

    #[test]
    fn negotiate_no_jsonapi_at_all_is_error() {
        let err = negotiate_accept("text/html, application/xml", &[], &[]).unwrap_err();
        assert!(matches!(err, crate::Error::NoAcceptableMediaType));
    }

    #[test]
    fn negotiate_empty_accept_is_error() {
        let err = negotiate_accept("", &[], &[]).unwrap_err();
        assert!(matches!(err, crate::Error::NoAcceptableMediaType));
    }

    #[test]
    fn negotiate_picks_higher_q_entry() {
        // Two JSON:API entries; the higher-q one (ext e2) wins.
        let mt = negotiate_accept(
            "application/vnd.api+json; ext=\"https://e1\"; q=0.5, \
             application/vnd.api+json; ext=\"https://e2\"; q=0.9",
            &["https://e1", "https://e2"],
            &[],
        )
        .unwrap();
        assert_eq!(mt.ext, vec!["https://e2"]);
    }

    #[test]
    fn negotiate_q_tie_prefers_specific_over_wildcard() {
        let mt = negotiate_accept(
            "*/*; q=1.0, application/vnd.api+json; ext=\"https://e1\"; q=1.0",
            &["https://e1"],
            &[],
        )
        .unwrap();
        assert_eq!(mt.ext, vec!["https://e1"]);
    }

    const ACCEPT_UNKNOWN_EXT: &str = "application/vnd.api+json; ext=\"https://e3\"";

    #[test]
    fn negotiate_unsupported_ext_is_406() {
        let err = negotiate_accept(ACCEPT_UNKNOWN_EXT, &["https://e1"], &[]).unwrap_err();
        assert!(matches!(err, crate::Error::AllMediaTypesUnsupportedParams));
    }

    #[test]
    fn negotiate_partly_supported_ext_is_406() {
        let err = negotiate_accept(
            "application/vnd.api+json; ext=\"https://e1 https://e3\"",
            &["https://e1"],
            &[],
        )
        .unwrap_err();
        assert!(matches!(err, crate::Error::AllMediaTypesUnsupportedParams));
    }

    #[test]
    fn negotiate_mixed_entries_picks_the_supported_one() {
        // The higher-q entry asks for an unadvertised ext, so it is skipped
        // and the lower-q entry wins with its own ext. (Core 1.0 picked the
        // higher-q entry and silently dropped `e3`, giving no ext at all.)
        let mt = negotiate_accept(
            "application/vnd.api+json; ext=\"https://e3\"; q=1.0, \
             application/vnd.api+json; ext=\"https://e1\"; q=0.5",
            &["https://e1"],
            &[],
        )
        .unwrap();
        assert_eq!(mt.ext, vec!["https://e1"]);
    }

    #[test]
    fn negotiate_wildcard_rescues_unsupported_ext() {
        // The JSON:API entry asks for `e1` (advertised) and `e3` (not), so it
        // is disqualified as a whole; the low-q wildcard then yields a plain
        // media type. (Core 1.0 kept the JSON:API entry and answered `e1`.)
        let mt = negotiate_accept(
            "application/vnd.api+json; ext=\"https://e1 https://e3\", */*; q=0.1",
            &["https://e1"],
            &[],
        )
        .unwrap();
        assert_eq!(mt, JsonApiMediaType::plain());
    }

    #[test]
    fn negotiate_param_names_are_case_insensitive() {
        // RFC 9110: parameter names are case-insensitive.
        let mt = negotiate_accept(
            "application/vnd.api+json; EXT=\"https://e1\"; Profile=\"https://p1\"",
            &["https://e1"],
            &["https://p1"],
        )
        .unwrap();
        assert_eq!(mt.ext, vec!["https://e1"]);
        assert_eq!(mt.profile, vec!["https://p1"]);

        // `Q` is a weight, not an unknown parameter: the higher `Q` wins.
        let mt = negotiate_accept(
            "application/vnd.api+json; ext=\"https://e1\"; Q=0.5, \
             application/vnd.api+json; ext=\"https://e2\"; Q=0.9",
            &["https://e1", "https://e2"],
            &[],
        )
        .unwrap();
        assert_eq!(mt.ext, vec!["https://e2"]);

        let err = negotiate_accept("application/vnd.api+json; Q=0", &[], &[]).unwrap_err();
        assert!(matches!(err, crate::Error::NoAcceptableMediaType));

        // A wildcard's `Q` is honoured too.
        let mt = negotiate_accept(
            "*/*; Q=0, application/vnd.api+json; ext=\"https://e1\"",
            &["https://e1"],
            &[],
        )
        .unwrap();
        assert_eq!(mt.ext, vec!["https://e1"]);
    }

    #[test]
    fn content_type_param_names_are_case_insensitive() {
        let mt = validate_content_type(
            "application/vnd.api+json; Ext=\"https://e1\"; PROFILE=\"https://p1\"",
        )
        .unwrap();
        assert_eq!(mt.ext, vec!["https://e1"]);
        assert_eq!(mt.profile, vec!["https://p1"]);

        let mt = JsonApiMediaType::parse("application/vnd.api+json; Ext=\"https://e1\"").unwrap();
        assert_eq!(mt.ext, vec!["https://e1"]);
    }

    #[test]
    fn negotiate_supported_ext_still_negotiated() {
        let mt = negotiate_accept(
            "application/vnd.api+json; ext=\"https://e1\"",
            &["https://e1"],
            &[],
        )
        .unwrap();
        assert_eq!(mt.ext, vec!["https://e1"]);
    }

    #[test]
    fn negotiate_unsupported_profile_still_dropped() {
        let mt =
            negotiate_accept("application/vnd.api+json; profile=\"https://p9\"", &[], &[]).unwrap();
        assert!(mt.profile.is_empty());
    }

    #[test]
    fn negotiate_malformed_q_defaults_to_one() {
        let mt = negotiate_accept("application/vnd.api+json; q=notanumber", &[], &[]).unwrap();
        assert!(mt.ext.is_empty());
        assert!(mt.profile.is_empty());
    }

    #[test]
    fn negotiate_bare_request_yields_empty_params() {
        // New contract: server capabilities are NOT advertised unless requested.
        let mt =
            negotiate_accept("application/vnd.api+json", &["https://e1"], &["https://p1"]).unwrap();
        assert!(mt.ext.is_empty());
        assert!(mt.profile.is_empty());
    }

    #[test]
    fn negotiate_q_zero_entry_is_rejected() {
        let err = negotiate_accept("application/vnd.api+json; q=0", &[], &[]).unwrap_err();
        assert!(matches!(err, crate::Error::NoAcceptableMediaType));
    }

    #[test]
    fn negotiate_q_zero_wildcard_falls_through_to_specific() {
        let mt = negotiate_accept(
            "*/*; q=0, application/vnd.api+json; ext=\"https://e1\"",
            &["https://e1"],
            &[],
        )
        .unwrap();
        assert_eq!(mt.ext, vec!["https://e1"]);
    }

    #[test]
    fn negotiate_q_zero_unsupported_ext_does_not_block_acceptable_entry() {
        // An entry that is both refused (q=0) and asks for an extension the server does not
        // support is disqualified; the acceptable entry next to it still wins, in either order.
        for header in [
            "application/vnd.api+json; ext=\"https://e3\"; q=0, application/vnd.api+json",
            "application/vnd.api+json, application/vnd.api+json; ext=\"https://e3\"; q=0",
        ] {
            let mt = negotiate_accept(header, &["https://e1"], &[]).unwrap();
            assert!(mt.ext.is_empty(), "{header}");
        }
        let mt = negotiate_accept(
            "application/vnd.api+json; ext=\"https://e3\"; q=0, \
             application/vnd.api+json; ext=\"https://e1\"; q=0.5",
            &["https://e1"],
            &[],
        )
        .unwrap();
        assert_eq!(mt.ext, vec!["https://e1"]);

        // On its own, the same entry is reported as an unsupported extension (it is checked
        // before q), not as a plain refusal; both answer 406 over HTTP.
        let err = negotiate_accept(
            "application/vnd.api+json; ext=\"https://e3\"; q=0",
            &["https://e1"],
            &[],
        )
        .unwrap_err();
        assert!(matches!(err, crate::Error::AllMediaTypesUnsupportedParams));
    }

    // --- round-trip ---

    #[test]
    fn round_trip() {
        let original =
            "application/vnd.api+json; ext=\"https://e1 https://e2\"; profile=\"https://p1\"";
        let mt = JsonApiMediaType::parse(original).unwrap();
        let reparsed = JsonApiMediaType::parse(&mt.to_header_value()).unwrap();
        assert_eq!(mt, reparsed);
    }

    // --- plain / with_ext constructors ---

    #[test]
    fn plain_media_type_has_no_params() {
        let mt = JsonApiMediaType::plain();
        assert!(mt.ext.is_empty());
        assert!(mt.profile.is_empty());
        assert_eq!(mt.to_header_value(), "application/vnd.api+json");
    }

    #[test]
    fn with_ext_single_uri() {
        let mt = JsonApiMediaType::with_ext(["https://jsonapi.org/ext/atomic"]);
        assert_eq!(mt.ext, vec!["https://jsonapi.org/ext/atomic".to_string()]);
        assert!(mt.profile.is_empty());
    }

    #[test]
    fn with_ext_multiple_uris() {
        let mt = JsonApiMediaType::with_ext(["uri1", "uri2"]);
        assert_eq!(mt.ext, vec!["uri1".to_string(), "uri2".to_string()]);
    }

    #[test]
    fn with_ext_from_owned_strings() {
        let uris: Vec<String> = vec!["a".into(), "b".into()];
        let mt = JsonApiMediaType::with_ext(uris);
        assert_eq!(mt.ext, vec!["a".to_string(), "b".to_string()]);
    }

    #[test]
    fn with_ext_round_trips_through_header_value() {
        let original = JsonApiMediaType::with_ext(["https://jsonapi.org/ext/atomic"]);
        let header = original.to_header_value();
        let parsed = JsonApiMediaType::parse(&header).unwrap();
        assert_eq!(parsed, original);
    }

    #[test]
    fn with_profile_single_uri() {
        let mt = JsonApiMediaType::with_profile(["https://example.com/profiles/cursor"]);
        assert_eq!(mt.profile, vec!["https://example.com/profiles/cursor"]);
        assert!(mt.ext.is_empty());
    }

    #[test]
    fn with_profile_round_trips_through_header_value() {
        let original = JsonApiMediaType::with_profile(["https://example.com/profiles/cursor"]);
        let header = original.to_header_value();
        let parsed = JsonApiMediaType::parse(&header).unwrap();
        assert_eq!(parsed, original);
    }

    // --- header safety (B2) ---

    fn is_header_representable(s: &str) -> bool {
        s.bytes().all(|b| b == b'\t' || (0x20..=0x7e).contains(&b))
    }

    #[test]
    fn with_ext_drops_non_header_safe_uri() {
        let mt = JsonApiMediaType::with_ext(["https://ok/ext", "https://bad/\next"]);
        assert_eq!(mt.ext, vec!["https://ok/ext".to_string()]);
    }

    #[test]
    fn with_profile_drops_non_header_safe_uri() {
        let mt = JsonApiMediaType::with_profile(["https://ok/p", "bad\u{7f}p"]);
        assert_eq!(mt.profile, vec!["https://ok/p".to_string()]);
    }

    #[test]
    fn constructed_media_type_is_always_header_representable() {
        let mt = JsonApiMediaType::with_ext(["https://e1", "e\r\n2", "e\u{0}3"]);
        assert!(is_header_representable(&mt.to_header_value()));
    }

    #[test]
    fn negotiate_non_header_safe_ext_is_406() {
        // Even if the server advertises an unsafe URI and the client requests
        // it, the entry is disqualified rather than negotiated.
        let err = negotiate_accept(
            "application/vnd.api+json; ext=\"bad\u{7f}uri\"",
            &["bad\u{7f}uri"],
            &[],
        )
        .unwrap_err();
        assert!(matches!(err, crate::Error::AllMediaTypesUnsupportedParams));
    }

    #[test]
    fn negotiate_drops_non_header_safe_profile() {
        let mt = negotiate_accept(
            "application/vnd.api+json; profile=\"https://p1 bad\u{7f}p\"",
            &[],
            &["https://p1", "bad\u{7f}p"],
        )
        .unwrap();
        assert_eq!(mt.profile, vec!["https://p1"]);
    }
}
