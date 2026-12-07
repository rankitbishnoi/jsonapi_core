use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use syn::ext::IdentExt;

use crate::parse::{FieldKind, ParsedField, StructAttrs};

/// Generate all impls: ResourceObject, Serialize, Deserialize, and the
/// HasLinks / HasMeta accessor traits when applicable.
pub fn generate(
    name: &syn::Ident,
    struct_attrs: &StructAttrs,
    fields: &[ParsedField],
) -> TokenStream {
    let resource_object_impl = gen_resource_object(name, struct_attrs, fields);
    let resource_type_impl = gen_resource_type(name, struct_attrs);
    let serialize_impl = gen_serialize(name, struct_attrs, fields);
    let deserialize_impl = gen_deserialize(name, struct_attrs, fields);
    let accessor_impls = gen_accessor_traits(name, fields);
    let reserved_name_warnings = gen_reserved_name_warnings(fields);

    quote! {
        #resource_object_impl
        #resource_type_impl
        #serialize_impl
        #deserialize_impl
        #accessor_impls
        #reserved_name_warnings
    }
}

/// For each field that lands on the wire as `type` or `id` (an `r#type` /
/// `r#id` field without `rename`), emit a use of a `#[deprecated]` constant
/// spanned at the field, so rustc prints a warning there. A warning, not an
/// error: such structs compiled on core 1.0 (which wrote `r#type`).
fn gen_reserved_name_warnings(fields: &[ParsedField]) -> TokenStream {
    let warnings = fields.iter().filter(|f| f.reserved_wire_name).map(|f| {
        let span = f.ident.span();
        let wire = f.wire_name.as_deref().unwrap_or_default();
        let marker = format_ident!(
            "{}_is_serialized_as_reserved_member_name",
            f.ident.unraw(),
            span = span
        );
        let note = format!(
            "this field is serialized as the member name `{wire}`, which JSON:API \
             forbids for attributes and relationships; add \
             `#[jsonapi(rename = \"...\")]` to choose a legal name"
        );
        quote::quote_spanned! {span=>
            const _: () = {
                #[deprecated(note = #note)]
                #[allow(non_upper_case_globals)]
                const #marker: () = ();
                #marker
            };
        }
    });
    quote! { #(#warnings)* }
}

/// Emit `impl ResourceType for #name { const TYPE = "<type>"; }` so the resource's
/// JSON:API type string is available statically — letting other resources infer
/// this one as a relationship target from `Relationship<#name>`.
fn gen_resource_type(name: &syn::Ident, struct_attrs: &StructAttrs) -> TokenStream {
    let type_name = &struct_attrs.type_name;
    quote! {
        impl ::jsonapi_core::ResourceType for #name {
            const TYPE: &'static str = #type_name;
        }
    }
}

/// Extract the target resource type `T` from a relationship field's type, so its
/// `<T as ResourceType>::TYPE` can populate the relationship's target in
/// `TypeInfo` without an explicit `type = "..."`. Handles `Relationship<T>` and a
/// single `Vec<...>` / `Option<...>` wrapper (`Vec<Relationship<T>>`); returns
/// `None` for anything else, so those relationships fall back to needing `type`.
fn relationship_inner_type(ty: &syn::Type) -> Option<&syn::Type> {
    let syn::Type::Path(type_path) = ty else {
        return None;
    };
    let segment = type_path.path.segments.last()?;
    let syn::PathArguments::AngleBracketed(args) = &segment.arguments else {
        return None;
    };
    let first_ty = args.args.iter().find_map(|arg| match arg {
        syn::GenericArgument::Type(inner) => Some(inner),
        _ => None,
    })?;
    if segment.ident == "Relationship" {
        Some(first_ty)
    } else if segment.ident == "Vec" || segment.ident == "Option" {
        relationship_inner_type(first_ty)
    } else {
        None
    }
}

