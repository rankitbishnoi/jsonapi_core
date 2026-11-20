use proc_macro2::TokenStream;
use quote::quote;
use syn::DeriveInput;
use syn::ext::IdentExt;

use crate::parse::{Cardinality, Field, Kind, field_inner, is_bare_string, option_inner};

pub fn generate(input: &DeriveInput, fields: &[Field]) -> TokenStream {
    let name = &input.ident;
    let name_str = name.to_string();
    let (impl_generics, ty_generics, where_clause) = input.generics.split_for_impl();

    let id_required = fields
        .iter()
        .find(|f| f.kind == Kind::Id)
        .is_some_and(|f| is_bare_string(&f.ty));

    let mut steps = Vec::new();
    let mut schema_tys = Vec::new();

    for f in fields {
        let ident_str = f.ident.unraw().to_string();
        let wire = quote! {
            <#name #ty_generics as ::jsonapi_openapi::jsonapi_core::ResourceObject>::wire_member(#ident_str)
                .expect(concat!(
                    "JsonApiSchema: no wire member for `", #ident_str,
                    "`; derive JsonApi on the same struct"
                ))
                .1
        };
        match f.kind {
            Kind::Lid => steps.push(quote! { let b = b.lid(); }),
            Kind::Meta => steps.push(quote! { let b = b.meta(); }),
            Kind::Links => steps.push(quote! { let b = b.links(); }),
            Kind::Id | Kind::Skip => {}
            Kind::Attribute => {
                let is_field = field_inner(&f.ty);
                let nullable = is_field.is_some() || option_inner(&f.ty).is_some();
                let ty = is_field.unwrap_or(&f.ty);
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
        impl #impl_generics ::jsonapi_openapi::utoipa::PartialSchema for #name #ty_generics #where_clause {
            fn schema() -> ::jsonapi_openapi::utoipa::openapi::RefOr<
                ::jsonapi_openapi::utoipa::openapi::schema::Schema,
            > {
                let b = ::jsonapi_openapi::__private::ResourceSchemaBuilder::new(
                    <#name #ty_generics as ::jsonapi_openapi::jsonapi_core::ResourceType>::TYPE,
                    #id_required,
                );
                #(#steps)*
                b.build(&<#name #ty_generics as ::jsonapi_openapi::jsonapi_core::ResourceObject>::type_info())
            }
        }

        impl #impl_generics ::jsonapi_openapi::utoipa::ToSchema for #name #ty_generics #where_clause {
            fn name() -> ::std::borrow::Cow<'static, str> {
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
