use proc_macro2::TokenStream;
use quote::quote;
use syn::ext::IdentExt;
use syn::{DeriveInput, Type};

use crate::parse::{Cardinality, Field, Kind, Parsed, field_inner, is_bare_string, option_inner};

/// The type whose schema describes an attribute: `value_type` if given, else
/// the declared type with `Option<Field<T>>`, `Option<T>` or `Field<T>`
/// unwrapped to `T`. Nullability comes from the wrapper, not from `T`.
fn schema_type(f: &Field) -> &Type {
    if let Some(ty) = &f.value_type {
        return ty;
    }
    match option_inner(&f.ty) {
        Some(inner) => field_inner(inner).unwrap_or(inner),
        None => field_inner(&f.ty).unwrap_or(&f.ty),
    }
}

pub fn generate(input: &DeriveInput, parsed: &Parsed) -> TokenStream {
    let name = &input.ident;
    let name_str = parsed
        .schema_name
        .as_ref()
        .map_or_else(|| name.unraw().to_string(), syn::LitStr::value);
    let fields = &parsed.fields;

    let id_required = fields
        .iter()
        .find(|f| f.kind == Kind::Id)
        .is_some_and(|f| is_bare_string(&f.ty));

    let mut steps = Vec::new();
    let mut schema_tys = Vec::new();

    for f in fields {
        let ident_str = f.ident.unraw().to_string();
        // The whole message is built here, so the generated code calls no
        // macro that a user `macro_rules!` could shadow.
        let missing = format!(
            "JsonApiSchema: `{}::wire_member(\"{ident_str}\")` returned None; \
             derive jsonapi_core::JsonApi on the same struct (a hand-written \
             ResourceObject impl must return the field from wire_member)",
            name.unraw()
        );
        let wire = quote! {
            <#name as ::jsonapi_openapi::jsonapi_core::ResourceObject>::wire_member(#ident_str)
                .expect(#missing)
                .1
        };
        match f.kind {
            Kind::Lid => steps.push(quote! { let b = b.lid(); }),
            Kind::Meta => steps.push(quote! { let b = b.meta(); }),
            Kind::Links => steps.push(quote! { let b = b.links(); }),
            Kind::Id | Kind::Skip => {}
            Kind::Attribute => {
                let nullable = option_inner(&f.ty).is_some() || field_inner(&f.ty).is_some();
                let ty = schema_type(f);
                steps.push(quote! {
                    let b = b.attribute(
                        #wire,
                        <#ty as ::jsonapi_openapi::utoipa::PartialSchema>::schema(),
                        #nullable,
                    );
                });
                schema_tys.push(ty.clone());
            }
            Kind::Relationship => {
                let card = match f.cardinality.expect("checked in parse") {
                    Cardinality::ToOne => quote! { ToOne },
                    Cardinality::ToMany => quote! { ToMany },
                };
                steps.push(quote! {
                    let b = b.relationship(
                        #wire,
                        ::jsonapi_openapi::jsonapi_core::Cardinality::#card,
                    );
                });
            }
        }
    }

    quote! {
        impl ::jsonapi_openapi::utoipa::PartialSchema for #name {
            fn schema() -> ::jsonapi_openapi::utoipa::openapi::RefOr<
                ::jsonapi_openapi::utoipa::openapi::schema::Schema,
            > {
                let b = ::jsonapi_openapi::__private::ResourceSchemaBuilder::new(
                    <#name as ::jsonapi_openapi::jsonapi_core::ResourceType>::TYPE,
                    #id_required,
                );
                #(#steps)*
                b.build(&<#name as ::jsonapi_openapi::jsonapi_core::ResourceObject>::type_info())
            }
        }

        impl ::jsonapi_openapi::utoipa::ToSchema for #name {
            fn name() -> ::std::borrow::Cow<'static, ::core::primitive::str> {
                ::std::borrow::Cow::Borrowed(#name_str)
            }

            fn schemas(
                out: &mut ::std::vec::Vec<(
                    ::std::string::String,
                    ::jsonapi_openapi::utoipa::openapi::RefOr<
                        ::jsonapi_openapi::utoipa::openapi::schema::Schema,
                    >,
                )>,
            ) {
                #(<#schema_tys as ::jsonapi_openapi::utoipa::ToSchema>::schemas(out);)*
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quote::ToTokens;
    use syn::parse_quote;

    fn field(ty: Type, value_type: Option<Type>) -> Field {
        Field {
            ident: parse_quote!(f),
            ty,
            kind: Kind::Attribute,
            cardinality: None,
            value_type,
        }
    }

    fn schema_ty(ty: Type, value_type: Option<Type>) -> String {
        schema_type(&field(ty, value_type))
            .to_token_stream()
            .to_string()
    }

    #[test]
    fn schema_type_unwraps_wrappers() {
        assert_eq!(schema_ty(parse_quote!(String), None), "String");
        assert_eq!(schema_ty(parse_quote!(Option<u8>), None), "u8");
        assert_eq!(schema_ty(parse_quote!(Field<u8>), None), "u8");
        assert_eq!(schema_ty(parse_quote!(jsonapi_core::Field<u8>), None), "u8");
        assert_eq!(schema_ty(parse_quote!(Option<Field<u8>>), None), "u8");
        assert_eq!(schema_ty(parse_quote!(Vec<u8>), None), "Vec < u8 >");
    }

    #[test]
    fn value_type_wins() {
        assert_eq!(
            schema_ty(parse_quote!(Option<Uuid>), Some(parse_quote!(String))),
            "String"
        );
    }
}
