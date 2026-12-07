# Changelog

All notable changes to the workspace crates (`jsonapi_core`,
`jsonapi_core_derive`, `jsonapi_core_validation`, `jsonapi_http`,
`jsonapi_axum`, `jsonapi_openapi`, and `jsonapi_openapi_derive`) are documented
in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html)
within the bounds described in the [versioning policy](https://github.com/rankitbishnoi/jsonapi_core/blob/main/README.md#versioning-policy).

From `1.0.0` the workspace has three release lines (see the
[versioning policy](https://github.com/rankitbishnoi/jsonapi_core/blob/main/README.md#release-lines)):

- **Core** — `jsonapi_core`, `jsonapi_core_derive`, `jsonapi_core_validation`.
  Headings like `[1.0.0]`; unreleased changes go under `[Unreleased]`.
- **HTTP** — `jsonapi_http`, `jsonapi_axum`. Headings like `[http-0.4.0]`;
  unreleased changes go under `[http-Unreleased]`.
- **OpenAPI** — `jsonapi_openapi`, `jsonapi_openapi_derive` (from `0.1.0`).
  Headings like `[openapi-0.1.0]`; unreleased changes go under
  `[openapi-Unreleased]`.

Up to and including `1.0.0-rc.2`, all five crates shared one lockstep workspace
version, and older headings refer to that shared version.

## [Unreleased]

### Changed

- `jsonapi_core`: the crate has its own README, so its crates.io page covers
  the crate itself. The repository-wide overview, versioning policy and
  repository layout stay in the root README.
- `jsonapi_core`, `jsonapi_core_derive`, `jsonapi_core_validation`: the sources
  moved from the repository root to `crates/<crate>/`. No API or behaviour
  change.
- Docs: the crate READMEs list every dependency their examples need. A crate
  that uses `#[derive(JsonApi)]` must depend on `serde` directly, because the
  generated impls name `::serde`; this was always true but undocumented.
- `jsonapi_core_derive`: the derive macros are built on `syn` 3. Generated code
  and the attribute set are unchanged.

## [http-Unreleased]

### Changed

- **`jsonapi_axum` feature `validator` now targets validator 0.21.**
  `JsonApiValidated<T>` and `from_validation_errors` take validator 0.21 types,
  so code deriving `Validate` with validator 0.20 no longer compiles against
  them. This needs a minor release of the HTTP line.
- `jsonapi_http`, `jsonapi_axum`: the sources moved from the repository root
  to `crates/<crate>/`. No API or behaviour change.
- Docs: the `jsonapi_http` and `jsonapi_axum` READMEs are shorter, list every
  dependency their examples need (including `serde` and `tokio`), compile
  their examples as doctests, and link the guide for the details.

### Upgrading from http 0.5

- Bump your `validator` dependency to `0.21` if you use the `validator`
  feature. Types that derive `Validate` from validator 0.20 do not satisfy
  `JsonApiValidated<T>`.

## [openapi-Unreleased]

### Changed

- `jsonapi_openapi`, `jsonapi_openapi_derive`: the sources moved from the
  repository root to `crates/<crate>/`. No API or behaviour change.
- Docs: the `jsonapi_openapi` README lists `serde` in its install section,
  which `#[derive(JsonApi)]` requires, and opens with a short quick start.
- `jsonapi_openapi_derive`: the derive macro is built on `syn` 3. Generated
  schemas are unchanged.

## [1.1.0] — 2026-12-06

### Changed

- `jsonapi_core`: **`negotiate_accept` now answers `AllMediaTypesUnsupportedParams`
  (406) when every JSON:API entry in `Accept` asks for an extension the server
  does not advertise**, as JSON:API 1.1 requires; it used to drop the extension
  and answer with the plain media type. A `*/*` or `application/*` entry still
  yields the plain media type. That is a deliberate leniency kept from 1.0:
  JSON:API 1.1 makes no wildcard exception.
- `jsonapi_core_derive`: **`#[derive(JsonApi)]` serializes a raw-identifier
  field under its name without `r#`**: `r#match` is now `"match"`, where 1.0
  wrote `"r#match"`, which is not a legal member name. With `case = ".."` the
  conversion runs on the unprefixed name (`r#match_day` → `matchDay`, was
  `rMatchDay`). Deserialization still accepts the 1.0 spellings, including
  through the `Document` required-attribute check, so a body that omits such a
  field is still `MissingAttribute` (422). An attribute or relationship named
  `r#type` or `r#id` without `rename` now gets a deprecation warning, because
  it would serialize as a forbidden member name.
- `jsonapi_core`: **`AtomicRequest::validate_lid_refs` matches a `ref.lid` on
  both `type` and `lid`**. A `ref` whose `type` differs from the `add` that
  introduced the `lid` is now `Error::InvalidAtomicOperation` (400); 1.0
  accepted it. A `lid` is scoped by type: the same `lid` may be introduced once
  per type, and introducing the same `(type, lid)` twice is rejected (1.0
  rejected any repeated `lid`).

### Added

- `jsonapi_core`: the `SortKey` trait, `SortDir`, and `#[derive(SortKey)]` for
  fieldless enums (`#[sort(case = ..)]`, `#[sort(rename = ..)]`,
  `#[sort(alias = ..)]`). New `Query::sort_keys`, `Query::check_filter_keys`,
  `Query::filter_one` and `Query::filter_all`. `rename` / `alias` values must
  be non-empty, contain no `,` and not start with `-`, and `rename` (per
  variant) and `case` (per enum) may be given only once; the default case is
  `camelCase`. Additive; parser defaults are unchanged.
- `jsonapi_core`: `ResourceObject::wire_member` (defaulted;
  `#[derive(JsonApi)]` implements it) and `FieldKind`, which map a Rust field
  name to its wire member name (after `rename` / `case`) and say whether it is
  an attribute or a relationship. `jsonapi_axum`'s `JsonApiValidated<T>` uses
  them to build its error pointers.
- `jsonapi_core`: `CursorPage::resolve_size(default_size, max_size) -> u64`
  clamps `page[size]` into `1..=max_size` like `OffsetPage::resolve` /
  `PageNumberPage::resolve`.

### Fixed

- `jsonapi_core`: `Document::from_slice` / `from_value` accept a required
  attribute under any of its fuzzy aliases (`created_at` or `created-at` for a
  `createdAt` field); the required-attribute pre-pass answered
  `MissingAttribute` (422) although the derived deserializer accepts them. The
  pre-pass now accepts exactly the keys the deserializer does, so any other
  spelling is still `MissingAttribute`.
- `jsonapi_core`: `OffsetPage::resolve` and `PaginationLinks` no longer
  overflow on `u64::MAX` page values (debug builds panicked, release builds
  wrapped). `PageWindow::number` saturates at `u64::MAX`, and a page-number
  `next` link is omitted when `number + 1` would not fit, or an offset `next`
  link when `offset + limit` would not fit.
- `jsonapi_core`: `AtomicRequest::validate_lid_refs` no longer rejects adding a
  resource created earlier in the request to a relationship by its `lid`; it
  used to count the linkage `lid` as a second introduction. An operation
  targets a relationship when its `ref` names a `relationship` or its `href`
  path ends in `/relationships/<name>`. Linkage `lid`s in such `add` /
  `update` operations, and the `lid` in an `update`'s resource, are now
  checked as references to an earlier `add` of the same type; only an `add`
  that creates a resource introduces a `lid`.
- `jsonapi_core`: `validate_content_type`, `JsonApiMediaType::parse` and
  `negotiate_accept` match media-type parameter names case-insensitively, as
  RFC 9110 requires: `Ext=` is no longer `415`, and `Q=0.5` is a weight, not
  an unknown parameter.

### Upgrading from core 1.0

- `negotiate_accept` answers 406 when every JSON:API `Accept` entry asks for an
  unadvertised `ext`. Advertise every `ext` your clients request on
  `AcceptLayer` / `JsonApiLayer`, atomic included. An atomic server behind
  `JsonApiLayer::new()` or `AcceptLayer::new()` without
  `.ext([ATOMIC_EXT_URI])` now answers `406` to
  `Accept: application/vnd.api+json; ext="https://jsonapi.org/ext/atomic"`; it
  used to answer `200`. This also reaches `jsonapi_http` 0.4 and
  `jsonapi_axum` 0.4 apps after a plain `cargo update`, because they depend on
  `jsonapi_core = "1"`; the fix there is the same `.ext([ATOMIC_EXT_URI])` on
  `AcceptLayer` / `JsonApiLayer`.
- Raw-identifier fields now serialize without `r#` (`"match"`, not
  `"r#match"`; under `case = ".."`, `matchDay`, not `rMatchDay`). Clients that
  read the old key must switch to the new one. Bodies that still send the old
  key deserialize as before, including through `Document::from_slice` and the
  `jsonapi_http` / `jsonapi_axum` extractors. Do not name an attribute
  `r#type` or `r#id`: it would serialize as an attribute called `type` or `id`,
  which JSON:API forbids (1.0's `r#type` was invalid too). The derive now warns
  about it; use `rename`.
- `validate_lid_refs` rejects a `ref` whose `type` does not match the `add`
  that introduced its `lid`. It also checks `lid`s in relationship linkage and
  in an `update`'s `data`: each must name an earlier `add` of the same type.
  Send the same `type` in the `ref` and the linkage as in the `add`.
- Media-type parameter names are now case-insensitive: a client that sends
  `Ext=` or `Q=` gets the same answer as for `ext=` / `q=`.
- `OffsetPage::resolve` and `PaginationLinks` no longer panic (debug) or wrap
  (release) on `u64::MAX` values: `PageWindow::number` saturates at
  `u64::MAX`, and a page-number `next` link is omitted when `number + 1` would
  not fit, or an offset `next` link when `offset + limit` would not fit.

## [http-0.5.0] — 2026-12-06

Requires `jsonapi_core` 1.1.

### Changed

- **`jsonapi_http`: `ContentTypeLayer` is no longer a unit struct.** It is now
  a struct with private fields; construct it with `ContentTypeLayer::new()` or
  `Default`. The bare `ContentTypeLayer` value expression no longer compiles.
- **`jsonapi_axum`: unknown query parameters are now rejected by the JSON:API
  extractors.** Every JSON:API extractor (the body and relationship extractors
  `JsonApi<T>`, `JsonApiValidated<T>`, `JsonApiToOne` and `JsonApiToMany`, as
  well as `JsonApiQuery`, `JsonApiQueryValidated` and the pagination
  extractors) answers `400` with `source.parameter` for an unknown
  all-lowercase query parameter; the body and relationship extractors check
  `Content-Type` first, so a wrong media type is still `415` when no query or
  pagination extractor precedes them in the handler (mount `JsonApiLayer` for
  a consistent `415`). A `POST` or
  `PATCH` with `?foo=1` now fails. The standard `sort`, `include`,
  `fields[..]`, `page[..]` and `filter[..]` parameters are unaffected. A name
  containing any character other than `a`-`z` (`camelCase`, `foo_bar`) is
  implementation-specific and passes when it is a valid JSON:API member name;
  any other (`_`, `-x`, `a$b`, an empty name such as `[x]` or `?=1`) is
  rejected with reason `invalid query parameter name`, as JSON:API 1.1
  requires. The `[...]` suffix is checked too: one or more bracket groups
  with nothing after the last `]`, each empty or a legal member name, so
  `page[a$b]`, `fields[a.b]`, `filter[x` and `page[x]y` are rejected the same
  way. Groups inside `filter[...]` skip the member-name check, because
  JSON:API leaves filter semantics to the server: `filter[author.name]` and
  `filter[author][name]` both pass; validate filter keys with
  `check_filter_keys`. A
  misused family is rejected the same way: a
  bare `filter`, `page` or `fields` (no `[...]`), or a `sort` or `include` with
  a `[...]` suffix. Allow such names with `allow_query_params` on any of the
  three `jsonapi_http` guard layers (the extractors check against the merged
  list, so a route-level layer works too); listing a family name such as
  `page` accepts its bare form. In a handler with no extractor, call
  `jsonapi_http::check_query_param_names`. The guard layers themselves reject
  unknown parameters only when opted in with `reject_unknown_query_params()`,
  so routes without a JSON:API extractor are unaffected by default.
- **`jsonapi_axum` feature `sqlx` now targets sqlx 0.9.** The optional `sqlx`
  dependency moves from 0.8 to 0.9, so `From<sqlx::Error>` and
  `SqlxResultExt` take sqlx 0.9 types. sqlx 0.8's SQLite driver pulls in
  `libsqlite3-sys` 0.30, which carries RUSTSEC-2026-0459; sqlx 0.9 fixes that.
  sqlx 0.9's new `ErrorKind::ExclusionViolation` (a Postgres exclusion
  constraint) is `409`, like a unique violation; under 0.8 it was `Other`
  (`500`).
- **`jsonapi_axum`: `From<sqlx::Error> for JsonApiError` maps constraint
  violations** (feature `sqlx`). Unique, exclusion and foreign-key violations
  are `409`, and not-null and check violations are `422`. Details are generic (constraint
  and column names are never echoed unless `debug-errors` is on). A
  foreign-key violation no longer surfaces as `500`. Where a foreign-key
  violation can only mean a missing related resource (create and update
  handlers), use the new `SqlxResultExt::fk_as_not_found` to answer `404`
  instead.
- **`jsonapi_axum`: sqlx pool exhausted or closed is `503`, not `500`**
  (feature `sqlx`). `sqlx::Error::PoolTimedOut` and `PoolClosed` now map to
  `503 Service Unavailable` with the generic `detail` "database unavailable"
  (plus the sqlx message under `debug-errors`), so clients and load balancers
  can tell "overloaded, retry" from a server bug.
- **`jsonapi_axum`: `from_validation_errors` keeps nested and schema-level
  errors** (feature `validator`). `from_validation_errors` and
  `JsonApiError::from_validation_errors` now expand nested
  `#[validate(nested)]` errors to `/data/attributes/<field>/<nested>` (list
  items add `/<index>`) instead of dropping them, and point a schema-level
  (`__all__`) error at `/data` instead of `/data/attributes/__all__`. A
  raw-identifier field (`r#match`) now points at `match`, its name on the wire.
- **`jsonapi_http`: `AcceptLayer` and `JsonApiLayer` add `Vary: Accept`.**
  They now append `Vary: Accept` to every response, including their own `406`
  and `415` rejections. An existing `Vary` is kept, and `Accept` is not added
  when `Vary` already lists it or is `*`.
- **`jsonapi_http` and `jsonapi_axum` require `jsonapi_core` 1.1.** Their
  dependency moves from `jsonapi_core = "1"` to `"1.1"`, and `jsonapi_axum`
  now enables axum's `original-uri` feature (see the pagination extractors
  below).
- **`jsonapi_http`, `jsonapi_axum`: a request whose `Content-Type` carries an
  `ext` URI the server does not advertise now answers `415`**, as JSON:API 1.1
  requires; it used to pass. So an atomic server without
  `.ext([ATOMIC_EXT_URI])` answers `415` to the atomic `Content-Type` and `406`
  to the atomic `Accept`. The new `check_content_type_with_ext(headers,
  server_ext)` is the check, `ContentTypeLayer::ext(..)` advertises the URIs,
  and `JsonApiLayer::ext(..)` now feeds both the `Accept` negotiation and the
  `Content-Type` check, including DELETE with a JSON:API body.
  `check_content_type` is unchanged, and the body extractors (`JsonApi<T>`,
  `JsonApiAtomic`) keep using it: the layer is where the rule is enforced. See
  Upgrading for atomic servers.
- **`jsonapi_http`: a `DELETE` with a JSON:API `Content-Type` gets the full
  `Content-Type` check.** When its `Content-Type` essence is
  `application/vnd.api+json` (in any case), `ContentTypeLayer` and
  `JsonApiLayer` check it as they check a `POST`, so a parameter other than
  `ext` / `profile` (`; charset=utf-8`) is `415`, as JSON:API 1.1 requires for
  every request. A `DELETE` with no `Content-Type` or a non-JSON:API one is
  still not checked.
- **`jsonapi_http`: an unknown include path names the `include` parameter.** It
  still answers `400`, now with `source.parameter: "include"` (it had no
  `source`), matching `IncludeLimitLayer`.
- **`jsonapi_axum`: `NormalizeErrorsLayer` keeps the inner response's headers,
  uses a JSON `message` as `detail`, and no longer echoes 5xx bodies.** Headers
  such as `Retry-After`, `Allow`, `WWW-Authenticate`, `X-RateLimit-*`,
  `Content-Security-Policy`, `Content-Security-Policy-Report-Only` and
  `Content-Range` (which a `416` must carry) are kept;
  the representation headers (other `Content-*`, `Transfer-Encoding`, `ETag`,
  `Last-Modified`) are not. On a 4xx the layer reads at most 16 KiB of the
  body: a JSON body's non-blank string `message` becomes `detail` instead of
  the raw JSON text, a blank one falls back to the body text, and a body over
  the cap or one that fails while streaming gives no `detail`. On a 5xx the
  body is not read and there is no `detail` unless the `debug-errors` feature
  is on. Only a `Content-Type` whose essence is `application/vnd.api+json` (in
  any case, optionally with parameters) counts as already JSON:API, so a
  lookalike such as `application/vnd.api+jsonx` is now rewritten and an
  upper-case `APPLICATION/VND.API+JSON` now passes through. The layer has no
  timer: add `tower_http::timeout::TimeoutLayer` outside (after, in `.layer`
  order) `NormalizeErrorsLayer`, so the timeout covers the body read; or use
  `ResponseBodyTimeoutLayer`.

### Added

- `jsonapi_http`: a runnable example, `tower_service`, that serves JSON:API
  from a plain `tower::Service` behind `JsonApiLayer` and `IncludeLimitLayer`,
  with no web framework (`cargo run -p jsonapi_http --example tower_service`).
- `jsonapi_axum`: `JsonApiQueryValidated::from_query` validates include paths
  against a registry you pass in, for apps without axum state or with a DI
  container. The guide and the `BaseUrl` rustdoc show how to supply `BaseUrl`
  without state through `axum::Extension<BaseUrl>`.
- `jsonapi_axum`: `JsonApiError` keeps the error it was converted from
  (`From<sqlx::Error>`, `From<anyhow::Error>`, `From<jsonapi_core::Error>`,
  `SqlxResultExt::fk_as_not_found`) and returns it from
  `std::error::Error::source()`, so middleware can log the database or anyhow
  cause. The response body is unchanged and never renders the source; `Debug`
  includes it.
- `jsonapi_axum`: `JsonApiError` implements `std::error::Error` and `Display`,
  and has `status()`, so it can travel through another framework's error type
  (such as `anyhow::Error` or a third-party framework's error type) and be
  recovered by downcasting. With the `anyhow` feature, `From<anyhow::Error>` returns a
  wrapped `JsonApiError` unchanged, including under `.context()`; any other
  `anyhow::Error` is still a `500`.
- `jsonapi_http`: feature `atomic-ops` (also enabled by `jsonapi_axum`'s
  `atomic-ops`) and module `jsonapi_http::atomic`. `deserialize_atomic_body`
  parses an Atomic Operations body into an `AtomicRequest`, deserializing each
  operation once and answering `400` with `source.pointer`
  `/atomic:operations` or `/atomic:operations/{i}`. It accepts at most
  `DEFAULT_MAX_ATOMIC_OPERATIONS` (100) operations; a longer array is `413` at
  `/atomic:operations` with detail `at most 100 operations per request`.
  `deserialize_atomic_body_with_limit(body, max_operations)` takes its own cap;
  `scope_error_pointers` / `scope_error_pointers_in_bytes` re-point an error
  document at one operation (an error whose `source` has `parameter` or
  `header` is left alone); `operation_pointer` and
  `ATOMIC_OPERATIONS_POINTER`.
- `jsonapi_http`: `atomic::LidMap` (feature `atomic-ops`) records the server
  id assigned to each client `lid`, keyed by resource type and `lid`
  (`insert(type, lid, id)`, `get(type, lid)`). `resolve` and `resolve_ref`
  return the id for an `id` or a known `(type, lid)`, and a `400` naming the
  lid otherwise, including when the `lid` was recorded under another type
  (`resolve_ref` points at `/ref/lid`).
- `jsonapi_axum`: `JsonApiAtomic` (feature `atomic-ops`), a request-body
  extractor for Atomic Operations. It requires the atomic `Content-Type`
  (`415` otherwise, including when any other `ext` URI is present; a `profile`
  may accompany it), checks query parameter names, honours the body limit
  (`413`) and parses the body with `deserialize_atomic_body_with_limit`. Its
  const parameter caps the operations per request:
  `JsonApiAtomic<const MAX_OPERATIONS: usize = 100>`, so `JsonApiAtomic<500>`
  raises the cap on one route and a longer array is `413`. Every `415` it
  answers, including to a plain `application/json` or
  `application/vnd.api+json` `Content-Type`, names the atomic media type in
  its `detail`. A malformed or non-UTF-8 `Content-Type` is `400`, as from
  `JsonApi<T>`.
  `JsonApiError::at_operation(idx)` re-points an error at
  `/atomic:operations/{idx}/...` without touching status or headers.
  `LidMap`, `deserialize_atomic_body`, `deserialize_atomic_body_with_limit`,
  `DEFAULT_MAX_ATOMIC_OPERATIONS` and `operation_pointer` are re-exported.
- `jsonapi_http`: `AcceptLayer::stamp_negotiated_profiles` and
  `JsonApiLayer::stamp_negotiated_profiles` (opt in) rewrite a JSON:API
  response `Content-Type` to carry the negotiated `profile` (never `ext`).
  Responders that set a media type explicitly (`jsonapi_axum`'s
  `JsonApiResponse::media_type`, `RelationshipResponse::media_type` and
  `AtomicJsonApiResponse`) are left alone via the new `ExplicitMediaType`
  response extension (re-exported by `jsonapi_axum`). Only a bare
  `application/vnd.api+json` `Content-Type` is rewritten. Enable stamping only
  when every route under the layer applies the profiles it advertises;
  non-explicit JSON:API error responses are stamped too.
- `jsonapi_axum`: `JsonApiToMany::ids_of(expected_type)` and
  `JsonApiToOne::id_of(expected_type)`, and in `jsonapi_http`
  `linkage_ids` / `linkage_id`, read relationship-endpoint linkage ids,
  answering `409` when a member's `type` differs and `400` (with the member's
  pointer) for a `lid`-only member.
- `jsonapi_http`: `check_query_param_names` and `AllowedQueryParams` (both
  re-exported by `jsonapi_axum`), plus `allow_query_params` on `JsonApiLayer`,
  `ContentTypeLayer` and `AcceptLayer` (see Changed). The check strips one
  leading `?`, percent-decodes names (lossily, so an undecodable name is still
  checked by its base name), and answers `400` with reason `unknown query
  parameter`, `missing [...] suffix`, `unexpected [...] suffix` or `invalid
  query parameter name`. Each layer merges its
  list into any `AllowedQueryParams` already on the request (union, from an
  outer layer or an `Extension(AllowedQueryParams(..))`), and the extractors
  check against the merged list.
- `jsonapi_http`: `reject_unknown_query_params()` on `JsonApiLayer`,
  `ContentTypeLayer` and `AcceptLayer` (opt in). The layer itself answers
  `400` for an unknown query parameter on every route under it, including
  routes with no JSON:API extractor, after the `415` and `406` checks (the
  `400` carries `Vary: Accept` when the layer negotiates `Accept`). A layer
  cannot see layers nested inside it, so with this enabled a name allowed only
  by an inner layer is rejected by the enclosing one; list it on the enforcing
  layer too.
- `jsonapi_http`: `QueryNamesChecked` (re-exported by `jsonapi_axum`), a
  request extension recording the raw query string that passed the
  query-parameter name check. An enforcing guard layer or the first axum
  query extractor inserts it, and later extractors skip their own check only
  while the request URI still has that exact query.
- `jsonapi_axum`: `JsonApiValidated<T>` (feature `validator`), a `JsonApi<T>`
  extractor that also runs `validator::Validate` and answers `422` with
  per-field pointers. Pointers use the wire member name (after `rename` /
  `case`) and point a validated relationship field under `relationships`, via
  `jsonapi_core`'s new `ResourceObject::wire_member` and `FieldKind`. Typed
  variants `from_validation_errors_for::<T>` and
  `JsonApiError::from_validation_errors_for::<T>` do the same outside the
  extractor. Nested `#[validate(nested)]` errors map to
  `/data/attributes/<field>/<nested>` (list items add `/<index>`). The
  extractor resolves each nested segment against the submitted body, so it
  is the key the client sent (`homeAddress/zipCode`), falling back to the
  Rust field name for a member the client left out; outside the extractor,
  `from_validation_errors_for_body::<T>(&errors, &body)` and
  `JsonApiError::from_validation_errors_for_body::<T>` do the same. A raw
  identifier (`r#match`) points at `match`. A schema-level (`__all__`) error
  points at the resource (`/data` or `/data/<i>`), and the extractor never
  returns `Ok` when `validate()` failed.
- `jsonapi_axum`: `SqlxResultExt::fk_as_not_found` (feature `sqlx`). On a
  `Result<T, sqlx::Error>`, it maps a foreign-key violation to `404` ("related
  resource not found") and every other error through the default
  `From<sqlx::Error>` mapping.
- `jsonapi_axum`: `PageNumberParams`, `OffsetParams` and
  `CursorParams<DEFAULT, MAX>` extractors with a per-route default and maximum
  page size, and `window` / `page` / `size` / `links` / `links_with_base`
  accessors. Links use the original request URI (`axum::extract::OriginalUri`)
  when present, so under `Router::nest` they keep the mount prefix; pass
  `links_with_base` the same base as `resource_self` (see Fixed).
  `page[offset]` / `page[number]` of `u64::MAX` saturate, and
  `page().size == Some(size())`. `jsonapi_axum` now enables axum's
  `original-uri` feature.
- `jsonapi_axum`: `JsonApiTestResponse` assertions (feature `testing`):
  `assert_resource`, `assert_collection_len`, `assert_contains_resource`,
  `assert_included`, `assert_link`, `assert_link_eq`, `assert_header`.
- `jsonapi_axum`: `testing::conformance::{ConformanceCheck, Check,
  ConformanceReport}` (feature `testing`) run a built-in set of JSON:API
  conformance probes against a `Router`. The `SuccessContentType` check
  compares the media-type essence exactly (so `application/vnd.api+jsonx`
  fails), and a `resource` path without `{id}` skips the resource-based
  checks with a reason instead of failing them.
  `ConformanceCheck::unknown_route(path)` sets the path the unknown-route
  check probes, for apps that serve JSON:API under a prefix.
- `jsonapi_http`: `IncludeLimitLayer` (re-exported by `jsonapi_axum`), a
  tower layer that answers `400` (`source.parameter` `include`) when `include`
  has more than `max_paths` paths (default 20) or a path deeper than
  `max_depth` (default 3). It decodes percent-encoding, counts paths across
  repeated `include` parameters, ignores empty paths and empty `.` segments
  (`a..b` is depth 2) and decodes invalid UTF-8 lossily so the limits always
  apply.
- `jsonapi_http`: `IncludeLoaders<E>` (re-exported by `jsonapi_axum`), a typed
  `IncludeResolver` built with `IncludeLoaders::new().on::<T, _, _>(|ids| ...)`,
  one closure per resource type. Each `T` is converted with
  `Resource::from_typed` (failure becomes `E` through
  `From<jsonapi_core::Error>`), a type with no loader yields no resources, and
  the value is `Send + Sync` so it can sit in axum state behind an `Arc`.
- `jsonapi_http`: `check_content_type_with_ext(headers, server_ext)` and
  `ContentTypeLayer::ext(..)` (see Changed).

### Fixed

- `jsonapi_http`: `negotiate`, and so `AcceptLayer` and `JsonApiLayer`,
  combine repeated `Accept` header lines before negotiating.
  `Accept: text/html` followed by `Accept: application/vnd.api+json` used to
  get `406`.
- `jsonapi_axum`: `RequestIdLayer` and the `RequestId` extractor accept a
  client-supplied request id only if, once trimmed, it is 1 to 128 characters
  of visible ASCII (no spaces or control characters). Any other value is
  ignored as if absent, and the layer falls back to a `RequestId` extension, a
  generated UUID (`generate()`) or no id. It used to echo any value into the
  response header and `errors[].id`.
- `jsonapi_axum`: `JsonApiTestResponse::assert_json_api_content_type` (feature
  `testing`) compares the media-type essence exactly (case-insensitively,
  parameters ignored) instead of a prefix match, so `application/vnd.api+jsonx`
  now fails it.
- `jsonapi_axum`: `links_with_base` on the pagination extractors and the
  released `pagination_links_with_base` no longer repeat a mount prefix that is
  in both the base and the request path (`https://h/api` + `/api/articles` was
  `https://h/api/api/articles`). One `BaseUrl` value now serves self links and
  pagination links.
- `jsonapi_axum`: `RequestIdLayer` stamps an error document only when the
  `Content-Type` essence is `application/vnd.api+json` (in any case; it was a
  prefix match, so `application/vnd.api+jsonx` was stamped). It reads at most
  16 KiB of the error body: a longer body, or one that fails while streaming,
  passes through unstamped, where it was buffered without a limit and a stream
  failure sent an empty body. After stamping it drops the inner
  `Content-Length`, which no longer matched the longer body.

### Performance

- `jsonapi_axum`: the query extractors (`JsonApiQuery`,
  `JsonApiQueryValidated` and the pagination extractors) parse the query at
  most once per request and share the result.
- `jsonapi_http`: `IncludeLimitLayer` counts include paths without copying
  them, and `resolve_includes` walks a repeated path once.

### Upgrading from http 0.4 / core 1.0

- Change your requirements to `jsonapi_axum = "0.5"` (or
  `jsonapi_http = "0.5"`) and `jsonapi_core = "1.1"`. A `"0.4"` requirement
  does not match `0.5.0`, so `cargo update` alone will not move you. An
  existing `jsonapi_core = "1"` requirement already accepts core `1.1.0`, so a
  `cargo update` brings in its `406` and raw-identifier changes (see
  Upgrading from core 1.0) even on http 0.4.
- Replace a bare `ContentTypeLayer` value with `ContentTypeLayer::new()` (or
  `ContentTypeLayer::default()`).
- With feature `sqlx`, bump your own `sqlx` requirement to `0.9`. A `0.8`
  `sqlx::Error` no longer converts into `JsonApiError`. sqlx 0.9 also wants
  `sqlx::AssertSqlSafe(..)` around a query string built at runtime (see the
  [sqlx changelog](https://github.com/launchbadge/sqlx/blob/main/CHANGELOG.md)).
- Requests with an unknown all-lowercase query parameter (for example
  `?q=` or `?foo=1`) now get `400` from every JSON:API extractor, including
  on `POST` and `PATCH`. List the names your API accepts with
  `.allow_query_params([..])` on `JsonApiLayer`, `ContentTypeLayer` or
  `AcceptLayer`, or with an `Extension(AllowedQueryParams(..))`.
- A bare `page`, `filter` or `fields`, or a `sort` / `include` with brackets,
  is now 400 from every extractor. List the family name in
  `allow_query_params` to accept it; core does not parse bare `page` /
  `filter`, so read the value from the request `Uri`. A name with a non-`a-z`
  character must be a valid JSON:API member name or be allowlisted (for
  example jQuery's `_` or Google's `_gl`).
- Outside the `filter` family, each `[...]` group in a query parameter name
  must be empty or a legal member name, so a key such as `page[x.y]` or
  `fields[a.b]` is now `400`. List the base name in `allow_query_params` to
  accept any bracket content. `filter[...]` groups may hold any key
  (`filter[author.name]` still passes); validate them with
  `check_filter_keys`.
- `RequestIdLayer` ignores a client request id longer than 128 characters or
  containing spaces or control characters. Clients that send such ids no
  longer see them echoed or stamped into `errors[].id`; send a shorter
  visible-ASCII id, or set the id with `tower-http`'s `SetRequestIdLayer`
  outside `RequestIdLayer`.
- With feature `sqlx`, unique and foreign-key violations are now `409` and
  not-null and check violations `422`, where they were `500`. Update clients
  and tests that expected `500`; on create and update queries where a
  foreign-key violation means a missing related resource, call
  `.fk_as_not_found()` (from `SqlxResultExt`) to answer `404`.
- With feature `sqlx`, a Postgres exclusion-constraint violation
  (`ErrorKind::ExclusionViolation` in sqlx 0.9, `Other` in 0.8) is now `409`,
  like a unique violation, where it was `500`. Update clients and tests that
  expected `500`.
- With feature `sqlx`, `sqlx::Error::PoolTimedOut` and `PoolClosed` are now
  `503`, where they were `500`. Update clients, alerts and tests that matched
  `500` for pool exhaustion.
- With feature `validator`, `from_validation_errors` now returns errors for
  nested `#[validate(nested)]` fields that it used to drop, and a schema-level
  error's `source.pointer` is `/data`, not `/data/attributes/__all__`, and a
  raw-identifier field's pointer drops `r#` (`/data/attributes/match`). Update
  clients and tests that match on those pointers.
- Responses through `AcceptLayer` and `JsonApiLayer` now carry
  `Vary: Accept`. Tests that compare the full header set need updating; an
  existing `Vary` is kept.
- With feature `testing`, `assert_json_api_content_type` no longer accepts a
  `Content-Type` that merely starts with `application/vnd.api+json` (such as
  `application/vnd.api+jsonx`).
- Any `ext` URI in a request `Content-Type` that the layer does not advertise
  is now `415`, on `POST` / `PUT` / `PATCH` and on a `DELETE` with a JSON:API
  `Content-Type`. List every extension you accept with `.ext([..])` on
  `JsonApiLayer` or `ContentTypeLayer`.
- A `DELETE` whose `Content-Type` is `application/vnd.api+json` with a
  parameter other than `ext` / `profile` (for example `; charset=utf-8`) is now
  `415`; 0.4 passed it. Send the bare media type, or no `Content-Type` on a
  `DELETE` without a body.
- Atomic Operations servers: advertise the extension with
  `.ext([ATOMIC_EXT_URI])` on `JsonApiLayer` (or on both `AcceptLayer` and
  `ContentTypeLayer`). Without it, core `1.1` answers `406` to
  `Accept: application/vnd.api+json; ext="https://jsonapi.org/ext/atomic"`,
  and http `0.5` answers `415` to the atomic `Content-Type`. The `406` also
  applies to http 0.4 apps once `cargo update` pulls in core `1.1.0`; the same
  `.ext([ATOMIC_EXT_URI])` on `AcceptLayer` / `JsonApiLayer` fixes it there.
  This note repeats the core one on purpose, for http users.
- An unknown include path's `400` now carries `source.parameter: "include"`.
  Update clients and tests that expected no `source`.
- `NormalizeErrorsLayer` now keeps the inner response's non-representation
  headers (`Retry-After`, `Allow`, `WWW-Authenticate`, `X-RateLimit-*`, CSP
  and so on), and a JSON body's string `message` becomes `detail` in place of
  the raw JSON text. A 4xx body over 16 KiB gives no `detail`. Update tests
  that matched the old header set or `detail`.
- `NormalizeErrorsLayer` now treats only `application/vnd.api+json` (any
  case, optionally with parameters) as already JSON:API; a lookalike such as
  `application/vnd.api+jsonx` is rewritten, and an upper-case
  `APPLICATION/VND.API+JSON` error now passes through where 0.4 rewrote it.
  Set the exact media type on responses you want passed through.
  `RequestIdLayer` uses the same rule to decide which error bodies it stamps,
  and leaves an error body over 16 KiB unstamped.
- 5xx responses rewritten by `NormalizeErrorsLayer` no longer carry the inner
  body text as `detail`. Enable `debug-errors` to get it back while debugging,
  and log the inner error in your app instead.
- `links_with_base` and `pagination_links_with_base` no longer double a mount
  prefix: when the path part of `base` is a whole-segment prefix of the request
  path, it is not repeated, so `https://h/api` with `/api/articles` gives
  `https://h/api/articles`. Pass the same base as `resource_self`. A base with
  no path (just scheme and host) gives the same links as before.

## [openapi-0.1.0] — 2026-12-06

The first release of the OpenAPI line. Requires `jsonapi_core` 1.1.

### Added

- `jsonapi_openapi`: a runnable example, `openapi_spec`, that builds an
  OpenAPI 3.1 document for a small API with the crate's document, parameter
  and media helpers and prints it as JSON
  (`cargo run -p jsonapi_openapi --example openapi_spec`; add
  `--features atomic-ops` for the Atomic Operations endpoint).
- New crates `jsonapi_openapi` and `jsonapi_openapi_derive` (OpenAPI release
  line, `0.1.0`): OpenAPI 3.1 generation on utoipa 6. `jsonapi_core` gains no
  utoipa dependency. `jsonapi_openapi::utoipa` re-exports utoipa, so building
  an `OpenApi` needs no separate utoipa dependency; add `utoipa = "6"` only to
  `#[derive(ToSchema)]` on your own attribute types.
- `jsonapi_openapi`: `#[derive(JsonApiSchema)]` (implemented in
  `jsonapi_openapi_derive`, re-exported by `jsonapi_openapi`), with the required
  `#[jsonapi_schema(to_one | to_many)]` attribute on relationship fields.
- `jsonapi_openapi`: document schemas `SingleDocument<T>`,
  `CollectionDocument<T>`, `ToOneDocument<T>`, `ToManyDocument<T>` and
  `ErrorDocument`, plus `AtomicRequestDocument` and `AtomicResponseDocument`
  behind `atomic-ops`; `schema_ref` and `register` (use `register`, not
  utoipa's `schema_from`, which does not pull in referenced schemas).
- `jsonapi_openapi`: query parameter helpers `params::{include, fields, sort,
  filter, page_number, page_offset, page_cursor}`.
- `jsonapi_openapi`: media helpers `JSON_API_MEDIA_TYPE`, `json_api_content`,
  `json_api_response`, `json_api_request_body` and `error_response`, plus
  `ATOMIC_MEDIA_TYPE`, `atomic_request_body` and `atomic_response` behind
  `atomic-ops`. The atomic response is keyed by `ATOMIC_MEDIA_TYPE`, which is
  what `jsonapi_axum`'s `AtomicJsonApiResponse` sends.
- `jsonapi_openapi_derive`: `Option<T>`, `Field<T>` and `Option<Field<T>>`
  attributes are unwrapped to `T` before its schema is taken, and the wrapper
  makes the attribute nullable, so `Option<serde_json::Value>` compiles.
- `jsonapi_openapi_derive`: `#[jsonapi_schema(value_type = Ty)]` on an
  attribute field uses `Ty`'s schema instead of the declared type's, for
  foreign types such as `Uuid` that have no utoipa schema.
- `jsonapi_openapi_derive`: `#[jsonapi_schema(name = "...")]` on the struct
  overrides the component name (and the document names built from it). The
  name must be non-empty ASCII letters, digits, `.`, `-` and `_`.
  `register` overwrites a component of the same name, so use it when two
  resources share a Rust ident. The default name of a raw-identifier struct
  drops `r#`. Avoid the built-in names `JsonApiResource`, `JsonApiError` and
  `JsonApiErrorDocument`: only one component of each name is kept.
- `jsonapi_openapi_derive`: unknown field `#[jsonapi(..)]` keys and generic
  structs are compile errors (``jsonapi_openapi does not recognise
  `#[jsonapi(<key>)]`; upgrade jsonapi_openapi``), and so are enums, tuple
  structs, a duplicate `value_type` or `name`, `value_type` on a relationship
  and `to_one` / `to_many` on an attribute. A derived `schema()` on a type
  whose hand-written `ResourceObject::wire_member` returns `None` for a field
  panics with a message naming the type and field (see the derive's
  `# Panics`).
- `jsonapi_openapi`: `NullableDocument<T>` (component `<T>NullableDocument`),
  a resource document whose `data` is the resource or `null`.
- `jsonapi_openapi`: `SingleDocument<T>`, `CollectionDocument<T>` and
  `NullableDocument<T>` require `T: ToSchema + ResourceType`, so a document of
  a type that is not a JSON:API resource is a compile error.
- `jsonapi_openapi`: every nullable value (an `Option` or `Field` attribute,
  to-one linkage, to-one relationship document data) is
  `anyOf: [<schema>, {"type": "null"}]`, so `null` validates for
  `Option<serde_json::Value>` and `Field<serde_json::Value>`.
- `jsonapi_openapi`: `identifier_schema(target_type: Option<&str>)` and
  `relationship_schema(target_type: Option<&str>, cardinality)`; `None` accepts
  any `type`. The identifier's "`id` or `lid`" rule is an `allOf`/`anyOf`
  schema.
- `jsonapi_openapi`: `AtomicResponseDocument` requires `atomic:results`, and
  describes the optional `links` on each result and the optional top-level
  `jsonapi`, `meta` and `links` that `jsonapi_core::AtomicResponse`
  serializes.
- `jsonapi_openapi`: the page-size parameters (`page[size]`, `page[limit]`)
  have a `default` and no `maximum`, and their description says the server
  clamps the value to `1..=max`; `page[number]` accepts `0` (treated as `1`).
  This matches the runtime, which clamps instead of rejecting.
- `jsonapi_openapi`: tests validate documents that `jsonapi_core` serializes
  against the generated schemas with a JSON Schema validator.
- Showcase example (not a published crate): the backend serves its OpenAPI
  document, built with `jsonapi_openapi`, at `GET /openapi.json`, outside
  `JsonApiLayer`.

## [http-0.4.0] — 2026-11-13

### Changed

- **`jsonapi_http` and `jsonapi_axum` leave the 1.0 line.** Their public API
  exposes pre-1.0 crates (`axum` 0.8, `tower` 0.5, `http-body-util` 0.1, and
  optionally `validator` 0.20 and `sqlx` 0.8), so a stable 1.0 promise would
  force a major bump every time one of those moves. They now version
  independently on 0.x, starting at `0.4.0`, and depend on `jsonapi_core = "1"`.
  The API is unchanged from `1.0.0-rc.2`.
- `jsonapi_axum` docs and examples use the crate-root link helpers
  (`jsonapi_core::resource_self`, `jsonapi_core::relationship_links`) instead
  of the `jsonapi_core::links` module path.

### Upgrading from 1.0.0-rc.x

- Change your requirement from `"1.0.0-rc.2"` to `"0.4"`. Because `0.4.0` sorts
  below `1.0.0-rc.2`, `cargo update` will **not** move you there on its own.
- The `1.0.0-rc.1` and `1.0.0-rc.2` releases of both crates are yanked.

## [1.0.0] — 2026-11-13

First stable release of the core line (`jsonapi_core`, `jsonapi_core_derive`,
`jsonapi_core_validation`). The public API listed in the
[versioning policy](https://github.com/rankitbishnoi/jsonapi_core/blob/main/README.md#what-is-public-api) is now covered by SemVer.

### Added

- The link helpers `collection_self`, `collection_self_links`,
  `resource_self`, `resource_self_links`, `relationship_self`,
  `relationship_related`, and `relationship_links` are re-exported at the
  crate root and are part of the public API. The `jsonapi_core::links` module
  path keeps working but, like every module path, is not covered by SemVer.

- Constructors for the newly sealed types: `PageWindow::new`,
  `CaseConfig::new`, `SortField::new`, `AtomicRequest::new`,
  `AtomicResponse::new` (+ `with_jsonapi` / `with_meta` / `with_links`),
  `AtomicResult::with_data` / `with_meta` / `with_links`,
  `OperationRef::new` (+ `with_relationship`), and
  `OperationTarget::reference` / `OperationTarget::href`.

### Changed

- **Breaking:** `Query`, `SortField`, `CaseConfig`, `PageWindow`,
  `AtomicRequest`, `AtomicResponse`, `AtomicResult`, `OperationTarget`, and
  `OperationRef` are now `#[non_exhaustive]`, so fields can be added in minor
  releases. Struct-literal construction from outside the crate no longer
  compiles; use the constructors above, or `Default` plus field assignment.
  Fields stay public for reading. `Field` and `Relationship<T>` are
  deliberately left exhaustive.
- `#[derive(JsonApi)]` output refers only to crate-root items, and
  `jsonapi_core` now depends on exact versions of `jsonapi_core_derive` and
  `jsonapi_core_validation`.
- `jsonapi_http` and `jsonapi_axum` are no longer versioned with the core
  crates; see the `http-0.4.0` entry above.

### Removed

- **Breaking:** `CursorLinks::build(first, prev, next, last)`, deprecated in
  favour of the fluent `.first()` / `.prev()` / `.next()` / `.last()` /
  `.links()` builder.
- **Breaking:** the public
  `impl From<jsonapi_core_validation::MemberNameKind<'_>> for MemberNameKind`.
  `jsonapi_core_validation` is an implementation detail; use
  `validate_member_name`, which returns `MemberNameKind` directly.

### Upgrading from 1.0.0-rc.2

- Your existing `"1.0.0-rc.2"` requirement already matches `1.0.0`; run
  `cargo update -p jsonapi_core`.
- Replace any `CursorLinks::build(true, prev, next, last)` call with
  `.first().prev(..).next(..).last(..).links()` (set only the links you need).
- Replace struct literals of the sealed types, e.g.
  `AtomicRequest { operations }` → `AtomicRequest::new(operations)`,
  `OperationTarget { r#ref: Some(r), href: None }` →
  `OperationTarget::reference(r)`,
  `SortField { field, descending }` → `SortField::new(field, descending)`.
- Prefer crate-root imports (`jsonapi_core::Resource`) over module paths
  (`jsonapi_core::model::Resource`).

## [1.0.0-rc.2] — 2026-10-19

### Changed

- **Breaking:** `Document::parse`, `Document::from_slice`, and
  `Document::from_value` now accept **partial-include responses**. You can parse
  a `?include=comments` response that compiles the requested comments in
  `included` while other relationships (e.g. `author`) carry linkage to resources
  that were not requested — the recommended parsing path no longer rejects it.
  Previously the pre-pass raised `Error::IncludedRefMissing` whenever a
  primary-data relationship referenced a `(type, id)` absent from a non-empty
  `included` array, which is the inverse of JSON:API's linkage requirement and
  over-fired on ordinary compound documents. The pre-pass now enforces the
  spec's actual **full-linkage** rule instead (see below).

### Added

- `Error::FullLinkageViolation { type, id, location }` — raised by the
  `Document::from_*` pre-pass when a resource in a non-empty `included` array is
  referenced by no resource identifier object anywhere in the document, as
  required for JSON:API compound documents. References are gathered from both the
  primary data's and the included resources' relationship linkage (transitive
  linkage counts), and an included resource identified by `lid` is matched
  against `lid` linkage. `location` points at the offending entry, e.g.
  `"included[3]"`.

### Removed

- **Breaking:** `Error::IncludedRefMissing` — replaced by
  `Error::FullLinkageViolation`. The old variant enforced the inverse of the
  spec's full-linkage rule and rejected valid partial-include responses. Code
  matching on it should match `FullLinkageViolation`, whose `location` names the
  unreferenced `included[N]` entry rather than a primary relationship path.

## [1.0.0-rc.1] — 2026-09-17

First release candidate for the stable `1.0` line. The public API surface
described in the [versioning policy](https://github.com/rankitbishnoi/jsonapi_core/blob/main/README.md#versioning-policy) is now
considered stable; the RC period is for consumer feedback before the final
`1.0.0` tag.

### Added

- **New crate `jsonapi_axum`** — a first-class [axum](https://docs.rs/axum)
  adapter, now published. You can build a JSON:API service with typed extractors
  (`JsonApi<T>` request bodies, `JsonApiQuery` / `JsonApiQueryValidated`,
  `NegotiatedMediaType`, `BaseUrl`), responders (`JsonApiResponse` with
  `201`/`Location`/sparse-fieldset support, `RelationshipResponse`),
  relationship-endpoint extractors (`JsonApiToOne` / `JsonApiToMany`), and a
  complete CRUD surface including PATCH partial updates. Errors funnel through
  `JsonApiError` with `IntoJsonApiError` + `ResultExt::or_json_api` for clean `?`
  in handlers, with optional `validator` (`from_validation_errors`), `anyhow`,
  and `sqlx` conversions. Tower layers cover content negotiation (`JsonApiLayer`),
  error-body normalization (`NormalizeErrorsLayer`, `not_found`), and
  request-id / error-id correlation (`RequestIdLayer`). Self-links and the
  `Location` header build from `BaseUrl`; `pagination_links` assembles
  first/prev/next/last. In-process test helpers ship behind the `testing`
  feature. Feature flags: `validator`, `anyhow`, `sqlx`, `uuid`, `debug-errors`,
  `testing`.
- **New crate `jsonapi_http`** — the framework-agnostic HTTP layer the adapters
  build on, now published. Provides request parsing (`check_content_type`,
  `deserialize_body`, `negotiate`, `parse_query`), response building
  (`json_api_response` / `document_response` and the fallible `try_*` variants),
  error-document mapping (`status_for`, `to_api_error`, `error_response*`, and the
  `with_status` / `ApiErrorExt` / `ApiErrors` builders), content-negotiation tower
  layers (`ContentTypeLayer`, `AcceptLayer`, `JsonApiLayer`), client-id policy
  (`ClientIdPolicy`, `check_client_id`, `check_id_matches`, `id_conflict`),
  compound-document include resolution (`IncludeResolver`, `resolve_includes`),
  and request-id error-id stamping. Depend on it directly to write an adapter for
  another framework.
- **New crate `jsonapi_core_validation`** — shared member-name validation used by
  both `jsonapi_core` (runtime) and `jsonapi_core_derive` (compile time) so the
  two can no longer drift. An implementation detail published as a dependency;
  not intended for direct use.
- You can now build JSON:API responses fallibly: `jsonapi_http::try_json_api_response`,
  `try_json_api_response_filtered`, and `try_document_response` return a
  `Result` instead of panicking when a payload cannot be serialized to JSON
  (e.g. an attribute with non-string map keys). The infallible builders remain,
  now with documented `# Panics` sections pointing at these variants.

- Dynamic `Resource` round-trips are now lossless for relationships:
  relationship-level `links` and `meta` are preserved (previously dropped), and
  relationships carrying only `links`/`meta` with no `data` are retained. A new
  public `ResourceRelationship` type (`data: Option<RelationshipData>`, `links`,
  `meta`, `ResourceRelationship::new(data)`, and its own `Serialize`/`Deserialize`)
  models the untyped relationship object.
- Server-side query parsing: `Query` (`from_pairs` / `from_query_string`) parses
  `sort`, `include`, `fields[type]`, `page[...]`, and `filter[...]`, with
  `SortField` for sort direction. Filter and page stay generic (server-defined
  semantics); repeated `filter[...]` keys accumulate, repeated `page[...]` keys are
  last-wins; unknown parameters are ignored.
- Cursor-pagination profile: `CURSOR_PAGINATION_PROFILE`, `CursorPage` (a typed
  view over the `page` map), and `CursorLinks` (a first/prev/next/last pagination
  link builder that preserves request parameters).
- `DocumentBuilder` — a fluent builder for response documents (`data`/`many`/
  `no_data`, `include`/`include_many` with `(type, id)` de-duplication and
  primary-skip, `link`/`links`/`meta`/`jsonapi`/`profile`/`ext`), plus
  `Document::errors` and `Document::meta_only` constructors.
- New `Error::QueryParse` variant for malformed query parameters.
- `negotiate_accept` now honours HTTP `Accept` quality weights (`q`): the
  highest-weighted acceptable media type wins (ties: an explicit
  `application/vnd.api+json` beats a wildcard, then document order), and `q=0`
  marks a media type as not acceptable.
- `Resource` and `ResourceRelationship` now implement `Default`, so you can
  build them with struct-update syntax (`Resource { r#type: "articles".into(),
  ..Default::default() }`). `ResourceRelationship` is `#[non_exhaustive]`, so
  `Default` is the only way for downstream crates to construct its empty state.
- `Links::insert`, `Links::get_raw` (distinguishes absent / null / present
  entries), and `From<BTreeMap<String, Option<Link>>>` for populating a `Links`
  without touching the inner map.
- `Document::parse` now surfaces a document carrying both `data` and `errors`
  as the typed `Error::Structure` variant instead of an opaque `Error::Json`.
- More common trait impls: `Default` for `Identity`, `ResourceIdentifier`,
  `OperationRef`, and `SortField`; `Clone` for `Registry`; `Eq` for
  `FieldsetConfig`.
- `impl Display for JsonApiMediaType` (the canonical string form;
  `to_header_value` delegates to it).
- `impl From<Links>` and `From<Meta>` for `ResourceRelationship`.
- `Cardinality` enum (`ToOne` / `ToMany`), exported at the crate root.
- **Ergonomic linkage constructors** — build identifiers and relationships without
  struct literals: `ResourceIdentifier::new(type, id)` / `::with_lid(type, lid)` /
  `::many(type, ids)`, and `Relationship::to_one(rid)` / `to_one_id(type, id)` /
  `to_one_null()` / `to_many(rids)`. Read a to-one's id with
  `ResourceRelationship::single_id` and a required identifier with
  `ResourceIdentifier::require_id`.
- **Relationship target inference in the derive** — a new `ResourceType` trait
  (auto-implemented by `#[derive(JsonApi)]`, exposing `TYPE`) lets a bare
  `#[jsonapi(relationship)] author: Relationship<AuthorResource>` infer its JSON:API
  type from the target, so you no longer repeat `#[jsonapi(relationship, type = "…")]`.
- `jsonapi_axum::pagination_links_with_base` — a pagination link builder that uses a
  configured base URL, so the `self` link and `first`/`prev`/`next`/`last` all agree
  on host (e.g. behind a reverse proxy) instead of reconstructing it from the
  incoming request URI.
- **Atomic Operations responder for axum**: `AtomicJsonApiResponse`, behind a new
  `atomic-ops` feature on `jsonapi_axum`, serializes an `atomic:results` document.
- `JsonApiError::unprocessable(detail)` and
  `JsonApiError::unprocessable_with_pointer(pointer, detail)` shorthands for the
  common `422` cases (the latter also sets `source.pointer`).
- `Error::LidNotAllowed { r#type, lid }` — a client-facing error that names the
  offending reference when a relationship supplies a client `lid` where a
  server-assigned `id` is required (maps to `400`).
- **New end-to-end example — a JSON:API showcase** (`examples/`). Run a complete
  axum + SQLite JSON:API server together with a Leptos (WASM) single-page app that
  drives every endpoint over real cross-origin HTTP, with a live, self-captured
  inspector showing the exact `application/vnd.api+json` request/response for each
  action — all three pagination strategies, compound documents, sparse fieldsets,
  sort/filter, `Field<T>` PATCH, relationship endpoints, the error model, and atomic
  operations (with `lid` references). See `examples/README.md` to run it locally.

### Changed

- `jsonapi_http` and `jsonapi_axum` now share the workspace version and are
  released in lockstep with the other crates (both realign from `0.2.0` to the
  current workspace version).
- The `jsonapi_axum` responder (`JsonApiResponse`) now returns a JSON:API `500`
  error document instead of panicking when a response payload cannot be
  serialized to JSON. The raw serializer message is only included when the
  `debug-errors` feature is enabled.
- Member-name validation is now shared between `jsonapi_core` and
  `jsonapi_core_derive` through a new internal `jsonapi_core_validation` crate,
  so compile-time (derive) and runtime validation can no longer drift. This is
  an internal restructure with no behavior change for consumers.
- **Breaking:** `ResourceObject::type_info()` is now a required trait method. It
  previously had a default body that panicked at runtime; a missing
  implementation is now a compile error. Code using `#[derive(JsonApi)]` is
  unaffected — the macro generates it. Manual `ResourceObject` implementations
  must add `type_info()`.
- **Breaking:** `Resource.relationships` is now
  `BTreeMap<String, ResourceRelationship>` instead of
  `BTreeMap<String, RelationshipData>`. Access linkage via the `.data` field
  (e.g. `resource.relationships["author"].data`). An empty `{}` relationship
  object is now rejected on deserialize (JSON:API requires at least one of
  `data`, `links`, or `meta`).
- **Breaking:** `negotiate_accept` now returns the *chosen* `Accept` entry's
  requested `ext`/`profile` intersected with the server's capabilities, rather
  than the server's full capabilities on any match. A bare
  `application/vnd.api+json` request or a wildcard yields a plain response
  (empty `ext`/`profile`). Servers that relied on the old behaviour to advertise
  extensions must request them explicitly.
- **Breaking:** `Document::from_str` is renamed to `Document::parse`. The old
  name shadowed `std::str::FromStr::from_str`; `parse` is unambiguous. Update
  `Document::<T>::from_str(s)` call sites to `Document::<T>::parse(s)`.
- **Breaking:** `Document::as_single` / `as_many` are renamed to `try_as_single`
  / `try_as_many`. They return `Result`, so the `as_` prefix violated the Rust
  API guideline that `as_` accessors are infallible. The consuming
  `into_single` / `into_many` accessors are unchanged.
- **Breaking:** the inner `BTreeMap` of `Links` is now private. Use
  `Links::insert`, `Links::get_raw`, the other inherent accessors, or
  `Links::from(map)` instead of `links.0`.
- **Breaking:** `JsonApiMediaType` is now `#[non_exhaustive]`. Construct it via
  `validate_content_type` / `negotiate_accept` rather than a struct literal.
- **Breaking:** `JsonApiObject` and `ResolveConfig` are now `#[non_exhaustive]`.
  Build them via `Default` / the provided setters rather than a struct literal,
  and add a wildcard arm when exhaustively matching.
- **Breaking:** `Error::RelationshipCardinalityMismatch`'s `expected` field is
  now a typed `Cardinality` enum instead of `&'static str`. Match on
  `Cardinality::ToOne` / `Cardinality::ToMany` instead of the string literals.
- Client-origin error variants now map to `4xx` instead of `500`:
  `Error::NullRelationship` → `422` and `Error::LidNotIndexed` → `400`, so malformed
  client input surfaces as a client error rather than a server error.

### Deprecated

- `CursorLinks::build(...)` is deprecated in favour of the fluent
  `CursorLinks::first()/.prev()/.next()/.last()` setters + `.links()`, which read
  more clearly at the call site and are harder to pass positional booleans to wrong.

### Performance

- Fewer allocations on the serde hot paths: the `Document` deserializer now
  consumes the attributes map instead of cloning each field, and the parse
  pre-pass, registry resolution, and media-type parsing were reworked to avoid
  intermediate allocations. No behavioral change.

## [0.3.0] — 2026-09-13

### Added

- `Resource::from_typed(T)` now facilitates deriving a `Resource` from a typed `ResourceObject`.

### Changed

- **Breaking:** the JSON:API `type` member is now exposed as the raw-identifier
  field `r#type` instead of `type_` on `Resource`, `ResourceIdentifier`,
  `LinkObject`, `ErrorLinks`, and `OperationRef`, as well as on the
  `Error::RegistryLookup` and `Error::IncludedRefMissing` variants. Update field
  access and struct-literal construction from `type_` to `r#type`. The JSON wire
  format is unchanged.

## [0.2.1] — 2026-04-25

Additive consumer-DX release. All changes are source-compatible with 0.2.0;
new API is additive and gated behind `#[non_exhaustive]` extension points.

### Added

- **`Document` accessors** removing the
  `match Document::Data { data: PrimaryData::Single(p), .. } => Ok(*p)`
  boilerplate at every consumer call site:
  - `Document::into_single` / `into_many` / `into_meta` — consuming.
  - `Document::as_single` / `as_many` / `primary` / `included` — borrowing.
  Errors surface as a new `Error::UnexpectedDocumentShape { expected, found }`
  variant so consumers can map shape mismatches to the right HTTP status
  (e.g. 422 vs 502).
- New `Error::UnexpectedDocumentShape` variant.
- **`Links` inherent helpers** so consumers no longer reach into the public
  `.0` field:
  - `Links::contains(rel)` — key presence (counts `null` entries).
  - `Links::get(rel) -> Option<&Link>` — flattens "absent" and "present-but-null"
    into `None`; use `links.0.get(rel)` if you need to distinguish them.
  - `Links::iter()` — `(name, &Link)` pairs, skipping `null` values.
  - `Links::keys()`, `Links::len()`, `Links::is_empty()`, `Links::new()`.
  - `Links` now also derives `Default`.
- **`HasLinks` / `HasMeta` accessor traits** auto-implemented by the derive
  macro when `#[jsonapi(links)]` / `#[jsonapi(meta)]` fields are present.
  Resources without those fields do not implement the traits — the absence
  is part of the type's contract (verified via a compile-fail test). The
  dynamic `Resource` fallback also implements both. Consumers no longer hand-roll
  per-resource accessor traits to bound generic code on resource-level
  metadata.
- **`Relationship::single_id`** — type-checked to-one access. Returns the
  server-assigned id, or one of `Error::NullRelationship`,
  `Error::LidNotIndexed`, or `Error::RelationshipCardinalityMismatch` when
  the relationship cannot deliver a single server id.
- **Typed parse errors** via new `Document::from_str` / `from_slice` /
  `from_value` constructors that run a structural pre-pass before delegating
  to the existing `Deserialize` impl. Replaces opaque `serde_json::Error`
  text with four new structured variants:
  - `Error::TypeMismatch { expected, got, location }` — the wire-side
    `data.type` (or any `data[i].type`) does not match the type declared on
    the Rust resource.
  - `Error::MalformedRelationship { name, location, reason }` — a
    relationship object is structurally invalid (non-object value, or `data`
    that is not null/object/array).
  - `Error::MissingAttribute { resource_type, attribute, location }` — a
    non-`Option`, non-`Vec` attribute on the consumer's struct is absent
    from the wire `attributes` block on the primary resource.
  - `Error::IncludedRefMissing { name, type_, id, location }` — a
    primary-resource relationship references a `(type, id)` pair not present
    in the wire `included` array. Intentionally primary-data-only —
    references inside an included resource are not validated, because
    partial-include APIs routinely return compound documents whose included
    resources reference other resources the consumer did not request.
    Skipped silently when `included` is absent or empty, and for `lid`-only
    references (atomic-ops resolves those at request execution time).
  Consumers can map these to specific HTTP statuses (e.g. 502 for upstream
  type drift, 422 for required-attribute mismatches) instead of
  one-size-fits-all parse errors. The pre-pass is a no-op for
  `Document<Resource>` on the type and required-attribute checks (open-set
  primary type); the relationship walk and `IncludedRefMissing` check still
  run.
- **`TypeInfo::required_attribute_names`** — new `&'static [&'static str]`
  field on `TypeInfo`, populated automatically by the derive (filter:
  attribute fields that are neither `Option` nor `Vec`). Backed by a new
  `TypeInfo::with_required_attributes(...)` builder method so manual
  `TypeInfo::new(...)` callers stay source-compatible.

### Packaging

- Published tarball trimmed: `jsonapi_core` now excludes `tests/**`
  (76 → 37 files). Test sources remain in the source repo for local and CI
  builds; only the registry artefact is leaner.
- `docs.rs` is configured to build both crates with `--all-features` so
  `atomic-ops` items are visible on the rendered documentation.
- `documentation` URL set on both crates' `[package]` metadata.

## [0.2.0] — 2026-04-24

The first DX-focused release. Bundles five derive and model improvements
surfaced during a real-world Drupal integration.

### Added

- **`Document<P, I = Resource>`** — `Document` is now generic over the primary
  type `P` *and* the included type `I`. The default `I = Resource` keeps the
  `included` array open-set, which matches real-world compound documents
  (heterogeneous authors, comments, tags). Existing `Document<Resource>` and
  `Document<Article>` call sites are unaffected because of the default.
- **`Relationship<T>` helpers** — `identifiers()`, `ids()`, `first_id()`,
  `first_id_or_lid()`. Consumers no longer need to `match` on the
  `#[non_exhaustive]` `RelationshipData` variants for common cases.
- **`Identity` accessors** — `as_id()` and `as_lid()` returning `Option<&str>`
  so consumers don't pattern-match on `#[non_exhaustive]` `Identity`.
- Pinning regression tests in `m3_derive.rs` covering null-tolerant Option
  attributes, sharper field-naming errors, and the
  `Vec<Relationship<T>>` array-of-wrappers shape (~400 lines).

### Changed

- **Derive: `Option<T>` attribute fields now accept wire `null`.** Previously
  errored with `invalid type: null, expected a string`. Pass-through semantics
  for `Option<serde_json::Value>` and `Option<Option<T>>` are preserved.
- **Derive: deserialization errors now name the offending wire field.** Errors
  surface as `field "foo": <inner error>` instead of bare serde messages.
- **`Document::deserialize` locates type mismatches.** Errors are now prefixed
  `in primary data: ...` or `in included[N]: ...` so the failing position is
  explicit.

### Fixed

- `docs/relationships.md` — corrected to reflect that `Vec<Relationship<T>>`
  parses the non-standard array-of-wrappers shape, not JSON:API to-many.

### Notes

This release does not break source compatibility for the supported call sites
documented through 0.1.x (typed `Document<T>` and dynamic `Document<Resource>`).
The added type parameter on `Document` is defaulted, so existing `Document<T>`
declarations continue to compile without changes.

## [0.1.2] — 2026-04-16

### Fixed

- Republished `jsonapi_core` and `jsonapi_core_derive` with `README` files
  attached to each crate's crates.io landing page (`readme = "../README.md"` in
  `[package]`).
- Pinned `jsonapi_core_derive` dependency from `jsonapi_core` to an exact
  version to prevent crates.io publish skew.

## [0.1.1] — 2026-04-16

### Added

- CI and release GitHub workflows (`ci.yml`, `release.yml`) for automated
  testing and crate publication.
- Comprehensive documentation suite under `docs/` (mdBook layout):
  introduction, defining resources, documents, relationships, registry +
  resolver, query builder, sparse fieldsets, content negotiation, atomic
  operations, error handling, member name validation, and a cookbook.
- Crate-level rustdoc tutorial with doctests in `lib.rs`.
- Field-level and item-level rustdoc on every public type and method
  (`#![warn(missing_docs)]`).
- Six runnable examples under `jsonapi_core/examples/`: `basic_serialize`,
  `basic_deserialize`, `dynamic_resource`, `query_builder`,
  `content_negotiation`, `atomic_operations`.

### Changed

- Examples and tests now compile conditionally on the `derive` feature, so a
  `--no-default-features` build succeeds.
- **MSRV bumped from 1.85 to 1.88** (CI and `Cargo.toml` `rust-version`).
- Replaced internal `HashMap` usage with `BTreeMap` in serialization paths for
  deterministic output ordering.
- `pub use model::*` replaced with explicit re-exports at the crate root.
- Atomic operations: `validate_lid_refs` returns structured `Error` variants
  instead of strings.

### Added (atomic operations extension)

- `atomic-ops` feature flag and `atomic` module implementing the JSON:API 1.1
  Atomic Operations extension: `AtomicRequest`, `AtomicResponse`,
  `AtomicResult`, `AtomicOperation`, `OperationTarget`, `OperationRef`,
  `validate_lid_refs`, `ATOMIC_EXT_URI`.
- Integration tests covering spec parity and `lid` cross-references.

### Added (sparse fieldsets + include paths)

- `TypeRegistry` and `TypeInfo` for static type metadata.
- `validate_include_paths()` walks the relationship graph.
- `FieldsetConfig` builder.
- `SparseSerializer<T>` for typed sparse fieldset filtering.
- `sparse_filter()` for dynamic `Value`-based fieldset filtering.

### Added (resolver)

- `Registry::resolve()` — kitsu-core-style flattened output with cycle
  detection, configurable `max_depth` via `ResolveConfig`.
- `Registry::get_all()` — type-only lookup, deserialization-skip on shape
  mismatch.

### Added (Rust-standards quality sweep)

- `#[non_exhaustive]` on every public enum.
- `#[must_use]` on builders and lookup methods.
- `Hash` derive on `Identity` for use in `HashSet` / `HashMap`.
- `Debug` / `Clone` / `Default` derives across model types where appropriate.
- Compile-fail tests covering invalid derive usage.

### Fixed

- `derive`: duplicate-field errors now point at the offending field span.
- `derive`: rejects conflicting field annotations (e.g. `id` + `relationship`).
- `derive`: surfaces deserialization errors for present-but-malformed `Vec` fields.
- `derive`: rejects `#[jsonapi(type = "...")]` on non-relationship fields.
- `Resource::serialize` propagates serde errors instead of panicking.
- `Registry::from_included` skips entries without `id` instead of panicking.
- `media_type::to_header_value` escapes quotes for round-trip correctness.
- `m4` resolver: root resource added to the ancestor set so back-references
  are correctly detected as cycles.

### Performance

- `member_name` validation: replaced `Vec<char>` allocation with iterator pass.
- `resolve_identifier`: removed unnecessary `Value` clone.
- `ResourceIdentifier::serialize`: borrowing repr to avoid clones.

## [0.1.0] — 2026-04-15

Initial release.

### Added

- Full type model for JSON:API v1.1: `Document`, `Resource`,
  `ResourceIdentifier`, `Relationship`, `RelationshipData`, `Link`, `Links`,
  `LinkObject`, `Hreflang`, `ApiError`, `ErrorSource`, `ErrorLinks`,
  `JsonApiObject`, `Meta`, `Identity`.
- Custom `Serialize` / `Deserialize` impls covering the JSON:API envelope
  format (mutually exclusive `data` / `errors`, meta-only documents, null
  primary data, to-one / to-many relationships).
- `#[derive(JsonApi)]` proc-macro generating `ResourceObject`, `Serialize`,
  and `Deserialize` impls. Field-level attributes: `id`, `lid`, `relationship`,
  `meta`, `links`, `rename`, `skip`. Struct-level attributes: `type`, `case`.
- Fuzzy deserialization aliases: camelCase, snake_case, kebab-case,
  PascalCase variants of every field name accepted on input.
- Compile-time validation of `type` strings and `rename` values per JSON:API
  member-name rules.
- `Registry` for typed lookup of `included` resources with `get`, `get_many`,
  `get_by_id`.
- `QueryBuilder` for JSON:API-aware query strings with bracket encoding and
  RFC 3986 percent-encoding.
- Content negotiation: `validate_content_type`, `negotiate_accept`,
  `JsonApiMediaType`, including `ext` and `profile` parameter handling.
- Member name validation per JSON:API 1.1 rules: `validate_member_name`,
  `MemberNameKind` (with `AtMember` for namespaced members).
- `Error` enum with structured variants for registry, member-name, media-type,
  document-structure, and include-path failures.

[Unreleased]: https://github.com/rankitbishnoi/jsonapi_core/compare/v1.1.0...HEAD
[http-Unreleased]: https://github.com/rankitbishnoi/jsonapi_core/compare/http-v0.5.0...HEAD
[openapi-Unreleased]: https://github.com/rankitbishnoi/jsonapi_core/compare/openapi-v0.1.0...HEAD
[1.1.0]: https://github.com/rankitbishnoi/jsonapi_core/compare/v1.0.0...v1.1.0
[http-0.5.0]: https://github.com/rankitbishnoi/jsonapi_core/compare/http-v0.4.0...http-v0.5.0
[openapi-0.1.0]: https://github.com/rankitbishnoi/jsonapi_core/tree/openapi-v0.1.0
[http-0.4.0]: https://github.com/rankitbishnoi/jsonapi_core/compare/v1.0.0-rc.2...http-v0.4.0
[1.0.0]: https://github.com/rankitbishnoi/jsonapi_core/compare/v1.0.0-rc.2...v1.0.0
[1.0.0-rc.2]: https://github.com/rankitbishnoi/jsonapi_core/compare/v1.0.0-rc.1...v1.0.0-rc.2
[1.0.0-rc.1]: https://github.com/rankitbishnoi/jsonapi_core/compare/v0.3.0...v1.0.0-rc.1
[0.3.0]: https://github.com/rankitbishnoi/jsonapi_core/compare/v0.2.1...v0.3.0
[0.2.1]: https://github.com/rankitbishnoi/jsonapi_core/compare/v0.2.0...v0.2.1
[0.2.0]: https://github.com/rankitbishnoi/jsonapi_core/compare/v0.1.2...v0.2.0
[0.1.2]: https://github.com/rankitbishnoi/jsonapi_core/compare/v0.1.1...v0.1.2
[0.1.1]: https://github.com/rankitbishnoi/jsonapi_core/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/rankitbishnoi/jsonapi_core/commit/b47dd17
