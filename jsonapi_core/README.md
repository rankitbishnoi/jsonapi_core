# jsonapi_core

[![Crates.io](https://img.shields.io/crates/v/jsonapi_core.svg)](https://crates.io/crates/jsonapi_core)
[![Documentation](https://docs.rs/jsonapi_core/badge.svg)](https://docs.rs/jsonapi_core)
[![CI](https://github.com/rankitbishnoi/jsonapi_core/actions/workflows/ci.yml/badge.svg)](https://github.com/rankitbishnoi/jsonapi_core/actions/workflows/ci.yml)
[![MSRV](https://img.shields.io/badge/MSRV-1.94.1-blue.svg)](https://github.com/rankitbishnoi/jsonapi_core/blob/main/README.md#msrv-policy)
[![License](https://img.shields.io/crates/l/jsonapi_core.svg)](#license)

A typed [JSON:API v1.1](https://jsonapi.org/format/) serialization library for Rust.

## Features

- **Full type model** — `Document`, `Resource`, `Relationship`, `Link`, `ApiError`, and all JSON:API 1.1 types with custom serde implementations
- **Derive macro** — `#[derive(JsonApi)]` maps Rust structs to JSON:API resource envelopes
- **Fuzzy deserialization** — accepts camelCase, snake_case, kebab-case, and PascalCase variants of field names
- **Registry** — typed lookups from `included` arrays via `Relationship<T>` references
- **Recursive resolver** — kitsu-core-style flattened output with cycle detection
- **Query builder** — JSON:API-aware query strings with bracket encoding and RFC 3986 percent-encoding
- **Query parsing** — server-side parsing of `sort`/`include`/`fields`/`page`/`filter` into a typed `Query`
- **Typed sort keys** — `SortKey`, `SortDir`, `#[derive(SortKey)]`
- **Cursor pagination** — the JSON:API cursor-pagination profile (`CursorPage`, `CursorLinks`)
- **Response builder** — fluent `DocumentBuilder` for assembling compound documents, plus error/meta-only constructors
- **Content negotiation** — `ext`/`profile` media-type parsing, `Content-Type` validation, `Accept` negotiation
- **Sparse fieldsets** — typed and dynamic filtering paths
- **Include path validation** — relationship graph walking with static type metadata
- **Atomic Operations extension** — feature-gated `atomic` module implementing the JSON:API v1.1 Atomic Operations extension (add/update/remove, lid cross-refs)

## Install

```sh
cargo add jsonapi_core
```

Requires Rust **1.94.1+** and the **2024 edition**.

## Quick Example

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

// Deserialize a JSON:API response
let json = r#"{
    "data": {
        "type": "articles", "id": "1",
        "attributes": {"title": "Hello JSON:API"},
        "relationships": {
            "author": {"data": {"type": "people", "id": "9"}}
        }
    },
    "included": [{
        "type": "people", "id": "9",
        "attributes": {"name": "Dan Gebhardt"}
    }]
}"#;

// Use Document<Resource> to handle mixed types in `included`
let doc: Document<Resource> = serde_json::from_str(json).unwrap();
let registry = doc.registry().unwrap();

// Typed lookup — deserializes the stored Value into a Person
let author: Person = registry.get_by_id("people", "9").unwrap();
assert_eq!(author.name, "Dan Gebhardt");
```

## Feature Flags

| Feature | Default | Description |
|---------|---------|-------------|
| `derive` | yes | Re-exports `#[derive(JsonApi)]` and `#[derive(SortKey)]` from `jsonapi_core_derive` |
| `atomic-ops` | off | Atomic Operations extension types (`atomic` module) |

See the [feature flags chapter](https://github.com/rankitbishnoi/jsonapi_core/blob/main/docs/feature-flags.md) of the guide for details.

## Examples

Runnable examples ship with the crate:

```sh
cargo run --example basic_serialize       -p jsonapi_core
cargo run --example basic_deserialize     -p jsonapi_core
cargo run --example dynamic_resource      -p jsonapi_core
cargo run --example query_builder         -p jsonapi_core
cargo run --example content_negotiation   -p jsonapi_core
cargo run --example atomic_operations     -p jsonapi_core --features atomic-ops
```

## Related crates

`jsonapi_core` is transport-agnostic. Companion crates build on it:

- **[`jsonapi_axum`](https://docs.rs/jsonapi_axum)** — [axum](https://docs.rs/axum)
  extractors, responders, and content-negotiation middleware. Start here for an axum service.
- **[`jsonapi_http`](https://docs.rs/jsonapi_http)** — the framework-agnostic layer the
  adapters are built on (request parsing, response building, tower layers).
- **[`jsonapi_openapi`](https://docs.rs/jsonapi_openapi)** — OpenAPI 3.1 schemas for your
  resources with `utoipa`.

## Documentation

- **[The jsonapi_core Guide](https://github.com/rankitbishnoi/jsonapi_core/blob/main/docs/SUMMARY.md)** — chapter-by-chapter walkthrough.
- **[API docs on docs.rs](https://docs.rs/jsonapi_core)** — type-level reference for every public item.

## Versioning

`jsonapi_core` follows [Semantic Versioning 2.0.0](https://semver.org/spec/v2.0.0.html).
What counts as public API, the MSRV policy, and how the core, HTTP and OpenAPI release
lines relate are described in the
[versioning policy](https://github.com/rankitbishnoi/jsonapi_core/blob/main/README.md#versioning-policy).
Changes are recorded in the
[changelog](https://github.com/rankitbishnoi/jsonapi_core/blob/main/CHANGELOG.md).

## License

Licensed under either of [Apache License, Version 2.0](http://www.apache.org/licenses/LICENSE-2.0)
or [MIT license](http://opensource.org/licenses/MIT) at your option.
