# Relationships and Identifiers

JSON:API expresses relationships as **resource identifiers** — small `{type, id}`
objects that point at the related resource by reference. The full related
resource may be inlined in the document's `included` array, but it doesn't have
to be.

`jsonapi_core` models this with three layered types:

| Type | What it is |
|------|------------|
| [`Identity`] | The id half of an identifier — either a server-assigned `Id(String)` or a JSON:API 1.1 client-local `Lid(String)`. |
| [`ResourceIdentifier`] | A `{type, id}` (or `{type, lid}`) object with optional `meta`. |
| [`RelationshipData`] | The wire shape of a relationship's `data` member: `null`, a single identifier, or an array. |
| [`ResourceRelationship`] | The untyped relationship object used in `Resource.relationships`; holds optional `data`, `links`, and `meta`. Preserves relationship-level links/meta. Construct with `ResourceRelationship::new(data)`. A links/meta-only relationship has `rel.data == None`. |
| [`Relationship<T>`] | The typed wrapper used in derived structs — carries `data`, optional `links`/`meta`, and a phantom target type for type-safe registry lookups. |

## `Identity`

```rust
pub enum Identity {
    Id(String),
    Lid(String),
}
```

`Id` is the server-assigned identifier — what you'll see in 99% of responses.
`Lid` is the client-generated local identifier introduced in 1.1 for
create-time cross-references (see [Atomic Operations](./atomic-operations.md)).

`ResourceIdentifier`'s `Deserialize` impl rejects identifiers that have **both**
`id` and `lid` (per spec) and identifiers that have **neither**.

## `ResourceIdentifier`

```rust
# use jsonapi_core::{Identity, Meta};
pub struct ResourceIdentifier {
    pub r#type: String,
    pub identity: Identity,
    pub meta: Option<Meta>,
}
```

Field name `r#type` (a raw identifier) maps to the reserved `type` keyword; on the
wire this is `"type"`. The custom `Serialize` impl handles the rename.

## `RelationshipData`

```rust
# use jsonapi_core::ResourceIdentifier;
pub enum RelationshipData {
    ToOne(Option<ResourceIdentifier>),  // null or one
    ToMany(Vec<ResourceIdentifier>),    // possibly empty array
}
```

Note the asymmetry: a to-one relationship's data may be `null` (no value), whereas
a to-many's data is always an array (which may be empty).

## `Relationship<T>`

This is what derived structs use for their relationship fields:

```rust
# use jsonapi_core::{Links, Meta, RelationshipData};
pub struct Relationship<T> {
    pub data: RelationshipData,
    pub links: Option<Links>,
    pub meta: Option<Meta>,
    // plus a private `PhantomData<T>` marker for the target type
#   _target: std::marker::PhantomData<T>,
}
```

The phantom `T` lets you call typed lookups like `registry.get::<Person>(&rel)`
without having to repeat the type at the call site. Construct one with
`Relationship::new(...)`:

```rust
# #[derive(jsonapi_core::JsonApi)]
# #[jsonapi(type = "people")]
# struct Person {
#     #[jsonapi(id)]
#     id: String,
#     name: String,
# }
use jsonapi_core::{Relationship, RelationshipData, ResourceIdentifier};

let author: Relationship<Person> = Relationship::new(
    RelationshipData::ToOne(Some(ResourceIdentifier::new("people", "9")))
);
```

## To-one vs to-many at the field level

The macro looks at the field type to figure out cardinality. The important
thing to internalise: **`Vec<Relationship<T>>` is not JSON:API to-many.** For
spec-standard to-many you want `Relationship<T>` — the same type you use for
to-one — and the wire payload populates it as `data: ToMany(vec)`.

| Field type | Wire shape it parses / emits | When to use |
|------------|------------------------------|-------------|
| `Relationship<T>` | `"rel": { "data": null \| rid \| [rid, rid, ...] }` | **Spec-standard to-one and to-many.** The enum inside `data` distinguishes the cardinalities (`RelationshipData::ToOne(..)` vs `ToMany(..)`). |
| `Vec<Relationship<T>>` | `"rel": [ { "data": rid, "meta": .. }, { "data": rid, .. } ]` | **Non-standard**: an array of full relationship-wrapper objects, each with its own `data` / `links` / `meta`. Only use this when a server speaks this shape. |

