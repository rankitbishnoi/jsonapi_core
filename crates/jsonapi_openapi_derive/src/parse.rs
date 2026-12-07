use syn::{Data, DeriveInput, Expr, Fields, Ident, LitStr, Type};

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
    /// `#[jsonapi_schema(value_type = Ty)]`: the type whose schema stands in
    /// for the declared one.
    pub value_type: Option<Type>,
}

pub struct Parsed {
    pub fields: Vec<Field>,
    /// `#[jsonapi_schema(name = "...")]` on the struct: the component name.
    pub schema_name: Option<LitStr>,
}

pub fn parse(input: &DeriveInput) -> syn::Result<Parsed> {
    if !input.generics.params.is_empty() {
        return Err(syn::Error::new_spanned(
            &input.generics,
            "#[derive(JsonApiSchema)] does not support generic structs",
        ));
    }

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

    let mut schema_name: Option<LitStr> = None;
    for attr in &input.attrs {
        if !attr.path().is_ident("jsonapi_schema") {
            continue;
        }
        attr.parse_nested_meta(|meta| {
            if !meta.path.is_ident("name") {
                return Err(meta.error("expected `name = \"...\"`"));
            }
            if schema_name.is_some() {
                return Err(meta.error("duplicate `name`"));
            }
            let name: LitStr = meta.value()?.parse()?;
            let value = name.value();
            let valid = !value.is_empty()
                && value
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'));
            if !valid {
                return Err(syn::Error::new(
                    name.span(),
                    "`name` must be a non-empty OpenAPI component name \
                     (ASCII letters, digits, `.`, `-` and `_`)",
                ));
            }
            schema_name = Some(name);
            Ok(())
        })?;
    }

    let mut out = Vec::new();
    for field in named {
        let ident = field.ident.clone().expect("named field");
        let mut kind = Kind::Attribute;
        for attr in &field.attrs {
            if !attr.path().is_ident("jsonapi") {
                continue;
            }
            // The field-kind keywords recognised below must mirror
            // `jsonapi_core_derive/src/parse.rs`: a kind added there but not
            // here is a compile error (the catch-all arm below).
            attr.parse_nested_meta(|meta| {
                let key = meta.path.get_ident().map(Ident::to_string);
                match key.as_deref() {
                    Some("id") => kind = Kind::Id,
                    Some("lid") => kind = Kind::Lid,
                    Some("relationship") => kind = Kind::Relationship,
                    Some("meta") => kind = Kind::Meta,
                    Some("links") => kind = Kind::Links,
                    Some("skip") => kind = Kind::Skip,
                    // The value is irrelevant here; JsonApi validates it.
                    Some("rename" | "type") => {
                        let _: Expr = meta.value()?.parse()?;
                    }
                    _ => {
                        let path = &meta.path;
                        let key = quote::quote!(#path).to_string().replace(' ', "");
                        return Err(meta.error(format!(
                            "jsonapi_openapi does not recognise `#[jsonapi({key})]`; upgrade jsonapi_openapi"
                        )));
                    }
                }
                Ok(())
            })?;
        }

        let mut cardinality: Option<Cardinality> = None;
        let mut value_type: Option<Type> = None;
        for attr in &field.attrs {
            if !attr.path().is_ident("jsonapi_schema") {
                continue;
            }
            attr.parse_nested_meta(|meta| {
                let found = if meta.path.is_ident("to_one") {
                    Cardinality::ToOne
                } else if meta.path.is_ident("to_many") {
                    Cardinality::ToMany
                } else if meta.path.is_ident("value_type") {
                    if kind != Kind::Attribute {
                        return Err(meta.error("value_type is only valid on attribute fields"));
                    }
                    if value_type.is_some() {
                        return Err(meta.error("duplicate value_type"));
                    }
                    value_type = Some(meta.value()?.parse()?);
                    return Ok(());
                } else {
                    return Err(meta.error("expected to_one, to_many or value_type"));
                };
                if kind != Kind::Relationship {
                    return Err(syn::Error::new_spanned(
                        attr,
                        "#[jsonapi_schema(to_one/to_many)] is only valid on #[jsonapi(relationship)] fields",
                    ));
                }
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
            value_type,
        });
    }
    Ok(Parsed {
        fields: out,
        schema_name,
    })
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
