# Error Handling in axum

Every error a handler returns is a `JsonApiError`, which renders as a JSON:API
error document. This chapter covers building one, mapping your own error types,
aggregating field errors, and attaching correlation ids. It is the HTTP
counterpart of the core [Error Handling](./error-handling.md) chapter.

## `JsonApiError`

`JsonApiError` is used both as an extractor `Rejection` and as an `IntoResponse`
error returned from a handler. Convenience constructors cover the common cases:

```rust
use jsonapi_axum::JsonApiError;

JsonApiError::not_found("article `9` does not exist");   // 404
JsonApiError::forbidden("not your resource");            // 403
JsonApiError::conflict("id already exists");             // 409, source.pointer /data/id
JsonApiError::internal("unexpected state");              // 500 (detail scrubbed by default)
```

`internal(detail)` returns a `500` whose body **never** echoes the raw `detail`,
so internal messages don't leak to clients — log the raw text in your app. Enable
the `debug-errors` feature to include it in the response for local debugging.

It also converts from the lower-level types: `From<jsonapi_core::Error>`,
`From<Box<ApiError>>`, and `From<ApiErrors>`.

## Building errors fluently

Start from an HTTP status with `with_status`, then chain the `ApiErrorExt`
setters (`pointer`, `detail`, `code`, `title`, `id`, `meta`, `about_link`):

```rust
use jsonapi_axum::{with_status, ApiErrorExt, JsonApiError};
use http::StatusCode;

let err = JsonApiError::from_api_error(
    with_status(StatusCode::UNPROCESSABLE_ENTITY)
        .pointer("/data/attributes/title")
        .detail("must not be empty"),
);
```

`with_status` takes a typed `StatusCode` (so an invalid code can't be built),
sets the numeric `status` and the canonical HTTP `title`; the setters fill in the
rest.

## Aggregating field errors

Validation typically produces one error per bad field. Collect them into an
`ApiErrors` accumulator; converting it to a `JsonApiError` yields a single
document with one member per problem (the shared status becomes the top-level
HTTP status):

```rust
use jsonapi_axum::{with_status, ApiErrorExt, ApiErrors, JsonApiError};
use http::StatusCode;

let mut errors = ApiErrors::new();
let unprocessable = StatusCode::UNPROCESSABLE_ENTITY;
errors.push(with_status(unprocessable).pointer("/data/attributes/title").detail("required"));
errors.push(with_status(unprocessable).pointer("/data/attributes/body").detail("required"));
let response: JsonApiError = errors.into();   // one 422 document, two members
```

## Mapping domain errors with `?`

Implement `IntoJsonApiError` for your own error type and use `.or_json_api()` so
`?` stays clean in handlers:

```rust
use jsonapi_axum::{IntoJsonApiError, JsonApiError, ResultExt};

struct NotAuthorized;
impl IntoJsonApiError for NotAuthorized {
    fn into_json_api_error(self) -> JsonApiError {
        JsonApiError::forbidden("not your resource")
    }
}

async fn handler() -> Result<(), JsonApiError> {
    authorize().or_json_api()?;   // NotAuthorized -> 403 JSON:API document
    Ok(())
}
# fn authorize() -> Result<(), NotAuthorized> { Ok(()) }
```

There is deliberately **no** blanket `From<E: IntoJsonApiError>` impl — it would
collide with the concrete `From<jsonapi_core::Error>` impl under Rust's coherence
rules. Use `.or_json_api()` / `.into_json_api_error()` instead.

## Passing `JsonApiError` through other error types

`JsonApiError` implements `std::error::Error` and is `Send + Sync + 'static`, so
it can sit inside another framework's error type (`anyhow::Error`,
`laravel::Error`, or any `Box<dyn Error + Send + Sync>`) and be recovered by
downcasting:

```rust
use jsonapi_axum::JsonApiError;

let boxed: Box<dyn std::error::Error + Send + Sync> =
    Box::new(JsonApiError::not_found("no such article"));

let recovered = boxed.downcast::<JsonApiError>().expect("still a JsonApiError");
assert_eq!(recovered.status(), http::StatusCode::NOT_FOUND);
```

`status()` returns the HTTP status without rendering the response.

