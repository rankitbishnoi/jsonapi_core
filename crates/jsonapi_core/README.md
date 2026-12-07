# jsonapi_core

[![Crates.io](https://img.shields.io/crates/v/jsonapi_core.svg)](https://crates.io/crates/jsonapi_core)
[![Documentation](https://docs.rs/jsonapi_core/badge.svg)](https://docs.rs/jsonapi_core)
[![CI](https://github.com/rankitbishnoi/jsonapi_core/actions/workflows/ci.yml/badge.svg)](https://github.com/rankitbishnoi/jsonapi_core/actions/workflows/ci.yml)
[![MSRV](https://img.shields.io/badge/MSRV-1.94.1-blue.svg)](https://github.com/rankitbishnoi/jsonapi_core/blob/main/README.md#msrv-policy)
[![License](https://img.shields.io/crates/l/jsonapi_core.svg)](#license)

A typed [JSON:API v1.1](https://jsonapi.org/format/) serialization library for Rust.

Part of the [jsonapi_core workspace](https://github.com/rankitbishnoi/jsonapi_core), core
release line.

## Install

```sh
cargo add jsonapi_core serde_json
```

`serde_json` is only for the example below. With `jsonapi_core` 1.1.0 or earlier, also add
`serde`: those versions' `#[derive(JsonApi)]` names `::serde` directly. Requires Rust
**1.94.1+** and the **2024 edition**.

## Quick start

```rust
use jsonapi_core::{Document, JsonApi, Relationship, Resource};

#[derive(Debug, Clone, PartialEq, JsonApi)]
#[jsonapi(type = "articles")]
struct Article {
    #[jsonapi(id)]
    id: String,
    title: String,
    #[jsonapi(relationship, type = "people")]
    author: Relationship<Person>,
}

#[derive(Debug, Clone, PartialEq, JsonApi)]
#[jsonapi(type = "people")]
struct Person {
    #[jsonapi(id)]
    id: String,
    name: String,
}

let json = r#"{"data": {"type": "articles", "id": "1", "attributes": {"title": "Hello"},
  "relationships": {"author": {"data": {"type": "people", "id": "9"}}}},
  "included": [{"type": "people", "id": "9", "attributes": {"name": "Dan"}}]}"#;
let doc: Document<Resource> = serde_json::from_str(json).unwrap();
let author: Person = doc.registry().unwrap().get_by_id("people", "9").unwrap();
assert_eq!(author.name, "Dan");
```

## What you get

- **Full type model**: `Document`, `Resource`, `Relationship`, `Link`, `ApiError` and every
  JSON:API 1.1 type, with spec-checking serde implementations.
- **Derive macros**: `#[derive(JsonApi)]` maps structs to resource objects;
  `#[derive(SortKey)]` gives typed sort keys. Deserialization accepts camelCase, snake_case,
  kebab-case and PascalCase member names.
- **Registry and resolver**: typed lookups into `included`, and a flattened resolver with
  cycle detection.
- **Queries**: a builder for JSON:API query strings and a parser for
  `sort`/`include`/`fields`/`page`/`filter` into a typed `Query`.
- **Responses**: `DocumentBuilder`, sparse fieldsets, include-path validation, offset,
  page-number and cursor pagination links.
- **Content negotiation**: `ext`/`profile` media types, `Content-Type` checks and `Accept`
  negotiation.
- **Atomic Operations** extension behind the `atomic-ops` feature.

## Feature flags

| Feature | Default | Adds |
|---------|---------|------|
| `derive` | yes | `#[derive(JsonApi)]` and `#[derive(SortKey)]`, re-exported from `jsonapi_core_derive` |
| `atomic-ops` | no | The Atomic Operations extension types (`atomic` module) |

## Examples

Runnable [examples](https://github.com/rankitbishnoi/jsonapi_core/tree/v1.2.0/crates/jsonapi_core/examples)
ship with the crate. In a clone of the repository:

```sh
cargo run -p jsonapi_core --example basic_serialize
cargo run -p jsonapi_core --example basic_deserialize
cargo run -p jsonapi_core --example dynamic_resource
cargo run -p jsonapi_core --example query_builder
cargo run -p jsonapi_core --example content_negotiation
cargo run -p jsonapi_core --example atomic_operations --features atomic-ops
```

## Documentation

- [API reference on docs.rs](https://docs.rs/jsonapi_core)
- [The jsonapi_core Guide](https://rankitbishnoi.github.io/jsonapi_core/): documents,
  resources, relationships, queries, pagination, responses, content negotiation and more.

## Related crates

- [`jsonapi_axum`](https://crates.io/crates/jsonapi_axum): axum extractors, responders and
  middleware. Start here for an axum service.
- [`jsonapi_http`](https://crates.io/crates/jsonapi_http): the framework-agnostic HTTP layer
  the adapters are built on.
- [`jsonapi_openapi`](https://crates.io/crates/jsonapi_openapi): OpenAPI 3.1 schemas for your
  resources, on `utoipa`.

## Versioning

`jsonapi_core` is on the core release line (1.x, tags `v<version>`) and follows SemVer. What
counts as public API and the MSRV policy are in the
[versioning policy](https://github.com/rankitbishnoi/jsonapi_core/blob/main/README.md#versioning-policy);
changes are in the [changelog](https://github.com/rankitbishnoi/jsonapi_core/blob/main/CHANGELOG.md).

## License

Licensed under either of [Apache License, Version 2.0](http://www.apache.org/licenses/LICENSE-2.0)
or [MIT license](http://opensource.org/licenses/MIT) at your option.