> **⚠ Common pitfall.** Writing `Vec<Relationship<T>>` for a JSON:API
> to-many field will produce a parse error at runtime — the derive expects
> a JSON array at the relationship key, not the spec's `{ "data": [..] }`
> wrapper. Use `Relationship<T>` and match on `data` instead.

### Worked example: spec-standard to-many

```rust
# #[derive(jsonapi_core::JsonApi)]
# #[jsonapi(type = "comments")]
# struct Comment {
#     #[jsonapi(id)]
#     id: String,
# }
use jsonapi_core::{JsonApi, Relationship, RelationshipData};

#[derive(JsonApi)]
#[jsonapi(type = "posts")]
struct Post {
    #[jsonapi(id)]
    id: String,
    #[jsonapi(relationship)]
    comments: Relationship<Comment>,  // ← single Relationship
}

// Wire payload:
//   "relationships": {
//     "comments": { "data": [ {"type":"comments","id":"1"}, ... ] }
//   }
//
// After deserialize: `post.comments.data` is
// `RelationshipData::ToMany(vec![rid, rid, ...])`.
```

The same `Relationship<Comment>` field also handles the null to-one
(`{ "data": null }`) and the single-identifier to-one (`{ "data": rid }`)
shapes — `RelationshipData` is the enum that disambiguates.

### When `Vec<Relationship<T>>` is correct

Only when a server emits an array of relationship-wrapper objects at the
relationship key — i.e.

```json
"comments": [
  { "data": { "type": "comments", "id": "1" }, "meta": { "pinned": true } },
  { "data": { "type": "comments", "id": "2" } }
]
```

That shape is outside JSON:API 1.1. If you find yourself wanting it for a
standard API, you probably want `Relationship<T>` instead.

## Optional relationships

Declare a to-one relationship as `Option<Relationship<T>>` when one struct has
to serve both `POST` and `PATCH`. A create sends the relationship; a `PATCH`
usually leaves it out. With a bare `Relationship<T>`, the missing member fails
the parse, so a `PATCH` body without it can't use that struct.

```rust
# use jsonapi_core::{JsonApi, Relationship};
# #[derive(JsonApi)]
# #[jsonapi(type = "people")]
# struct Person {
#     #[jsonapi(id)]
#     id: String,
#     name: String,
# }
#[derive(JsonApi)]
#[jsonapi(type = "articles")]
struct Article {
    #[jsonapi(id)]
    id: String,
    title: String,
    #[jsonapi(relationship, type = "people")]
    author: Option<Relationship<Person>>,
}
```

The three wire states stay distinct:

| Wire | Parsed as | Meaning on a `PATCH` |
|------|-----------|----------------------|
| No `author` member | `None` | Leave the relationship alone. |
| `"author": {"data": null}` | `Some(rel)` with `RelationshipData::ToOne(None)` | Clear it. |
| `"author": {"data": {"type": "people", "id": "9"}}` | `Some(rel)` with `RelationshipData::ToOne(Some(..))` | Replace it with that resource. |

Checking `is_none()` alone would treat "clear it" as "leave it", so match on
`Some(rel)` and read `rel.data` to tell them apart. The tests
`absent_relationship_deserializes_to_none`,
`present_relationship_deserializes_to_some` and
`null_linkage_is_some_with_null_data` in
`crates/jsonapi_core/tests/optional_relationship.rs` pin all three.

Serializing `None` leaves the member out of `relationships` entirely
(`none_is_omitted_on_serialize`). It does not write `"data": null`, so a `None`
never clears a relationship by accident.

A required relationship that is missing fails the parse with
`Error::Json`, carrying serde's `missing field` message, for example
``in primary data: missing field `author` `` (`required_relationship_missing_is_an_error`).
Use `Option` only where a missing relationship is valid; otherwise keep
`Relationship<T>` and let the parse reject the body.

## Looking up the related value

Once you have a deserialized document, the [`Registry`] resolves identifiers
into typed values:

