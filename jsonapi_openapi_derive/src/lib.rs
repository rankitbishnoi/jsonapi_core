//! Derive macro for `jsonapi_openapi`. Use `jsonapi_openapi::JsonApiSchema`.
#![deny(missing_docs)]

mod codegen;
mod parse;

use proc_macro::TokenStream;
use syn::{DeriveInput, parse_macro_input};

/// Derives `utoipa::PartialSchema` and `utoipa::ToSchema` for a type that also
/// derives `jsonapi_core::JsonApi`.
///
/// Every `#[jsonapi(relationship)]` field needs
/// `#[jsonapi_schema(to_one)]` or `#[jsonapi_schema(to_many)]`. An attribute
/// field may carry `#[jsonapi_schema(value_type = Ty)]` to use `Ty`'s schema,
/// and the struct may carry `#[jsonapi_schema(name = "...")]` to set the
/// component name (non-empty; ASCII letters, digits, `.`, `-` and `_`).
/// `Option<T>`, `Field<T>` and `Option<Field<T>>` attributes are unwrapped to
/// `T` and accept `null`; `T` (or the `value_type`) must implement
/// `utoipa::ToSchema`. Unknown `#[jsonapi(...)]` field keys and generic
/// structs are compile errors.
///
/// # Panics
///
/// The generated `schema()` reads each attribute and relationship wire name
/// from `ResourceObject::wire_member`, which `#[derive(JsonApi)]` implements.
/// On a type whose `ResourceObject` impl is written by hand and returns `None`
/// for such a field (the trait default), `schema()` panics with a message
/// naming the type and the field.
#[proc_macro_derive(JsonApiSchema, attributes(jsonapi_schema))]
pub fn derive_json_api_schema(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    match parse::parse(&input).map(|parsed| codegen::generate(&input, &parsed)) {
        Ok(tokens) => tokens.into(),
        Err(err) => err.to_compile_error().into(),
    }
}
