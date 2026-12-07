# Atomic Operations

The [JSON:API Atomic Operations extension](https://jsonapi.org/ext/atomic/)
lets a client batch multiple `add` / `update` / `remove` operations into a
single request, executed transactionally on the server. `jsonapi_core`
supports it behind the `atomic-ops` feature.

## Enabling the feature

```toml
[dependencies]
jsonapi_core = { version = "1.2", features = ["atomic-ops"] }
```

This unlocks the `jsonapi_core::atomic` module.

## The Content-Type

An Atomic Operations request **must** declare the extension URI in its
`Content-Type`:

```text
Content-Type: application/vnd.api+json; ext="https://jsonapi.org/ext/atomic"
```

`jsonapi_core` provides a constant and a constructor:

```rust
use jsonapi_core::{ATOMIC_EXT_URI, JsonApiMediaType};

let mt = JsonApiMediaType::with_ext([ATOMIC_EXT_URI]);
let header_value = mt.to_header_value();
// → application/vnd.api+json; ext="https://jsonapi.org/ext/atomic"
```

## The request envelope

```rust
# use jsonapi_core::atomic::AtomicOperation;
pub struct AtomicRequest {
    pub operations: Vec<AtomicOperation>,
}
```

Wire form:

```json
{ "atomic:operations": [ /* ... */ ] }
```

The order of operations is significant — later ops can reference `lid` values
introduced by earlier `add` ops.

## The `AtomicOperation` enum

```rust
# use jsonapi_core::atomic::OperationTarget;
# use jsonapi_core::{PrimaryData, Resource};
pub enum AtomicOperation {
    Add    { target: OperationTarget, data: PrimaryData<Resource> },
    Update { target: OperationTarget, data: PrimaryData<Resource> },
    Remove { target: OperationTarget },
}
```

Tagged on the wire by `op` (`"add"`, `"update"`, `"remove"`).

`OperationTarget` describes *where* the operation applies:

```rust
# use jsonapi_core::atomic::OperationRef;
#[non_exhaustive]
pub struct OperationTarget {
    pub r#ref: Option<OperationRef>,
    pub href: Option<String>,
}
```

Build one with `OperationTarget::reference(OperationRef::new(type, identity))`
(optionally `.with_relationship(name)` on the `OperationRef`),
`OperationTarget::href(url)`, or `OperationTarget::default()` for no target.

| `ref` | `href` | Meaning |
|-------|--------|---------|
| `Some` | `None` | Structured pointer (`type` + `id`/`lid` + optional relationship) |
| `None` | `Some` | URL pointer |
| `None` | `None` | No target — typically `add` of a top-level resource |

Having both set is a spec violation. Use `OperationTarget::is_valid()` to check
for that case, or call `AtomicRequest::validate_lid_refs` (below) which catches
it along with `lid` errors.

## Building a request

```rust
use std::collections::BTreeMap;
use jsonapi_core::{
    AtomicOperation, AtomicRequest, Identity, OperationRef, OperationTarget, PrimaryData,
    RelationshipData, Resource, ResourceIdentifier, ResourceRelationship,
};

// 1. Add a person with lid "p1".
let person = Resource::new("people")
    .with_lid("p1")
    .with_attributes(serde_json::json!({"name": "Dan Gebhardt"}));

// 2. Add an article with lid "a1", whose author is the lid-referenced person.
let mut article_rels: BTreeMap<String, ResourceRelationship> = BTreeMap::new();
article_rels.insert(
    "author".into(),
    ResourceRelationship::new(RelationshipData::ToOne(Some(ResourceIdentifier::with_lid("people", "p1")))),
);
let article = Resource::new("articles")
    .with_lid("a1")
    .with_attributes(serde_json::json!({"title": "Hello JSON:API"}))
    .with_relationships(article_rels);

// 3. Update the article's author relationship via lid reference.
let req = AtomicRequest::new(vec![
    AtomicOperation::Add {
        target: OperationTarget::default(),
        data: PrimaryData::Single(Box::new(person)),
    },
    AtomicOperation::Add {
        target: OperationTarget::default(),
        data: PrimaryData::Single(Box::new(article)),
    },
    AtomicOperation::Update {
        target: OperationTarget::reference(
            OperationRef::new("articles", Identity::Lid("a1".into()))
                .with_relationship("author"),
        ),
        data: PrimaryData::Single(Box::new(
            Resource::new("people")
                .with_lid("p1")
                .with_attributes(serde_json::json!({})),
        )),
    },
]);
```

## Pre-flight validation

Before sending — or after receiving — call `validate_lid_refs`:

```rust
# use jsonapi_core::atomic::AtomicRequest;
# fn main() -> Result<(), jsonapi_core::Error> {
# let req = AtomicRequest::new(vec![]);
req.validate_lid_refs()?;
# Ok(())
# }
```

This single check catches:

- Any `ref.lid` that wasn't introduced by a strictly earlier `add` (forward
  reference).