```rust
# #[derive(jsonapi_core::JsonApi)]
# #[jsonapi(type = "people")]
# struct Person {
#     #[jsonapi(id)]
#     id: String,
#     name: String,
# }
# fn main() -> Result<(), Box<dyn std::error::Error>> {
# let json = r#"{
#   "data": {"type": "articles", "id": "1", "attributes": {"title": "Hello"},
#     "relationships": {
#       "author": {"data": {"type": "people", "id": "9"}},
#       "comments": {"data": [{"type": "comments", "id": "5"}]}}},
#   "included": [
#     {"type": "people", "id": "9", "attributes": {"name": "Dan"}},
#     {"type": "comments", "id": "5", "attributes": {"body": "First"},
#      "relationships": {"author": {"data": {"type": "people", "id": "9"}}}}
#   ]
# }"#;
use jsonapi_core::{Document, PrimaryData, RelationshipData, Resource};

let doc: Document<Resource> = serde_json::from_str(json)?;
let registry = doc.registry()?;

// Get the article (dynamic)
if let Document::Data { data: PrimaryData::Single(article), .. } = &doc {
    // The article's relationships are a BTreeMap<String, ResourceRelationship>
    let author_rel = &article.relationships["author"];
    if let Some(RelationshipData::ToOne(Some(rid))) = &author_rel.data {
        // `as_id()` returns `Option<&str>` — `None` for a client-local `lid`
        // or any future `#[non_exhaustive]` variant. Use `as_lid()` or
        // `identity.as_id().or_else(|| identity.as_lid())` if you also
        // accept client-local ids.
        let id = rid.identity.as_id().expect("server id expected");
        let author: Person = registry.get_by_id(&rid.r#type, id)?;
    }
}
# Ok(())
# }
```

In the **typed** path (where the article is a `Document<Article>`), the article's
`author` field is already a `Relationship<Person>`, so `registry.get(&article.author)`
works directly:

```rust
# use jsonapi_core::{JsonApi, Relationship};
# #[derive(Debug, Clone, PartialEq, JsonApi)]
# #[jsonapi(type = "articles")]
# struct Article {
#     #[jsonapi(id)]
#     id: String,
#     title: String,
#     #[jsonapi(relationship, type = "people")]
#     author: Relationship<Person>,
#     #[jsonapi(relationship, type = "comments")]
#     comments: Relationship<Comment>,
# }
# #[derive(Debug, Clone, PartialEq, JsonApi)]
# #[jsonapi(type = "people")]
# struct Person {
#     #[jsonapi(id)]
#     id: String,
#     name: String,
# }
# #[derive(Debug, Clone, PartialEq, JsonApi)]
# #[jsonapi(type = "comments")]
# struct Comment {
#     #[jsonapi(id)]
#     id: String,
#     body: String,
#     #[jsonapi(relationship, type = "people")]
#     author: Relationship<Person>,
# }
# fn main() -> Result<(), Box<dyn std::error::Error>> {
# let json = r#"{
#   "data": {"type": "articles", "id": "1", "attributes": {"title": "Hello"},
#     "relationships": {
#       "author": {"data": {"type": "people", "id": "9"}},
#       "comments": {"data": [{"type": "comments", "id": "5"}]}}},
#   "included": [
#     {"type": "people", "id": "9", "attributes": {"name": "Dan"}},
#     {"type": "comments", "id": "5", "attributes": {"body": "First"},
#      "relationships": {"author": {"data": {"type": "people", "id": "9"}}}}
#   ]
# }"#;
# let doc: jsonapi_core::Document<Article> = serde_json::from_str(json)?;
# let article = match &doc {
#     jsonapi_core::Document::Data { data: jsonapi_core::PrimaryData::Single(a), .. } => (**a).clone(),
#     _ => unreachable!(),
# };
# let registry = doc.registry()?;
let person: Person = registry.get(&article.author)?;
# Ok(())
# }
```

See [The Registry and Resolver](./registry-and-resolver.md) for the full set
of registry operations, including `get_many` (to-many), `get_all` (every
included resource of a type), and `resolve` (recursive flattening).

## Reading linkage ids at a relationship endpoint

On a relationship endpoint (`/articles/1/relationships/tags`) the body is bare
linkage. With `jsonapi_axum`, `JsonApiToMany::ids_of("tags")` and
`JsonApiToOne::id_of("people")` return the server-assigned ids and answer `409`
when a member's `type` is not the expected one, so a client cannot attach a
`people` identifier to a `tags` relationship. See
[Extractors and Responders](./axum-extractors-responders.md#relationship-endpoints).
The framework-neutral versions are `jsonapi_http::linkage_ids` and `linkage_id`.
