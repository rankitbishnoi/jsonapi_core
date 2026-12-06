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
/// `#[jsonapi_schema(to_one)]` or `#[jsonapi_schema(to_many)]`.
#[proc_macro_derive(JsonApiSchema, attributes(jsonapi_schema))]
pub fn derive_json_api_schema(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    match parse::parse(&input).map(|fields| codegen::generate(&input, &fields)) {
        Ok(tokens) => tokens.into(),
        Err(err) => err.to_compile_error().into(),
    }
}