- Any `ref` whose `type` differs from the `add` that introduced its `lid`. A
  `lid` is scoped by type, so `{"type": "people", "lid": "a"}` does not match
  an earlier `add` of `{"type": "articles", "lid": "a"}`.
- Any `(type, lid)` pair that's introduced **twice** in the same request.
  The same `lid` may be introduced once per type.
- Any `lid` in relationship linkage, or in an `update`'s `data`, that doesn't
  name an earlier `add` of the same type. An operation targets a relationship
  when its `ref` names a `relationship` or its `href` ends in
  `/relationships/<name>`; its linkage refers to resources and introduces
  none.
- Any `OperationTarget` that has both `ref` and `href` set.

Failures return `Error::InvalidAtomicOperation { index, reason }`, where
`index` is the zero-based position of the offending operation.

Note: serialization and deserialization of `AtomicRequest` remain infallible
with respect to `lid` semantics. The wire format is permissive; validation
is opt-in and explicit.

## Serializing

```rust
# fn main() -> Result<(), Box<dyn std::error::Error>> {
# let req = jsonapi_core::atomic::AtomicRequest::new(vec![]);
let body = serde_json::to_string_pretty(&req)?;
# Ok(())
# }
```

The output uses the `atomic:operations` key (per spec):

```json
{
  "atomic:operations": [
    { "op": "add", "data": { "type": "people", "lid": "p1", ... } },
    { "op": "add", "data": { "type": "articles", "lid": "a1", ... } },
    { "op": "update",
      "ref": { "type": "articles", "lid": "a1", "relationship": "author" },
      "data": { "type": "people", "lid": "p1", "attributes": {} } }
  ]
}
```

## The response envelope

```rust
# use jsonapi_core::{JsonApiObject, Links, Meta, PrimaryData, Resource};
pub struct AtomicResponse {
    pub results: Vec<AtomicResult>,    // serialized as "atomic:results"
    pub jsonapi: Option<JsonApiObject>,
    pub meta: Option<Meta>,
    pub links: Option<Links>,
}

pub struct AtomicResult {
    pub data: Option<PrimaryData<Resource>>,
    pub meta: Option<Meta>,
    pub links: Option<Links>,
}
```

`results` aligns 1:1 with the request's `operations`. A `remove` typically
produces an empty `AtomicResult` (`{}`).

```rust
# use jsonapi_core::atomic::{AtomicRequest, AtomicResponse};
# fn main() -> Result<(), Box<dyn std::error::Error>> {
# let req = AtomicRequest::new(vec![]);
# let body = r#"{"atomic:results": []}"#;
let resp: AtomicResponse = serde_json::from_str(&body)?;
assert_eq!(resp.results.len(), req.operations.len());
# Ok(())
# }
```

## Putting it together (request flow)

1. Build the `AtomicRequest`.
2. Call `validate_lid_refs()` to catch self-inflicted errors.
3. Serialize to JSON.
4. Set `Content-Type: application/vnd.api+json; ext="https://jsonapi.org/ext/atomic"`.
5. POST the body.
6. Parse the response into `AtomicResponse`.

The `examples/atomic_operations.rs` file in the workspace runs this exact flow:

```sh
cargo run --example atomic_operations --features atomic-ops
```

## Resolving `lid`s on the server (`jsonapi_http`)

With `jsonapi_http`'s `atomic-ops` feature, `jsonapi_http::atomic::LidMap`
tracks the server id assigned to each client `lid`, keyed by type and `lid`,
while you execute the operations in order. Core's `validate_lid_refs` also
requires a `ref` (and any relationship linkage) to match the `add`'s type, and
rejects introducing the same `(type, lid)` twice.