/// Emit `HasLinks` / `HasMeta` impls only when the resource carries the
/// corresponding `#[jsonapi(links)]` / `#[jsonapi(meta)]` field. We
/// intentionally don't emit a default-`None` impl for resources without the
/// field — that would silently lie about the resource's shape.
fn gen_accessor_traits(name: &syn::Ident, fields: &[ParsedField]) -> TokenStream {
    let links_impl = fields
        .iter()
        .find(|f| matches!(f.kind, FieldKind::Links))
        .map(|f| {
            let ident = &f.ident;
            quote! {
                impl ::jsonapi_core::HasLinks for #name {
                    fn links(&self) -> ::core::option::Option<&::jsonapi_core::Links> {
                        self.#ident.as_ref()
                    }
                }
            }
        })
        .unwrap_or_default();

    let meta_impl = fields
        .iter()
        .find(|f| matches!(f.kind, FieldKind::Meta))
        .map(|f| {
            let ident = &f.ident;
            quote! {
                impl ::jsonapi_core::HasMeta for #name {
                    fn meta(&self) -> ::core::option::Option<&::jsonapi_core::Meta> {
                        self.#ident.as_ref()
                    }
                }
            }
        })
        .unwrap_or_default();

    quote! {
        #links_impl
        #meta_impl
    }
}

