# jsonapi_openapi_derive

[![Crates.io](https://img.shields.io/crates/v/jsonapi_openapi_derive.svg)](https://crates.io/crates/jsonapi_openapi_derive)
[![Documentation](https://docs.rs/jsonapi_openapi_derive/badge.svg)](https://docs.rs/jsonapi_openapi_derive)
[![License](https://img.shields.io/crates/l/jsonapi_openapi_derive.svg)](#license)

The `#[derive(JsonApiSchema)]` macro behind
[`jsonapi_openapi`](https://crates.io/crates/jsonapi_openapi). Don't depend on this crate
directly: use `jsonapi_openapi::JsonApiSchema`, which re-exports it.

Part of the [jsonapi_core workspace](https://github.com/rankitbishnoi/jsonapi_core), OpenAPI
release line.

Derive it next to `#[derive(JsonApi)]`. Attributes: `#[jsonapi_schema(to_one)]` or
`#[jsonapi_schema(to_many)]` on every relationship field, `#[jsonapi_schema(value_type = T)]`
on an attribute whose type has no `utoipa` schema, and `#[jsonapi_schema(name = "..")]` on the
struct to rename the component. See the
[`jsonapi_openapi` README](https://crates.io/crates/jsonapi_openapi) for an example and the
[OpenAPI chapter](https://rankitbishnoi.github.io/jsonapi_core/openapi.html) of the guide for
the generated schemas.

## License

Licensed under either of [Apache License, Version 2.0](http://www.apache.org/licenses/LICENSE-2.0)
or [MIT license](http://opensource.org/licenses/MIT) at your option.
