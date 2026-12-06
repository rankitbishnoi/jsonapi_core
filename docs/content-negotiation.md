# Content Negotiation

JSON:API 1.1 has strict rules about HTTP `Content-Type` and `Accept` headers:

- The base media type is `application/vnd.api+json`.
- The only allowed parameters are `ext` (extension URIs) and `profile`
  (profile URIs).
- Any other parameter on a `Content-Type` is a **415 Unsupported Media Type**.
- An `Accept` header where every JSON:API instance carries unknown parameters,
  or asks for an `ext` the server does not advertise, is a **406 Not
  Acceptable**. `jsonapi_core` makes one exception that JSON:API 1.1 does not:
  a `*/*` or `application/*` entry still yields the plain media type (see
  below).

`jsonapi_core::media_type` provides three building blocks for handling all of
this:

- [`JsonApiMediaType`] — the parsed media-type value.
- [`validate_content_type`] — strict parser for incoming `Content-Type` headers.
- [`negotiate_accept`] — picks a media type from an `Accept` header.

## Validating `Content-Type`

```rust
# fn main() -> Result<(), Box<dyn std::error::Error>> {
use jsonapi_core::validate_content_type;

let mt = validate_content_type("application/vnd.api+json")?;
assert!(mt.ext.is_empty());
assert!(mt.profile.is_empty());

// With extensions and profiles:
let mt = validate_content_type(
    r#"application/vnd.api+json; ext="https://example.com/ext1"; profile="https://example.com/p1""#,
)?;
assert_eq!(mt.ext, vec!["https://example.com/ext1".to_string()]);
assert_eq!(mt.profile, vec!["https://example.com/p1".to_string()]);

// Unknown parameter → 415:
let err = validate_content_type("application/vnd.api+json; charset=utf-8");
assert!(err.is_err());
# Ok(())
# }
```

In a typical web framework:

```rust
# use jsonapi_core::validate_content_type;
# // A stand-in for your framework's header map and response types.
# struct HeaderMap(std::collections::HashMap<&'static str, &'static str>);
# impl HeaderMap {
#     fn get(&self, name: &str) -> Option<&str> { self.0.get(name).copied() }
# }
# struct Response;
# impl Response {
#     fn status(_code: u16) -> Self { Response }
#     fn ok() -> Self { Response }
#     fn header(self, _name: &str, _value: String) -> Self { self }
#     fn body(self, _body: String) -> Self { self }
# }
# fn build_response_body() -> String { String::new() }
# fn handle(headers: &HeaderMap) -> Response {
match validate_content_type(headers.get("content-type").unwrap_or("")) {
    Ok(_)  => { /* accept the request */ }
    Err(_) => return Response::status(415),
}
# Response::ok()
# }
```

`validate_content_type` accepts any `ext` URI: it parses, it does not know which
extensions your server supports. JSON:API 1.1 also requires a `415` when the
`Content-Type` carries an `ext` the server does not support. In `jsonapi_http`,
`check_content_type_with_ext(headers, server_ext)` applies that rule (a
`profile` in `Content-Type` is ignored):

```rust
use jsonapi_http::check_content_type_with_ext;
# fn main() -> Result<(), jsonapi_core::Error> {
# let mut headers = http::HeaderMap::new();
# headers.insert(
#     http::header::CONTENT_TYPE,
#     http::HeaderValue::from_static(r#"application/vnd.api+json; ext="https://jsonapi.org/ext/atomic""#),
# );

// Err(MediaTypeMismatch) -> 415 unless every `ext` URI is listed.
let media = check_content_type_with_ext(&headers, &["https://jsonapi.org/ext/atomic"])?;
# assert_eq!(media.ext, vec!["https://jsonapi.org/ext/atomic".to_string()]);
# Ok(())
# }
```

The tower layers enforce it for a whole router: advertise the URIs with
`ContentTypeLayer::ext(..)` or `JsonApiLayer::ext(..)`. With none advertised, any
`ext` on a request `Content-Type` is a `415`, so a server that accepts atomic
operations must advertise `ATOMIC_EXT_URI`. The body extractors do not know the
server's extensions and keep the plain `check_content_type`; the layer is where
the unsupported-`ext` rule lives.

## Negotiating `Accept`

`negotiate_accept` chooses the response media type. Pass it the client's
`Accept` header and the server's declared extension and profile URIs.

