# jsonapi_core_derive

[![Crates.io](https://img.shields.io/crates/v/jsonapi_core_derive.svg)](https://crates.io/crates/jsonapi_core_derive)
[![Documentation](https://docs.rs/jsonapi_core_derive/badge.svg)](https://docs.rs/jsonapi_core_derive)
[![License](https://img.shields.io/crates/l/jsonapi_core_derive.svg)](#license)

The `#[derive(JsonApi)]` and `#[derive(SortKey)]` macros behind
[`jsonapi_core`](https://crates.io/crates/jsonapi_core). Don't depend on this crate
directly: `jsonapi_core` re-exports both macros through its default `derive` feature.

Part of the [jsonapi_core workspace](https://github.com/rankitbishnoi/jsonapi_core), core
release line.

```toml
[dependencies]
jsonapi_core = "1.2"
# With jsonapi_core 1.1.0 or earlier, also add serde = "1": those versions'
# derive names ::serde directly.
```

```rust
use jsonapi_core::JsonApi;

#[derive(JsonApi)]
#[jsonapi(type = "articles")]
struct Article {
    #[jsonapi(id)]
    id: String,
    title: String,
}
```

Struct attributes: `type`, `case`. Field attributes: `id`, `lid`, `relationship` (with an
optional target `type`), `meta`, `links`, `rename`, `skip`. `#[derive(SortKey)]` takes
`#[sort(case)]` on the enum and `#[sort(rename)]` / `#[sort(alias)]` on variants. See the
[derive macro reference](https://rankitbishnoi.github.io/jsonapi_core/derive-macro-reference.html)
and the [`jsonapi_core` API docs](https://docs.rs/jsonapi_core).

## License

Licensed under either of [Apache License, Version 2.0](http://www.apache.org/licenses/LICENSE-2.0)
or [MIT license](http://opensource.org/licenses/MIT) at your option.
