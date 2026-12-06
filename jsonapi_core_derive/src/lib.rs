#![deny(missing_docs)]
#![deny(rustdoc::broken_intra_doc_links)]
//! Derive macro implementation for [`jsonapi_core`](https://docs.rs/jsonapi_core).
//!
//! This crate exposes the `#[derive(JsonApi)]` and `#[derive(SortKey)]` macros.
//! `#[derive(JsonApi)]` generates `ResourceObject`, `serde::Serialize`, and
//! `serde::Deserialize` impls for user-defined JSON:API resource types;
//! `#[derive(SortKey)]` maps `sort` tokens onto a fieldless enum. Both are
//! re-exported by `jsonapi_core` under the `derive` feature (on by default) and
//! are not intended to be used directly.

mod codegen;
mod parse;
mod sort_key;
mod validate;

use proc_macro::TokenStream;
use syn::{DeriveInput, parse_macro_input};

/// Derive macro for JSON:API resource types.
///
/// Generates implementations of `ResourceObject`, `Serialize`, and `Deserialize` that
/// produce and consume the JSON:API resource envelope format.
///
/// # Struct-Level Attributes
///
/// | Attribute | Required | Description |
/// |-----------|----------|-------------|
/// | `#[jsonapi(type = "...")]` | yes | The JSON:API type string (e.g. `"articles"`) |
/// | `#[jsonapi(case = "...")]` | no | Output case convention: `"camelCase"`, `"snake_case"`, `"kebab-case"`, `"PascalCase"`, `"none"` |
///
/// # Field-Level Attributes
///
/// | Attribute | Description |
/// |-----------|-------------|
/// | `#[jsonapi(id)]` | Marks the resource ID field. Required, exactly one per struct. Type: `String` or `Option<String>`. |
/// | `#[jsonapi(lid)]` | Marks the local identifier field (JSON:API 1.1). At most one. Type: `Option<String>`. |
/// | `#[jsonapi(relationship)]` | Field appears in `relationships`, not `attributes`. Must be `Relationship<T>`, `Option<Relationship<T>>` (the member may be absent, as in a `PATCH`) or `Vec<Relationship<T>>`. The target type for `TypeInfo` / include validation is inferred from `T` (via `<T as ResourceType>::TYPE`). |
/// | `#[jsonapi(relationship, type = "...")]` | Override the inferred target type — needed only for a heterogeneous `Relationship<Resource>` or a `T` that isn't a derived resource. |
/// | `#[jsonapi(meta)]` | Maps to resource-level `meta`. At most one. Type: `Option<Meta>`. |
/// | `#[jsonapi(links)]` | Maps to resource-level `links`. At most one. Type: `Option<Links>`. |
/// | `#[jsonapi(rename = "...")]` | Override the wire name for this field. |
/// | `#[jsonapi(skip)]` | Exclude from serialization and deserialization. |
///
/// Unannotated fields are serialized as attributes.
///
/// # PATCH partial updates (`Field<T>`)
///
/// For JSON:API `PATCH`, declare an attribute or relationship as
/// `jsonapi_core::Field<T>` to capture member presence: an absent wire
/// key deserializes to `Field::Absent` (leave unchanged), an explicit `null` to
/// `Field::Null` (clear), and a value to `Field::Set(v)`. A `Field<T>` attribute
/// is never treated as required, so a PATCH body may omit it without triggering
/// a `MissingAttribute` (422). Serialization mirrors this: `Absent` omits the
/// key, `Null` emits `null`, `Set` emits the value.
///
/// # Fuzzy Deserialization
///
/// The generated `Deserialize` impl accepts all common case variants of each field
/// name (camelCase, snake_case, kebab-case, PascalCase). This handles servers with
/// inconsistent casing. Output casing is controlled by `#[jsonapi(case = "...")]`.
///
/// A raw-identifier field drops the `r#` prefix on the wire: `r#match` is
/// written as `match`. The `r#match` spelling that core 1.0 wrote is still
/// accepted on input, including by the `Document` required-attribute check.
///
/// An `r#type` or `r#id` attribute or relationship without `rename` would go
/// on the wire as `type` or `id`, which JSON:API forbids as field names. The
/// macro emits a deprecation warning at such a field (not an error, so code
/// that compiled on core 1.0 still compiles); add `#[jsonapi(rename = "...")]`.
///
/// # Compile-Time Validation
///
/// The macro rejects invalid usage at compile time:
/// - Missing `#[jsonapi(id)]` field
/// - Duplicate `id`, `lid`, `meta`, or `links` annotations
/// - Invalid type string or rename value (per JSON:API member-name rules)
/// - `type = "..."` on non-relationship fields
///
/// # Example
///
/// ```ignore
/// use jsonapi_core::{JsonApi, Relationship, Meta, Links};
///
/// #[derive(Debug, Clone, PartialEq, JsonApi)]
/// #[jsonapi(type = "articles", case = "camelCase")]
/// struct Article {
///     #[jsonapi(id)]
///     id: String,
///     title: String,
///     word_count: u32,
///     #[jsonapi(relationship, type = "people")]
///     author: Relationship<Person>,
///     #[jsonapi(meta)]
///     extra: Option<Meta>,
///     #[jsonapi(links)]
///     resource_links: Option<Links>,
///     #[jsonapi(skip)]
///     cached: Option<String>,
/// }
/// ```
///
/// This generates `impl ResourceObject for Article` providing `resource_type()` → `"articles"`,
/// a `Serialize` impl producing the JSON:API envelope with camelCase member names
/// (`wordCount`), and a `Deserialize` impl accepting any common casing.
#[proc_macro_derive(JsonApi, attributes(jsonapi))]
pub fn derive_json_api(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);

    match parse::parse(&input) {
        Ok((struct_attrs, fields)) => {
            codegen::generate(&input.ident, &struct_attrs, &fields).into()
        }
        Err(err) => err.to_compile_error().into(),
    }
}

/// Derive `jsonapi_core::SortKey` for a fieldless enum.
///
/// Each variant maps to a wire field name: the variant name in camelCase by
/// default. This differs from `#[derive(JsonApi)]`, whose default case is
/// `none`; use `#[sort(case = "snake_case")]` to change it.
///
/// | Attribute | On | Description |
/// |-----------|----|-------------|
/// | `#[sort(case = "...")]` | enum | Case convention (same values as `#[jsonapi(case = ...)]`); default `"camelCase"` |
/// | `#[sort(rename = "x")]` | variant | Replace the wire name |
/// | `#[sort(alias = "y")]` | variant | Extra name accepted by `from_field`, not listed in `fields()`; repeatable |
///
/// `rename` and `alias` values must be non-empty, contain no `,` and not start
/// with `-` (a leading `-` is indistinguishable from the descending marker:
/// `sort=--x` yields `-x`, descending); dots are allowed for
/// relationship paths. Duplicate names (including aliases), a `rename` given
/// twice on one variant, `case` given twice on the enum, and non-fieldless
/// enums are compile errors.
///
/// ```ignore
/// #[derive(jsonapi_core::SortKey)]
/// enum ArticleSort {
///     #[sort(alias = "created_at")]
///     CreatedAt,
///     Title,
/// }
/// ```
#[proc_macro_derive(SortKey, attributes(sort))]
pub fn derive_sort_key(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    sort_key::expand(&input)
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}
