use syn::{Data, DeriveInput, Expr, Fields, Ident, Token, Type};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Cardinality {
    ToOne,
    ToMany,
}

#[derive(PartialEq, Eq)]
pub enum Kind {
    Id,
    Lid,
    Attribute,
    Relationship,
    Meta,
    Links,
    Skip,
}

pub struct Field {
    pub ident: Ident,
    pub ty: Type,
    pub kind: Kind,
    pub cardinality: Option<Cardinality>,
}

pub fn parse(input: &DeriveInput) -> syn::Result<Vec<Field>> {
    let named = match &input.data {
        Data::Struct(data) => match &data.fields {
            Fields::Named(fields) => &fields.named,
            _ => {
                return Err(syn::Error::new(
                    input.ident.span(),
                    "#[derive(JsonApiSchema)] only supports structs with named fields",
                ));
            }
        },
        _ => {
            return Err(syn::Error::new(
                input.ident.span(),
                "#[derive(JsonApiSchema)] only supports structs",
            ));
        }
    };

    let mut out = Vec::new();
    for field in named {
        let ident = field.ident.clone().expect("named field");
        let mut kind = Kind::Attribute;
        for attr in &field.attrs {
            if !attr.path().is_ident("jsonapi") {
                continue;
            }
            // The field-kind keywords recognised below must mirror
            // `jsonapi_core_derive/src/parse.rs`: a kind added there but not here
            // would be classified as an attribute and panic at spec build.
            attr.parse_nested_meta(|meta| {
                let new_kind = if meta.path.is_ident("id") {
                    Some(Kind::Id)
                } else if meta.path.is_ident("lid") {
                    Some(Kind::Lid)
                } else if meta.path.is_ident("relationship") {
                    Some(Kind::Relationship)
                } else if meta.path.is_ident("meta") {
                    Some(Kind::Meta)
                } else if meta.path.is_ident("links") {
                    Some(Kind::Links)
                } else if meta.path.is_ident("skip") {
                    Some(Kind::Skip)
                } else {
                    None
                };
                if let Some(k) = new_kind {
                    kind = k;
                } else if meta.input.peek(Token![=]) {
                    // rename / type: value is irrelevant here; JsonApi validates it.
                    let _: Expr = meta.value()?.parse()?;
                }
                Ok(())
            })?;
        }

        let mut cardinality: Option<Cardinality> = None;
        for attr in &field.attrs {
            if !attr.path().is_ident("jsonapi_schema") {
                continue;
            }
            if kind != Kind::Relationship {
                return Err(syn::Error::new_spanned(
                    attr,
                    "#[jsonapi_schema(to_one/to_many)] is only valid on #[jsonapi(relationship)] fields",
                ));
            }
            attr.parse_nested_meta(|meta| {
                let found = if meta.path.is_ident("to_one") {
                    Cardinality::ToOne
                } else if meta.path.is_ident("to_many") {
                    Cardinality::ToMany
                } else {
                    return Err(meta.error("expected to_one or to_many"));
                };
                if cardinality.is_some() {
                    return Err(meta.error("use only one of to_one or to_many"));
                }
                cardinality = Some(found);
                Ok(())
            })?;
        }

        if kind == Kind::Relationship && cardinality.is_none() {
            return Err(syn::Error::new(
                ident.span(),
                format!(
                    "relationship field `{ident}` needs #[jsonapi_schema(to_one)] or #[jsonapi_schema(to_many)]"
                ),
            ));
        }

        out.push(Field {
            ident,
            ty: field.ty.clone(),
            kind,
            cardinality,
        });
    }
    Ok(out)
}

/// `Option<T>` (single-segment path) -> `T`.
pub fn option_inner(ty: &Type) -> Option<&Type> {
    let Type::Path(p) = ty else { return None };
    if p.qself.is_some() || p.path.segments.len() != 1 || p.path.segments[0].ident != "Option" {
        return None;
    }
    first_type_arg(&p.path.segments[0])
}

/// `Field<T>` (matched by last path segment, as `jsonapi_core_derive` does) -> `T`.
pub fn field_inner(ty: &Type) -> Option<&Type> {
    let Type::Path(p) = ty else { return None };
    let last = p.path.segments.last()?;
    if p.qself.is_some() || last.ident != "Field" {
        return None;
    }
    first_type_arg(last)
}

pub fn is_bare_string(ty: &Type) -> bool {
    matches!(ty, Type::Path(p) if p.qself.is_none()
        && p.path.segments.len() == 1
        && p.path.segments[0].ident == "String")
}

fn first_type_arg(seg: &syn::PathSegment) -> Option<&Type> {
    if let syn::PathArguments::AngleBracketed(args) = &seg.arguments
        && let Some(syn::GenericArgument::Type(t)) = args.args.first()
    {
        return Some(t);
    }
    None
}
