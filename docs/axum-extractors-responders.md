# Extractors and Responders

`jsonapi_axum` reads requests through **extractors** and writes responses through
**responders**. Both are thin bindings over `jsonapi_http`; every failure becomes
a spec-shaped [`JsonApiError`](./axum-error-handling.md).

## Extracting a request body — `JsonApi<T>`

`JsonApi<T>` validates the `Content-Type`, buffers the body, and deserializes a
`Document<T>` for a type deriving `JsonApi`:

```rust
use jsonapi_axum::{JsonApi, JsonApiError, JsonApiResponse, DocumentBuilder};
# #[derive(jsonapi_core::JsonApi, Clone, Debug)]
# #[jsonapi(type = "articles")]
# struct Article {
#     #[jsonapi(id)]
#     id: String,
#     title: String,
# }

async fn create(JsonApi(document): JsonApi<Article>)
    -> Result<JsonApiResponse<Article>, JsonApiError>
{
    // `?` converts jsonapi_core::Error into JsonApiError via its `From` impl.
    let article = document.into_single()?;
    Ok(JsonApiResponse::new(DocumentBuilder::single(article).build()))
}
# fn main() {
#     let _: axum::Router = axum::Router::new().route("/articles", axum::routing::post(create));
# }
```

The rejection maps the failure to the right status automatically:

