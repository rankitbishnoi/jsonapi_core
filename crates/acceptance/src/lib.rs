//! End-to-end acceptance tests for `jsonapi_core`.
//!
//! Tests live in `tests/` and exercise realistic JSON:API payloads as a
//! downstream consumer would.
//!
//! The library target holds only doctest harnesses: every chapter of the guide
//! (`docs/*.md`), and the README of any crate that cannot compile its own, is
//! included as a doc comment, so `cargo test -p acceptance --doc` compiles and
//! runs each ` ```rust ` block.

/// The guide's chapters, compiled as doctests. Each item carries one chapter.
#[cfg(doctest)]
mod book {
    #[doc = include_str!("../../../docs/atomic-operations.md")]
    pub struct AtomicOperations;
    #[doc = include_str!("../../../docs/axum-error-handling.md")]
    pub struct AxumErrorHandling;
    #[doc = include_str!("../../../docs/axum-extractors-responders.md")]
    pub struct AxumExtractorsResponders;
    #[doc = include_str!("../../../docs/axum-includes-pagination.md")]
    pub struct AxumIncludesPagination;
    #[doc = include_str!("../../../docs/axum-testing.md")]
    pub struct AxumTesting;
    #[doc = include_str!("../../../docs/building-responses.md")]
    pub struct BuildingResponses;
    #[doc = include_str!("../../../docs/content-negotiation.md")]
    pub struct ContentNegotiation;
    #[doc = include_str!("../../../docs/cookbook.md")]
    pub struct Cookbook;
    #[doc = include_str!("../../../docs/defining-resources.md")]
    pub struct DefiningResources;
    #[doc = include_str!("../../../docs/derive-macro-reference.md")]
    pub struct DeriveMacroReference;
    #[doc = include_str!("../../../docs/documents-and-resources.md")]
    pub struct DocumentsAndResources;
    #[doc = include_str!("../../../docs/error-handling.md")]
    pub struct ErrorHandling;
    #[doc = include_str!("../../../docs/feature-flags.md")]
    pub struct FeatureFlags;
    #[doc = include_str!("../../../docs/getting-started.md")]
    pub struct GettingStarted;
    #[doc = include_str!("../../../docs/http-servers.md")]
    pub struct HttpServers;
    #[doc = include_str!("../../../docs/include-validation.md")]
    pub struct IncludeValidation;
    #[doc = include_str!("../../../docs/installation.md")]
    pub struct Installation;
    #[doc = include_str!("../../../docs/introduction.md")]
    pub struct Introduction;
    #[doc = include_str!("../../../docs/laravel-rust.md")]
    pub struct LaravelRust;
    #[doc = include_str!("../../../docs/member-name-validation.md")]
    pub struct MemberNameValidation;
    #[doc = include_str!("../../../docs/openapi.md")]
    pub struct Openapi;
    #[doc = include_str!("../../../docs/pagination.md")]
    pub struct Pagination;
    #[doc = include_str!("../../../docs/query-builder.md")]
    pub struct QueryBuilder;
    #[doc = include_str!("../../../docs/query-parsing.md")]
    pub struct QueryParsing;
    #[doc = include_str!("../../../docs/registry-and-resolver.md")]
    pub struct RegistryAndResolver;
    #[doc = include_str!("../../../docs/relationships.md")]
    pub struct Relationships;
    #[doc = include_str!("../../../docs/sparse-fieldsets.md")]
    pub struct SparseFieldsets;
}

/// READMEs of crates that cannot compile their own: `jsonapi_core_derive` is a
/// proc-macro crate, and its example needs `jsonapi_core`.
#[cfg(doctest)]
mod readmes {
    #[doc = include_str!("../../jsonapi_core_derive/README.md")]
    pub struct JsonapiCoreDerive;
}
