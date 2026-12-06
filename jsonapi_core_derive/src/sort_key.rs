//! Implementation of `#[derive(SortKey)]`.

use proc_macro2::TokenStream;
use quote::quote;
use syn::ext::IdentExt;
use syn::{Data, DeriveInput, Fields, LitStr};

use crate::parse::CaseKind;

struct Variant {
    ident: syn::Ident,
    name: String,
    aliases: Vec<String>,
}

pub fn expand(input: &DeriveInput) -> syn::Result<TokenStream> {
    let Data::Enum(data) = &input.data else {
        return Err(syn::Error::new(
            input.ident.span(),
            "SortKey can only be derived for fieldless enums",
        ));
    };

    let case = parse_case(input)?;
    let mut variants = Vec::new();
    let mut seen: Vec<String> = Vec::new();

    for v in &data.variants {
        if !matches!(v.fields, Fields::Unit) {
            return Err(syn::Error::new_spanned(
                v,
                "SortKey can only be derived for fieldless enums",
            ));
        }
        let mut rename: Option<String> = None;
        let mut aliases = Vec::new();
        for attr in &v.attrs {
            if !attr.path().is_ident("sort") {
                continue;
            }
            attr.parse_nested_meta(|meta| {
                if meta.path.is_ident("rename") {
                    let value: LitStr = meta.value()?.parse()?;
                    if rename.is_some() {
                        return Err(syn::Error::new(
                            value.span(),
                            "duplicate `rename`; give it once per variant",
                        ));
                    }
                    validate_sort_name(&value.value(), value.span())?;
                    rename = Some(value.value());
                    Ok(())
                } else if meta.path.is_ident("alias") {
                    let value: LitStr = meta.value()?.parse()?;
                    validate_sort_name(&value.value(), value.span())?;
                    aliases.push((value.value(), value.span()));
                    Ok(())
                } else {
                    Err(meta.error("expected `rename` or `alias`"))
                }
            })?;
        }
        let name = rename.unwrap_or_else(|| case.convert(&v.ident.unraw().to_string()));
        let mut all = vec![(name.clone(), v.ident.span())];
        all.extend(aliases.iter().cloned());
        for (n, span) in all {
            if seen.contains(&n) {
                return Err(syn::Error::new(
                    span,
                    format!("duplicate sort field name \"{n}\""),
                ));
            }
            seen.push(n);
        }
        variants.push(Variant {
            ident: v.ident.clone(),
            name,
            aliases: aliases.into_iter().map(|(a, _)| a).collect(),
        });
    }

    let ident = &input.ident;
    let (impl_generics, ty_generics, where_clause) = input.generics.split_for_impl();
    let arms = variants.iter().map(|v| {
        let id = &v.ident;
        let names = std::iter::once(&v.name).chain(v.aliases.iter());
        quote! { #(#names)|* => ::core::option::Option::Some(Self::#id), }
    });
    let names = variants.iter().map(|v| &v.name);

    Ok(quote! {
        impl #impl_generics ::jsonapi_core::SortKey for #ident #ty_generics #where_clause {
            fn from_field(name: &str) -> ::core::option::Option<Self> {
                match name {
                    #(#arms)*
                    _ => ::core::option::Option::None,
                }
            }

            fn fields() -> &'static [&'static str] {
                &[#(#names),*]
            }
        }
    })
}

/// Reject names that cannot be told apart in a `sort` value: the parser splits
/// on `,`, and a leading `-` is indistinguishable from the descending marker
/// (`sort=--x` yields `-x`, descending).
fn validate_sort_name(name: &str, span: proc_macro2::Span) -> syn::Result<()> {
    let reason = if name.is_empty() {
        "must not be empty"
    } else if name.contains(',') {
        "must not contain ','"
    } else if name.starts_with('-') {
        "must not start with '-' (a leading '-' is indistinguishable from the descending marker)"
    } else {
        return Ok(());
    };
    Err(syn::Error::new(
        span,
        format!("invalid sort field name \"{name}\": {reason}"),
    ))
}

fn parse_case(input: &DeriveInput) -> syn::Result<CaseKind> {
    let mut case = CaseKind::CamelCase;
    let mut seen_case = false;
    for attr in &input.attrs {
        if !attr.path().is_ident("sort") {
            continue;
        }
        attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("case") {
                let value: LitStr = meta.value()?.parse()?;
                if seen_case {
                    return Err(syn::Error::new(
                        value.span(),
                        "duplicate `case`; give it once per enum",
                    ));
                }
                seen_case = true;
                case = CaseKind::from_str(&value.value(), value.span())?;
                Ok(())
            } else {
                Err(meta.error("expected `case`"))
            }
        })?;
    }
    Ok(case)
}
