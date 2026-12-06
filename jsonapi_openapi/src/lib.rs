//! OpenAPI 3.1 schemas for `jsonapi_core` resources, built on `utoipa`.
//!
//! Derive [`JsonApiSchema`] next to `jsonapi_core::JsonApi`. Every
//! `#[jsonapi(relationship)]` field must carry `#[jsonapi_schema(to_one)]` or
//! `#[jsonapi_schema(to_many)]`.
//!
//! # Attribute types
//!
//! `Option<T>`, `Field<T>` and `Option<Field<T>>` attributes are unwrapped to
//! `T` and accept `null`. `T` must implement `utoipa::ToSchema`; its
//! `PartialSchema::schema` gives the schema and its `ToSchema::schemas` adds
//! the components it references. For a type with no schema (`Uuid`, chrono
//! types), name a stand-in with the same JSON shape on the attribute field:
//! `#[jsonapi_schema(value_type = String)]`.
//!
//! To `#[derive(ToSchema)]` on your own attribute types, add `utoipa = "6"`
//! as a direct dependency: utoipa's derive expands to paths that start with
//! `utoipa::`, so the re-export [`utoipa`] is not enough for it.
//! Building an `OpenApi` needs only the re-export.
//!
//! # Component name
//!
//! The component name is the Rust ident (without `r#`) unless the struct
//! carries `#[jsonapi_schema(name = "AdminUser")]`. [`register`] overwrites a
//! component of the same name, so rename one of two resources that share an
//! ident. The names `JsonApiResource`, `JsonApiError` and
//! `JsonApiErrorDocument` are taken by this crate's own components; a resource
//! with one of those names collides with the built-in and `register` keeps
//! only one of the two.
//!
//! # Panics
//!
//! A derived `schema()` panics if the type's `ResourceObject` impl is written
//! by hand and its `wire_member` returns `None` for an attribute or
//! relationship field. Derive `jsonapi_core::JsonApi` on the same struct.
//!
//! # Compile errors
//!
//! An unknown field `#[jsonapi(...)]` key is a compile error
//! (``jsonapi_openapi does not recognise `#[jsonapi(<key>)]`; upgrade
//! jsonapi_openapi``), and so is a generic struct.
//!
//! # Example
//!
//! ```rust
//! use jsonapi_core::{JsonApi, Relationship};
//! use jsonapi_openapi::utoipa::openapi::path::{HttpMethod, OperationBuilder, PathItem, PathsBuilder};
//! use jsonapi_openapi::utoipa::openapi::{ComponentsBuilder, InfoBuilder, OpenApiBuilder};
//! use jsonapi_openapi::{
//!     CollectionDocument, ErrorDocument, JsonApiSchema, SingleDocument, error_response,
//!     json_api_response, params, register, schema_ref,
//! };
//!
//! #[derive(Debug, Clone, JsonApi, JsonApiSchema)]
//! #[jsonapi(type = "people")]
//! struct Person {
//!     #[jsonapi(id)]
//!     id: String,
//!     name: String,
//! }
//!
//! #[derive(Debug, Clone, JsonApi, JsonApiSchema)]
//! #[jsonapi(type = "articles", case = "camelCase")]
//! struct Article {
//!     #[jsonapi(id)]
//!     id: String,
//!     title: String,
//!     published_at: Option<String>,
//!     #[jsonapi(relationship)]
//!     #[jsonapi_schema(to_one)]
//!     author: Relationship<Person>,
//! }
//!
//! let list = OperationBuilder::new()
//!     .summary(Some("List articles"))
//!     .parameter(params::include())
//!     .parameter(params::fields::<Article>())
//!     .parameters(Some(params::page_number(1, 50)))
//!     .response(
//!         "200",
//!         json_api_response("OK", schema_ref::<CollectionDocument<Article>>()),
//!     )
//!     .response("400", error_response("Invalid request"))
//!     .build();
//!
//! let mut components = ComponentsBuilder::new();
//! components = register::<CollectionDocument<Article>>(components);
//! components = register::<SingleDocument<Article>>(components);
//! components = register::<ErrorDocument>(components);
//!
//! let api = OpenApiBuilder::new()
//!     .info(InfoBuilder::new().title("Blog").version("1.0.0").build())
//!     .paths(
//!         PathsBuilder::new()
//!             .path("/articles", PathItem::new(HttpMethod::Get, list))
//!             .build(),
//!     )
//!     .components(Some(components.build()))
//!     .build();
//!
//! let json = serde_json::to_value(&api).unwrap();
//! let schemas = &json["components"]["schemas"];
//! assert!(schemas["Article"].is_object());
//! assert!(schemas["ArticleCollectionDocument"].is_object());
//! assert!(schemas["JsonApiResource"].is_object());
//! assert!(schemas["JsonApiErrorDocument"].is_object());
//! assert!(json["paths"]["/articles"]["get"]["responses"]["200"]["content"]
//!     ["application/vnd.api+json"]
//!     .is_object());
//! ```
//!
//! # Register, do not `schema_from`
//!
//! utoipa 6's `ComponentsBuilder::schema_from` inserts only the schema you pass
//! and does not pull in the schemas it references. Use [`register`], which
//! inserts the schema plus everything it references.
//!
//! # Features
//!
//! `atomic-ops` adds `AtomicRequestDocument`, `AtomicResponseDocument`,
//! `ATOMIC_MEDIA_TYPE`, `atomic_request_body` and `atomic_response`.
#![deny(missing_docs)]
#![cfg_attr(docsrs, feature(doc_cfg))]

mod document;
mod media;
pub mod params;
mod resource;

#[cfg(feature = "atomic-ops")]
#[cfg_attr(docsrs, doc(cfg(feature = "atomic-ops")))]
pub use document::{AtomicRequestDocument, AtomicResponseDocument};
pub use document::{
    CollectionDocument, ErrorDocument, NullableDocument, SingleDocument, ToManyDocument,
    ToOneDocument, register, schema_ref,
};
pub use jsonapi_openapi_derive::JsonApiSchema;
#[cfg(feature = "atomic-ops")]
#[cfg_attr(docsrs, doc(cfg(feature = "atomic-ops")))]
pub use media::{ATOMIC_MEDIA_TYPE, atomic_request_body, atomic_response};
pub use media::{
    JSON_API_MEDIA_TYPE, error_response, json_api_content, json_api_request_body, json_api_response,
};
pub use resource::{identifier_schema, relationship_schema};
pub use utoipa;

#[doc(hidden)]
pub use jsonapi_core;

/// Compiles and runs the README's Rust blocks as doctests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;

#[doc(hidden)]
pub mod __private {
    pub use crate::resource::ResourceSchemaBuilder;
}
