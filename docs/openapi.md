# OpenAPI Generation

`jsonapi_openapi` generates OpenAPI 3.1 schemas for `jsonapi_core` resources
using [`utoipa`](https://docs.rs/utoipa) 6. It is a separate crate: `jsonapi_core`
has no utoipa dependency, and a utoipa major bump only bumps `jsonapi_openapi`
(a minor bump while it is 0.x).

```toml
[dependencies]
jsonapi_openapi = "0.1"
# For #[derive(JsonApi)] and Relationship (the derive feature is on by default):
jsonapi_core = "1.2"
serde_json = "1"
```

`jsonapi_openapi::utoipa` re-exports utoipa, which is enough to build an
`OpenApi`. If you `#[derive(ToSchema)]` on your own attribute types (a nested
struct or enum), also add `utoipa = "6"` (the same major): utoipa's derive
expands to paths that start with `utoipa::`, which the re-export does not
provide.

## Deriving a schema

Add `#[derive(JsonApiSchema)]` next to `#[derive(JsonApi)]`. The derive only
classifies fields (id, lid, attributes, relationships, meta, links, skipped
fields). Wire names, the type string and relationship targets come at runtime
from the code `JsonApi` generated, so `case` and `rename` are reflected as they
serialize. `to_one` / `to_many` are declared by hand, and `Option` attributes
are nullable in the schema although core omits `None` when serializing.

Relationships need one extra attribute, because cardinality cannot be read from
`Relationship<T>`:

```rust
# use jsonapi_core::{JsonApi, Relationship};
# use jsonapi_openapi::JsonApiSchema;
# #[derive(Debug, Clone, JsonApi, JsonApiSchema)]
# #[jsonapi(type = "people")]
# struct Person { #[jsonapi(id)] id: String, name: String }
#[derive(Debug, Clone, JsonApi, JsonApiSchema)]
#[jsonapi(type = "articles", case = "camelCase")]
struct Article {
    #[jsonapi(id)]
    id: String,
    title: String,
    #[jsonapi(relationship)]
    #[jsonapi_schema(to_one)]
    author: Relationship<Person>,
}
```

Each of these is a compile error with a message naming the fix: a relationship
without `to_one` / `to_many`, the attribute on a non-relationship field, both
`to_one` and `to_many`, and an unknown key.

### Attribute types

An attribute's type must implement `utoipa::ToSchema`: its `PartialSchema`
gives the schema, and `ToSchema::schemas` adds the components it references.
The derive unwraps `Option<T>`, `Field<T>` and `Option<Field<T>>` to `T` first and marks
the attribute as accepting `null`, so `Option<serde_json::Value>` works even
though utoipa has no schema for `Option<Value>`. `Vec<T>` is left as is and
becomes an array.

A type with no `ToSchema` of its own, such as `uuid::Uuid` or a chrono
type, does not compile. Name a type with the same JSON shape instead with
`#[jsonapi_schema(value_type = ..)]`. The orphan rule stops you from
implementing `ToSchema` for a foreign type, and this needs no impl:

```rust
# use jsonapi_core::JsonApi;
# use jsonapi_openapi::JsonApiSchema;
# #[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
# struct Uuid(String);
#[derive(Debug, Clone, JsonApi, JsonApiSchema)]
#[jsonapi(type = "orders")]
struct Order {
    #[jsonapi(id)]
    id: String,
    #[jsonapi_schema(value_type = String)]
    tracking_id: Uuid,
    // The wrapper still makes it nullable: the schema is `String` or `null`.
    #[jsonapi_schema(value_type = String)]
    refund_id: Option<Uuid>,
}
```

`value_type` is valid on attribute fields only; the type must implement
`utoipa::ToSchema`. Relationships keep `to_one` / `to_many`.

### Component name

The component name is the Rust ident (a raw ident without `r#`). Two resources with the same ident in
different modules (`admin::User`, `public::User`) would collide, and
`register` overwrites an existing component of the same name without warning.
Give one of them another name:

```rust
# use jsonapi_core::JsonApi;
# use jsonapi_openapi::JsonApiSchema;
#[derive(Debug, Clone, JsonApi, JsonApiSchema)]
#[jsonapi(type = "users")]
#[jsonapi_schema(name = "AdminUser")]
struct User {
    #[jsonapi(id)]
    id: String,
}
```

The name must be non-empty and use only ASCII letters, digits, `.`, `-` and
`_` (the characters OpenAPI allows in a component key); anything else is a
compile error. The document schemas follow the name: `AdminUserDocument`,
`AdminUserCollectionDocument`, and so on.

`JsonApiResource`, `JsonApiError` and `JsonApiErrorDocument` are the names of
the built-in components. A resource with one of these names collides with the
built-in, and `register` keeps only one of the two, so rename it.

### Strict keys and generics

The derive reads the field `#[jsonapi(...)]` keys it knows: `id`, `lid`,
`relationship`, `meta`, `links`, `skip`, `rename` and `type`. Any other key is
a compile error (``jsonapi_openapi does not recognise `#[jsonapi(<key>)]`;
upgrade jsonapi_openapi``), so a field kind added to a newer `jsonapi_core` is
not silently treated as an attribute. Generic structs are rejected
(`#[derive(JsonApiSchema)] does not support generic structs`).

The derive reads wire names from the `ResourceObject::wire_member` that
`#[derive(JsonApi)]` generates. On a type whose `ResourceObject` impl is
written by hand and returns `None` for an attribute or relationship field, the
generated `schema()` panics with a message naming the type and the field.

## Building an OpenApi document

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

### Use `register`

**Use `register`, not `ComponentsBuilder::schema_from`.** In utoipa 6,
`schema_from` inserts only the schema you pass and does not pull in the schemas
it references, so the `$ref` targets (`Article`, `JsonApiResource`, ...) would
be missing from the document. `register::<S>(builder)` inserts `S` plus every
schema it references. `JsonApiError` comes in via `register::<ErrorDocument>`.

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

## Documents

`SingleDocument<T>` and `CollectionDocument<T>` describe `data` (an object or an
array of `$ref`s to the resource), `included` (an array of `JsonApiResource`),
and `links`, `meta` and `jsonapi`. `NullableDocument<T>` is the same with `data`
as the resource or `null`, for a to-one related-resource endpoint such as
`GET /articles/1/author` when the article may have no author. These three need
`T` to implement `ResourceType` (normally via `#[derive(JsonApi)]`).
`ToOneDocument<T>` has `data` as an identifier or `null`; `ToManyDocument<T>`
has an array of identifiers. `ErrorDocument` describes `errors` plus the
optional `meta`, `jsonapi` and `links`.

Every nullable value (an `Option` or `Field` attribute, to-one linkage,
`NullableDocument` data) is `anyOf: [<schema>, {"type": "null"}]`. It is not
`oneOf`, because a schema that already accepts `null`, such as utoipa's `{}` for
`serde_json::Value`, would match both branches and `oneOf` would reject `null`.

Identifiers require `id` or `lid`, so an identifier that carries only `lid`
validates. The schema is
`allOf: [<identifier object>, {anyOf: [{required: [id]}, {required: [lid]}]}]`
(each `anyOf` branch also says `type: object`, so the schema survives a serde
round-trip through utoipa).
`identifier_schema(target_type)` and `relationship_schema(target_type,
cardinality)` expose these building blocks; pass `None` as `target_type` to
accept any `type`.

## Media types

Responses and request bodies are declared as `application/vnd.api+json`:
`json_api_content`, `json_api_response` and `json_api_request_body` wrap a
schema accordingly. `error_response` builds an error response that references
the error document; call `register::<ErrorDocument>` so the referenced
components exist.

## Query parameters

The `params` module builds utoipa `Parameter`s for the standard JSON:API query
families:

| Function | Parameters |
|----------|------------|
| `params::include()` | `include` |
| `params::fields::<T>()` | `fields[TYPE]` for `T` |
| `params::sort::<S>()` | `sort`, listing each key of `S` ascending and descending |
| `params::filter(key)` | `filter[key]` |
| `params::page_number(default, max)` | `page[number]`, `page[size]` |
| `params::page_offset(default, max)` | `page[offset]`, `page[limit]` |
| `params::page_cursor(default, max)` | `page[after]`, `page[before]`, `page[size]` |

Page sizes (`page[size]`, `page[limit]`) carry `default` but no `maximum`. The
server clamps them to `1..=max` rather than rejecting them, so a client that
validates requests against the spec must be allowed to send any non-negative
value; the parameter description states the clamp. `page[number]` likewise
accepts `0`, which the server treats as page 1.

## Atomic Operations

With the `atomic-ops` feature, `AtomicRequestDocument` and
`AtomicResponseDocument` describe `atomic:operations` and `atomic:results`
(both required; each result has optional `data`, `meta` and `links`, and the
response has optional top-level `jsonapi`, `meta` and `links`),
`ATOMIC_MEDIA_TYPE` is the media type with the extension,
`atomic_request_body()` is a ready-made request body, and
`atomic_response(description)` is a ready-made response keyed by the same media
type (what `AtomicJsonApiResponse` sends). See
[Feature Flags](./feature-flags.md).

## Design decisions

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

## Serving the spec

Mount `/openapi.json` outside `JsonApiLayer`. The layer answers `406` to
`Accept: application/json`, which Swagger UI and code generators send, so a spec
route behind it is unreachable for them.

```rust
# use axum::{Router, routing::get};
# use jsonapi_axum::JsonApiLayer;
# async fn openapi_json() -> &'static str { "{}" }
# let api_routes_with_json_api_layer: Router = Router::new().layer(JsonApiLayer::new());
# let _app: Router =
Router::new()
    .route("/openapi.json", get(openapi_json))
    .merge(api_routes_with_json_api_layer)
# ;
```

`examples/backend/src/openapi.rs` in the repository describes the whole showcase
API this way, and its tests validate real responses against the generated
components. For a self-contained program that prints a spec, run
`cargo run -p jsonapi_openapi --example openapi_spec`.

There is no `utoipa-axum` integration in 0.1.
