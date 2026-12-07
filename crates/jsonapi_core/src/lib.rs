#![cfg_attr(docsrs, feature(doc_cfg))]
//! # jsonapi_core
//!
//! A typed [JSON:API v1.1](https://jsonapi.org/format/) serialization library for Rust.
//!
//! `jsonapi_core` gives you a complete type model for JSON:API documents — resources,
//! relationships, links, errors — with a derive macro that handles the envelope format
//! so you work with plain Rust structs. It also provides a query builder, content
//! negotiation, sparse fieldset filtering, and a registry for resolving `included`
//! resources.
//!
//! # Defining a Resource
//!
//! Use `#[derive(JsonApi)]` to map a Rust struct to a JSON:API resource. Fields become
//! attributes by default. Annotate relationships, meta, and links explicitly.
//!
//! ```
//! # #[cfg(feature = "derive")] {
//! use jsonapi_core::{JsonApi, Relationship};
//!
//! #[derive(Debug, Clone, PartialEq, JsonApi)]
//! #[jsonapi(type = "articles")]
//! struct Article {
//!     #[jsonapi(id)]
//!     id: String,
//!     title: String,
//!     body: String,
//!     #[jsonapi(relationship, type = "people")]
//!     author: Relationship<Person>,
//! }
//!
//! #[derive(Debug, Clone, PartialEq, JsonApi)]
//! #[jsonapi(type = "people")]
//! struct Person {
//!     #[jsonapi(id)]
//!     id: String,
//!     name: String,
//! }
//! # }
//! ```
//!
//! # Serializing
//!
//! Wrap a resource in a [`Document`] and serialize with serde. The derive macro produces
//! the JSON:API envelope (`type`, `id`, `attributes`, `relationships`).
//!
//! ```
//! # #[cfg(feature = "derive")] {
//! # use jsonapi_core::{JsonApi, Relationship, Document, PrimaryData,
//! #     RelationshipData, ResourceIdentifier, ResourceObject};
//! # #[derive(Debug, Clone, PartialEq, JsonApi)]
//! # #[jsonapi(type = "articles")]
//! # struct Article {
//! #     #[jsonapi(id)]
//! #     id: String,
//! #     title: String,
//! #     body: String,
//! #     #[jsonapi(relationship, type = "people")]
//! #     author: Relationship<Person>,
//! # }
//! # #[derive(Debug, Clone, PartialEq, JsonApi)]
//! # #[jsonapi(type = "people")]
//! # struct Person {
//! #     #[jsonapi(id)]
//! #     id: String,
//! #     name: String,
//! # }
//! let article = Article {
//!     id: "1".into(),
//!     title: "JSON:API paints my bikeshed!".into(),
//!     body: "The shortest article. Ever.".into(),
//!     author: Relationship::new(RelationshipData::ToOne(Some(
//!         ResourceIdentifier::new("people", "9"),
//!     ))),
//! };
//!
//! let doc: Document<Article> = Document::Data {
//!     data: PrimaryData::Single(Box::new(article)),
//!     included: vec![],
//!     meta: None,
//!     jsonapi: None,
//!     links: None,
//! };
//!
//! let json = serde_json::to_string_pretty(&doc).unwrap();
//! assert!(json.contains("\"type\": \"articles\""));
//! # }
//! ```
//!
//! # Deserializing and the Registry
//!
//! Parse a JSON:API response and use the [`Registry`] to look up included resources.
//! [`Document<P>`](Document) is generic over the primary type `P` and, separately, the
//! included type (which defaults to [`Resource`] so mixed `included` arrays Just Work).
//! Write `Document<Article>` for a typed primary with dynamic included, `Document<Resource>`
//! for fully dynamic, or `Document<Article, Article>` for a homogeneous typed document.
//!
//! ```
//! # #[cfg(feature = "derive")] {
//! use jsonapi_core::{JsonApi, Document, PrimaryData, Resource, ResourceObject};
//!
//! #[derive(Debug, Clone, PartialEq, JsonApi)]
//! #[jsonapi(type = "people")]
//! struct Person {
//!     #[jsonapi(id)]
//!     id: String,
//!     name: String,
//! }
//!
//! let json = r#"{
//!     "data": {
//!         "type": "articles", "id": "1",
//!         "attributes": {"title": "Hello JSON:API"},
//!         "relationships": {
//!             "author": {"data": {"type": "people", "id": "9"}}
//!         }
//!     },
//!     "included": [{
//!         "type": "people", "id": "9",
//!         "attributes": {"name": "Dan Gebhardt"}
//!     }]
//! }"#;
//!
//! let doc: Document<Resource> = serde_json::from_str(json).unwrap();
//! let registry = doc.registry().unwrap();
//!
//! // Typed lookup — deserializes the stored Value into a Person
//! let author: Person = registry.get_by_id("people", "9").unwrap();
//! assert_eq!(author.name, "Dan Gebhardt");
//! # }
//! ```
//!
//! # Document Accessors
//!
//! Pattern-matching on [`Document`] and [`PrimaryData`] for the common single-primary
//! case is verbose. The accessors on [`Document`] do the unwrap for you and return
//! [`Error::UnexpectedDocumentShape`] when the shape is wrong:
//!
//! - [`Document::into_single`] / [`Document::into_many`] / [`Document::into_meta`] — consuming.
//! - [`Document::try_as_single`] / [`Document::try_as_many`] / [`Document::primary`] / [`Document::included`] — borrowing.
//! - [`Document::parse`] / [`Document::from_slice`] / [`Document::from_value`] —
//!   parse with a structural pre-pass that surfaces
//!   [`Error::TypeMismatch`], [`Error::MalformedRelationship`],
//!   [`Error::MissingAttribute`], and [`Error::FullLinkageViolation`]
//!   as typed errors instead of `serde_json::Error` strings.
//!
//! ```
//! # use jsonapi_core::{Document, Resource, ResourceObject};
//! let json = r#"{"data":{"type":"articles","id":"1","attributes":{"title":"Hi"}}}"#;
//! let doc: Document<Resource> = serde_json::from_str(json).unwrap();
//!
//! let article = doc.into_single().unwrap();
//! assert_eq!(article.resource_type(), "articles");
//! assert_eq!(article.resource_id(), Some("1"));
//! ```
//!
//! # Resource-Level `links` and `meta`
//!
//! When a resource carries a `#[jsonapi(links)]` or `#[jsonapi(meta)]` field,
//! the derive auto-implements the [`HasLinks`] / [`HasMeta`] traits so
//! consumers can read those blocks uniformly without pattern-matching on
//! concrete types. Resources without those fields do *not* implement the
//! traits — the absence is part of the type's contract.
//!
//! ```
//! # #[cfg(feature = "derive")] {
//! use jsonapi_core::{HasMeta, JsonApi, Meta};
//!
//! #[derive(Debug, Clone, PartialEq, JsonApi)]
//! #[jsonapi(type = "articles")]
//! struct Article {
//!     #[jsonapi(id)]
//!     id: String,
//!     title: String,
//!     #[jsonapi(meta)]
//!     extra: Option<Meta>,
//! }
//!
//! fn meta_count<R: HasMeta>(r: &R) -> usize {
//!     r.meta().map(|m| m.len()).unwrap_or(0)
//! }
//! # }
//! ```
//!
//! # Working with Relationships
//!
//! [`Relationship<T>`] and [`Identity`] expose small helper methods so consumers
//! don't need to `match` on the `#[non_exhaustive]` variants directly.
//!
//! - [`Relationship::ids()`](Relationship::ids) — iterator of server-assigned IDs, regardless of cardinality.
//! - [`Relationship::first_id()`](Relationship::first_id) — the first server id (or `None` for null / empty / lid-only).
//! - [`Relationship::first_id_or_lid()`](Relationship::first_id_or_lid) — the first identifier of either kind.
//! - [`Relationship::single_id()`](Relationship::single_id) — type-checked to-one access; errors on null, lid-only, or to-many.
//! - [`Relationship::identifiers()`](Relationship::identifiers) — unified slice view of all identifiers.
//! - [`Identity::as_id()`](Identity::as_id) / [`Identity::as_lid()`](Identity::as_lid) — `Option<&str>` accessors.
//!
//! # Dynamic Resources
//!
//! When you don't know the schema at compile time, use [`Resource`] as an open-set
//! fallback. It stores attributes as `serde_json::Value` and relationships as a
//! `BTreeMap<String, ResourceRelationship>` (preserving relationship-level links and meta).
//!
//! ```
//! use jsonapi_core::{Document, PrimaryData, Resource, ResourceObject};
//!
//! let json = r#"{"data": {"type": "widgets", "id": "42", "attributes": {"color": "red"}}}"#;
//! let doc: Document<Resource> = serde_json::from_str(json).unwrap();
//!
//! if let Document::Data { data: PrimaryData::Single(widget), .. } = &doc {
//!     assert_eq!(widget.resource_type(), "widgets");
//!     assert_eq!(widget.attributes["color"], "red");
//! }
//! ```
//!
//! # Recursive Resolver
//!
//! The [`Registry::resolve()`] method produces kitsu-core-style flattened output:
//! attributes are hoisted onto the resource, relationships are resolved and inlined
//! recursively, and the JSON:API envelope is stripped.
//!
//! ```
//! use jsonapi_core::{Document, Registry, ResolveConfig, Resource};
//!
//! let json = r#"{
//!     "data": {
//!         "type": "articles", "id": "1",
//!         "attributes": {"title": "Hello"},
//!         "relationships": {
//!             "author": {"data": {"type": "people", "id": "9"}}
//!         }
//!     },
//!     "included": [{
//!         "type": "people", "id": "9",
//!         "attributes": {"name": "Dan"}
//!     }]
//! }"#;
//!
//! let doc: Document<Resource> = serde_json::from_str(json).unwrap();
//! let registry = doc.registry().unwrap();
//! let value: serde_json::Value = serde_json::to_value(&doc).unwrap();
//! let data = &value["data"];
//!
//! let flat = registry.resolve(data, &ResolveConfig::default());
//! assert_eq!(flat["title"], "Hello");
//! assert_eq!(flat["author"]["name"], "Dan");
//! ```
//!
//! # Sparse Fieldsets
//!
//! Use [`FieldsetConfig`] to filter which fields appear in serialized output.
//! Two paths are available: [`SparseSerializer`] wraps a typed resource, and
//! [`sparse_filter()`] operates on a raw `serde_json::Value` document.
//!
//! ```
//! # #[cfg(feature = "derive")] {
//! # use jsonapi_core::{JsonApi, Relationship, RelationshipData,
//! #     ResourceIdentifier, FieldsetConfig, SparseSerializer, ResourceObject};
//! # #[derive(Debug, Clone, PartialEq, JsonApi)]
//! # #[jsonapi(type = "articles")]
//! # struct Article {
//! #     #[jsonapi(id)]
//! #     id: String,
//! #     title: String,
//! #     body: String,
//! #     #[jsonapi(relationship, type = "people")]
//! #     author: Relationship<Person>,
//! # }
//! # #[derive(Debug, Clone, PartialEq, JsonApi)]
//! # #[jsonapi(type = "people")]
//! # struct Person {
//! #     #[jsonapi(id)]
//! #     id: String,
//! #     name: String,
//! # }
//! # let article = Article {
//! #     id: "1".into(), title: "Hello".into(), body: "World".into(),
//! #     author: Relationship::new(RelationshipData::ToOne(Some(
//! #         ResourceIdentifier::new("people", "9"),
//! #     ))),
//! # };
//! // Only include the "title" field for articles
//! let config = FieldsetConfig::new().fields("articles", &["title"]);
//! let json = serde_json::to_value(SparseSerializer::new(&article, &config)).unwrap();
//!
//! assert_eq!(json["attributes"]["title"], "Hello");
//! assert!(json["attributes"].get("body").is_none());
//! # }
//! ```
//!
//! # Include Path Validation
//!
//! [`TypeRegistry`] stores static type metadata and validates that include paths
//! are traversable through the relationship graph.
//!
//! ```
//! # #[cfg(feature = "derive")] {
//! # use jsonapi_core::{JsonApi, Relationship, TypeRegistry, ResourceObject};
//! # #[derive(Debug, Clone, PartialEq, JsonApi)]
//! # #[jsonapi(type = "articles")]
//! # struct Article {
//! #     #[jsonapi(id)]
//! #     id: String,
//! #     title: String,
//! #     #[jsonapi(relationship, type = "people")]
//! #     author: Relationship<Person>,
//! # }
//! # #[derive(Debug, Clone, PartialEq, JsonApi)]
//! # #[jsonapi(type = "people")]
//! # struct Person {
//! #     #[jsonapi(id)]
//! #     id: String,
//! #     name: String,
//! # }
//! let mut registry = TypeRegistry::new();
//! registry.register::<Article>();
//!
//! // "author" is a valid include path from articles
//! assert!(registry.validate_include_paths("articles", &["author"]).is_ok());
//!
//! // "editor" is not a relationship on articles
//! assert!(registry.validate_include_paths("articles", &["editor"]).is_err());
//! # }
//! ```
//!
//! # Query Builder
//!
//! [`QueryBuilder`] produces JSON:API-compliant query strings with correct bracket
//! encoding and RFC 3986 percent-encoding.
//!
//! ```
//! use jsonapi_core::QueryBuilder;
//!
//! let qs = QueryBuilder::new()
//!     .include(&["author", "comments"])
//!     .fields("articles", &["title", "body"])
//!     .filter("published", "true")
//!     .sort(&["-created", "title"])
//!     .page("number", "1")
//!     .build();
//!
//! assert!(qs.contains("include=author,comments"));
//! assert!(qs.contains("fields[articles]=title,body"));
//! assert!(qs.contains("filter[published]=true"));
//! ```
//!
//! # Case Conversion
//!
//! The derive macro generates fuzzy deserialization aliases for all common case
//! variants of each field name. Output casing is controlled by [`CaseConvention`]
//! via the `#[jsonapi(case = "...")]` attribute.
//!
//! ```
//! use jsonapi_core::{CaseConvention, CaseConfig};
//!
//! let config = CaseConfig::new(CaseConvention::CamelCase);
//! assert_eq!(config.member_case.convert("first_name"), "firstName");
//! assert_eq!(CaseConvention::KebabCase.convert("firstName"), "first-name");
//! assert_eq!(CaseConvention::None.convert("first_name"), "first_name");
//! ```
//!
//! # Content Negotiation
//!
//! Validate incoming `Content-Type` headers and negotiate `Accept` headers per the
//! JSON:API 1.1 protocol, with one deliberate leniency kept from 1.0: a `*/*` or
//! `application/*` entry still yields the plain media type when every JSON:API
//! entry is disqualified (see [`negotiate_accept`]).
//!
//! ```
//! use jsonapi_core::{validate_content_type, negotiate_accept, JsonApiMediaType};
//!
//! // Validate a Content-Type header (rejects unknown parameters)
//! let mt = validate_content_type("application/vnd.api+json").unwrap();
//! assert!(mt.ext.is_empty());
//!
//! // Negotiate an Accept header (returns the chosen entry's ext, each of which
//! // must be advertised, and its profiles filtered to what the server supports)
//! let response = negotiate_accept(
//!     "application/vnd.api+json, application/json",
//!     &[],  // server extensions
//!     &[],  // server profiles
//! ).unwrap();
//! assert_eq!(response.to_header_value(), "application/vnd.api+json");
//! ```
//!
//! # Atomic Operations
//!
//! The [`atomic`] module (feature `atomic-ops`) implements the JSON:API
//! [Atomic Operations extension](https://jsonapi.org/ext/atomic/) for bundling
//! add/update/remove operations into a single request.
//!
//! ```
//! # #[cfg(feature = "atomic-ops")] {
//! use jsonapi_core::{
//!     atomic::{AtomicOperation, AtomicRequest, OperationTarget, ATOMIC_EXT_URI},
//!     PrimaryData, Resource,
//! };
//!
//! let req = AtomicRequest::new(vec![AtomicOperation::Add {
//!     target: OperationTarget::default(),
//!     data: PrimaryData::Single(Box::new(
//!         Resource::new("articles")
//!             .with_lid("a1")
//!             .with_attributes(serde_json::json!({"title": "Hello"})),
//!     )),
//! }]);
//!
//! assert_eq!(ATOMIC_EXT_URI, "https://jsonapi.org/ext/atomic");
//! let json = serde_json::to_string(&req).unwrap();
//! assert!(json.contains("\"op\":\"add\""));
//! req.validate_lid_refs().unwrap();
//! # }
//! ```
//!
//! # Member Name Validation
//!
//! Validate member names at runtime per JSON:API 1.1 rules. The derive macro also
//! performs compile-time validation of type strings and `#[jsonapi(rename)]` values.
//!
//! ```
//! use jsonapi_core::{validate_member_name, MemberNameKind};
//!
//! // Standard member name
//! assert!(matches!(validate_member_name("first-name"), Ok(MemberNameKind::Standard)));
//!
//! // @-member (extension namespaced)
//! match validate_member_name("@ext:comments").unwrap() {
//!     MemberNameKind::AtMember { namespace, member } => {
//!         assert_eq!(namespace, "ext");
//!         assert_eq!(member, "comments");
//!     }
//!     _ => unreachable!(),
//! }
//!
//! // Invalid: empty string
//! assert!(validate_member_name("").is_err());
//! ```
//!
//! # Feature Flags
//!
//! | Feature | Default | Description |
//! |---------|---------|-------------|
//! | `derive` | yes | Re-exports `#[derive(JsonApi)]` from `jsonapi_core_derive` |
//! | `atomic-ops` | no | Atomic Operations extension types (`atomic` module) |

