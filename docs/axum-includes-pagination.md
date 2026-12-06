# Compound Documents and Pagination

Two handler-level concerns get dedicated helpers in `jsonapi_axum`: assembling
the `included` array for an `?include=` request, and generating pagination
`links`.

## Resolving includes

`resolve_includes` builds the deduped `included` array of a compound document
from the requested `include` paths. You implement `IncludeResolver` — a **batch
loader keyed by identity** — and the library walks the linkage (including
transitive paths like `comments.author`), dedups by `(type, id)`, and calls your
loader **once per type per level** (no N+1). It never touches a datastore and
never applies sort / filter / page — fetching and those concerns stay yours.

```rust
use std::future::Future;
use jsonapi_axum::{resolve_includes, IncludeResolver, DocumentBuilder,
                   JsonApiQuery, JsonApiResponse, JsonApiError, ResultExt};
use jsonapi_core::Resource;
use axum::extract::State;
use axum::response::IntoResponse;
# struct MyError;
# impl jsonapi_axum::IntoJsonApiError for MyError {
#     fn into_json_api_error(self) -> JsonApiError {
#         JsonApiError::internal("include loading failed")
#     }
# }

# #[derive(Clone)]
struct Store { /* your data */ }

impl IncludeResolver for Store {
    type Error = MyError;   // your own error type, mapped at the edge

    fn load(&self, type_name: &str, ids: &[String])
        -> impl Future<Output = Result<Vec<Resource>, Self::Error>> + Send
    {
        // Fetch the resources of `type_name` with these ids and return them as
        // dynamic `Resource`s (e.g. via `Resource::from_typed`).
        # async { unimplemented!() }
    }
}

async fn list(State(store): State<Store>, JsonApiQuery(query): JsonApiQuery)
    -> Result<impl IntoResponse, JsonApiError>
{
    let primary: Vec<Resource> = vec![/* your primaries as dynamic resources */];
    let paths: Vec<&str> = query.include.iter().map(String::as_str).collect();
    let included = resolve_includes(&primary, &paths, &store).await.or_json_api()?;
    let doc = DocumentBuilder::collection(primary).include_many(included).build();
    Ok(JsonApiResponse::new(doc))
}
# fn main() {
#     let _: axum::Router = axum::Router::new()
#         .route("/articles", axum::routing::get(list))
#         .with_state(Store {});
# }
```

## Building a resolver from closures

`IncludeLoaders` is a ready-made `IncludeResolver`: register one closure per
resource type and it dispatches by type, converting each typed row with
`Resource::from_typed`.

```rust
use jsonapi_axum::IncludeLoaders;
# #[derive(Debug)]
# struct AppError;
# impl From<jsonapi_core::Error> for AppError {
#     fn from(_: jsonapi_core::Error) -> Self { AppError }
# }
# #[derive(jsonapi_core::JsonApi, Clone, Debug)]
# #[jsonapi(type = "people")]
# struct AuthorResource {
#     #[jsonapi(id)]
#     id: String,
#     name: String,
# }
# #[derive(jsonapi_core::JsonApi, Clone, Debug)]
# #[jsonapi(type = "tags")]
# struct TagResource {
#     #[jsonapi(id)]
#     id: String,
#     label: String,
# }

let loaders = IncludeLoaders::<AppError>::new()
    .on::<AuthorResource, _, _>(move |ids| async move { /* fetch authors by ids */ todo!() })
    .on::<TagResource, _, _>(move |ids| async move { /* fetch tags by ids */ todo!() });
// resolve_includes(&primary, &paths, &loaders).await
```

Build it once at startup and store it in app state behind an `Arc` (it is
`Send + Sync`). `AppError` needs `From<jsonapi_core::Error>`; a conversion
failure becomes that error. A linkage to a type with no registered loader
yields no resources and no error. A second `.on` for the same type replaces
the first.

A few properties worth knowing:

- **`IncludeResolver::Error` is your own type**, not `JsonApiError` — the
  resolver lives in the framework-agnostic `jsonapi_http`. Map it at the handler
  edge with `.or_json_api()` (see
  [Error Handling in axum](./axum-error-handling.md)).
- Primary resources are never re-emitted as included; lid-only refs and cyclic
  linkage terminate safely; a loader returning fewer rows than requested simply
  drops the missing refs.
- `fields[type]` filtering of the included resources happens later, at
  serialization (`JsonApiResponse::fields`), so the two compose.

Pair this with `JsonApiQueryValidated<T>` (see
[Extractors and Responders](./axum-extractors-responders.md)), or its `from_query`
constructor when you have no axum state, to reject unknown include paths before
doing any loading.

See `examples/compound_document.rs` for a runnable server.

## Limiting include

`IncludeLimitLayer` bounds `include` before any handler or resolver runs. It
answers `400` with `source.parameter` `include` when a request names too many
paths or a path that is too deep.

```rust
use jsonapi_axum::IncludeLimitLayer;
# use axum::{Router, routing::get};
# async fn list() {}

let app = Router::new()
    .route("/articles", get(list))
    .layer(IncludeLimitLayer::new().max_depth(2).max_paths(10));
# let _: Router = app;
```

