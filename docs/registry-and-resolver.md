# The Registry and Resolver

The [`Registry`] is the answer to the question: *"a JSON:API document arrived
with twenty resources in `included` — how do I get the one I actually want?"*

It's a lookup table populated from a deserialized `Document`'s `included` array,
keyed by `(type, id)`. It supports four read patterns:

- **`get(&Relationship<T>)`** — type-safe lookup driven by the relationship value.
- **`get_many(&Relationship<T>)`** — same, for to-many relationships.
- **`get_by_id(type, id)`** — explicit lookup by the wire identifiers.
- **`get_all(type)`** — every entry of a given type, deserialized as `T`.

Plus one recursive operation:

- **`resolve(value, &ResolveConfig)`** — kitsu-core-style flattened output with
  cycle detection.

## Building a registry

In the common case, you get a registry from `Document::registry()`:

```rust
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
use jsonapi_core::{Document, Resource};

let doc: Document<Resource> = serde_json::from_str(json)?;
let registry = doc.registry()?;
# Ok(())
# }
```

`registry()` returns `Result<Registry>` because building the registry involves
re-serializing each `included` resource through serde. For `Document::Errors`
and `Document::Meta`, an empty registry is returned.

You can also build a registry directly from any slice that implements
`ResourceObject`:

```rust
# use jsonapi_core::Resource;
# fn main() -> Result<(), Box<dyn std::error::Error>> {
use jsonapi_core::Registry;

let included: Vec<Resource> = vec![/* ... */];
let registry = Registry::from_included(&included)?;
# Ok(())
# }
```

## Typed lookups by relationship

If you have a derived struct, the relationship field carries the target type as a
phantom — so `get` infers the return type:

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
let author: Person = registry.get(&article.author)?;
# Ok(())
# }
```

For a to-many relationship:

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
let comments: Vec<Comment> = registry.get_many(&article.comments)?;
# Ok(())
# }
```

`get` and `get_many` both error with:

- `Error::RegistryLookup { r#type, id }` — no entry for that identifier
- `Error::NullRelationship` — relationship was `ToOne(None)`
- `Error::RelationshipCardinalityMismatch { expected }` — `get` called on
  to-many or `get_many` called on to-one
- `Error::LidNotIndexed` — relationship references an `lid`, but the registry
  is keyed by server-assigned `id` only

## Lookups by explicit type and id

When you don't have a typed `Relationship<T>` (e.g. you're working with the
dynamic `Resource`):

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
let author: Person = registry.get_by_id("people", "9")?;
# Ok(())
# }
```

The turbofish form is also handy when the type isn't inferable:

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
let author = registry.get_by_id::<Person>("people", "9")?;
# Ok(())
# }
```

## Bulk fetches

`get_all` returns every resource in the registry of a given type that
deserializes as `T`. Resources of the same wire type that fail to deserialize
as `T` are silently omitted:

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
let everyone: Vec<Person> = registry.get_all("people");
# Ok(())
# }
```

This is intentional. The registry stores values as `serde_json::Value` and
can hold the same wire type with different attribute shapes; `get_all` filters
to the ones that match `T`.

## The recursive resolver

`Registry::resolve` produces a flattened, kitsu-core-style representation of a
resource: attributes are hoisted to the top level, relationships are replaced
with the resolved related resource (recursively), and the JSON:API envelope is
stripped.

```rust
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
use jsonapi_core::{Document, ResolveConfig, Resource};

let doc: Document<Resource> = serde_json::from_str(json)?;
let registry = doc.registry()?;
let value: serde_json::Value = serde_json::to_value(&doc)?;
let data = &value["data"];

let flat = registry.resolve(data, &ResolveConfig::default());
assert_eq!(flat["title"], "Hello");
assert_eq!(flat["author"]["name"], "Dan");
# Ok(())
# }
```

Behaviour to be aware of:

- **Cycles** are detected and broken — when a back-reference would re-enter
  an ancestor, the inner copy is left as a bare `{type, id}` identifier.
- **Missing resources** (referenced from `relationships` but absent from
  `included`) are left as bare identifiers.
- **Depth limit**: `ResolveConfig::max_depth` defaults to `10`. Beyond that,
  relationships stop expanding.
- Resource-level `meta` and `links` are preserved on the flattened output;
  relationship-level `meta`/`links` are dropped.

The output is a `serde_json::Value` — useful for handing to a UI layer that
prefers a single tree over JSON:API's normalized form.

## A complete example

```rust
use jsonapi_core::{Document, ResolveConfig, Resource};

let json = r#"{
    "data": {
        "type": "articles", "id": "1",
        "attributes": {"title": "Hello"},
        "relationships": {
            "author": {"data": {"type": "people", "id": "9"}}
        }
    },
    "included": [{
        "type": "people", "id": "9",
        "attributes": {"name": "Dan"}
    }]
}"#;

let doc: Document<Resource> = serde_json::from_str(json).unwrap();
let registry = doc.registry().unwrap();

// (a) Typed lookup (the stored value is a whole resource, so the target type
// is a `#[derive(JsonApi)]` struct, not a plain serde struct):
#[derive(jsonapi_core::JsonApi)]
#[jsonapi(type = "people")]
struct Person {
    #[jsonapi(id)]
    id: String,
    name: String,
}

let person: Person = registry.get_by_id("people", "9").unwrap();
assert_eq!(person.name, "Dan");

// (b) Recursive resolve:
let value: serde_json::Value = serde_json::to_value(&doc).unwrap();
let flat = registry.resolve(&value["data"], &ResolveConfig::default());
println!("{}", serde_json::to_string_pretty(&flat).unwrap());
```

## Server side: resolving `included`

The `Registry` reads a compound document. To build one on the server, use
`jsonapi_http::IncludeResolver` and `resolve_includes`; `IncludeLoaders`
assembles a resolver from one typed closure per resource type. See
[Includes and pagination in axum](./axum-includes-pagination.md).