pub mod builder;
pub mod case;
pub mod error;
pub mod field;
pub mod fieldset;
pub mod links;
pub mod media_type;
pub mod model;
pub mod pagination;
pub mod query;
pub mod registry;
pub mod type_registry;
pub mod validation;

#[cfg(feature = "atomic-ops")]
#[cfg_attr(docsrs, doc(cfg(feature = "atomic-ops")))]
pub mod atomic;

pub use builder::DocumentBuilder;
pub use case::{CaseConfig, CaseConvention};
pub use error::{Cardinality, Error, Result};
pub use field::Field;
pub use fieldset::{FieldsetConfig, SparseSerializer, sparse_filter};
pub use links::{
    collection_self, collection_self_links, relationship_links, relationship_related,
    relationship_self, resource_self, resource_self_links,
};
pub use media_type::{JsonApiMediaType, negotiate_accept, validate_content_type};
pub use model::{
    ApiError, Document, ErrorLinks, ErrorSource, FieldKind, HasLinks, HasMeta, Hreflang, Identity,
    JsonApiObject, Link, LinkObject, Links, Meta, PrimaryData, Relationship, RelationshipData,
    Resource, ResourceIdentifier, ResourceObject, ResourceRelationship, ResourceType,
};
pub use pagination::{
    CURSOR_PAGINATION_PROFILE, CursorLinks, CursorPage, OffsetPage, PageNumberPage, PageStrategy,
    PageWindow, PaginationLinks,
};
pub use query::{Query, QueryBuilder, SortDir, SortField, SortKey};
pub use registry::{Registry, ResolveConfig};
pub use type_registry::{TypeInfo, TypeRegistry};
pub use validation::{MemberNameKind, validate_member_name};

#[cfg(feature = "atomic-ops")]
#[cfg_attr(docsrs, doc(cfg(feature = "atomic-ops")))]
pub use atomic::{
    ATOMIC_EXT_URI, AtomicOperation, AtomicRequest, AtomicResponse, AtomicResult, OperationRef,
    OperationTarget,
};

#[cfg(feature = "derive")]
#[cfg_attr(docsrs, doc(cfg(feature = "derive")))]
pub use jsonapi_core_derive::{JsonApi, SortKey};

// Compiles the crate README's Rust blocks (its Quick Example needs `derive`).
#[cfg(all(doctest, feature = "derive"))]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;

#[doc(hidden)]
pub mod __private {
    //! Not public API. Re-exports referenced by `#[derive(JsonApi)]`-generated
    //! code. Generated code names only `::jsonapi_core`, so a crate that
    //! derives `JsonApi` needs no `serde` or `serde_json` dependency of its own
    //! (`crates/consumer_check` builds exactly that case).
    pub use serde;
    pub use serde_json;
}
