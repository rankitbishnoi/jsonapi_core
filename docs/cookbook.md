# Cookbook

Short, runnable recipes for tasks that don't fit into one of the conceptual
chapters.

## Round-trip a typed resource

```rust
# fn main() -> Result<(), Box<dyn std::error::Error>> {
use jsonapi_core::{
    Document, JsonApi, PrimaryData, Relationship, RelationshipData,
    ResourceIdentifier,
};

#[derive(Debug, Clone, PartialEq, JsonApi)]
#[jsonapi(type = "articles")]
struct Article {
    #[jsonapi(id)]
    id: String,
    title: String,
    #[jsonapi(relationship, type = "people")]
    author: Relationship<Person>,
}

#[derive(Debug, Clone, PartialEq, JsonApi)]
#[jsonapi(type = "people")]
struct Person { #[jsonapi(id)] id: String, name: String }

let article = Article {
    id: "1".into(),
    title: "Hello".into(),
    author: Relationship::new(RelationshipData::ToOne(Some(ResourceIdentifier::new("people", "9")))),
};

let doc: Document<Article> = Document::Data {
    data: PrimaryData::Single(Box::new(article)),
    included: vec![], meta: None, jsonapi: None, links: None,
};
let json = serde_json::to_string(&doc)?;
# Ok(())
# }
```

## Walk a heterogeneous `included`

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
use jsonapi_core::{Document, PrimaryData, Resource, ResourceObject};

let doc: Document<Resource> = serde_json::from_str(json)?;
if let Document::Data { included, .. } = &doc {
    for resource in included {
        match resource.resource_type() {
            "people"   => { /* handle person */ }
            "comments" => { /* handle comment */ }
            other      => eprintln!("ignoring {other}"),
        }
    }
}
# Ok(())
# }
```

## Look up a typed value by relationship

Continuing from the round-trip recipe above (reusing its `article` and a `doc`
whose `included` array carries the author):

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
let registry = doc.registry()?;              // index the document's `included`
let author: Person = registry.get(&article.author)?;
# Ok(())
# }
```

## Build a query string for an article fetch

```rust
use jsonapi_core::QueryBuilder;

let qs = QueryBuilder::new()
    .include(&["author", "comments.author"])
    .fields("articles", &["title", "body"])
    .fields("people", &["name"])
    .build();

let url = format!("https://api.example.com/articles/1?{qs}");
```

## Validate include paths against a registered graph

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
use jsonapi_core::TypeRegistry;

let mut registry = TypeRegistry::new();
registry.register::<Article>().register::<Person>().register::<Comment>();

registry.validate_include_paths("articles", &["author", "comments.author"])?;
# Ok(())
# }
```

## Serialize a typed resource through a sparse fieldset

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
use jsonapi_core::{FieldsetConfig, SparseSerializer};

let config = FieldsetConfig::new().fields("articles", &["title"]);
let json = serde_json::to_string(&SparseSerializer::new(&article, &config))?;
# Ok(())
# }
```

## Filter a raw document

```rust
# let doc_value = serde_json::json!({"data": {"type": "articles", "id": "1", "attributes": {"title": "Hi", "body": "..."}}});
use jsonapi_core::{FieldsetConfig, sparse_filter};

let config = FieldsetConfig::new()
    .fields("articles", &["title"])
    .fields("people", &["name"]);
let filtered = sparse_filter(&doc_value, &config);
```

## Negotiate `Accept` and validate `Content-Type`

```rust
# fn main() -> Result<(), Box<dyn std::error::Error>> {
# let req_content_type = "application/vnd.api+json";
# let req_accept = "application/vnd.api+json";
use jsonapi_core::{negotiate_accept, validate_content_type};

validate_content_type(req_content_type)?;        // 415 on Err
let mt = negotiate_accept(req_accept, &[], &[])?; // 406 on Err
println!("Content-Type: {}", mt.to_header_value());
# Ok(())
# }
```

## Build an error response

```rust
use jsonapi_core::{ApiError, Document, ErrorSource, Resource};

let doc: Document<Resource> = Document::Errors {
    errors: vec![ApiError::new()
        .with_status("422")
        .with_title("Validation failed")
        .with_source(ErrorSource::pointer("/data/attributes/title"))],
    meta: None, jsonapi: None, links: None,
};
```

## Resolve an entire response into kitsu-core-style flat output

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
let value = serde_json::to_value(&doc)?;
let flat = registry.resolve(&value["data"], &ResolveConfig::default());
# Ok(())
# }
```

## Issue an Atomic Operations request (feature `atomic-ops`)

```rust
# fn main() -> Result<(), Box<dyn std::error::Error>> {
use jsonapi_core::{
    JsonApiMediaType,
    atomic::{ATOMIC_EXT_URI, AtomicRequest},
};

let req = AtomicRequest::default(); // populate operations…
req.validate_lid_refs()?;            // pre-flight
let body = serde_json::to_string(&req)?;
let content_type = JsonApiMediaType::with_ext([ATOMIC_EXT_URI]).to_header_value();
# Ok(())
# }
```

## Run the workspace examples

The crate ships runnable examples for each major feature:

```sh
cargo run --example basic_serialize       -p jsonapi_core
cargo run --example basic_deserialize     -p jsonapi_core
cargo run --example dynamic_resource      -p jsonapi_core
cargo run --example query_builder         -p jsonapi_core
cargo run --example content_negotiation   -p jsonapi_core
cargo run --example atomic_operations     -p jsonapi_core --features atomic-ops
```