`Display` writes only the status line, for example
`JSON:API error response (404 Not Found)`. It never includes the body, because
`JsonApiError::internal` scrubs its detail on purpose and `Display` must not put
it back into a log. Log the original error before converting it.

With the `anyhow` feature, a `JsonApiError` that went into an `anyhow::Error`
(directly or under `.context(..)`) comes back out of `From<anyhow::Error>` with
its original status and body. Any other `anyhow::Error` is a `500`. A
`JsonApiError` nested in another error's `source()` chain (a `thiserror` enum
with `#[from] JsonApiError` that is then put into `anyhow`, for example) is not
found and still becomes a `500`: the outer error type decides.

## Optional integrations (off by default)

| Feature | Effect |
|---------|--------|
| `validator` | `from_validation_errors(&ValidationErrors) -> Vec<ApiError>` — one `422` per field, `source.pointer` `/data/attributes/<field>`, deterministic ordering. `from_validation_errors_for::<T>` maps fields to wire names (and relationships to `/data/relationships/<wire>`) via `ResourceObject::wire_member`; nested segments stay Rust field names. `from_validation_errors_for_body::<T>(&errors, &body)` also maps nested members to the keys the client sent in `body`. Also enables the `JsonApiValidated<T>` extractor. |
| `anyhow` | `From<anyhow::Error> for JsonApiError`: a wrapped `JsonApiError` comes back unchanged, anything else is `500`. |
| `sqlx` | `From<sqlx::Error> for JsonApiError`: `RowNotFound` → `404`, unique or exclusion violation → `409`, foreign-key violation → `409` (`SqlxResultExt::fk_as_not_found` turns it into `404`), not-null / check violation → `422`, pool timeout or closed (`PoolTimedOut`, `PoolClosed`) → `503`, else `500`. |
| `debug-errors` | Include the raw `detail` in an `internal` `500`, and let `NormalizeErrorsLayer` put a 5xx body in `detail` (local debugging only). |

```toml
jsonapi_axum = { version = "0.5", features = ["validator", "anyhow", "sqlx"] }
```

The `sqlx` constraint mappings use generic details; constraint and column names
are never echoed (unless `debug-errors` is on). A foreign-key violation is
`409` ("operation conflicts with a related resource") by default, because the
same database error covers a create or update that names a missing related row
and a delete blocked by dependents. Where it can only mean a missing related
resource (a create or update handler that sets relationships), call
`fk_as_not_found()` on the query result to answer the spec's `404` ("related
resource not found"):

```rust
use jsonapi_axum::SqlxResultExt;
# use jsonapi_axum::JsonApiError;
# // Generic over the driver: the book's doctest crate enables no sqlx driver.
# async fn create<DB: sqlx::Database>(
#     pool: sqlx::Pool<DB>,
#     id: String,
#     title: String,
#     author_id: String,
# ) -> Result<(), JsonApiError>
# where
#     for<'t> &'t String: sqlx::Encode<'t, DB> + sqlx::Type<DB>,
#     for<'c> &'c sqlx::Pool<DB>: sqlx::Executor<'c, Database = DB>,
#     DB::Arguments: sqlx::IntoArguments<DB>,
# {

sqlx::query("INSERT INTO articles (id, title, author_id) VALUES ($1, $2, $3)")
    .bind(&id)
    .bind(&title)
    .bind(&author_id)
    .execute(&pool)
    .await
    .fk_as_not_found()?; // unknown author -> 404; other errors map as usual
# Ok(())
# }
```

With the `validator` feature, feed field errors straight into a document:

```rust
use jsonapi_axum::{from_validation_errors, JsonApiError};
# use validator::Validate;
# #[derive(jsonapi_core::JsonApi, Validate)]
# #[jsonapi(type = "articles")]
# struct Article {
#     #[jsonapi(id)]
#     id: String,
#     #[validate(length(min = 1))]
#     title: String,
# }
# fn handler(article: Article) -> Result<(), JsonApiError> {

article.validate()
    .map_err(|e| JsonApiError::from_api_errors(from_validation_errors(&e)))?;
# Ok(())
# }
```

Nested `#[validate(nested)]` errors extend the pointer with the nested Rust
field names. Only the request body knows the names the client used for nested
members, so when you have it as a `serde_json::Value`, pass it in:

