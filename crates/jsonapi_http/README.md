# jsonapi_http

[![Crates.io](https://img.shields.io/crates/v/jsonapi_http.svg)](https://crates.io/crates/jsonapi_http)
[![Documentation](https://docs.rs/jsonapi_http/badge.svg)](https://docs.rs/jsonapi_http)
[![CI](https://github.com/rankitbishnoi/jsonapi_core/actions/workflows/ci.yml/badge.svg)](https://github.com/rankitbishnoi/jsonapi_core/actions/workflows/ci.yml)
[![MSRV](https://img.shields.io/badge/MSRV-1.94.1-blue.svg)](https://github.com/rankitbishnoi/jsonapi_core/blob/main/README.md#msrv-policy)
[![License](https://img.shields.io/crates/l/jsonapi_http.svg)](#license)

Framework-agnostic [JSON:API v1.1](https://jsonapi.org/format/) request parsing, response
building and [tower](https://docs.rs/tower) middleware over the
[`http`](https://docs.rs/http) crate's types, for writing a JSON:API adapter for any web
framework.

Part of the [jsonapi_core workspace](https://github.com/rankitbishnoi/jsonapi_core), HTTP
release line. **Building an axum service? Use
[`jsonapi_axum`](https://crates.io/crates/jsonapi_axum) instead**: it is the axum adapter
built on this crate.

## Install

```toml
[dependencies]
jsonapi_http = "0.5"
jsonapi_core = "1.1"
http = "1"
bytes = "1"
serde = "1"
```

Requires Rust **1.94.1+**.

## Quick start

An adapter reads the request, calls into `jsonapi_http`, and turns any failure into a
JSON:API error document. This one checks the `Content-Type`, decodes a typed document and
echoes it back:

```rust
use bytes::Bytes;
use http::{Request, Response};
use jsonapi_core::ResourceObject;
use jsonapi_http::{check_content_type, deserialize_body, document_response, error_response, error_response_for};
use serde::{Serialize, de::DeserializeOwned};

fn echo<T>(req: &Request<Bytes>) -> Response<Bytes>
where
    T: ResourceObject + Serialize + DeserializeOwned,
{
    let media_type = match check_content_type(req.headers()) {
        Ok(media_type) => media_type,
        Err(err) => return error_response_for(&err), // 415 or 400
    };
    match deserialize_body::<T>(req.body()) {
        Ok(document) => document_response(&document, &media_type),
        Err(err) => error_response([*err]), // 400 / 409 / 422 with source.pointer
    }
}
```

The tower layers (`JsonApiLayer`, `ContentTypeLayer`, `AcceptLayer`, `IncludeLimitLayer`)
drop into any tower-based router unchanged.

## What you get

| Area | Items |
|------|-------|
| Requests | `check_content_type`, `negotiate`, `parse_query`, `deserialize_body`, `check_query_param_names` |
| Responses | `document_response`, `json_api_response`, `content_type_value` |
| Errors | `error_response`, `error_response_for`, `to_api_error`, `status_for`, `with_status` + `ApiErrorExt`, `ApiErrors` |
| Middleware | `JsonApiLayer`, `ContentTypeLayer`, `AcceptLayer` (415 / 406, `Vary: Accept`, query-parameter allowlists), `IncludeLimitLayer` |
| Compound documents | `IncludeResolver`, `IncludeLoaders`, `resolve_includes` (one load per type per level, no N+1) |
| Ids and linkage | `ClientIdPolicy`, `check_client_id`, `check_id_matches`, `linkage_ids` |

Every failure, from a layer or a handler, goes through `error_response`, so an error has
the same wire format wherever it was raised. See the
[API reference](https://docs.rs/jsonapi_http) for everything else.

This crate parses `sort`, `filter` and `page`; applying them to a datastore is up to you.
It never buffers a request body: the adapter collects the body into `Bytes` and enforces
any size limit before calling `deserialize_body`.

## Feature flags

| Feature | Default | Adds |
|---------|---------|------|
| `atomic-ops` | no | `jsonapi_http::atomic`: `deserialize_atomic_body` (400 with `/atomic:operations/{i}` pointers, 413 past 100 operations), `LidMap` and error-pointer scoping. Enables `jsonapi_core/atomic-ops`. |

## Examples

[`tower_service`](https://github.com/rankitbishnoi/jsonapi_core/blob/http-v0.6.0/crates/jsonapi_http/examples/tower_service.rs)
serves `/articles` from a plain `tower::Service` wrapped in `JsonApiLayer` and
`IncludeLimitLayer`, and prints its `200`, `201`, `400`, `406`, `415` and `422` responses.
In a clone of the repository:

```sh
cargo run -p jsonapi_http --example tower_service
```

## Documentation

- [API reference on docs.rs](https://docs.rs/jsonapi_http)
- [Building HTTP servers](https://rankitbishnoi.github.io/jsonapi_core/http-servers.html) in the
  jsonapi_core Guide

## Related crates

- [`jsonapi_core`](https://crates.io/crates/jsonapi_core): the JSON:API type model this crate
  works with.
- [`jsonapi_axum`](https://crates.io/crates/jsonapi_axum): the axum adapter built on this crate.

## Versioning

`jsonapi_http` is on the HTTP release line (0.x, tags `http-v<version>`) with `jsonapi_axum`.
See the
[versioning policy](https://github.com/rankitbishnoi/jsonapi_core/blob/main/README.md#versioning-policy)
and the [changelog](https://github.com/rankitbishnoi/jsonapi_core/blob/main/CHANGELOG.md).

## License

Licensed under either of [Apache License, Version 2.0](http://www.apache.org/licenses/LICENSE-2.0)
or [MIT license](http://opensource.org/licenses/MIT) at your option.
