# Using jsonapi_axum with Laravel Rust

[Laravel Rust](https://laravel.com/rust) is built on axum, so it serves
JSON:API through `jsonapi_axum` directly. It does not go through `jsonapi_http`.
This chapter walks through the example in
[`examples/laravel/`](https://github.com/rankitbishnoi/jsonapi_core/tree/main/examples/laravel),
a small articles-and-authors API on SQLite. Every code block below is copied from
that example, and the tests in `examples/laravel/tests/api.rs` back the
behaviour described here.

## When this applies

The example uses Laravel Rust 0.2.0 (pinned as `=0.2.0`) and axum 0.8. Laravel
Rust needs Rust 1.99, while this repository's crates support 1.94.1, so the
example is its own Cargo workspace with its own toolchain file and is not
built with the rest of the repository.

Laravel Rust has no JSON:API resource layer. You write the resources with
`#[derive(JsonApi)]` and keep the Laravel models separate (see
[Models versus resources](#models-versus-resources)).

## Extractors

Laravel accepts any axum extractor whose state is `()`, so the `jsonapi_axum`
extractors work in Laravel handlers as they are. `JsonApi<T>` reads the request
body, so it goes last in the argument list, as with any axum body extractor.

Two tests check that the request reaches the extractors intact.
`bracket_query_reaches_extractor` sends `filter[title]` and `page[size]` and
sees both applied, including a percent-encoded space arriving decoded.
`body_strings_are_not_trimmed` posts `"  padded  "`, reads it back padded, and
then filters with `filter[title]=%20%20padded%20%20`, which returns exactly one
article only if the query's spaces also arrive untrimmed. Laravel's `TrimStrings`
and `ConvertEmptyStringsToNull` act on Laravel's own input loader, not on the raw
body and query the extractors read. For `ConvertEmptyStringsToNull`,
`validation_failure_points_at_attribute` posts an empty title: it reaches
validation as `""` and gives a `422`, where a `null` would fail to deserialize
with a `400`.

The middleware goes on Laravel's `api` group, wrapped with `laravel::http::layer`.
Outermost first:

```rust,ignore
middleware.api(|api| {
    api.append(layer(NormalizeErrorsLayer::new()))
        .append(layer(JsonApiLayer::new()))
        .append(layer(IncludeLimitLayer::new()))
        .append(layer(Extension(base)));
});
```

Source: `examples/laravel/src/app.rs`. `JsonApiLayer` gives the 415, the 406 and
`Vary: Accept`; `plain_json_body_is_415` covers the 415, and `conformance_kit_passes` covers the
406 and `Vary: Accept` through the kit's `Check::UnacceptableAccept` and
`Check::VaryAccept`.

## Returning documents

Laravel has its own `IntoResponse` trait. It is implemented for
`http::Response<B>`, but not for axum's `IntoResponse` types, so a
`JsonApiResponse` can't be returned from a Laravel handler directly. One
function converts it once, keeping the status, headers and body that
`jsonapi_axum` built:

```rust,ignore
pub fn json_api(r: impl axum::response::IntoResponse) -> http::Response<Body> {
    r.into_response()
}
```

Source: `examples/laravel/src/respond.rs`. Handlers return
`laravel::Result<Response<Body>>` and wrap the result in `json_api(..)`:

```rust,ignore
Ok(json_api(JsonApiResponse::new(document).fields(query.fields)))
```

Source: `examples/laravel/src/handlers/articles.rs`, `index`. `.fields(..)`
applies the request's sparse fieldsets (`fields[articles]`, `fields[people]`);
`index_applies_sparse_fieldsets`, `show_applies_sparse_fieldsets` and
`person_show_applies_sparse_fieldsets` cover it. `PATCH` and `DELETE`
answer `204` with an empty body. `create_returns_201_with_location` checks the
`201`, the `self` link and the `Location` header on a create;
`update_returns_204_and_persists` and `delete_returns_204` read the article back
after a `PATCH` and a `DELETE`.

## Errors

A handler can fail with a `JsonApiError` (from `jsonapi_axum`) or with a
`laravel::Error`. Do not use a bare `?` to turn the first into the second. It
compiles, but the `laravel::Error` it builds has no status, so Laravel's error
reporter counts it as a 500 and reports a 404 as a server failure. The example
lifts the error with its status instead:

```rust,ignore
pub fn json_api_error(error: JsonApiError) -> laravel::Error {
    laravel::Error::new(error.status(), error)
}
```

Source: `examples/laravel/src/respond.rs`. Handlers call it as
`.map_err(json_api_error)?`:

```rust,ignore
let query = JsonApiQueryValidated::<ArticleResource>::from_query(query, &registry)
    .map_err(json_api_error)?
    .query;
```

Source: `examples/laravel/src/handlers/articles.rs`, `index`.

With the status set, Laravel reports only the 5xx errors, to its log and to
any reporters. Two tests pin this down:

- `json_api_error_through_laravel_error_keeps_status_and_body` requests a missing
  article and checks the 404, the `application/vnd.api+json` content type, the
  JSON:API body, and `assert_not_reported::<JsonApiError>()`.
- `server_json_api_error_reaches_laravel_reporters` hits a route that fails with
  a 500 `JsonApiError` and checks `assert_reported::<JsonApiError>()`.

Laravel still needs to send the error back with its JSON:API body. A renderer
registered in `with_errors` does that:

```rust,ignore
.with_errors(|errors, _| {
    errors.render(|error: &JsonApiError, _request, _status| Some(json_api(error.clone())));
})
```

Source: `examples/laravel/src/app.rs`.

### Framework errors

Laravel's group middleware only runs on matched routes, so an unknown `/api`
path never reaches it. `routes.rs` adds a fallback that returns
`jsonapi_axum::not_found`, and `unknown_api_route_is_json_api_404` checks it.

`NormalizeErrorsLayer` rewrites non-JSON:API error responses from inside the
group, such as a `Throttle` 429, into JSON:API documents. The layer keeps the
inner response's headers, so a 429 keeps its `Retry-After` and `X-RateLimit-*`,
and it uses the string `message` of Laravel's JSON body as `detail`. This comes
from the layer's unit tests, not from a run with Laravel's `Throttle`, which is
not in the `api` group (see [Known gaps](#known-gaps-and-upstream-changes)).

A 405 and a 413 are different. Laravel renders them outside the `api` group,
through an error type that is private, so neither the layer nor an error
renderer can reach them. They stay Laravel JSON or HTML. The tests
`wrong_method_is_json_api_405` and `oversized_body_is_json_api_413` describe the
JSON:API behaviour and are marked
`#[ignore = "needs laravel/rust-framework PR #476 (https://github.com/laravel/rust-framework/pull/476)"]`
until [laravel/rust-framework#476](https://github.com/laravel/rust-framework/pull/476)
lands. That open PR adds `Errors::render_json` for custom global JSON error
envelopes, and it closes issue #465, which tracked this gap.

## Base URL and registry without state

Laravel owns the state type, so there is no place for the `FromRef` impls that
`JsonApiQueryValidated` and `BaseUrl` use by default. The
[Apps without state](./axum-extractors-responders.md#apps-without-state) section
describes the two patterns. The example applies them like this.

The base URL is `APP_URL` plus `/api`, the prefix of the `api` routes. It is
added as an extension on the `api` group (the last layer in the snippet above).
Handlers read it with `Extension<BaseUrl>`. `pagination_links_use_app_url`
checks that pagination links start with `APP_URL`.

The type registry is a Laravel service, registered once:

```rust,ignore
.with_services(|app| {
    let mut registry = TypeRegistry::new();
    registry
        .register::<ArticleResource>()
        .register::<PersonResource>();
    app.instance(registry);
})
```

Source: `examples/laravel/src/app.rs`. Handlers take it as `Inject<TypeRegistry>`
and pass it to `JsonApiQueryValidated::from_query`, as in the `index` snippet
above. An unknown include path then answers `400`; `unknown_include_is_400`
checks that the detail names the bad path and that `source.parameter` is
`"include"`.

That one value serves `resource_self_links` and `links_with_base`. The request
path already starts with `/api`, and the pagination builders do not repeat a
prefix that the base carries too. The value is built in `src/app.rs`:

```rust,ignore
let base = BaseUrl(format!("{}/api", config.app.url.trim_end_matches('/')));
```

Source: `examples/laravel/src/app.rs`.

## Models versus resources

`#[model]` derives `Serialize` for Laravel's own JSON, and `#[derive(JsonApi)]`
derives `Serialize` for the JSON:API wire shape, so one struct cannot carry
both. The example keeps two sets of structs:

```rust,ignore
#[model]
pub struct Article {
    pub id: i64,
    pub author_id: i64,
    pub title: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub author: BelongsTo<Person>,
}
```

Source: `examples/laravel/src/models.rs`.

```rust,ignore
#[derive(Debug, Clone, JsonApi)]
#[jsonapi(type = "articles")]
pub struct ArticleResource {
    #[jsonapi(id)]
    pub id: Option<String>,
    pub title: String,
    #[jsonapi(relationship, type = "people")]
    pub author: Option<Relationship<PersonResource>>,
    #[jsonapi(links)]
    pub links: Option<Links>,
}

impl From<&Article> for ArticleResource {
    fn from(article: &Article) -> Self {
        Self {
            id: Some(article.id.to_string()),
            title: article.title.clone(),
            author: Some(Relationship::to_one_id(
                "people",
                article.author_id.to_string(),
            )),
            links: None,
        }
    }
}
```

Source: `examples/laravel/src/resources.rs`. The `id` is a string, `author_id`
becomes the `author` relationship, and the timestamps stay private. `id` is
optional because a create request leaves it out; `author` is optional because a
`PATCH` may leave it out, and `store` rejects a create without one. A `PATCH`
that carries `author` gets a `403` with the pointer `/data/relationships/author`,
because the example doesn't change an article's author
(`update_with_author_is_403`). For what an absent, `null` and present
`author` each mean, see [Optional relationships](./relationships.md#optional-relationships).

Generating the resources from the models is not possible yet; see
[Known gaps](#known-gaps-and-upstream-changes).

## Includes with eager loading

The handler loads the author only when the request asks for it, then puts the
loaded people in `included`:

```rust,ignore
if includes_author(&query) {
    articles = articles.with(Article::author);
}
```

```rust,ignore
fn loaded_authors(articles: &[Article]) -> Vec<PersonResource> {
    articles
        .iter()
        .filter_map(|article| article.author.try_loaded())
        .map(PersonResource::from)
        .collect()
}
```

Source: `examples/laravel/src/handlers/articles.rs`.
`include_author_returns_compound_document` checks that `included.0.type` is
`people` and that its id matches the article's `author` linkage.

## Pagination with Laravel's paginator

Laravel's paginator reads `?page=`, but JSON:API uses `page[number]` and
`page[size]`. The handler takes `PageNumberParams<10, 50>` (default size 10,
maximum 50), hands the number to the paginator, and builds the links from the
total:

```rust,ignore
let window = page.window();
// ...
let page_of_articles = articles
    .paginate(window.limit)
    .page(Some(window.number))
    .await?;
// ...
.links(page.links_with_base(&base, Some(page_of_articles.total())))
```

Source: `examples/laravel/src/handlers/articles.rs`, `index`.
`bracket_query_reaches_extractor` checks that `page[size]=1` returns one article
and a `next` link.

`sort` maps onto the query builder through a `#[derive(SortKey)]` allowlist, so
a field it does not list is a `400` at `source.parameter` `sort`. The id is
always the last key, which keeps the pages stable:

```rust,ignore
#[derive(SortKey)]
enum ArticleSort {
    Id,
    Title,
}

let sort = query
    .sort_keys::<ArticleSort>()
    .map_err(|error| json_api_error(error.into()))?;
// ...
let mut articles = Article::query();
for (field, dir) in sort {
    articles = articles.order_by(match (field, dir) {
        (ArticleSort::Id, SortDir::Asc) => Article::id.asc(),
        (ArticleSort::Id, SortDir::Desc) => Article::id.desc(),
        (ArticleSort::Title, SortDir::Asc) => Article::title.asc(),
        (ArticleSort::Title, SortDir::Desc) => Article::title.desc(),
    });
}
// Break ties, and order an unsorted request, by id so pages are stable.
articles = articles.order_by(Article::id);
```

Source: `examples/laravel/src/handlers/articles.rs`, `index`.
`index_sorts_by_title_and_id` and `unknown_sort_field_is_400` cover it.

## Validation

Laravel's `#[derive(Validate)]` runs after `JsonApi<T>` has parsed the document:

```rust,ignore
#[derive(Validate)]
struct ArticleAttributes {
    #[validate(required, max_length(255))]
    title: String,
}
```

Source: `examples/laravel/src/handlers/articles.rs`. A failure becomes a JSON:API
`422` with a `source.pointer`, through a function that takes the resource type:

```rust,ignore
pub fn invalid_input_to_json_api<T: ResourceObject>(e: &InvalidInput) -> JsonApiError {
    let errors = e.errors().iter().flat_map(|(field, messages)| {
        let (first, rest) = field.split_once('.').unwrap_or((field.as_str(), ""));
        let pointer = match T::wire_member(first) {
            Some((FieldKind::Relationship, wire)) => {
                format!("/data/relationships/{wire}")
            }
            Some((FieldKind::Attribute, wire)) => {
                let mut pointer = format!("/data/attributes/{wire}");
                if !rest.is_empty() {
                    pointer.push('/');
                    pointer.push_str(&rest.replace('.', "/"));
                }
                pointer
            }
            _ => format!("/data/attributes/{}", field.replace('.', "/")),
        };
        messages.iter().map(move |message| {
            with_status(http::StatusCode::UNPROCESSABLE_ENTITY)
                .pointer(pointer.clone())
                .detail(message.clone())
        })
    });
    JsonApiError::from_api_errors(errors)
}
```

Source: `examples/laravel/src/respond.rs`. The first dot segment of a key goes
through `T::wire_member`, so the pointer carries the member name the client
sees, not the Rust field name. A relationship points at
`/data/relationships/<wire>`; an attribute points at `/data/attributes/<wire>`,
with the rest of Laravel's dot notation turned into slashes. A key the resource
does not know keeps its own spelling as an attribute path.
`validation_failure_points_at_attribute` posts an empty title and checks the
`422` and the `/data/attributes/title` pointer. Unit tests in `respond.rs`
cover a relationship key, a dotted attribute key, an unknown dotted key
(`nope.x` gives `/data/attributes/nope/x`), and a camelCase resource where
`published_at` gives `/data/attributes/publishedAt`. The code comment calls this a
prototype of something a `jsonapi_laravel` adapter would own.

A create names its author in `relationships.author.data`, and `find_author`
answers each way that can go wrong with its own status. A missing linkage is a
`422` at `/data/relationships/author/data`. A linkage of another type is a `409`
at `/data/relationships/author/data/type` (`wrong_author_type_is_409`). An id
that names no person is a `404` at `/data/relationships/author/data/id`
(`unknown_author_is_404`). `index` accepts only `filter[title]`:
`query.check_filter_keys(&["title"])` turns any other filter into a `400`
(`unknown_filter_is_400`), and `query.filter_one("title")` reads the value.

## Testing with the conformance kit

`jsonapi_axum::testing::ConformanceCheck` drives an axum `Router`. The test
turns the Laravel application into a router and points the kit at the `/api`
paths, including the unknown-route probe:

```rust,ignore
let router = app.clone().into_router();

ConformanceCheck::new(router)
    .collection("/api/articles")
    .resource("/api/articles/{id}", "1")
    .unknown_route("/api/__conformance_no_such_route__")
    .create_body(new_article("Notes", "1"))
    .patch_body(serde_json::json!({
        "data": { "type": "articles", "id": "1", "attributes": { "title": "Renamed" } }
    }))
    .run()
    .await
    .assert_passed();
```

Source: `examples/laravel/tests/api.rs`, `conformance_kit_passes`. Each test gets a
fresh in-memory SQLite database. See [Testing axum Handlers](./axum-testing.md)
for the kit itself.

## Known gaps and upstream changes

These match the Known gaps in the example's README.

| Gap | Detail |
|-----|--------|
| 405 and 413 are not JSON:API | Laravel renders them outside the `api` group, and their error type is private. [laravel/rust-framework#476](https://github.com/laravel/rust-framework/pull/476), an open PR adding `Errors::render_json` for custom global JSON error envelopes (it closes #465) |
| 429 from `Throttle` is not observed | `NormalizeErrorsLayer` keeps `Retry-After` and `X-RateLimit-*` and uses Laravel's `message` as `detail` (covered by its unit tests), but this was not observed with Laravel's `Throttle`, which is not in the `api` group. |
| Resources are written by hand | Model metadata is not public yet, so they can't be generated from the models. [laravel/rust-framework#690](https://github.com/laravel/rust-framework/pull/690) (PR) |
| No OpenAPI from Laravel's routes | Packages cannot read the route table or validation rules yet. [laravel/rust-framework#369](https://github.com/laravel/rust-framework/pull/369) (PR) |