Defaults are depth `3` and `20` paths. Depth is the number of `.`-separated
segments in a path. Paths are counted after percent-decoding, across repeated
`include` parameters, and empty segments (`a,,b,`) are ignored. `0` allows no
include at all. Invalid UTF-8 after percent-decoding is decoded lossily, so the
limits always apply.

Mount `IncludeLimitLayer` to bound include fan-out; duplicate paths are walked
once by `resolve_includes`, so repeating a path costs no extra loader calls.

## Pagination links

`pagination_links` builds the top-level pagination `links` object from the
request URI. You pass the `PageStrategy` you actually applied (from
`jsonapi_core`) and the optional total count:

```rust
use jsonapi_axum::pagination_links;
use jsonapi_core::PageStrategy;
# use jsonapi_axum::DocumentBuilder;
# #[derive(jsonapi_core::JsonApi, Clone, Debug)]
# #[jsonapi(type = "articles")]
# struct Article {
#     #[jsonapi(id)]
#     id: String,
#     title: String,
# }
# let uri: http::Uri = "/articles?page[number]=2&sort=-title".parse().unwrap();
# let page: Vec<Article> = Vec::new();

let links = pagination_links(
    &uri,
    PageStrategy::PageNumber { number: 2, size: 10 },
    Some(35),  // total item count, if known — enables the `last` link
);
# assert!(links.contains("next") && links.contains("last"));
let doc = DocumentBuilder::collection(page).links(links).build();
```

It uses the request path as the base and **preserves every non-`page[...]`
query parameter** — `sort`, `filter`, `fields`, `include`, and any custom
params — across every generated link (`first` / `prev` / `next` / `last` /
`self`), so a client walking the pages keeps the rest of its query intact. The
pagination math itself is delegated to `jsonapi_core`'s pagination support (see
[Cursor Pagination](./pagination.md)).

## Pagination extractors

`PageNumberParams`, `OffsetParams` and `CursorParams` parse the matching
`page[...]` parameters, apply a per-route default and maximum page size as const
generics (`<DEFAULT, MAX>`, default `<20, 100>`), and build the links. A size of
`0` clamps to `1`; a non-integer `page[number]` / `page[size]` is a `400` naming
the parameter. Like the other extractors they reject unknown lowercase query
parameters.

```rust
use jsonapi_axum::PageNumberParams;
# use jsonapi_axum::{DocumentBuilder, JsonApiResponse};
# #[derive(jsonapi_core::JsonApi, Clone, Debug)]
# #[jsonapi(type = "articles")]
# struct Article {
#     #[jsonapi(id)]
#     id: String,
#     title: String,
# }
# struct Store;
# impl Store {
#     async fn page(&self, _offset: u64, _limit: u64) -> (Vec<Article>, u64) { (Vec::new(), 0) }
# }
# #[allow(non_upper_case_globals)]
# static store: Store = Store;

// Default 25 per page, never more than 50.
async fn list(page: PageNumberParams<25, 50>) -> JsonApiResponse<Article> {
    let window = page.window();            // PageWindow: number, limit, offset
    let (rows, total) = store.page(window.offset, window.limit).await;
    let doc = DocumentBuilder::collection(rows)
        .links(page.links(Some(total)))    // or links_with_base("https://api.example.com", ..)
        .build();
    JsonApiResponse::new(doc)
}
# fn main() {
#     let _: axum::Router = axum::Router::new().route("/articles", axum::routing::get(list));
# }
```

`OffsetParams` (`page[offset]` / `page[limit]`) has the same `window` /
`links` / `links_with_base` methods. `CursorParams` exposes `page()` (the
parsed `CursorPage`, whose `size` is already clamped to `1..=MAX`) and
`size()`, and builds links from the cursors you computed: `links(next, prev)`
/ `links_with_base(base, next, prev)`. It is stateless and does not set the
cursor-profile media type; your handler does.

### One base URL

`links_with_base` takes the same value as `resource_self`: the origin plus any
mount prefix, such as `https://api.example.com/api` for routes under `/api`. The
request path already starts with `/api`, so the builders do not repeat a prefix
that both the base and the path carry.

| `base` | request path | link base |
|---|---|---|
| `https://h` | `/api/articles` | `https://h/api/articles` |
| `https://h/api` | `/api/articles` | `https://h/api/articles` |
| `https://h/v1` | `/articles` | `https://h/v1/articles` |
| `https://h/ap` | `/api/x` | `https://h/ap/api/x` |

The prefix is matched on whole path segments, so `/ap` is not treated as the
start of `/api/x`. The third row is a proxy that strips `/v1` before the
request reaches the app, so the path has no prefix to collapse. A trailing slash
on `base` is ignored.

One edge case follows from the collapse. If a proxy adds a prefix that also
starts the app's own routes (base `https://h/api`, app path `/api/x`, public URL
`/api/api/x`), the join yields `/api/x`, so set the base to match the URL clients
actually use.