```rust
use jsonapi_axum::JsonApiError;
# use validator::Validate;
# #[derive(jsonapi_core::JsonApi, Validate)]
# #[jsonapi(type = "articles")]
# struct Article {
#     #[jsonapi(id)]
#     id: String,
#     #[validate(length(min = 1))]
#     title: String,
# }
# fn handler(article: Article, body: serde_json::Value) -> Result<(), JsonApiError> {

article.validate().map_err(|e| {
    // `/data/attributes/homeAddress/zipCode`, not `.../zip_code`
    JsonApiError::from_validation_errors_for_body::<Article>(&e, &body)
})?;
# Ok(())
# }
```

`JsonApiValidated<T>` does this for you.

## Framework-generated errors

`NormalizeErrorsLayer` rewrites any `>= 400` response whose `Content-Type` is not
`application/vnd.api+json` into a JSON:API error document with the same status.
Responses that are already JSON:API (that media type exactly, optionally followed
by parameters such as `ext`) pass through untouched. A lookalike such as
`application/vnd.api+jsonx` is rewritten.

- **Headers.** The rewritten response keeps the inner response's headers, such as
  `Retry-After`, `Allow`, `WWW-Authenticate`, `X-RateLimit-*`,
  `Content-Security-Policy` and `Content-Security-Policy-Report-Only`. It drops
  the ones that describe the old body: every other `Content-*` header,
  `Transfer-Encoding`, `ETag` and `Last-Modified`. `Content-Type` is always
  `application/vnd.api+json`.
- **`detail` on a 4xx.** The layer reads at most 16 KiB of the inner body. If the
  body is a JSON object with a non-blank string `message`, that string is the
  `detail`. Any other body, including JSON with no non-blank string `message`,
  becomes the trimmed body text. A body over 16 KiB, a body that fails while
  streaming, and an empty or non-UTF-8 body give no `detail`.
- **`detail` on a 5xx.** The layer does not read the body and sets no `detail`,
  so internal text such as a SQL error is never echoed. With the `debug-errors`
  feature on, a 5xx body becomes `detail` the same way as a 4xx; use that for
  local debugging only.
- **Slow bodies.** The layer has no timer. Add
  `tower_http::timeout::TimeoutLayer` outside (after, in `.layer` order)
  `NormalizeErrorsLayer`, so the timeout covers the body read; or use
  `ResponseBodyTimeoutLayer`. The timeout's own `408` then has an empty,
  non-JSON:API body; add a second `NormalizeErrorsLayer` outside the timeout
  to shape it, as the showcase in `examples/backend` does.

## Correlation / request ids

`RequestIdLayer` makes every error response traceable: it resolves a correlation
id, echoes it as an `x-request-id` response header, and stamps it onto each
`errors[].id` of a JSON:API error document (never overwriting an id a handler
already set). Only a JSON:API error response (`>= 400` with an
`application/vnd.api+json` `Content-Type`) is buffered and stamped, and only up to
16 KiB: a longer body, a non-JSON:API error body, or one whose stream fails
passes through unstamped (the `x-request-id` header is still set). Success
responses pass through untouched.

Don't reinvent id generation — compose with `tower-http`'s `SetRequestIdLayer`.
Install `RequestIdLayer` **outermost** relative to `NormalizeErrorsLayer` so it
also stamps documents the normalize layer synthesizes (e.g. a `404`):

```rust
use jsonapi_axum::{JsonApiLayer, NormalizeErrorsLayer, RequestIdLayer};
use tower_http::request_id::{MakeRequestUuid, SetRequestIdLayer};

# let router: axum::Router = axum::Router::new();
let app = router
    .layer(JsonApiLayer::new())
    .layer(NormalizeErrorsLayer::new())
    .layer(RequestIdLayer::new())                              // reads x-request-id, stamps
    .layer(SetRequestIdLayer::x_request_id(MakeRequestUuid));  // mints it (outermost)
```

The id is resolved from (1) the configured header (default `x-request-id`),
(2) a `RequestId` request extension, then (3) a generated UUID — the last **only**
with the `uuid` feature and `RequestIdLayer::new().generate()`. With no source
and generation off, the layer is a graceful no-op. A handler can read the
resolved id with the `RequestId` extractor.
