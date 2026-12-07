# Derive Macro Reference

This is the full reference for `#[derive(JsonApi)]`. The conceptual introduction
lives in [Defining Resources](./defining-resources.md); this chapter is the
flat lookup.

## Struct-level attributes

| Attribute | Required | Description |
|-----------|----------|-------------|
| `#[jsonapi(type = "...")]` | yes | The JSON:API type string (e.g. `"articles"`). Validated as a JSON:API member name at compile time. |
| `#[jsonapi(case = "...")]` | no | Output case convention. Values: `"camelCase"`, `"snake_case"`, `"kebab-case"`, `"PascalCase"`, `"none"` (default). |

## Field-level attributes

| Attribute | Description |
|-----------|-------------|
| `#[jsonapi(id)]` | Marks the resource ID field. **Required**, exactly one per struct. Type: `String` or `Option<String>`. |
| `#[jsonapi(lid)]` | Marks the local-identifier field (JSON:API 1.1). At most one. Type: `Option<String>`. |
| `#[jsonapi(relationship)]` | Field appears in `relationships`, not `attributes`. Use `Relationship<T>` for spec-standard JSON:API relationships (both to-one and to-many — cardinality lives inside `RelationshipData`). Use `Option<Relationship<T>>` when the member may be absent, such as a `PATCH` body; see [Optional relationships](./relationships.md#optional-relationships). Use `Vec<Relationship<T>>` only for the non-standard array-of-wrappers wire shape. See [Relationships](./relationships.md#to-one-vs-to-many-at-the-field-level). |
| `#[jsonapi(relationship, type = "...")]` | Relationship plus an explicit target type for `TypeRegistry`. |
| `#[jsonapi(meta)]` | Maps to the resource-level `meta` member. At most one. Type: `Option<Meta>`. |
| `#[jsonapi(links)]` | Maps to the resource-level `links` member. At most one. Type: `Option<Links>`. |
| `#[jsonapi(rename = "...")]` | Override the wire name for this field. Validated as a JSON:API member name at compile time. |
| `#[jsonapi(skip)]` | Exclude from both serialization and deserialization. |

Unannotated fields are serialized as **attributes**.

## Generated code

For a derived struct, the macro produces:

1. **`impl ResourceObject for T`** with `resource_type`, `resource_id`,
   `resource_lid`, `field_names`, and `type_info`.
2. **`impl Serialize for T`** that writes the JSON:API envelope.
3. **`impl<'de> Deserialize<'de> for T`** with fuzzy member-name aliases.

The `type_info()` impl returns a `TypeInfo` populated with:

- `type_name` — the struct's `type` string.
- `field_names` — wire names of all attribute and relationship fields, in
  declaration order.
- `relationships` — `(field_name, target_type)` pairs for every relationship
  field that has `type = "..."` set.
- `required_attribute_names` — wire names of attribute fields declared as
  required (not `Option`, `Vec` or `Field<T>`), which drive the
  `MissingAttribute` check in `Document::parse` (see
  [Error Handling](./error-handling.md)). The check accepts exactly the keys the
  derived deserializer accepts, including a raw-identifier field's core 1.0
  spelling (`r#match`): a name's fuzzy aliases (`created_at`, `created-at` or
  `CreatedAt` for `createdAt`), or only the wire name for a renamed field.

## Output casing rules

When `case = "..."` is set:

- The struct's `type` string is **not** transformed — it's used verbatim.
- Field names (attributes and relationships) are converted using the chosen
  convention.
- A field-level `rename` overrides the conversion for that one field.
- The chosen convention's variant is the **canonical** alias for deserialization.
  The other case variants are still accepted for fuzzy parsing.

| Convention | `published_at` becomes | `firstName` becomes |
|------------|------------------------|---------------------|
| `camelCase` | `publishedAt` | `firstName` |
| `snake_case` | `published_at` | `first_name` |
| `kebab-case` | `published-at` | `first-name` |
| `PascalCase` | `PublishedAt` | `FirstName` |
| `none` (default) | `published_at` | `firstName` |

### Raw identifiers

A raw-identifier field uses its name without the `r#` prefix: `r#match` goes on
the wire as `match`, and `r#match_day` under `case = "camelCase"` as `matchDay`.
`#` is not legal in a JSON:API member name. Core 1.0 emitted the raw spelling
(`r#match`, or its case conversion such as `rMatchDay`); deserialization still
accepts those keys, so payloads written by 1.0 stay readable.