| Failure | Status |
|---------|--------|
| Wrong `Content-Type` | `415` |
| Body over the size limit (axum's `DefaultBodyLimit`) | `413` |
| Malformed JSON | `400` |
| Unknown all-lowercase query parameter | `400`, `source.parameter` |
| Invalid query parameter name | `400`, `source.parameter` |
| Wire `type` ≠ the struct's `type` | `409`, `source.pointer` `/data/type` |
| A required attribute is missing | `422`, `source.pointer` `/data/attributes/<name>` |

### Client-supplied ids

On a **create**, JSON:API lets a client omit `id` (server assigns) or supply
one. Model the request body with an optional id so both parse:

```rust
#[derive(jsonapi_core::JsonApi)]
#[jsonapi(type = "articles")]
struct NewArticle {
    #[jsonapi(id)]
    id: Option<String>,   // optional on input; the server owns identity
    title: String,
}
# fn main() {}
```

Two helpers enforce id policy:

```rust
use jsonapi_axum::ClientIdPolicy;
# use jsonapi_axum::{JsonApi, JsonApiError, JsonApiResponse};
# #[derive(jsonapi_core::JsonApi, Clone, Debug)]
# #[jsonapi(type = "articles")]
# struct NewArticle {
#     #[jsonapi(id)]
#     id: Option<String>,
#     title: String,
# }

async fn create(body: JsonApi<NewArticle>) -> Result<JsonApiResponse<NewArticle>, JsonApiError> {
    // Reject a client-supplied id outright (403), or Accept / Assign it:
    body.check_client_id(ClientIdPolicy::Forbid)?;
    // ...
#     todo!()
}

async fn update(
    axum::extract::Path(id): axum::extract::Path<String>,
    body: JsonApi<NewArticle>,
) -> Result<JsonApiResponse<NewArticle>, JsonApiError> {
    // On PATCH, a body id must match the URL id (409 on mismatch):
    body.require_id(&id)?;
    // ...
#     todo!()
}
# fn main() {
#     let _: axum::Router = axum::Router::new()
#         .route("/articles", axum::routing::post(create))
#         .route("/articles/{id}", axum::routing::patch(update));
# }
```

`ClientIdPolicy` is `Assign` (default — client id ignored), `Accept` (taken
as-is), or `Forbid` (rejected with `403`).

## Extracting query parameters

`JsonApiQuery` parses `sort` / `page` / `filter` / `fields` / `include` into a
typed [`Query`](./query-parsing.md). It needs no application state:

```rust
use jsonapi_axum::JsonApiQuery;
# use jsonapi_axum::JsonApiResponse;
# #[derive(jsonapi_core::JsonApi, Clone, Debug)]
# #[jsonapi(type = "articles")]
# struct Article {
#     #[jsonapi(id)]
#     id: String,
#     title: String,
# }

async fn list(JsonApiQuery(query): JsonApiQuery) -> JsonApiResponse<Article> {
    // query.sort, query.page, query.filter, query.fields, query.include
    # unimplemented!()
}
# fn main() {
#     let _: axum::Router = axum::Router::new().route("/articles", axum::routing::get(list));
# }
```

`JsonApiQueryValidated<T>` additionally validates the `include` paths against a
`TypeRegistry` in state, rooted at `T`'s resource type — an unknown path is
rejected with a `400` naming the bad segment. Provide the registry as
`Arc<TypeRegistry>` (via axum's `FromRef`):

```rust
use jsonapi_axum::JsonApiQueryValidated;
# use std::sync::Arc;
# use axum::{Router, routing::get};
# use jsonapi_axum::{JsonApiResponse, TypeRegistry};
# #[derive(jsonapi_core::JsonApi, Clone, Debug)]
# #[jsonapi(type = "articles")]
# struct Article {
#     #[jsonapi(id)]
#     id: String,
#     title: String,
# }

async fn list(q: JsonApiQueryValidated<Article>) -> JsonApiResponse<Article> {
    // q.query is parsed and its include paths are known-valid for `articles`.
    # unimplemented!()
}
// Router::new().route("/articles", get(list)).with_state(Arc::new(registry))
# fn main() {
#     let mut registry = TypeRegistry::new();
#     registry.register::<Article>();
#     let _: Router = Router::new().route("/articles", get(list)).with_state(Arc::new(registry));
# }
```

### Apps without state

A router whose state is `()`, or a framework that owns the state type ([Laravel
Rust](./laravel-rust.md) is one), has no place for a `FromRef` impl. Two patterns cover it.

Supply the base URL as an axum extension and read it back with
`Extension<BaseUrl>` (`BaseUrl` is described under
[Two infallible helper extractors](#two-infallible-helper-extractors)):

```rust
use axum::{Extension, Router, routing::get};
use jsonapi_axum::BaseUrl;
# use jsonapi_axum::JsonApiResponse;
# #[derive(jsonapi_core::JsonApi, Clone, Debug)]
# #[jsonapi(type = "articles")]
# struct Article {
#     #[jsonapi(id)]
#     id: String,
#     title: String,
# }

async fn show(Extension(BaseUrl(base)): Extension<BaseUrl>) -> JsonApiResponse<Article> {
    // build links from `base`
    # unimplemented!()
}
// Router::new().route("/articles/{id}", get(show))
//     .layer(Extension(BaseUrl("https://api.example".into())))
# fn main() {
#     let _: Router = Router::new().route("/articles/{id}", get(show))
#         .layer(Extension(BaseUrl("https://api.example".into())));
# }
```

For include validation, take the registry from wherever your app keeps it (an
extension here, a DI container elsewhere), parse the query with `JsonApiQuery`,
and pass both to `JsonApiQueryValidated::from_query`. It returns the same `400`
as the state-based extractor, because the extractor calls it:

```rust
use std::sync::Arc;
use axum::Extension;
use jsonapi_axum::{JsonApiError, JsonApiQuery, JsonApiQueryValidated};
# use jsonapi_axum::{JsonApiResponse, TypeRegistry};
# #[derive(jsonapi_core::JsonApi, Clone, Debug)]
# #[jsonapi(type = "articles")]
# struct Article {
#     #[jsonapi(id)]
#     id: String,
#     title: String,
# }

async fn list(
    Extension(registry): Extension<Arc<TypeRegistry>>,
    JsonApiQuery(query): JsonApiQuery,
) -> Result<JsonApiResponse<Article>, JsonApiError> {
    let validated = JsonApiQueryValidated::<Article>::from_query(query, &registry)?;
    // validated.query.include is known-valid for `articles`.
    # unimplemented!()
}
# fn main() {
#     let _: axum::Router = axum::Router::new().route("/articles", axum::routing::get(list));
# }
```

Use `JsonApiQuery` when you don't need include validation. See
[Include Path Validation](./include-validation.md) for how the registry works.

### Unknown query parameters

JSON:API reserves every query parameter name made only of `a`-`z`; a server must
answer `400` to one it does not support. Every JSON:API extractor therefore
rejects an unknown all-lowercase parameter (for example `?foo=1`) with a `400`
whose `source.parameter` names it; body and relationship extractors check
`Content-Type` (`415`) first. Names with any other character
(`camelCase`, `foo_bar`, `foo-bar`) are implementation-specific: they pass when
they are valid JSON:API member names, and anything else (`_`, `-x`, `a$b`) is a
`400` with reason `invalid query parameter name`. A misused family is a `400`
too: a bare `filter`, `page` or `fields` without a `[...]` suffix, or a `sort`
or `include` with one (`sort[x]=title`). Each `[...]` group must be empty or
a valid member name (`page[a.b]` is a `400`), except inside `filter[...]`:
JSON:API leaves filter semantics to the server, so `filter[author.name]` passes
and your handler validates the keys, for example with `check_filter_keys`.
Names are percent-decoded first.

To accept such names, list them on a guard layer (all three layers have
`allow_query_params`). This works for custom lowercase names, for names that
are not valid member names (such as jQuery's `_` cache-buster), and for a bare
family:

```rust
# use jsonapi_axum::JsonApiLayer;
# let router: axum::Router = axum::Router::new();
let app = router.layer(JsonApiLayer::new().allow_query_params(["q", "debug", "_"]));
```

Listing `page` or `filter` only lets the bare name through the check:
`jsonapi_core` does not parse a bare `page` or `filter`, so read the value from
the request `Uri` yourself.

A layer merges its list into any allowlist already on the request (from an outer
layer or an `Extension`), and the extractors check against the merged list, so a
route-level layer can allow a name for just its routes.

By default the layers do not reject unknown parameters themselves, so routes
without a JSON:API extractor (health checks, static files) are unaffected. To
reject them for every route under a layer, opt in; the check runs after the
`Content-Type` (`415`) and `Accept` (`406`) checks:

```rust
# use jsonapi_axum::JsonApiLayer;
# let router: axum::Router = axum::Router::new();
let app = router.layer(JsonApiLayer::new().reject_unknown_query_params());
```

A layer cannot see the layers nested inside it, so with
`reject_unknown_query_params()` a name allowed only by an inner layer is
rejected by the enclosing enforcing layer; list it on the enforcing layer too.

A handler that uses no JSON:API extractor can run the same check itself:

```rust
use jsonapi_axum::check_query_param_names;
# use jsonapi_axum::JsonApiError;
# fn handler(uri: http::Uri) -> Result<(), JsonApiError> {

check_query_param_names(&uri, &["q"]).map_err(|e| JsonApiError::from_core(&e))?;
# Ok(())
# }
# fn main() {
#     assert!(handler("/search?q=rust".parse().unwrap()).is_ok());
#     let err = handler("/search?foo=1".parse().unwrap()).unwrap_err();
#     assert_eq!(err.status(), http::StatusCode::BAD_REQUEST);
# }
```

A `Content-Type` that carries an `ext` URI the server does not support is also a
`415`, but the extractors cannot know the server's extensions, so the guard layers
enforce that rule: advertise them with `.ext([..])` on `JsonApiLayer` or
`ContentTypeLayer`. A router with `JsonApiAtomic` needs
`JsonApiLayer::new().ext([ATOMIC_EXT_URI])`; without it the layer answers `415`
before the extractor runs. Every guard layer a request passes through must
advertise the extension. A global `JsonApiLayer::new()` plus
`route_layer(JsonApiLayer::new().ext([ATOMIC_EXT_URI]))` still fails, because
the outer layer answers `415` or `406` first, the same trap as the query
parameter names above.

You can also supply the allowlist as an extension added outside the layers; every
layer merges it with its own list, and the extractors see it even with no layer:

```rust
use axum::Extension;
use jsonapi_axum::AllowedQueryParams;
# use jsonapi_axum::ContentTypeLayer;
# let router: axum::Router = axum::Router::new();

let app = router
    .layer(ContentTypeLayer::new())
    .layer(Extension(AllowedQueryParams(vec!["q".into()])));
```

### Validating the body — `JsonApiValidated<T>`

With the `validator` feature, `JsonApiValidated<T>` is a drop-in for `JsonApi<T>`
that also runs `validator::Validate` on every primary resource. All violations
are aggregated into one `422` document with `source.pointer`
`/data/attributes/<wire>` (`/data/<index>/attributes/<wire>` for a collection),
where `<wire>` is the member name after `rename` / `case`; a validated
relationship field points at `/data/relationships/<wire>`.

A `#[validate(nested)]` violation extends the pointer with the nested members
as the client sent them: `/data/attributes/homeAddress/zipCode` for a
`zip_code` field sent as `zipCode`. Each nested segment is the key in the body
that equals the Rust field name, else the one key that matches it ignoring case
and non-alphanumeric characters, else the Rust field name (for a member the
client left out). The body is parsed a second time only when validation fails.

It derefs to `JsonApi<T>`, so `require_id` and `check_client_id` work
unchanged:

```rust
use jsonapi_axum::JsonApiValidated;
# use jsonapi_axum::JsonApiResponse;
# #[derive(jsonapi_core::JsonApi, Clone, Debug)]
# #[jsonapi(type = "articles")]
# struct Article {
#     #[jsonapi(id)]
#     id: String,
#     title: String,
# }
# #[derive(jsonapi_core::JsonApi, validator::Validate, Clone, Debug)]
# #[jsonapi(type = "articles")]
# struct NewArticle {
#     #[jsonapi(id)]
#     id: Option<String>,
#     #[validate(length(min = 1))]
#     title: String,
# }

async fn create(document: JsonApiValidated<NewArticle>) -> JsonApiResponse<Article> {
    let new = document.into_inner().into_single().expect("single resource");
    # unimplemented!()
}
# fn main() {
#     let _: axum::Router = axum::Router::new().route("/articles", axum::routing::post(create));
# }
```

## Two infallible helper extractors

- **`NegotiatedMediaType`** reads the [`JsonApiMediaType`] that
  `JsonApiLayer` / `AcceptLayer` negotiated and stored in the request
  extensions, falling back to `JsonApiMediaType::plain()` when no layer ran — so
  it never fails. Pass it to `JsonApiResponse::media_type` to echo negotiated
  `ext` / `profile` back on the response.
- **`BaseUrl`** pulls your application's base URL from state (via `FromRef`), for
  building `self` / `related` links and the `Location` header. Give it the origin
  plus the mount prefix (`https://api.example.com/api`); that one value serves
  `resource_self*` and every `links_with_base`. Without state,
  use `Extension<BaseUrl>` (see [Apps without state](#apps-without-state)).
  Unlike the state-based `BaseUrl`, `Extension<BaseUrl>` is not infallible: it
  answers `500` when no `Extension` layer supplies the value.

```rust
use jsonapi_axum::{NegotiatedMediaType, JsonApiResponse};
# use jsonapi_axum::DocumentBuilder;
# #[derive(jsonapi_core::JsonApi, Clone, Debug)]
# #[jsonapi(type = "articles")]
# struct Article {
#     #[jsonapi(id)]
#     id: String,
#     title: String,
# }

async fn list(NegotiatedMediaType(media): NegotiatedMediaType)
    -> JsonApiResponse<Article>
{
#   let doc = DocumentBuilder::collection(Vec::<Article>::new()).build();
    JsonApiResponse::new(doc).media_type(media)
}
# fn main() {
#     let _: axum::Router = axum::Router::new().route("/articles", axum::routing::get(list));
# }
```

## Writing responses — `JsonApiResponse<P, I>`

`JsonApiResponse` wraps a `Document` and implements `IntoResponse`. It defaults
to `200 OK` with a plain JSON:API `Content-Type`, and degrades a serialization
failure to a JSON:API `500` rather than panicking at the response boundary. It
also implements `From<Document>`, so `.into()` works.

```rust
use axum::http::StatusCode;
use jsonapi_axum::{DocumentBuilder, JsonApiResponse};
# #[derive(jsonapi_core::JsonApi, Clone, Debug)]
# #[jsonapi(type = "articles")]
# struct Article {
#     #[jsonapi(id)]
#     id: String,
#     title: String,
# }
# let article = Article { id: "1".into(), title: "Hello".into() };
# let id = "1";
# let media = jsonapi_axum::JsonApiMediaType::plain();
# let query = jsonapi_axum::Query::default();
# let doc = DocumentBuilder::single(article.clone()).build();

// 200 OK
JsonApiResponse::new(DocumentBuilder::single(article).build());

// 201 Created with a Location header (shorthand for .status(201).location(..))
JsonApiResponse::new(doc).created(format!("/articles/{}", id));
# let doc = DocumentBuilder::single(Article { id: "1".into(), title: "Hello".into() }).build();

// custom status, negotiated media type, and sparse fieldsets in one chain
JsonApiResponse::new(doc)
    .status(StatusCode::ACCEPTED)
    .media_type(media)
    .fields(query.fields);   // applies fields[type] filtering; empty is a no-op
```

`fields(..)` applies [sparse-fieldset](./sparse-fieldsets.md) filtering from the
request `Query`; an empty config skips the filtering round-trip entirely.

## Relationship endpoints

JSON:API defines dedicated relationship URLs
(`/articles/1/relationships/author`) whose payload is bare **linkage**, not a
full resource. `jsonapi_axum` has matching extractors and a responder:

- **`JsonApiToOne(pub Option<ResourceIdentifier>)`** — extracts a to-one
  payload; `null` clears the relationship. An array payload is rejected `400`.
- **`JsonApiToMany(pub Vec<ResourceIdentifier>)`** — extracts a to-many payload.
  A `null` or object payload is rejected `400`.
- **`JsonApiAtomic<const MAX_OPERATIONS: usize = 100>(pub AtomicRequest)`**
  (feature `atomic-ops`) — extracts an Atomic Operations request. `415` unless
  the `Content-Type` carries the atomic `ext`; a malformed body is `400` at
  `/atomic:operations/{i}`; more than `MAX_OPERATIONS` operations is `413` at
  `/atomic:operations` (write `JsonApiAtomic<500>` to raise the cap). Use
  `JsonApiError::at_operation(idx)` to scope a per-operation error. See
  [Atomic Operations](atomic-operations.md).
- **`RelationshipResponse`** — a responder for a linkage document, with the same
  fluent `status` / `media_type` plus `links` and `meta`:

```rust
use jsonapi_axum::{JsonApiToOne, RelationshipResponse};
use jsonapi_core::RelationshipData;

async fn replace_author(JsonApiToOne(identifier): JsonApiToOne)
    -> RelationshipResponse
{
    // persist the new linkage, then echo it back
    RelationshipResponse::new(RelationshipData::ToOne(identifier))
}
# fn main() {
#     let _: axum::Router = axum::Router::new()
#         .route("/articles/{id}/relationships/author", axum::routing::patch(replace_author));
# }
```

Both extractors can check the linkage `type` for you. `ids_of` / `id_of` return
the server-assigned ids and answer `409` (with `source.pointer`
`/data/<index>/type` or `/data/type`) when a member's `type` differs from the
one the endpoint expects; a `lid`-only identifier is `400`:

```rust
# use jsonapi_axum::{JsonApiError, JsonApiToMany, JsonApiToOne, RelationshipResponse};
async fn add_tags(links: JsonApiToMany)
    -> Result<RelationshipResponse, JsonApiError>
{
    let tag_ids: Vec<String> = links.ids_of("tags")?;
    // persist, then echo the linkage back
    # unimplemented!()
}

async fn set_author(author: JsonApiToOne) -> Result<RelationshipResponse, JsonApiError> {
    let author_id: Option<String> = author.id_of("people")?; // None clears it
    # unimplemented!()
}
# fn main() {
#     let _: axum::Router = axum::Router::new()
#         .route("/articles/{id}/relationships/tags", axum::routing::post(add_tags))
#         .route("/articles/{id}/relationships/author", axum::routing::patch(set_author));
# }
```

For the exhaustive method list, see the
[docs.rs API reference](https://docs.rs/jsonapi_axum).
