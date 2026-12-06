# jsonapi_openapi_derive

Derive macro for [`jsonapi_openapi`](https://docs.rs/jsonapi_openapi). Do not
depend on this crate directly; use `jsonapi_openapi::JsonApiSchema`, which
re-exports it. See the `jsonapi_openapi` documentation for the generated
component names and schema shapes.

## Usage

Derive `JsonApiSchema` next to `JsonApi`. Every relationship field needs
`#[jsonapi_schema(to_one)]` or `#[jsonapi_schema(to_many)]`:

```rust,ignore
use jsonapi_core::{JsonApi, Relationship};
use jsonapi_openapi::JsonApiSchema;

#[derive(Debug, Clone, JsonApi, JsonApiSchema)]
#[jsonapi(type = "articles")]
#[jsonapi_schema(name = "BlogArticle")]
struct Article {
    #[jsonapi(id)]
    id: String,
    title: String,
    #[jsonapi_schema(value_type = String)]
    published: Option<uuid::Uuid>,
    #[jsonapi(relationship)]
    #[jsonapi_schema(to_one)]
    author: Relationship<Person>,
}
```

Attributes: `to_one` and `to_many` on relationship fields, `value_type = T` on
attribute fields whose type has no `utoipa` schema, and `name = "..."` on the
struct to override the component name.

## License

Licensed under either of [Apache License, Version 2.0](http://www.apache.org/licenses/LICENSE-2.0)
or [MIT license](http://opensource.org/licenses/MIT) at your option.