```rust
use jsonapi_http::LidMap;
# use jsonapi_core::{Identity, OperationRef, ResourceIdentifier};
# fn main() -> Result<(), Box<jsonapi_core::ApiError>> {
# let identifier = ResourceIdentifier::with_lid("articles", "a");
# let op_ref = OperationRef::new("articles", Identity::Lid("a".into()));

let mut lids = LidMap::new();
// after an `add` that carried `"lid": "a"` created row 42:
lids.insert("articles", "a", "42");

// a later operation referencing the resource by id or lid:
let id = lids.resolve(&identifier)?;      // `Id` passes through, `Lid` is looked up
let id = lids.resolve_ref(&op_ref)?;      // same, for an operation `ref`
# assert_eq!(id, "42");
# Ok(())
# }
```

An unknown `lid`, or one recorded under a different type, is a `400` whose
detail names it. `resolve` sets no
`source.pointer`; `resolve_ref` sets `/ref/lid`, which `scope_error_pointers`
turns into `/atomic:operations/{i}/ref/lid`. `scope_error_pointers` leaves an
error alone when its `source` already has `parameter` or `header`. A later
`insert` of the same type and `lid` replaces the earlier id.

## The axum extractor (`jsonapi_axum`)

With `jsonapi_axum`'s `atomic-ops` feature, `JsonApiAtomic` extracts the request:

```rust
use jsonapi_axum::{JsonApiAtomic, JsonApiError, LidMap};

async fn operations(JsonApiAtomic(request): JsonApiAtomic) -> Result<(), JsonApiError> {
    let mut lids = LidMap::new();
    for (idx, op) in request.operations.iter().enumerate() {
        // run the operation; on failure scope the error to it:
        // run(op, &mut lids).map_err(|e| JsonApiError::from(e).at_operation(idx))?;
    }
    Ok(())
}
```

If the router sits behind `JsonApiLayer` or `ContentTypeLayer`, advertise the
extension on it with `.ext([ATOMIC_EXT_URI])`; otherwise the layer answers `415`
to the atomic `Content-Type` and `406` to an atomic `Accept` before the
extractor runs. Every guard layer a request passes through must advertise the
extension. A global `JsonApiLayer::new()` plus
`route_layer(JsonApiLayer::new().ext([ATOMIC_EXT_URI]))` still fails, because
the outer layer answers `415` or `406` first.

The extractor answers `415` unless the `Content-Type` carries the atomic
`ext` and no other `ext` URI (a `profile` may sit alongside it), `400` for a
malformed or non-UTF-8 `Content-Type`, `400` for a query parameter name that
fails `check_query_param_names`, `413` past the body limit, and `400` with
`source.pointer` `/atomic:operations` or `/atomic:operations/{i}` for a
malformed body. Every `415` detail names the atomic media type, so the client
sees what the route expects.

A request may hold at most 100 operations by default
(`jsonapi_http::DEFAULT_MAX_ATOMIC_OPERATIONS`). A longer `atomic:operations`
array is a `413` with `source.pointer` `/atomic:operations` and detail
`at most 100 operations per request`, answered before any operation is
deserialized, so the client can split the batch. Set the cap per route with the
extractor's const parameter:

```rust
# use jsonapi_axum::{AtomicJsonApiResponse, JsonApiAtomic};
# use jsonapi_core::AtomicResponse;
// Up to 500 operations on this route.
async fn bulk(JsonApiAtomic(request): JsonApiAtomic<500>) -> AtomicJsonApiResponse {
    // ...
#     AtomicJsonApiResponse(AtomicResponse::new(request.operations.iter().map(|_| Default::default()).collect()))
}
```

Outside axum, `jsonapi_http::deserialize_atomic_body(body)` applies the default
cap and `deserialize_atomic_body_with_limit(body, max_operations)` takes your
own. Both deserialize each operation once and accept an empty
`atomic:operations` array.
`JsonApiError::at_operation(idx)` rewrites an error's pointers to
`/atomic:operations/{idx}/...` and leaves status and headers alone; calling it
twice does not double the prefix.