fn gen_resource_object(
    name: &syn::Ident,
    struct_attrs: &StructAttrs,
    fields: &[ParsedField],
) -> TokenStream {
    let type_name = &struct_attrs.type_name;

    // Find id field
    let id_field = fields
        .iter()
        .find(|f| matches!(f.kind, FieldKind::Id))
        .expect("codegen invariant: validate_fields guarantees exactly one #[jsonapi(id)] field");
    let id_ident = &id_field.ident;
    let id_expr = if id_field.is_option {
        quote! { self.#id_ident.as_deref() }
    } else {
        quote! { ::core::option::Option::Some(self.#id_ident.as_str()) }
    };

    // Find lid field (optional)
    let lid_expr = if let Some(lid_field) = fields.iter().find(|f| matches!(f.kind, FieldKind::Lid))
    {
        let lid_ident = &lid_field.ident;
        quote! { self.#lid_ident.as_deref() }
    } else {
        quote! { ::core::option::Option::None }
    };

    // Collect wire names for field_names() — attributes + relationships
    let field_name_strs: Vec<&str> = fields
        .iter()
        .filter(|f| matches!(f.kind, FieldKind::Attribute | FieldKind::Relationship))
        .filter_map(|f| f.wire_name.as_deref())
        .collect();

    // Collect relationship (wire_name, target_type) pairs for type_info(). The
    // target is the explicit `type = "..."` when given, otherwise inferred from
    // the field's `Relationship<T>` via `<T as ResourceType>::TYPE` — so a bare
    // `#[jsonapi(relationship)]` still registers a valid include-path target
    // instead of silently dropping out of `TypeInfo.relationships`.
    let rel_pairs: Vec<(&str, TokenStream)> = fields
        .iter()
        .filter(|f| matches!(f.kind, FieldKind::Relationship))
        .filter_map(|f| {
            let wire = f.wire_name.as_deref()?;
            let target = if let Some(explicit) = f.rel_target_type.as_deref() {
                quote! { #explicit }
            } else {
                let inner = relationship_inner_type(&f.ty)?;
                quote! { <#inner as ::jsonapi_core::ResourceType>::TYPE }
            };
            Some((wire, target))
        })
        .collect();

    let rel_name_tokens: Vec<&str> = rel_pairs.iter().map(|(n, _)| *n).collect();
    let rel_target_tokens: Vec<&TokenStream> = rel_pairs.iter().map(|(_, t)| t).collect();

    // Wire names of attributes the consumer declared as required:
    // attribute fields that are neither Option, Vec, nor a `Field<T>` tri-state.
    // A `Field<T>` carries presence (absent/null/set), so a PATCH may legitimately
    // omit it — it must never trigger the `MissingAttribute` (422) pre-pass.
    // A raw-identifier field stays required, as in core 1.0: its alias list
    // below includes the 1.0 spelling (`r#match`), so the pre-pass accepts a
    // body written either way and a missing one is still a 422.
    let required_fields: Vec<&ParsedField> = fields
        .iter()
        .filter(|f| {
            matches!(f.kind, FieldKind::Attribute) && !f.is_option && !f.is_vec && !f.is_field
        })
        .collect();
    let required_attr_strs: Vec<&str> = required_fields
        .iter()
        .filter_map(|f| f.wire_name.as_deref())
        .collect();
    // Per required attribute, the keys its deserializer accepts (empty for a
    // field with no aliases, such as a renamed one: the wire name only), so the
    // pre-pass accepts exactly what deserialization does.
    let required_alias_lists: Vec<TokenStream> = required_fields
        .iter()
        .map(|f| {
            let aliases = &f.aliases;
            quote! { &[#(#aliases),*] }
        })
        .collect();

    // (rust field, kind, wire name) for `wire_member()`.
    let wire_arms: Vec<TokenStream> = fields
        .iter()
        .filter_map(|f| {
            let wire = f.wire_name.as_deref()?;
            let kind = match f.kind {
                FieldKind::Attribute => quote! { ::jsonapi_core::FieldKind::Attribute },
                FieldKind::Relationship => quote! { ::jsonapi_core::FieldKind::Relationship },
                _ => return None,
            };
            let rust = f.ident.unraw().to_string();
            Some(quote! {
                #rust => ::core::option::Option::Some((#kind, #wire)),
            })
        })
        .collect();

    quote! {
        impl ::jsonapi_core::ResourceObject for #name {
            fn resource_type(&self) -> &str {
                #type_name
            }

            fn resource_id(&self) -> ::core::option::Option<&str> {
                #id_expr
            }

            fn resource_lid(&self) -> ::core::option::Option<&str> {
                #lid_expr
            }

            fn field_names() -> &'static [&'static str] {
                &[#(#field_name_strs),*]
            }

            fn type_info() -> ::jsonapi_core::TypeInfo where Self: Sized {
                ::jsonapi_core::TypeInfo::new(
                    #type_name,
                    &[#(#field_name_strs),*],
                    &[#((#rel_name_tokens, #rel_target_tokens)),*],
                )
                .with_required_attributes(&[#(#required_attr_strs),*])
            }

            fn required_attribute_aliases() -> &'static [&'static [&'static str]]
            where
                Self: Sized,
            {
                &[#(#required_alias_lists),*]
            }

            fn wire_member(
                rust_field: &str,
            ) -> ::core::option::Option<(::jsonapi_core::FieldKind, &'static str)>
            where
                Self: Sized,
            {
                match rust_field {
                    #(#wire_arms)*
                    _ => ::core::option::Option::None,
                }
            }
        }
    }
}

fn gen_serialize(
    name: &syn::Ident,
    struct_attrs: &StructAttrs,
    fields: &[ParsedField],
) -> TokenStream {
    let type_name = &struct_attrs.type_name;

    // id field
    let id_field = fields
        .iter()
        .find(|f| matches!(f.kind, FieldKind::Id))
        .expect("codegen invariant: validate_fields guarantees exactly one #[jsonapi(id)] field");
    let id_ident = &id_field.ident;
    let id_entry = if id_field.is_option {
        quote! {
            if let ::core::option::Option::Some(ref __id) = self.#id_ident {
                __map.serialize_entry("id", __id)?;
            }
        }
    } else {
        quote! {
            __map.serialize_entry("id", &self.#id_ident)?;
        }
    };

    // lid field
    let lid_entry = fields
        .iter()
        .find(|f| matches!(f.kind, FieldKind::Lid))
        .map(|f| {
            let lid_ident = &f.ident;
            quote! {
                if let ::core::option::Option::Some(ref __lid) = self.#lid_ident {
                    __map.serialize_entry("lid", __lid)?;
                }
            }
        })
        .unwrap_or_default();

    // Attribute fields
    let attr_fields: Vec<&ParsedField> = fields
        .iter()
        .filter(|f| matches!(f.kind, FieldKind::Attribute))
        .collect();

    let attrs_entry = if attr_fields.is_empty() {
        quote! {}
    } else {
        let attr_inserts: Vec<TokenStream> = attr_fields
            .iter()
            .map(|f| gen_field_serialize(f, "__attrs"))
            .collect();

        quote! {
            {
                let mut __attrs = ::jsonapi_core::__private::serde_json::Map::new();
                #(#attr_inserts)*
                if !__attrs.is_empty() {
                    __map.serialize_entry("attributes", &__attrs)?;
                }
            }
        }
    };

    // Relationship fields
    let rel_fields: Vec<&ParsedField> = fields
        .iter()
        .filter(|f| matches!(f.kind, FieldKind::Relationship))
        .collect();

    let rels_entry = if rel_fields.is_empty() {
        quote! {}
    } else {
        let rel_inserts: Vec<TokenStream> = rel_fields
            .iter()
            .map(|f| gen_field_serialize(f, "__rels"))
            .collect();

        quote! {
            {
                let mut __rels = ::jsonapi_core::__private::serde_json::Map::new();
                #(#rel_inserts)*
                if !__rels.is_empty() {
                    __map.serialize_entry("relationships", &__rels)?;
                }
            }
        }
    };

    // links field
    let links_entry = fields
        .iter()
        .find(|f| matches!(f.kind, FieldKind::Links))
        .map(|f| {
            let ident = &f.ident;
            quote! {
                if let ::core::option::Option::Some(ref __links) = self.#ident {
                    __map.serialize_entry("links", __links)?;
                }
            }
        })
        .unwrap_or_default();

    // meta field
    let meta_entry = fields
        .iter()
        .find(|f| matches!(f.kind, FieldKind::Meta))
        .map(|f| {
            let ident = &f.ident;
            quote! {
                if let ::core::option::Option::Some(ref __meta) = self.#ident {
                    __map.serialize_entry("meta", __meta)?;
                }
            }
        })
        .unwrap_or_default();

    quote! {
        impl ::jsonapi_core::__private::serde::Serialize for #name {
            fn serialize<__S: ::jsonapi_core::__private::serde::Serializer>(
                &self,
                serializer: __S,
            ) -> ::core::result::Result<__S::Ok, __S::Error> {
                use ::jsonapi_core::__private::serde::ser::SerializeMap;

                let mut __map = serializer.serialize_map(::core::option::Option::None)?;

                __map.serialize_entry("type", #type_name)?;
                #id_entry
                #lid_entry
                #attrs_entry
                #rels_entry
                #links_entry
                #meta_entry

                __map.end()
            }
        }
    }
}

fn gen_deserialize(
    name: &syn::Ident,
    struct_attrs: &StructAttrs,
    fields: &[ParsedField],
) -> TokenStream {
    let type_name = &struct_attrs.type_name;

    // id field
    let id_field = fields
        .iter()
        .find(|f| matches!(f.kind, FieldKind::Id))
        .expect("codegen invariant: validate_fields guarantees exactly one #[jsonapi(id)] field");
    let id_ident = &id_field.ident;
    let id_extract = if id_field.is_option {
        quote! {
            let #id_ident: ::core::option::Option<String> = __obj
                .get("id")
                .and_then(|v| v.as_str())
                .map(::std::string::String::from);
        }
    } else {
        quote! {
            let #id_ident: String = __obj
                .get("id")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ::jsonapi_core::__private::serde::de::Error::custom("resource must have an `id` string"))?
                .to_string();
        }
    };

    // lid field
    let lid_extract = fields
        .iter()
        .find(|f| matches!(f.kind, FieldKind::Lid))
        .map(|f| {
            let ident = &f.ident;
            quote! {
                let #ident: ::core::option::Option<String> = __obj
                    .get("lid")
                    .and_then(|v| v.as_str())
                    .map(::std::string::String::from);
            }
        });

    // Attribute fields
    let attr_extracts: Vec<TokenStream> = fields
        .iter()
        .filter(|f| matches!(f.kind, FieldKind::Attribute))
        .map(|f| gen_field_extract(f, "__attrs"))
        .collect();

    // Relationship fields
    let rel_extracts: Vec<TokenStream> = fields
        .iter()
        .filter(|f| matches!(f.kind, FieldKind::Relationship))
        .map(|f| gen_field_extract(f, "__rels"))
        .collect();

    // links field
    let links_extract = fields
        .iter()
        .find(|f| matches!(f.kind, FieldKind::Links))
        .map(|f| {
            let ident = &f.ident;
            quote! {
                let #ident = __obj
                    .get("links")
                    .map(|v| ::jsonapi_core::__private::serde_json::from_value(v.clone()).map_err(::jsonapi_core::__private::serde::de::Error::custom))
                    .transpose()?;
            }
        });

    // meta field
    let meta_extract = fields
        .iter()
        .find(|f| matches!(f.kind, FieldKind::Meta))
        .map(|f| {
            let ident = &f.ident;
            quote! {
                let #ident = __obj
                    .get("meta")
                    .map(|v| ::jsonapi_core::__private::serde_json::from_value(v.clone()).map_err(::jsonapi_core::__private::serde::de::Error::custom))
                    .transpose()?;
            }
        });

    // skip fields — initialize with Default
    let skip_inits: Vec<TokenStream> = fields
        .iter()
        .filter(|f| matches!(f.kind, FieldKind::Skip))
        .map(|f| {
            let ident = &f.ident;
            quote! { let #ident = ::core::default::Default::default(); }
        })
        .collect();

    // Struct constructor
    let field_idents: Vec<&syn::Ident> = fields.iter().map(|f| &f.ident).collect();

    quote! {
        impl<'de> ::jsonapi_core::__private::serde::Deserialize<'de> for #name {
            fn deserialize<__D: ::jsonapi_core::__private::serde::Deserializer<'de>>(
                deserializer: __D,
            ) -> ::core::result::Result<Self, __D::Error> {
                let __value = <::jsonapi_core::__private::serde_json::Value as ::jsonapi_core::__private::serde::Deserialize>::deserialize(deserializer)?;
                let __obj = __value
                    .as_object()
                    .ok_or_else(|| ::jsonapi_core::__private::serde::de::Error::custom("resource must be a JSON object"))?;

                // Validate type
                let __type_str = __obj
                    .get("type")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| ::jsonapi_core::__private::serde::de::Error::custom("resource must have a `type` string"))?;
                if __type_str != #type_name {
                    return ::core::result::Result::Err(::jsonapi_core::__private::serde::de::Error::custom(
                        ::std::format!("expected type \"{}\", got \"{}\"", #type_name, __type_str),
                    ));
                }

                #id_extract
                #lid_extract

                let __attrs = __obj.get("attributes").and_then(|v| v.as_object());
                #(#attr_extracts)*

                let __rels = __obj.get("relationships").and_then(|v| v.as_object());
                #(#rel_extracts)*

                #links_extract
                #meta_extract
                #(#skip_inits)*

                ::core::result::Result::Ok(#name {
                    #(#field_idents),*
                })
            }
        }
    }
}

/// Generate the code that inserts a single attribute or relationship field into
/// the wire map (`__attrs` or `__rels`) during serialization.
fn gen_field_serialize(field: &ParsedField, target_var: &str) -> TokenStream {
    let ident = &field.ident;
    let wire = field
        .wire_name
        .as_ref()
        .expect("codegen invariant: attribute/relationship fields always have a wire_name");
    let target = format_ident!("{}", target_var);

    if field.is_field {
        // Tri-state PATCH member: omit the key when Absent, emit `null` for Null,
        // emit the value for Set. This is what makes an outgoing patch document
        // carry only the members the handler actually touched.
        quote! {
            match &self.#ident {
                ::jsonapi_core::Field::Absent => {}
                ::jsonapi_core::Field::Null => {
                    #target.insert(#wire.to_string(), ::jsonapi_core::__private::serde_json::Value::Null);
                }
                ::jsonapi_core::Field::Set(__val) => {
                    #target.insert(
                        #wire.to_string(),
                        ::jsonapi_core::__private::serde_json::to_value(__val).map_err(::jsonapi_core::__private::serde::ser::Error::custom)?,
                    );
                }
            }
        }
    } else if field.is_option {
        quote! {
            if let ::core::option::Option::Some(ref __val) = self.#ident {
                #target.insert(
                    #wire.to_string(),
                    ::jsonapi_core::__private::serde_json::to_value(__val).map_err(::jsonapi_core::__private::serde::ser::Error::custom)?,
                );
            }
        }
    } else {
        quote! {
            #target.insert(
                #wire.to_string(),
                ::jsonapi_core::__private::serde_json::to_value(&self.#ident).map_err(::jsonapi_core::__private::serde::ser::Error::custom)?,
            );
        }
    }
}

/// Generate the extraction code for a single attribute or relationship field.
fn gen_field_extract(field: &ParsedField, source_var: &str) -> TokenStream {
    let ident = &field.ident;
    let ty = &field.ty;
    let source = format_ident!("{}", source_var);

    // Build the lookup chain
    let lookup = if field.aliases.is_empty() {
        // Single lookup (no aliases, or renamed field)
        let wire = field
            .wire_name
            .as_ref()
            .expect("codegen invariant: attribute/relationship fields always have a wire_name");
        quote! { #source.and_then(|__s| __s.get(#wire)) }
    } else {
        // Fuzzy alias chain: try output case first, then alternatives
        let first = &field.aliases[0];
        let mut chain = quote! { #source.and_then(|__s| __s.get(#first)) };
        for alias in &field.aliases[1..] {
            chain = quote! {
                #chain.or_else(|| #source.and_then(|__s| __s.get(#alias)))
            };
        }
        chain
    };

    let wire = field
        .wire_name
        .as_ref()
        .expect("codegen invariant: attribute/relationship fields always have a wire_name");
    if field.is_field {
        // Tri-state PATCH member: the wire key being ABSENT → Absent, an explicit
        // `null` → Null, and any other value → Set(deserialized). This is the
        // whole point of G4 — distinguishing "leave unchanged" from "clear".
        quote! {
            let #ident: #ty = match #lookup {
                ::core::option::Option::None => ::jsonapi_core::Field::Absent,
                ::core::option::Option::Some(__v) if __v.is_null() => ::jsonapi_core::Field::Null,
                ::core::option::Option::Some(__v) => ::jsonapi_core::Field::Set(
                    ::jsonapi_core::__private::serde_json::from_value(__v.clone()).map_err(|__err| {
                        <__D::Error as ::jsonapi_core::__private::serde::de::Error>::custom(
                            ::std::format!("field `{}`: {}", #wire, __err),
                        )
                    })?,
                ),
            };
        }
    } else if field.is_option {
        // Preserve pass-through semantics for `Option<serde_json::Value>`: we
        // deserialize on the *inner* type (via inference through the Some
        // branch), so `Option<Value>` with wire `null` yields
        // `Some(Value::Null)`. For all other inner types, a wire `null` fails
        // inner deserialization — we then fall back to `None` so Drupal-style
        // "null for unset optional" payloads parse cleanly.
        quote! {
            let #ident: #ty = match #lookup {
                ::core::option::Option::Some(__v) => {
                    let __is_null = __v.is_null();
                    match ::jsonapi_core::__private::serde_json::from_value(__v.clone()) {
                        ::core::result::Result::Ok(__parsed) => {
                            ::core::option::Option::Some(__parsed)
                        }
                        ::core::result::Result::Err(__err) => {
                            if __is_null {
                                ::core::option::Option::None
                            } else {
                                return ::core::result::Result::Err(
                                    <__D::Error as ::jsonapi_core::__private::serde::de::Error>::custom(
                                        ::std::format!("field `{}`: {}", #wire, __err),
                                    ),
                                );
                            }
                        }
                    }
                }
                ::core::option::Option::None => ::core::option::Option::None,
            };
        }
    } else if field.is_vec {
        quote! {
            let #ident: #ty = match #lookup {
                ::core::option::Option::Some(v) => {
                    ::jsonapi_core::__private::serde_json::from_value(v.clone()).map_err(|__err| {
                        <__D::Error as ::jsonapi_core::__private::serde::de::Error>::custom(
                            ::std::format!("field `{}`: {}", #wire, __err),
                        )
                    })?
                }
                ::core::option::Option::None => ::core::default::Default::default(),
            };
        }
    } else {
        quote! {
            let __raw = #lookup
                .ok_or_else(|| <__D::Error as ::jsonapi_core::__private::serde::de::Error>::missing_field(#wire))?
                .clone();
            let #ident: #ty = ::jsonapi_core::__private::serde_json::from_value(__raw).map_err(|__err| {
                <__D::Error as ::jsonapi_core::__private::serde::de::Error>::custom(
                    ::std::format!("field `{}`: {}", #wire, __err),
                )
            })?;
        }
    }
}
