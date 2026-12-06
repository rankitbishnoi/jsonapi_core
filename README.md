# <h1><img src="https://raw.githubusercontent.com/rankitbishnoi/jsonapi_core/main/assets/logo.png" alt="Project Logo" width="40" align="absmiddle" /> jsonapi_core </h1>

[![Crates.io](https://img.shields.io/crates/v/jsonapi_core.svg)](https://crates.io/crates/jsonapi_core)
[![Documentation](https://docs.rs/jsonapi_core/badge.svg)](https://docs.rs/jsonapi_core)
[![CI](https://github.com/rankitbishnoi/jsonapi_core/actions/workflows/ci.yml/badge.svg)](https://github.com/rankitbishnoi/jsonapi_core/actions/workflows/ci.yml)
[![MSRV](https://img.shields.io/badge/MSRV-1.94.1-blue.svg)](https://github.com/rankitbishnoi/jsonapi_core)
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
- **OpenAPI generation** — [`jsonapi_openapi`](https://docs.rs/jsonapi_openapi) derives OpenAPI 3.1 schemas for your resources with `utoipa`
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

## Building an HTTP server

`jsonapi_core` is transport-agnostic. Two companion crates turn it into a server stack:

- **[`jsonapi_axum`](https://docs.rs/jsonapi_axum)** — [axum](https://docs.rs/axum)
  extractors (`JsonApi<T>`, `JsonApiQuery`), responders (`JsonApiResponse`), and
  content-negotiation middleware (`JsonApiLayer`). Start here for an axum service.
- **[`jsonapi_http`](https://docs.rs/jsonapi_http)** — the framework-agnostic layer the
  adapters are built on (request parsing, response building, tower layers). Depend on it
  directly to write an adapter for another framework.

To use `jsonapi_axum` inside an axum-based framework, see the
[Laravel Rust chapter](https://github.com/rankitbishnoi/jsonapi_core/blob/main/docs/laravel-rust.md).

## Feature Flags

| Feature | Default | Description |
|---------|---------|-------------|
| `derive` | yes | Re-exports `#[derive(JsonApi)]` and `#[derive(SortKey)]` from `jsonapi_core_derive` |
| `atomic-ops` | off | Atomic Operations extension types (`atomic` module) |

See [`docs/feature-flags.md`](https://github.com/rankitbishnoi/jsonapi_core/blob/main/docs/feature-flags.md) for details.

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

The companion crates have their own:

```sh
cargo run --example tower_service         -p jsonapi_http      # JSON:API over a plain tower::Service
cargo run --example openapi_spec          -p jsonapi_openapi   # print an OpenAPI 3.1 document
```

## Documentation

- **[The jsonapi_core Guide](https://github.com/rankitbishnoi/jsonapi_core/blob/main/docs/SUMMARY.md)** — chapter-by-chapter walkthrough
  covering documents, resources, relationships, the registry, the query builder,
  query parsing, sparse fieldsets, cursor pagination, building responses,
  content negotiation, building HTTP servers with `jsonapi_http` and
  `jsonapi_axum`, the Laravel Rust integration, atomic operations, OpenAPI
  generation, and a cookbook of common recipes.
- **[API docs on docs.rs](https://docs.rs/jsonapi_core)** — type-level reference
  for every public item.

The guide is laid out as an [mdbook](https://rust-lang.github.io/mdBook/) under
`docs/`. To build it locally:

```sh
cargo install mdbook
mdbook serve docs
```

Or browse the markdown directly starting at [`docs/introduction.md`](https://github.com/rankitbishnoi/jsonapi_core/blob/main/docs/introduction.md).

## Repository layout

| Path | Contents |
|------|----------|
| `jsonapi_core/` | The library crate. |
| `jsonapi_core_derive/` | The proc-macro crate (re-exported via the `derive` feature). |
| `jsonapi_core_validation/` | Shared member-name validation used by both the runtime and derive crates (internal implementation detail). |
| `jsonapi_http/` | Framework-agnostic HTTP integration (request parsing, response building, tower layers). |
| `jsonapi_axum/` | [axum](https://docs.rs/axum) adapter: JSON:API extractors, responders, and middleware. |
| `jsonapi_openapi/` | OpenAPI 3.1 schemas for JSON:API resources and documents, on utoipa. |
| `jsonapi_openapi_derive/` | The proc-macro crate behind `jsonapi_openapi` (re-exported by it). |
| `acceptance/` | Spec-conformance integration tests. |
| `docs/` | The guide book (mdBook sources; its Rust examples are compiled as doctests by `acceptance`). |

## Versioning policy

`jsonapi_core` follows [Semantic Versioning 2.0.0](https://semver.org/spec/v2.0.0.html).

### Release lines

The workspace publishes three independently versioned release lines:

- **Core (1.x)** — `jsonapi_core`, `jsonapi_core_derive`, and
  `jsonapi_core_validation`, versioned in lockstep and released together under a
  `v<version>` tag. `jsonapi_core` depends on exact versions of the other two.
- **HTTP (0.x)** — `jsonapi_http` and `jsonapi_axum`, released together under an
  `http-v<version>` tag. Their public API exposes pre-1.0 ecosystem crates
  (`axum` 0.8, `tower` 0.5, `http-body-util` 0.1, and optionally `validator`
  0.20 and `sqlx` 0.9), so they stay on 0.x and take a minor bump whenever one
  of those crates does — without forcing a `jsonapi_core` major release. They
  depend on `jsonapi_core = "1.1"`.
- **OpenAPI (0.x)** — `jsonapi_openapi` and `jsonapi_openapi_derive`, released
  together under an `openapi-v<version>` tag, with `jsonapi_openapi` depending on
  the derive crate by exact version. Their public API exposes `utoipa` 6, so
  they stay on 0.x and take a minor bump whenever `utoipa` takes a major.
  `jsonapi_core` has no `utoipa` dependency. They depend on
  `jsonapi_core = "1.1"`, so that version must be on crates.io before the first
  OpenAPI release.

Pin only the crates you depend on directly (e.g. `jsonapi_core = "1.1"` for the
type model, `jsonapi_axum = "0.5"` for an axum service, `jsonapi_openapi = "0.1"`
for OpenAPI schemas); `jsonapi_core_derive` is re-exported via the `derive`
feature, `jsonapi_openapi_derive` is re-exported by `jsonapi_openapi`, and
`jsonapi_core_validation` is an internal detail.

### What is public API

The following are **public API** and changes to them are governed by SemVer:

- All items re-exported at the `jsonapi_core` crate root (`Document`,
  `PrimaryData`, `Resource`, `ResourceObject`, `FieldKind`, `ResourceIdentifier`,
  `ResourceRelationship`, `ResourceType`, `Identity`, `Relationship`,
  `RelationshipData`, `Links`, `Link`, `LinkObject`, `Hreflang`, `Meta`,
  `HasLinks`, `HasMeta`, `Field`, `JsonApiObject`, `ApiError`, `ErrorLinks`,
  `ErrorSource`, `Registry`, `ResolveConfig`, `TypeRegistry`, `TypeInfo`,
  `QueryBuilder`, `Query`, `SortField`, `SortKey`, `SortDir`, `FieldsetConfig`,
  `SparseSerializer`, `sparse_filter`, `DocumentBuilder`, `CursorPage`,
  `CursorLinks`, `CURSOR_PAGINATION_PROFILE`, `OffsetPage`, `PageNumberPage`, `PageStrategy`,
  `PageWindow`, `PaginationLinks`,
  `collection_self`, `collection_self_links`, `resource_self`,
  `resource_self_links`, `relationship_self`, `relationship_related`,
  `relationship_links`,
  `CaseConfig`, `CaseConvention`, `Error`, `Result`, `Cardinality`, `JsonApiMediaType`,
  `validate_content_type`, `negotiate_accept`, `validate_member_name`,
  `MemberNameKind`).
- All items re-exported under the `atomic-ops` feature (`AtomicRequest`,
  `AtomicResponse`, `AtomicResult`, `AtomicOperation`, `OperationTarget`,
  `OperationRef`, `ATOMIC_EXT_URI`).
- The `#[derive(JsonApi)]` attribute set: `type`, `case` on the struct;
  `id`, `lid`, `relationship`, `meta`, `links`, `rename`, `skip`, and
  relationship `type` on fields.
- The `#[derive(SortKey)]` attribute set: `#[sort(case)]` on the enum;
  `#[sort(rename)]` and `#[sort(alias)]` on variants.
- Default behaviours documented in the crate-level rustdoc and the
  [guide](https://github.com/rankitbishnoi/jsonapi_core/blob/main/docs/SUMMARY.md): the fuzzy-deserialization alias set, the
  `Option::None` → omitted-on-serialize rule, the `null` → `None` deserialize
  fall-through, the registry's silent skip on shape mismatch, the resolver's
  cycle detection.
- The minimum supported Rust version (MSRV).
- **OpenAPI line** (`jsonapi_openapi`, 0.x): the items re-exported at the
  `jsonapi_openapi` crate root (`register`, `schema_ref`, `SingleDocument`,
  `CollectionDocument`, `NullableDocument`, `ToOneDocument`, `ToManyDocument`,
  `ErrorDocument`, `identifier_schema`, `relationship_schema`,
  `json_api_content`, `json_api_request_body`, `json_api_response`,
  `error_response`, `JSON_API_MEDIA_TYPE`, the `params` module, `utoipa`, and
  under `atomic-ops` `AtomicRequestDocument`, `AtomicResponseDocument`,
  `ATOMIC_MEDIA_TYPE`, `atomic_request_body`, `atomic_response`); the
  `#[derive(JsonApiSchema)]` attribute set (`to_one`, `to_many`, `value_type`
  on fields; `name` on the struct); and the generated component names and
  schema shapes (`<T>`, `<T>Document`, `<T>CollectionDocument`,
  `<T>NullableDocument`, `<T>ToOneDocument`, `<T>ToManyDocument`,
  `JsonApiResource`, `JsonApiError`, `JsonApiErrorDocument`,
  `JsonApiAtomicRequest` and `JsonApiAtomicResponse` (both feature
  `atomic-ops`)), which become class names in generated clients. Renaming or
  removing any of these, or changing a schema's shape, is a breaking change (a
  minor bump while 0.x); adding components or optional properties is not.
  `jsonapi_openapi::__private` and the derive's generated code are not public
  API.

### What is *not* public API

- Anything inside a `pub(crate)` or private module path. Items not re-exported
  at the crate root may be relocated or removed in any release.
- Module paths. `jsonapi_core`'s modules (`jsonapi_core::model`,
  `jsonapi_core::links`, …) are reachable, but only the crate-root re-exports
  listed above are covered by SemVer — import from the root
  (`jsonapi_core::Resource`, not `jsonapi_core::model::Resource`).
- `jsonapi_core_validation`, in its entirety. It exists only so the runtime and
  the derive share one implementation; `jsonapi_core` pins it to an exact
  version and its API may change in any release.
- The exact text of error `Display` messages (the `Error` *enum variants* are
  public; the formatted strings are not).
- The exact alias ordering inside the fuzzy-deserialization fall-through chain
  (the *set* of accepted aliases is public; ties resolve in implementation
  order).
- Items marked `#[doc(hidden)]`, such as `jsonapi_core::__private`,
  `TypeInfo::required_attribute_aliases` and
  `TypeInfo::with_required_attribute_aliases`. They exist for
  derive-generated code and may change in any release. `TypeInfo`'s derived
  `PartialEq` compares the hidden alias lists too, so a derived `TypeInfo`
  can be unequal to a hand-built one with the same public fields.
- Internals of the `jsonapi_core_derive` proc-macro crate. Use the derive only
  through `jsonapi_core`'s `derive` feature; do not depend on
  `jsonapi_core_derive` directly.
- Unreleased items behind unstable feature flags (none currently exist; this
  applies to any future `unstable_*` flags).

### `#[non_exhaustive]` guarantees

All public enums (`PrimaryData`, `Document`, `RelationshipData`, `Identity`,
`Hreflang`, `Link`, `CaseConvention`, `MemberNameKind`, `Error`, …) carry
`#[non_exhaustive]`. New variants may be added in **minor** releases. Match
arms in consumer code must include a `_ =>` fall-through. The exceptions are
`Field` (`Absent` / `Null` / `Set`), which is deliberately exhaustive, like
`Option`, and `SortDir` (`Asc` / `Desc`), which is deliberately exhaustive
because a sort has only two directions.

Public data structs that track the JSON:API spec are sealed the same way
(`Resource`, `ResourceIdentifier`, `ApiError`, `ErrorSource`, `ErrorLinks`,
`LinkObject`, `Query`, `SortField`, `CaseConfig`, `TypeInfo`, the pagination
types including `PageWindow`, and the atomic types `AtomicRequest`,
`AtomicResponse`, `AtomicResult`, `OperationTarget`, `OperationRef`). New
fields may be added in **minor** releases, so build them with their
constructors and `with_*` setters (or `Default` plus field assignment) rather
than struct literals. `Relationship<T>` is deliberately not sealed.

### MSRV policy

The minimum supported Rust version is currently **1.94.1**. MSRV bumps require
a minor-version release (`1.x.0` on the core line, `0.x.0` on the HTTP and
OpenAPI lines) and will be called out in the
[changelog](https://github.com/rankitbishnoi/jsonapi_core/blob/main/CHANGELOG.md).

### Stability

The core line's public API described above is stable as of `1.0.0`. Breaking changes
to it require a major-version bump (`2.0.0`); new functionality ships in minor
releases and fixes in patch releases, per SemVer. A detailed changelog
accompanies every release so each upgrade has a clear migration path.

Conformance fixes that reject or correct input or output the JSON:API
specification forbids, and fixes for panics, may ship in a minor release. Each
is listed in the changelog with an *Upgrading* note.

### Changelog

See [`CHANGELOG.md`](https://github.com/rankitbishnoi/jsonapi_core/blob/main/CHANGELOG.md) for a release-by-release record.

## License

Licensed under either of [Apache License, Version 2.0](http://www.apache.org/licenses/LICENSE-2.0)
or [MIT license](http://opensource.org/licenses/MIT) at your option.