`Document::from_slice` accepts those keys too: the required-attribute check
treats the 1.0 spelling as an alias, so a body that omits the field is still
`Error::MissingAttribute` (422), as in 1.0.

Don't name an attribute `r#type` or `r#id`: it would go on the wire as an
attribute called `type` or `id`, which JSON:API forbids. The derive emits a
deprecation warning on such a field; use `#[jsonapi(rename = "...")]` instead.

## Compile-time errors

The macro emits a compile error when:

- The `#[jsonapi(id)]` attribute is missing or applied to more than one field.
- `#[jsonapi(lid)]`, `#[jsonapi(meta)]`, or `#[jsonapi(links)]` is applied to
  more than one field.
- The struct-level `type = "..."` value violates JSON:API member-name rules.
- A field-level `rename = "..."` value violates JSON:API member-name rules.
- `type = "..."` is used on a non-relationship field.
- `case = "..."` is set to an unknown value.

Each of these has a `tests/compile_fail/` companion test in the crate.

## Hand-rolling `ResourceObject`

When you need behaviour the macro can't express, implement `ResourceObject`
yourself. `resource_type`, `resource_id`, `field_names` and `type_info` are
required; omitting `type_info()` is a compile error. `resource_lid` and
`wire_member` have defaults that return `None` (see below for why you should
still override `wire_member`).

```rust
use jsonapi_core::{FieldKind, ResourceObject, TypeInfo};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct My { /* ... */ }

impl ResourceObject for My {
    fn resource_type(&self) -> &str { "my-things" }
    fn resource_id(&self) -> Option<&str> { /* ... */ None }
    fn field_names() -> &'static [&'static str] { &["foo", "bar"] }
    fn type_info() -> TypeInfo {
        TypeInfo::new(
            "my-things",
            &["foo", "bar"],
            &[],
        )
    }
    fn wire_member(rust_field: &str) -> Option<(FieldKind, &'static str)> {
        match rust_field {
            "foo" => Some((FieldKind::Attribute, "foo")),
            "bar" => Some((FieldKind::Attribute, "bar")),
            _ => None,
        }
    }
}
```

`wire_member` maps a Rust field name to the member that carries it: a
`FieldKind` (`Attribute` or `Relationship`) and the wire name after any
`rename` / `case`. It returns `None` for `id`, `lid`, `meta`, `links`, skipped
fields and unknown names. The method has a default that returns `None`, and the
derive implements it. A hand-written impl should override it:
`JsonApiValidated` (in `jsonapi_axum`) uses it to point a validation error at
`/data/attributes/<wire>` or `/data/relationships/<wire>`. Without the override
those errors fall back to `/data/attributes/<rust field name>`, even for a
relationship field.

You're then responsible for producing the correct JSON:API envelope from your
`Serialize` / `Deserialize` impls. Look at `Resource`'s impl in
`crates/jsonapi_core/src/model/resource.rs` for a worked example.

## `#[derive(SortKey)]`

Derives `jsonapi_core::SortKey` for a fieldless enum, mapping `sort` tokens to
variants (see [Query Parsing](./query-parsing.md#typed-sort-keys-and-filter-allowlists)).

| Attribute | On | Effect |
|---|---|---|
| `#[sort(case = "...")]` | enum | Case convention for wire names (same values as `#[jsonapi(case = ...)]`); default `"camelCase"` |
| `#[sort(rename = "x")]` | variant | Replace the wire name |
| `#[sort(alias = "y")]` | variant | Extra name accepted when parsing, not listed in `fields()`; repeatable |

The default case is `camelCase`, unlike `#[derive(JsonApi)]`, whose default is
`none` (variants are PascalCase identifiers, so `none` would give `CreatedAt`).
Add `#[sort(case = "snake_case")]` on the enum to get `created_at`.

`rename` and `alias` values must be non-empty, contain no `,` and not start
with `-`, because `Query::sort_keys` can never receive such a name. Dots are
allowed, for relationship sort paths such as `author.name`. Violations,
duplicate names (aliases included) and enums with data-carrying variants are
compile errors.
