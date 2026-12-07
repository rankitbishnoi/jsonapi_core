# jsonapi_axum

[![Crates.io](https://img.shields.io/crates/v/jsonapi_axum.svg)](https://crates.io/crates/jsonapi_axum)
[![Documentation](https://docs.rs/jsonapi_axum/badge.svg)](https://docs.rs/jsonapi_axum)
[![CI](https://github.com/rankitbishnoi/jsonapi_core/actions/workflows/ci.yml/badge.svg)](https://github.com/rankitbishnoi/jsonapi_core/actions/workflows/ci.yml)
[![MSRV](https://img.shields.io/badge/MSRV-1.94.1-blue.svg)](https://github.com/rankitbishnoi/jsonapi_core/blob/main/README.md#msrv-policy)
[![License](https://img.shields.io/crates/l/jsonapi_axum.svg)](#license)

Build [JSON:API v1.1](https://jsonapi.org/format/) servers with [axum](https://docs.rs/axum):
typed extractors, responders and content-negotiation middleware for
[`jsonapi_core`](https://crates.io/crates/jsonapi_core) resources.

Part of the [jsonapi_core workspace](https://github.com/rankitbishnoi/jsonapi_core), HTTP
release line. It is a thin binding: the JSON:API logic lives in the framework-agnostic
[`jsonapi_http`](https://crates.io/crates/jsonapi_http), and this crate adds axum's
`FromRequest` / `IntoResponse` glue.

## Install

```toml
[dependencies]
jsonapi_axum = "0.5"
jsonapi_core = "1.1" # #[derive(JsonApi)] expands to ::jsonapi_core paths
serde = "1"          # only with jsonapi_core 1.1.0 or earlier, whose derive names ::serde
axum = "0.8"
tokio = { version = "1", features = ["macros", "rt-multi-thread", "net"] }
```

Requires Rust **1.94.1+**. The most-used `jsonapi_core` types (`Document`, `DocumentBuilder`,
`Query`, `Resource`, `Relationship`, `TypeRegistry`, `ApiError`, `JsonApiMediaType`) are
re-exported, so handlers can import from `jsonapi_axum` alone.

## Quick start

```rust,no_run
use axum::{Router, routing::post};
use jsonapi_axum::{DocumentBuilder, JsonApi, JsonApiLayer, JsonApiResponse};

#[derive(Clone, jsonapi_core::JsonApi)]
#[jsonapi(type = "articles")]
struct Article {
    #[jsonapi(id)]
    id: String,
    title: String,
}

// POST /articles: a typed request document in, a JSON:API document out.
async fn create(JsonApi(document): JsonApi<Article>) -> JsonApiResponse<Article> {
    let article = document.into_single().expect("single resource");
    JsonApiResponse::new(DocumentBuilder::single(article).build())
}

#[tokio::main]
async fn main() {
    // JsonApiLayer answers 415 to a bad Content-Type and 406 to an unacceptable Accept.
    let app: Router = Router::new().route("/articles", post(create)).layer(JsonApiLayer::new());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:3000").await.unwrap();
    axum::serve(listener, app).await.unwrap();
}
```

## What you get

| Item | Role |
|------|------|
| `JsonApi<T>`, `JsonApiValidated<T>` | Extract a typed request document; failures are `415` / `400` / `409` / `422` error documents with `source.pointer`. |
| `JsonApiQuery`, `JsonApiQueryValidated<T>` | Parse `sort` / `filter` / `fields` / `include` / `page` into a typed `Query`, optionally checking `include` paths against a `TypeRegistry`. |
| `PageNumberParams`, `OffsetParams`, `CursorParams` | Pagination extractors with per-route default and maximum sizes, and link builders. |
| `JsonApiToOne`, `JsonApiToMany` | Relationship-endpoint extractors that check the linkage `type`. |
| `JsonApiResponse` | The JSON:API responder: status, negotiated `ext` / `profile`, sparse fieldsets. |
| `JsonApiError` | The error responder and rejection type; `with_status` + `ApiErrorExt` and `ApiErrors` build and aggregate errors. |
| `JsonApiLayer`, `ContentTypeLayer`, `AcceptLayer`, `IncludeLimitLayer` | tower layers for content negotiation, query-parameter rules and `include` limits. |
| `NormalizeErrorsLayer`, `not_found` | Turn non-JSON:API error responses (axum rejections, unmatched routes) into JSON:API error documents. |
| `RequestIdLayer`, `RequestId` | Echo a correlation id and stamp it on every error document. |
| `resolve_includes`, `IncludeLoaders` | Assemble the `included` array of a compound document with one load per type per level. |
| `JsonApiAtomic`, `AtomicJsonApiResponse` | Atomic Operations requests and responses (feature `atomic-ops`). |
| `testing` | In-process request builder, fluent assertions and one-call conformance probes (feature `testing`). |

Errors map cleanly with `?`: implement `IntoJsonApiError` for your error type and call
`.or_json_api()`:

```rust
use jsonapi_axum::{IntoJsonApiError, JsonApiError, ResultExt};

struct NotAuthorized;

fn authorize() -> Result<(), NotAuthorized> {
    Err(NotAuthorized)
}

impl IntoJsonApiError for NotAuthorized {
    fn into_json_api_error(self) -> JsonApiError {
        JsonApiError::forbidden("not your resource")
    }
}

async fn handler() -> Result<(), JsonApiError> {
    authorize().or_json_api()?; // NotAuthorized becomes a 403 error document
    Ok(())
}
```

Applying `sort`, `filter` and `page` to your datastore is up to you, as are request body
limits (use axum's `DefaultBodyLimit`).

## Feature flags

All off by default.

| Feature | Adds |
|---------|------|
| `validator` | `JsonApiValidated<T>` and `from_validation_errors`: `validator` 0.21 errors become one `422` document with a pointer per field. |
| `anyhow` | `From<anyhow::Error> for JsonApiError`: a wrapped `JsonApiError` passes through, anything else is a `500` that never leaks the message. |
| `sqlx` | `From<sqlx::Error> for JsonApiError`: row not found `404`, unique / exclusion / foreign-key `409`, not-null / check `422`, pool timeout or closed `503`, anything else `500`. |
| `uuid` | `RequestIdLayer::generate()` mints a UUID when no upstream request id exists. |
| `atomic-ops` | `JsonApiAtomic`, `AtomicJsonApiResponse` and `JsonApiError::at_operation`. Enables `jsonapi_core/atomic-ops` and `jsonapi_http/atomic-ops`. |
| `testing` | `jsonapi_axum::testing`; enable it in `[dev-dependencies]`. |
| `debug-errors` | Put internal error text in `500` and mapped database errors. For local debugging only. |

## Examples

In a clone of the repository:

```sh
cargo run -p jsonapi_axum --example crud_server        # list / get / create / update / delete
cargo run -p jsonapi_axum --example compound_document  # ?include= with an IncludeResolver
```

Sources: [`crud_server.rs`](https://github.com/rankitbishnoi/jsonapi_core/blob/http-v0.6.0/crates/jsonapi_axum/examples/crud_server.rs),
[`compound_document.rs`](https://github.com/rankitbishnoi/jsonapi_core/blob/http-v0.6.0/crates/jsonapi_axum/examples/compound_document.rs).

## Documentation

- [API reference on docs.rs](https://docs.rs/jsonapi_axum)
- The jsonapi_core Guide:
  [extractors and responders](https://rankitbishnoi.github.io/jsonapi_core/axum-extractors-responders.html),
  [error handling](https://rankitbishnoi.github.io/jsonapi_core/axum-error-handling.html)
  (normalizing framework errors, request ids, `sqlx` mapping),
  [compound documents and pagination](https://rankitbishnoi.github.io/jsonapi_core/axum-includes-pagination.html),
  [testing](https://rankitbishnoi.github.io/jsonapi_core/axum-testing.html) and
  [content negotiation](https://rankitbishnoi.github.io/jsonapi_core/content-negotiation.html)

## Related crates

- [`jsonapi_core`](https://crates.io/crates/jsonapi_core): the JSON:API type model and derive.
- [`jsonapi_http`](https://crates.io/crates/jsonapi_http): the framework-agnostic layer this
  crate binds to axum.
- [`jsonapi_openapi`](https://crates.io/crates/jsonapi_openapi): OpenAPI 3.1 schemas for your
  resources.

## Versioning

`jsonapi_axum` is on the HTTP release line (0.x, tags `http-v<version>`) with `jsonapi_http`,
and takes a minor bump whenever `axum`, `tower` or another exposed pre-1.0 dependency does.
See the
[versioning policy](https://github.com/rankitbishnoi/jsonapi_core/blob/main/README.md#versioning-policy)
and the [changelog](https://github.com/rankitbishnoi/jsonapi_core/blob/main/CHANGELOG.md).

## License

Licensed under either of [Apache License, Version 2.0](http://www.apache.org/licenses/LICENSE-2.0)
or [MIT license](http://opensource.org/licenses/MIT) at your option.
