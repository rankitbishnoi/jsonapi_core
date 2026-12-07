# jsonapi_openapi

Generate OpenAPI 3.1 schemas for [`jsonapi_core`](https://docs.rs/jsonapi_core)
resources with [`utoipa`](https://docs.rs/utoipa). Add `#[derive(JsonApiSchema)]`
next to `#[derive(JsonApi)]`; the derive reads the resource shape from the code
`JsonApi` already generated. Wire names, the `type` string and relationship
targets come from that code; `to_one` / `to_many` are declared by hand, and
`Option` attributes are nullable in the schema although core omits `None` when
serializing.

## Install

```toml
[dependencies]
jsonapi_openapi = "0.1"
# For #[derive(JsonApi)] and Relationship (the derive feature is on by default):
jsonapi_core = "1.1"
serde_json = "1"
```

The crate re-exports `utoipa` as `jsonapi_openapi::utoipa`, so building an
`OpenApi` from resources whose attributes are standard types (strings, numbers,
`Vec`, `serde_json::Value`, ...) needs no separate `utoipa` dependency. If you
`#[derive(ToSchema)]` on your own attribute types (a nested struct or enum),
also add `utoipa = "6"` (the same major): utoipa's derive expands to paths that
start with `utoipa::`, which the re-export does not provide. You still need
`jsonapi_core` (with the `derive` feature) for `#[derive(JsonApi)]` and
`Relationship`, and `serde_json` for the serialization step in the example.
Enable the `atomic-ops` feature for the Atomic Operations documents and media
type.

## Example

Every `#[jsonapi(relationship)]` field needs `#[jsonapi_schema(to_one)]` or
`#[jsonapi_schema(to_many)]`.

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

**Use `register`, not `ComponentsBuilder::schema_from`.** In utoipa 6,
`schema_from` inserts only the schema you pass and does not pull in the schemas
it references, so the `$ref` targets (`Article`, `JsonApiResource`, ...) would
be missing from the document. `register::<S>(builder)` inserts `S` plus every
schema it references. `JsonApiError` comes in via `register::<ErrorDocument>`.

## Attribute types and names

- An attribute type must implement `utoipa::ToSchema`.
- `Option<T>`, `Field<T>` and `Option<Field<T>>` attributes are unwrapped to
  `T` and accept `null`, so `Option<serde_json::Value>` works.
- For a type with no utoipa schema (`Uuid`, chrono types), name a stand-in with
  `#[jsonapi_schema(value_type = String)]` on the attribute field.
- `#[jsonapi_schema(name = "AdminUser")]` on the struct sets the component
  name. Use it when two resources share a Rust ident: `register` overwrites a
  component of the same name.
- An unknown `#[jsonapi(...)]` field key and a generic struct are compile
  errors.
- The derive needs `#[derive(JsonApi)]` on the same struct. With a
  hand-written `ResourceObject` impl whose `wire_member` returns `None` for an
  attribute or relationship field, the generated `schema()` panics.

## What is provided

- `#[derive(JsonApiSchema)]` with `#[jsonapi_schema(to_one | to_many)]` on
  relationships, `#[jsonapi_schema(value_type = ..)]` on attributes and
  `#[jsonapi_schema(name = "..")]` on the struct.
- Documents: `SingleDocument<T>`, `CollectionDocument<T>`,
  `NullableDocument<T>` (`data` may be `null`), `ToOneDocument<T>`,
  `ToManyDocument<T>`, `ErrorDocument`, and with `atomic-ops`
  `AtomicRequestDocument` and `AtomicResponseDocument`. The resource documents
  need `T` to implement `ResourceType` (normally via `#[derive(JsonApi)]`).
- `schema_ref::<S>()` for a `$ref` to a component, and `register::<S>()`.
- `identifier_schema(target_type)` and `relationship_schema(target_type,
  cardinality)` for resource identifiers and relationship objects; `None`
  accepts any `type`.
- Nullable values are `anyOf: [<schema>, {"type": "null"}]`.
- Media helpers: `JSON_API_MEDIA_TYPE`, `json_api_content`, `json_api_response`,
  `json_api_request_body`, `error_response` (also `register::<ErrorDocument>`),
  and with `atomic-ops` `ATOMIC_MEDIA_TYPE`, `atomic_request_body` and `atomic_response` (the response
  is keyed by the atomic media type, which is what `AtomicJsonApiResponse`
  sends).
- Query parameters in `params`: `include`, `fields`, `sort`, `filter`,
  `page_number`, `page_offset`, `page_cursor`. Page sizes have a `default` but
  no `maximum`: the server clamps them to `1..=max` instead of rejecting them,
  and the parameter description says so.

Responses and request bodies are declared as `application/vnd.api+json`.

## Component names

| Schema | Component name |
|--------|----------------|
| Resource `Article` | `Article` (the Rust ident, or `#[jsonapi_schema(name = "..")]`) |
| `SingleDocument<Article>` | `ArticleDocument` |
| `CollectionDocument<Article>` | `ArticleCollectionDocument` |
| `NullableDocument<Article>` | `ArticleNullableDocument` |
| `ToOneDocument<Article>` | `ArticleToOneDocument` |
| `ToManyDocument<Article>` | `ArticleToManyDocument` |
| Shared resource schema | `JsonApiResource` |
| `ErrorDocument` | `JsonApiErrorDocument` (references `JsonApiError`) |
| `AtomicRequestDocument` (`atomic-ops`) | `JsonApiAtomicRequest` |
| `AtomicResponseDocument` (`atomic-ops`) | `JsonApiAtomicResponse` |

`JsonApiResource`, `JsonApiError` and `JsonApiErrorDocument` are reserved for
the built-in components. `register` replaces a component of the same name
without a warning, so a resource with one of these names collides with the
built-in and only one of the two is kept; rename it with
`#[jsonapi_schema(name = "..")]`. A raw ident is used without `r#`
(`struct r#match` is `match`).

## Decisions

- Attributes are never marked `required`. Sparse fieldsets legally drop any
  attribute from a response. `type` is always required, and `id` is required
  when the id field is a `String` (not `Option<String>`).
- The resource `type` is a single-value enum, `{"type":"string","enum":["articles"]}`,
  because utoipa 6 has no `const` builder.
- `additionalProperties` is not set to `false`.
- `to_one` / `to_many` is mandatory on every relationship field. A missing,
  duplicated or misplaced `#[jsonapi_schema(...)]` is a compile error.
- A relationship to the untyped `jsonapi_core::Resource` produces a linkage
  whose `type` is a plain string with no enum.
- `jsonapi_openapi` depends on utoipa 6. While this crate is 0.x, a utoipa
  major bump is a minor bump here (0.1 to 0.2); `jsonapi_core` has no utoipa
  dependency.

There is no `utoipa-axum` integration in 0.1; you assemble paths yourself.

## Examples

`examples/openapi_spec.rs` describes a small API (a paginated, sortable and
filterable collection, a single resource, a create request body and error
responses) and prints the OpenAPI document as JSON. With `atomic-ops` it also
describes an Atomic Operations endpoint.

```sh
cargo run -p jsonapi_openapi --example openapi_spec
cargo run -p jsonapi_openapi --example openapi_spec --features atomic-ops
```

## Serving the document

If you serve the spec from an axum app that uses `JsonApiLayer`, mount
`/openapi.json` outside that layer. `JsonApiLayer` answers `406` to
`Accept: application/json`, which Swagger UI and code generators send. See the
[showcase backend](https://github.com/rankitbishnoi/jsonapi_core/blob/main/examples/backend/src/openapi.rs)
for a complete example.

## License

Licensed under either of [Apache License, Version 2.0](http://www.apache.org/licenses/LICENSE-2.0)
or [MIT license](http://opensource.org/licenses/MIT) at your option.
