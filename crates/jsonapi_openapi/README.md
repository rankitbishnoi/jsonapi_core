# jsonapi_openapi

[![Crates.io](https://img.shields.io/crates/v/jsonapi_openapi.svg)](https://crates.io/crates/jsonapi_openapi)
[![Documentation](https://docs.rs/jsonapi_openapi/badge.svg)](https://docs.rs/jsonapi_openapi)
[![CI](https://github.com/rankitbishnoi/jsonapi_core/actions/workflows/ci.yml/badge.svg)](https://github.com/rankitbishnoi/jsonapi_core/actions/workflows/ci.yml)
[![MSRV](https://img.shields.io/badge/MSRV-1.94.1-blue.svg)](https://github.com/rankitbishnoi/jsonapi_core/blob/main/README.md#msrv-policy)
[![License](https://img.shields.io/crates/l/jsonapi_openapi.svg)](#license)

OpenAPI 3.1 schemas for [`jsonapi_core`](https://crates.io/crates/jsonapi_core) resources,
built on [`utoipa`](https://docs.rs/utoipa): add `#[derive(JsonApiSchema)]` next to
`#[derive(JsonApi)]`.

Part of the [jsonapi_core workspace](https://github.com/rankitbishnoi/jsonapi_core), OpenAPI
release line.

## Install

```toml
[dependencies]
jsonapi_openapi = "0.1"
jsonapi_core = "1.2" # for #[derive(JsonApi)] and Relationship
serde = "1"          # only with jsonapi_core 1.1.0 or earlier, whose derive names ::serde
serde_json = "1"     # to serialize the OpenAPI document
```

Requires Rust **1.94.1+**. `utoipa` is re-exported as `jsonapi_openapi::utoipa`; add
`utoipa = "6"` yourself only if you `#[derive(ToSchema)]` on your own attribute types.

## Quick start

```rust
use jsonapi_core::JsonApi;
use jsonapi_openapi::utoipa::openapi::{ComponentsBuilder, OpenApiBuilder};
use jsonapi_openapi::{JsonApiSchema, SingleDocument, register};

#[derive(Debug, Clone, JsonApi, JsonApiSchema)]
#[jsonapi(type = "people")]
struct Person {
    #[jsonapi(id)]
    id: String,
    name: String,
}

// `register` adds the document schema and every schema it references.
let components = register::<SingleDocument<Person>>(ComponentsBuilder::new()).build();
let api = OpenApiBuilder::new().components(Some(components)).build();

let json = serde_json::to_value(&api).unwrap();
assert!(json["components"]["schemas"]["PersonDocument"].is_object());
assert!(json["components"]["schemas"]["Person"].is_object());
```

## Describing an endpoint

Every `#[jsonapi(relationship)]` field needs `#[jsonapi_schema(to_one)]` or
`#[jsonapi_schema(to_many)]`. Query parameters, responses and error documents come from
helpers:

```rust
use jsonapi_core::{JsonApi, Relationship};
use jsonapi_openapi::utoipa::openapi::path::{HttpMethod, OperationBuilder, PathItem, PathsBuilder};
use jsonapi_openapi::utoipa::openapi::{ComponentsBuilder, InfoBuilder, OpenApiBuilder};
use jsonapi_openapi::{
    CollectionDocument, ErrorDocument, JsonApiSchema, SingleDocument, error_response,
    json_api_response, params, register, schema_ref,
};

#[derive(Debug, Clone, JsonApi, JsonApiSchema)]
#[jsonapi(type = "people")]
struct Person {
    #[jsonapi(id)]
    id: String,
    name: String,
}

#[derive(Debug, Clone, JsonApi, JsonApiSchema)]
#[jsonapi(type = "articles", case = "camelCase")]
struct Article {
    #[jsonapi(id)]
    id: String,
    title: String,
    published_at: Option<String>,
    #[jsonapi(relationship)]
    #[jsonapi_schema(to_one)]
    author: Relationship<Person>,
}

let list = OperationBuilder::new()
    .summary(Some("List articles"))
    .parameter(params::include())
    .parameter(params::fields::<Article>())
    .parameters(Some(params::page_number(1, 50)))
    .response(
        "200",
        json_api_response("OK", schema_ref::<CollectionDocument<Article>>()),
    )
    .response("400", error_response("Invalid request"))
    .build();

let mut components = ComponentsBuilder::new();
components = register::<CollectionDocument<Article>>(components);
components = register::<SingleDocument<Article>>(components);
components = register::<ErrorDocument>(components);

let api = OpenApiBuilder::new()
    .info(InfoBuilder::new().title("Blog").version("1.0.0").build())
    .paths(
        PathsBuilder::new()
            .path("/articles", PathItem::new(HttpMethod::Get, list))
            .build(),
    )
    .components(Some(components.build()))
    .build();

let json = serde_json::to_value(&api).unwrap();
let schemas = &json["components"]["schemas"];
assert!(schemas["Article"].is_object());
assert!(schemas["ArticleCollectionDocument"].is_object());
assert!(schemas["JsonApiResource"].is_object());
assert!(schemas["JsonApiErrorDocument"].is_object());
assert!(json["paths"]["/articles"]["get"]["responses"]["200"]["content"]
    ["application/vnd.api+json"]
    .is_object());
```

Use `register`, not utoipa's `ComponentsBuilder::schema_from`: in utoipa 6, `schema_from`
inserts only the schema you pass, so the `$ref` targets would be missing from the document.

## What you get

- `#[derive(JsonApiSchema)]`: `to_one` / `to_many` on relationships, `value_type = T` for
  attribute types without a utoipa schema (`Uuid`, chrono types), `name = ".."` to rename the
  component.
- Documents: `SingleDocument<T>`, `CollectionDocument<T>`, `NullableDocument<T>`,
  `ToOneDocument<T>`, `ToManyDocument<T>` and `ErrorDocument`, registered as `<T>Document`,
  `<T>CollectionDocument`, and so on. Component names are public API.
- `register`, `schema_ref`, `identifier_schema` and `relationship_schema`.
- Request and response helpers for `application/vnd.api+json`: `json_api_content`,
  `json_api_request_body`, `json_api_response`, `error_response`.
- Query parameters in `params`: `include`, `fields`, `sort`, `filter`, `page_number`,
  `page_offset`, `page_cursor`.

Serving the document from an axum app that uses `JsonApiLayer`? Mount `/openapi.json`
outside the layer: it answers `406` to the `Accept: application/json` that Swagger UI and
code generators send. There is no `utoipa-axum` integration in 0.1.

## Feature flags

| Feature | Default | Adds |
|---------|---------|------|
| `atomic-ops` | no | `AtomicRequestDocument`, `AtomicResponseDocument`, `ATOMIC_MEDIA_TYPE`, `atomic_request_body` and `atomic_response`. |

## Examples

[`openapi_spec`](https://github.com/rankitbishnoi/jsonapi_core/blob/openapi-v0.1.1/crates/jsonapi_openapi/examples/openapi_spec.rs)
describes a paginated, sortable and filterable collection, a single resource, a create body
and error responses, and prints the OpenAPI document. The
[showcase backend](https://github.com/rankitbishnoi/jsonapi_core/blob/openapi-v0.1.1/examples/backend/src/openapi.rs)
serves one from axum. In a clone of the repository:

```sh
cargo run -p jsonapi_openapi --example openapi_spec
cargo run -p jsonapi_openapi --example openapi_spec --features atomic-ops
```

## Documentation

- [API reference on docs.rs](https://docs.rs/jsonapi_openapi)
- [OpenAPI generation](https://rankitbishnoi.github.io/jsonapi_core/openapi.html) in the
  jsonapi_core Guide: every component name, nullable and required rules, and the design
  decisions

## Related crates

- [`jsonapi_core`](https://crates.io/crates/jsonapi_core): the resources these schemas describe.
- [`jsonapi_axum`](https://crates.io/crates/jsonapi_axum): serve those resources with axum.

## Versioning

`jsonapi_openapi` is on the OpenAPI release line (0.x, tags `openapi-v<version>`) with
`jsonapi_openapi_derive`. It exposes utoipa 6, so a utoipa major is a minor bump here. See the
[versioning policy](https://github.com/rankitbishnoi/jsonapi_core/blob/main/README.md#versioning-policy)
and the [changelog](https://github.com/rankitbishnoi/jsonapi_core/blob/main/CHANGELOG.md).

## License

Licensed under either of [Apache License, Version 2.0](http://www.apache.org/licenses/LICENSE-2.0)
or [MIT license](http://opensource.org/licenses/MIT) at your option.