The function parses each JSON:API entry in the `Accept` header, respects `q`
weights (see [Quality weights](#quality-weights-q) below), selects the
highest-weighted acceptable entry, and returns **that entry's** `ext`/`profile`
checked against the server's capabilities. A bare `application/vnd.api+json`
or a wildcard entry requests a plain response — the server's capabilities are
NOT injected into the result.

```rust
# fn main() -> Result<(), Box<dyn std::error::Error>> {
use jsonapi_core::negotiate_accept;

let response = negotiate_accept(
    "application/vnd.api+json, application/json",
    &["https://example.com/ext1"],   // server extensions
    &["https://example.com/p1"],     // server profiles
)?;

println!("Content-Type: {}", response.to_header_value());
// → application/vnd.api+json
# Ok(())
# }
```

A client that explicitly requests an extension gets it back (when the server
supports it), but a bare request yields a plain response:

```rust
# use jsonapi_core::negotiate_accept;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
// Client requests ext1 explicitly → server returns it (server supports it):
let mt = negotiate_accept(
    r#"application/vnd.api+json; ext="https://example.com/ext1""#,
    &["https://example.com/ext1"],
    &[],
)?;
assert_eq!(mt.ext, vec!["https://example.com/ext1".to_string()]);

// Bare accept → plain response regardless of server capabilities:
let mt = negotiate_accept("application/vnd.api+json", &["https://example.com/ext1"], &[])?;
assert!(mt.ext.is_empty());
# Ok(())
# }
```

Wildcards also yield a plain response, even when the server has capabilities:

```rust
# use jsonapi_core::negotiate_accept;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let response = negotiate_accept("*/*", &[], &[])?;
assert_eq!(response.to_header_value(), "application/vnd.api+json");

let mt = negotiate_accept("*/*", &["https://example.com/ext1"], &[])?;
assert!(mt.ext.is_empty());
# Ok(())
# }
```

An entry that asks for an `ext` the server does not advertise is not
acceptable, as JSON:API 1.1 requires. It is skipped like an entry with an
unknown parameter, so a plain entry beside it still wins. So does a wildcard
entry, which is a deliberate leniency (see below):

```rust
# use jsonapi_core::negotiate_accept;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
// The only entry needs an extension the server lacks → 406.
let err = negotiate_accept(
    r#"application/vnd.api+json; ext="https://example.com/unknown""#,
    &["https://example.com/ext1"],
    &[],
);
assert!(matches!(err, Err(jsonapi_core::Error::AllMediaTypesUnsupportedParams)));

// A plain entry or a wildcard next to it rescues the request:
let mt = negotiate_accept(
    r#"application/vnd.api+json; ext="https://example.com/unknown", */*"#,
    &[],
    &[],
)?;
assert!(mt.ext.is_empty());
# Ok(())
# }
```

Requested `profile` URIs the server does not advertise are dropped, because
JSON:API lets a server ignore profiles.

A `*/*` or `application/*` entry accepts a plain response, so it rescues an
`Accept` whose JSON:API entries are all disqualified (unknown parameters or
unadvertised extensions): the result is the plain media type. This is a
deliberate leniency kept from `jsonapi_core` 1.0. JSON:API 1.1 makes no
wildcard exception: it asks for a `406` whenever every JSON:API instance in
`Accept` is disqualified. If every JSON:API instance in `Accept` carries unknown
parameters or an unsupported `ext`, and no wildcard entry is present, you get
`Error::AllMediaTypesUnsupportedParams` — translate to **406 Not Acceptable**.

## Quality weights (`q`)

`negotiate_accept` honours RFC 7231 §5.3.1 quality weights:

- A missing or malformed `q` defaults to **1.0**.
- `q=0` (or lower) marks a media type as **not acceptable** — it is excluded
  from selection.
- Among candidates with equal weight, a specific `application/vnd.api+json`
  entry wins over a wildcard, then document order is used as a tiebreaker.

```rust
# use jsonapi_core::negotiate_accept;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
// Higher q wins — ext1 entry at q=0.9 beats plain at q=0.5:
let mt = negotiate_accept(
    r#"application/vnd.api+json; ext="https://example.com/ext1"; q=0.9, application/vnd.api+json; q=0.5"#,
    &["https://example.com/ext1"],
    &[],
)?;
assert_eq!(mt.ext, vec!["https://example.com/ext1".to_string()]);

// q=0 means not acceptable — returns an error:
let err = negotiate_accept("application/vnd.api+json; q=0", &[], &[]);
assert!(err.is_err());
# Ok(())
# }
```

## Constructing media types

`JsonApiMediaType` has constructors for the common cases:

```rust
use jsonapi_core::JsonApiMediaType;

// application/vnd.api+json
let mt = JsonApiMediaType::plain();

// application/vnd.api+json; ext="https://jsonapi.org/ext/atomic"
let mt = JsonApiMediaType::with_ext(["https://jsonapi.org/ext/atomic"]);
```

For full control, start from `JsonApiMediaType::plain()`, set the public `ext`
and `profile` fields (the struct is `#[non_exhaustive]`, so a struct literal
does not compile outside the crate), then call `to_header_value()`:

```rust
# use jsonapi_core::JsonApiMediaType;
let mut mt = JsonApiMediaType::plain();
mt.ext = vec!["https://example.com/ext1".into()];
mt.profile = vec!["https://example.com/p1".into()];
let header = mt.to_header_value();
// → application/vnd.api+json; ext="https://example.com/ext1"; profile="https://example.com/p1"
```

## Compatibility checks

`is_compatible_with` checks whether one media type's `ext` and `profile` URIs
are all present in another's:

```rust
# use jsonapi_core::JsonApiMediaType;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
let server = JsonApiMediaType::parse(
    r#"application/vnd.api+json; ext="https://example.com/ext1 https://example.com/ext2""#,
)?;
let client = JsonApiMediaType::parse(
    r#"application/vnd.api+json; ext="https://example.com/ext1""#,
)?;

assert!(client.is_compatible_with(&server));   // client wants ext1 — server has it
assert!(!server.is_compatible_with(&client));  // server has more than client offered
# Ok(())
# }
```

## Putting it together

A handler skeleton:

```rust
# // A stand-in for your framework's header map and response types.
# struct HeaderMap(std::collections::HashMap<&'static str, &'static str>);
# impl HeaderMap {
#     fn get(&self, name: &str) -> Option<&str> { self.0.get(name).copied() }
# }
# struct Response;
# impl Response {
#     fn status(_code: u16) -> Self { Response }
#     fn ok() -> Self { Response }
#     fn header(self, _name: &str, _value: String) -> Self { self }
#     fn body(self, _body: String) -> Self { self }
# }
# fn build_response_body() -> String { String::new() }
use jsonapi_core::{JsonApiMediaType, negotiate_accept, validate_content_type};

fn handle_request(headers: &HeaderMap, body: &[u8]) -> Response {
    // 1. Validate Content-Type → 415 on failure. `validate_content_type` accepts
    //    any `ext`; to apply the 1.1 rule, also answer 415 when the parsed
    //    `ext` list holds a URI outside the server's list (see above).
    if validate_content_type(headers.get("content-type").unwrap_or("")).is_err() {
        return Response::status(415);
    }

    // 2. Negotiate response media type → 406 on failure.
    let response_mt = match negotiate_accept(
        headers.get("accept").unwrap_or("*/*"),
        &[],   // server extensions
        &[],   // server profiles
    ) {
        Ok(mt) => mt,
        Err(_) => return Response::status(406),
    };

    // 3. Process the request, build the response, set Content-Type.
    let body = build_response_body();
    Response::ok()
        .header("content-type", response_mt.to_header_value())
        .body(body)
}
```

For the **Atomic Operations** extension, the wire `Content-Type` must declare
the extension URI — see the [Atomic Operations](./atomic-operations.md) chapter
for the pattern.

## `Vary: Accept` and profile stamping in axum

`AcceptLayer` and `JsonApiLayer` append `Vary: Accept` to every response,
including their own `406` and `415` rejections, so caches key on the negotiated
media type. An existing `Vary` is kept; `Accept` is not added when `Vary` already
lists it or is `*`.

Stamping the negotiated `profile` onto the response `Content-Type` is opt in:

```rust
# use jsonapi_axum::JsonApiLayer;
# let router: axum::Router = axum::Router::new();
let app = router.layer(JsonApiLayer::new().profile(["https://example.com/p"]).stamp_negotiated_profiles());
```

Only a bare `application/vnd.api+json` `Content-Type` is rewritten (never `ext`),
and responders that set a media type explicitly (`JsonApiResponse::media_type`,
`RelationshipResponse::media_type`, `AtomicJsonApiResponse`) are left alone.
Enable stamping only when every route under the layer applies the profiles it
advertises: it stamps non-explicit responses, including JSON:API error documents,
whether or not the handler honoured the profile.
