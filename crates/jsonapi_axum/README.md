# jsonapi_axum

[axum](https://docs.rs/axum) adapter for [`jsonapi_core`](https://docs.rs/jsonapi_core) —
build [JSON:API v1.1](https://jsonapi.org/format/) servers in Rust with typed extractors,
responders, and content-negotiation middleware.

It is a **thin binding**: all JSON:API logic lives in the framework-agnostic
[`jsonapi_http`](https://docs.rs/jsonapi_http) crate, and `jsonapi_axum` only provides
axum's `FromRequest` / `FromRequestParts` / `IntoResponse` glue. The same building blocks
can back adapters for other frameworks.

## What you get

| Type | Role |
|------|------|
| `JsonApi<T>` | Extract and deserialize a typed request document (`415` / `400` / `409` / `422` on failure, with `source.pointer`). The `415` for an `ext` the server does not support needs `JsonApiLayer` or `ContentTypeLayer`; see [Content negotiation](#content-negotiation). |
| `JsonApiQuery` | Parse `sort` / `page` / `filter` / `fields` / `include` into a typed `Query`. Needs no application state. |
| `JsonApiQueryValidated<T>` | Like `JsonApiQuery`, but also validates `include` paths against a `TypeRegistry` from state, or one you pass to `from_query`. Opt-in. |
| `JsonApiResponse<P, I>` | An `IntoResponse` that serializes a document with the JSON:API media type. Supports custom status and `ext`/`profile`. |
| `JsonApiError` | The shared rejection + error responder — every failure renders as a spec-shaped error document. Also a `std::error::Error`, so it can pass through other error types. |
| `ContentTypeLayer` / `AcceptLayer` / `JsonApiLayer` | tower layers that enforce `Content-Type` (415) and `Accept` (406) for a whole router, add `Vary: Accept` (the two that negotiate `Accept`), allowlist custom query parameters, and (opt in) reject unknown query parameters (400) and stamp negotiated profiles. |
| `IncludeLimitLayer` | tower layer that rejects an `include` with more than 20 paths or a path deeper than 3 (both configurable) with a `400` before any handler runs. |
| `PageNumberParams` / `OffsetParams` / `CursorParams` | Pagination extractors with a per-route default and max page size (`<DEFAULT, MAX>`) and link builders. |
| `JsonApiValidated<T>` | `JsonApi<T>` plus `validator::Validate`, aggregated into one `422` (feature `validator`). |
| `JsonApiToOne` / `JsonApiToMany` | Relationship-endpoint extractors; `id_of` / `ids_of` check the linkage `type` (409 on mismatch). |
| `JsonApiAtomic` | Extract an Atomic Operations request (`415` unless the atomic `ext` is the only `ext` present, `400` at `/atomic:operations/{i}`, `413` past 100 operations; `JsonApiAtomic<N>` sets the cap per route); pair with `JsonApiError::at_operation` and `LidMap` (feature `atomic-ops`). |
| `testing::ConformanceCheck` | One-call JSON:API conformance probes against a `Router` (feature `testing`). |

## Install

```toml
[dependencies]
jsonapi_axum = "0.5"
# Required to derive JsonApi on your resource types (the derive macro expands to
# ::jsonapi_core paths, so the crate must be a direct dependency):
jsonapi_core = "1.1"
axum = "0.8"
```

The most-used `jsonapi_core` runtime types (`Document`, `DocumentBuilder`, `Query`,
`TypeRegistry`, `ApiError`, `Resource`, `Relationship`, `JsonApiMediaType`, cursor-pagination
helpers) are **re-exported** from `jsonapi_axum`, so handler code can import from one crate.
The whole crate is also available as `jsonapi_axum::jsonapi_core`.

## Quick start

```rust,no_run
use axum::routing::get;
use axum::Router;
use jsonapi_axum::{DocumentBuilder, JsonApi, JsonApiLayer, JsonApiResponse};

#[derive(Clone, jsonapi_core::JsonApi)]
#[jsonapi(type = "articles")]
struct Article {
    #[jsonapi(id)]
    id: String,
    title: String,
}

// POST /articles — deserialize a typed JSON:API document from the request body.
async fn create(JsonApi(document): JsonApi<Article>) -> JsonApiResponse<Article> {
    let article = document.into_single().expect("single resource");
    JsonApiResponse::new(DocumentBuilder::single(article).build())
}

#[tokio::main]
async fn main() {
    let app: Router = Router::new()
        .route("/articles", get(|| async { "…" }).post(create))
        // One layer enforces JSON:API content negotiation for the whole API:
        // 415 for a bad request Content-Type, 406 for an unacceptable Accept.
        .layer(JsonApiLayer::new());

    let listener = tokio::net::TcpListener::bind("127.0.0.1:3000").await.unwrap();
    axum::serve(listener, app).await.unwrap();
}
```

A complete, runnable CRUD server (list / get / create / update / delete with an in-memory
store) lives in [`examples/crud_server.rs`](https://github.com/rankitbishnoi/jsonapi_core/blob/http-v0.5.0/jsonapi_axum/examples/crud_server.rs):

```sh
cargo run -p jsonapi_axum --example crud_server
```

## Content negotiation

`ContentTypeLayer` / `JsonApiLayer` enforce `Content-Type` on `POST` / `PUT` / `PATCH`, and on
a `DELETE` whose `Content-Type` is `application/vnd.api+json` (with any parameters). Such a
`DELETE` gets the full check, so an unadvertised `ext` or a parameter other than `ext` /
`profile` is a `415`. A `GET`, or a `DELETE` with no `Content-Type` or a non-JSON:API one, is
never rejected with a `415`. `AcceptLayer` / `JsonApiLayer` negotiate the `Accept` header (returning `406` when
nothing is acceptable) and store the negotiated `JsonApiMediaType` in the request
extensions. A handler that wants the response `Content-Type` to carry negotiated
`ext`/`profile` reads it (e.g. `axum::Extension<JsonApiMediaType>`) and passes it to
`JsonApiResponse::media_type` — a responder's `IntoResponse` cannot see the request, so it
cannot apply it automatically.

`ContentTypeLayer` / `JsonApiLayer` also answer `415` to a `Content-Type` whose `ext` URI the
server did not advertise with `.ext([..])`; a router with `JsonApiAtomic` needs
`JsonApiLayer::new().ext([ATOMIC_EXT_URI])`. The extractors keep the plain
content-type check: `JsonApi<T>`, `JsonApiValidated<T>`, `JsonApiToOne` and `JsonApiToMany`
accept any `ext`, because they do not know which extensions the server supports. Without
one of these layers a request naming an unsupported `ext` is not rejected, so mount
`JsonApiLayer` (or `ContentTypeLayer`) for the `415` JSON:API 1.1 requires.

The extractors check `Content-Type` before query parameter names, so `application/json`
with an unknown query parameter is a `415`, but only when no `JsonApiQuery`,
`JsonApiQueryValidated` or pagination extractor runs earlier in the same handler. axum runs
those first and they answer `400`. The guard layers give the `415` whatever the handler
extracts.

`AcceptLayer` and `JsonApiLayer` add `Vary: Accept` to every response
(`ContentTypeLayer` does not negotiate `Accept`, so it does not). Stamping the
negotiated `profile` onto the response `Content-Type` is opt in
(`.stamp_negotiated_profiles()`); enable it only when every route under the layer
applies the profiles it advertises, because non-explicit responses (including
error documents) are stamped too.

## Query parameters

Every JSON:API extractor rejects an unknown all-lowercase query parameter with a `400`
(`source.parameter`), as the spec requires. Allow custom names with
`allow_query_params(["q"])` on any of the three guard layers (`JsonApiLayer`,
`ContentTypeLayer`, `AcceptLayer`); in a handler without an extractor, call
`jsonapi_axum::check_query_param_names(&uri, &["q"])`. Names containing anything other
than `a`-`z` (`fooBar`, `foo_bar`) pass when they are valid JSON:API member names; others
(`_`, `-x`) are a `400` unless allowlisted. A bare `page`, `filter` or `fields`, or a `sort`
/ `include` with brackets, is a `400` too; list the bare name to accept it, and read its
value from the request `Uri` (core does not parse a bare `page` / `filter`). Each `[...]`
group must be empty or a valid member name, except inside `filter[...]`, where any key
(`filter[author.name]`) passes and the app validates it with `check_filter_keys`.

Each layer merges its list into any allowlist already on the request, so an outer
`axum::Extension(jsonapi_axum::AllowedQueryParams(vec!["q".into()]))` or a route-level
layer also works. The layers do not reject unknown parameters themselves unless you opt
in with `.reject_unknown_query_params()`, which covers every route under the layer; with
that on, list a name allowed by an inner layer on the enforcing layer too.

## Pagination extractors

```rust,ignore
async fn list(page: PageNumberParams<25, 50>) -> JsonApiResponse<Article> {
    let window = page.window(); // number, limit, offset — clamped to 1..=50
    let (rows, total) = store.page(window.offset, window.limit).await;
    JsonApiResponse::new(DocumentBuilder::collection(rows).links(page.links(Some(total))).build())
}
```

`OffsetParams` is the same for `page[offset]` / `page[limit]`; `CursorParams` exposes
`page()` / `size()` and `links(next, prev)`.

## Validating includes

`JsonApiQueryValidated<T>` validates `include` paths against a `TypeRegistry`, rooted at
`T`'s resource type. Provide the registry through state as `Arc<TypeRegistry>` (via axum's
`FromRef`):

```rust,ignore
async fn list(query: JsonApiQueryValidated<Article>) -> JsonApiResponse<Article> {
    // `query.query` is parsed and its include paths are known-valid for `articles`.
    # unimplemented!()
}

// Router::new().route("/articles", get(list)).with_state(Arc::new(registry))
//
// Without state: JsonApiQueryValidated::<Article>::from_query(query, &registry)
```

Apps that don't need include validation use `JsonApiQuery`, which requires no state.

## Compound documents / includes

`resolve_includes` assembles the deduped `included` array of a compound document from the
requested `include` paths. You implement `IncludeResolver` — a **batch loader keyed by
identity** — and the library walks the linkage (including transitive paths like
`comments.author`), dedups by `(type, id)`, and calls your loader **once per type per level**
(no N+1). It never touches a datastore and never applies sort/filter/page — fetching and
those concerns stay yours.

```rust,ignore
use std::future::Future;
use jsonapi_axum::{resolve_includes, IncludeResolver, DocumentBuilder, JsonApiResponse};
use jsonapi_core::Resource;

struct Store { /* your data */ }

impl IncludeResolver for Store {
    type Error = MyError; // mapped to JsonApiError at the edge (see below)

    fn load(&self, type_name: &str, ids: &[String])
        -> impl Future<Output = Result<Vec<Resource>, Self::Error>> + Send
    {
        // Fetch the resources of `type_name` with these ids and return them as
        // dynamic `Resource`s (e.g. via `Resource::from_typed`).
        # unimplemented!()
    }
}

async fn list(State(store): State<Store>, JsonApiQuery(query): JsonApiQuery)
    -> Result<impl IntoResponse, JsonApiError>
{
    let primary: Vec<Resource> = /* your primaries as dynamic resources */;
    let paths: Vec<&str> = query.include.iter().map(String::as_str).collect();
    let included = resolve_includes(&primary, &paths, &store).await.or_json_api()?;
    let doc = DocumentBuilder::collection(primary).include_many(included).build();
    Ok(JsonApiResponse::new(doc))
}
```

`IncludeResolver::Error` is your own type, not `JsonApiError` (the resolver lives in the
framework-agnostic `jsonapi_http`); map it at the handler edge with `.or_json_api()` (see
[Mapping domain errors](#mapping-domain-errors-with-)). `fields[type]` filtering of included
resources happens later at serialization (`JsonApiResponse::fields`), so the two compose.

Instead of a hand-written resolver, `IncludeLoaders` builds one from a closure per resource
type. Build it once, keep it in app state behind an `Arc`; a type with no loader yields no
resources:

```rust,ignore
let loaders = IncludeLoaders::<AppError>::new()
    .on::<AuthorResource, _, _>(move |ids| async move { /* fetch authors by ids */ todo!() });
let included = resolve_includes(&primary, &paths, &loaders).await?;
```

See `examples/compound_document.rs` for a runnable server.

## Errors

Every error a handler returns is a `JsonApiError`, which renders as a JSON:API error
document. Build one-off errors fluently with `with_status` + the `ApiErrorExt` setters, or
use the convenience constructors (`not_found`, `forbidden`, `conflict`, `internal`):

```rust,ignore
use jsonapi_axum::{with_status, ApiErrorExt, JsonApiError};
use http::StatusCode;

let err = JsonApiError::from_api_error(
    with_status(StatusCode::UNPROCESSABLE_ENTITY)
        .pointer("/data/attributes/title")
        .detail("must not be empty"),
);
```

`internal(detail)` returns a `500` whose body never echoes the raw `detail` (so internal
messages don't leak); log the raw text in your app. Enable the `debug-errors` feature to
include it in the response for local debugging.

### Mapping domain errors with `?`

Implement `IntoJsonApiError` for your own error type and use `.or_json_api()` so `?` stays
clean in handlers:

```rust,ignore
use jsonapi_axum::{IntoJsonApiError, JsonApiError, ResultExt};

struct NotAuthorized;
impl IntoJsonApiError for NotAuthorized {
    fn into_json_api_error(self) -> JsonApiError {
        JsonApiError::forbidden("not your resource")
    }
}

async fn handler() -> Result<(), JsonApiError> {
    authorize().or_json_api()?; // NotAuthorized -> 403 JSON:API document
    Ok(())
}
# fn authorize() -> Result<(), NotAuthorized> { Ok(()) }
```

There is deliberately **no** blanket `From<E: IntoJsonApiError>` impl — it would collide with
the concrete `From<jsonapi_core::Error>` impl under coherence. Use `.or_json_api()` /
`.into_json_api_error()` instead.

### Aggregating field errors

Collect one error per invalid attribute into an `ApiErrors` accumulator; converting it to a
`JsonApiError` yields a single document with one member per problem (the shared status
becomes the top-level HTTP status):

```rust,ignore
use jsonapi_axum::{with_status, ApiErrorExt, ApiErrors, JsonApiError};
use http::StatusCode;

let mut errors = ApiErrors::new();
let unprocessable = StatusCode::UNPROCESSABLE_ENTITY;
errors.push(with_status(unprocessable).pointer("/data/attributes/title").detail("required"));
errors.push(with_status(unprocessable).pointer("/data/attributes/body").detail("required"));
let response: JsonApiError = errors.into(); // one 422 document, two members
```

### Framework-generated errors

`NormalizeErrorsLayer` rewrites any `>= 400` response whose `Content-Type` is not exactly
`application/vnd.api+json` (parameters allowed) into a JSON:API error document with the same
status, and `not_found` is a `Router::fallback` that answers `404` as one.

- It keeps the inner headers (`Retry-After`, `Allow`, `WWW-Authenticate`, `X-RateLimit-*`,
  `Content-Security-Policy`, `Content-Security-Policy-Report-Only`, and `Content-Range` on a
  `416`) and drops the ones that
  describe the old body: other `Content-*` headers, `Transfer-Encoding`, `ETag`, `Last-Modified`.
- On a 4xx it reads at most 16 KiB of the body. A JSON object's non-blank string `message`
  becomes `detail`; any other body becomes its trimmed text. A body over 16 KiB, a stream
  error, or an empty or non-UTF-8 body gives no `detail`.
- On a 5xx it does not read the body and sets no `detail`, unless the `debug-errors` feature
  is on.
- It has no timer. Add `tower_http::timeout::TimeoutLayer` outside (after, in `.layer` order)
  `NormalizeErrorsLayer`, so the timeout covers the body read; or use `ResponseBodyTimeoutLayer`.
  The timeout's own `408` has an empty, non-JSON:API body; add a second `NormalizeErrorsLayer`
  outside the timeout to shape it too.

### Correlation / request ids

`RequestIdLayer` makes every error response traceable: it resolves a correlation id, echoes it
as an `x-request-id` response header, and stamps it onto each `errors[].id` of a JSON:API error
document (never overwriting an id a handler already set). Only JSON:API error responses
(`>= 400` with an `application/vnd.api+json` `Content-Type`) are buffered and stamped, and
only up to 16 KiB; a larger or failing error body passes through unstamped. Success responses
pass through untouched.

Don't reinvent id generation — compose with `tower-http`'s `SetRequestIdLayer` (which mints /
propagates `x-request-id`). Install `RequestIdLayer` **outermost** relative to
`NormalizeErrorsLayer` so it also stamps documents the normalize layer synthesizes (e.g. a
404):

```rust,ignore
use jsonapi_axum::{JsonApiLayer, NormalizeErrorsLayer, RequestIdLayer};
use tower_http::request_id::{MakeRequestUuid, SetRequestIdLayer};

let app = router
    .layer(JsonApiLayer::new())
    .layer(NormalizeErrorsLayer::new())
    .layer(RequestIdLayer::new())                                   // reads x-request-id, stamps
    .layer(SetRequestIdLayer::x_request_id(MakeRequestUuid));       // mints x-request-id (outermost)
```

The id is resolved from (1) the configured header (default `x-request-id`), (2) a `RequestId`
request extension, then (3) a generated UUID — the last **only** with the `uuid` feature and
`RequestIdLayer::new().generate()`. With no source and generation off, the layer is a no-op.
A header id is used only if, once trimmed, it is 1 to 128 characters of visible ASCII (no
spaces or control characters); any other value is ignored as if absent.
A handler can read the resolved id with the `RequestId` extractor.

### Optional integrations (off by default)

| Feature | Effect |
|---|---|
| `validator` | `from_validation_errors(&ValidationErrors) -> Vec<ApiError>` — one `422` per field, `source.pointer` = `/data/attributes/<field>` (`from_validation_errors_for::<T>` uses wire names and relationship pointers; `JsonApiValidated` also maps nested members to the keys the client sent); also `JsonApiValidated<T>`. |
| `anyhow` | `From<anyhow::Error> for JsonApiError`: a wrapped `JsonApiError` comes back unchanged, anything else is `500` (the `anyhow::Error` is kept as `source()` for logging, never in the body). |
| `sqlx` | `From<sqlx::Error> for JsonApiError`: `RowNotFound` -> `404`, unique / exclusion -> `409`, foreign-key -> `409` (call `.fk_as_not_found()` from `SqlxResultExt` on create/update queries to answer `404` for a missing related resource), not-null / check -> `422` (generic details), pool timeout / closed -> `503`, else `500`. The `sqlx::Error` is kept as `source()` for logging, never in the body. |
| `debug-errors` | Include the raw `detail` in an `internal` `500`, append the database message (with constraint and column names) to the `409` / `422` / `503` / `404` details mapped from `sqlx` errors, and let `NormalizeErrorsLayer` put a 5xx body in `detail` (for local debugging only). |
| `uuid` | Enable `RequestIdLayer::generate()` to mint a UUID when no upstream request id is present. |
| `atomic-ops` | Atomic Operations: the `AtomicJsonApiResponse` responder, the `JsonApiAtomic` extractor and `JsonApiError::at_operation`, plus re-exports of `LidMap`, `deserialize_atomic_body`, `deserialize_atomic_body_with_limit`, `DEFAULT_MAX_ATOMIC_OPERATIONS` and `operation_pointer`. Enables `jsonapi_core/atomic-ops` and `jsonapi_http/atomic-ops`. |
| `testing` | In-process test utilities (`jsonapi_axum::testing`) — request builder, `Router::send`, fluent response assertions. |

```toml
jsonapi_axum = { version = "0.5", features = ["validator", "anyhow", "sqlx", "uuid"] }
```

## Testing

Enable the `testing` feature in your `[dev-dependencies]` for in-process helpers that cut the
`oneshot` + build-request + collect-body + parse-JSON boilerplate:

```toml
[dev-dependencies]
jsonapi_axum = { version = "0.5", features = ["testing"] }
```

```rust,ignore
use jsonapi_axum::testing::{RouterTestExt, TestRequest};
use http::StatusCode;

#[tokio::test]
async fn create_rejects_blank_title() {
    let request = TestRequest::post("/articles").body_json(&body).build(); // JSON:API Content-Type defaulted
    app().send(request).await
        .assert_status(StatusCode::UNPROCESSABLE_ENTITY)
        .assert_error(422)
        .assert_error_pointer("/data/attributes/title");
}
```

Beyond errors there are `assert_resource`, `assert_collection_len`, `assert_contains_resource`,
`assert_included`, `assert_link` / `assert_link_eq` and `assert_header`.
`ConformanceCheck::new(app).collection("/articles").resource("/articles/{id}", "1")
.create_body(..).patch_body(..).run().await.assert_passed()` probes content negotiation,
unknown query parameters, malformed bodies, id mismatches and `Vary: Accept` in one call.

Helpers are async (bring your own runtime); drop to `.json()` / `.data()` / `.errors()` for
anything the `assert_*` set doesn't cover. `raw_body(..)` plus an explicit `Content-Type`
header lets you construct deliberately-malformed requests.

## Scope

This crate parses and represents `sort` / `filter` / `page`; **applying** them to a
datastore is the consumer's job (it is ORM-specific and a deliberate non-goal). Request
body-size limits are the adapter's responsibility — apply axum's `DefaultBodyLimit` /
`RequestBodyLimitLayer` as usual.

## License

MIT OR Apache-2.0, matching the workspace.
