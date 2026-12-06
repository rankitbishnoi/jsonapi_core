# JSON:API on Laravel Rust

A small JSON:API server built on [Laravel Rust](https://laravel.com/rust) 0.2.0
and `jsonapi_axum`. It serves articles and their authors from SQLite through real Laravel
models, and shows where the two fit together and where they still need glue.

The example is its own Cargo workspace. It is not part of the repository's root workspace or
the showcase workspace in `examples/`, because Laravel Rust needs Rust 1.99 and this
repository's crates support Rust 1.94.1.

## Run it

You need Rust 1.99. `rust-toolchain.toml` selects it, so `rustup` installs it on the first
`cargo` command.

```shell
cd examples/laravel
cp .env.example .env
mkdir -p storage
cargo run -- key:generate
cargo run -- migrate --seed
cargo run -- serve
```

The server listens on `http://localhost:8000`:

```shell
curl -H 'accept: application/vnd.api+json' 'localhost:8000/api/articles?include=author&page[size]=2'
```

## Test it

```shell
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

Each test gets a fresh in-memory SQLite database, migrated and seeded with the rows in
`database/seeders/mod.rs`. `tests/api.rs` holds the behaviour tests, including a run of the
`jsonapi_axum::testing::ConformanceCheck` kit against the Laravel router.

## Endpoints

| Method | Path | Notes |
|---|---|---|
| `GET` | `/api/articles` | `page[number]`, `page[size]` (default 10, max 50), `filter[title]` (exact match), `sort` (`id`, `title`; `-` for descending; other fields are `400`), `include=author`, `fields[articles]`, `fields[people]` |
| `POST` | `/api/articles` | Needs `title` and an `author` relationship. Responds `201` with `Location`. |
| `GET` | `/api/articles/{article}` | `include=author`, `fields[articles]`, `fields[people]` |
| `PATCH` | `/api/articles/{article}` | Updates `title`. Responds `204`. The document must send `title` and can't change `author`: a PATCH carrying `author` gets `403`. |
| `DELETE` | `/api/articles/{article}` | Responds `204`. |
| `GET` | `/api/people/{person}` | `fields[people]`. A person has no relationships, so any `include` is `400`. |

## How it fits together

`src/app.rs` holds the wiring.

The `api` middleware group runs four tower layers through `laravel::http::layer`, outermost
first: `NormalizeErrorsLayer`, `JsonApiLayer` (415, 406 and `Vary: Accept`),
`IncludeLimitLayer`, and `axum::Extension(BaseUrl(..))` with `APP_URL` plus `/api` as the base.

Handlers use the `jsonapi_axum` extractors directly, since Laravel accepts any axum extractor
whose state is `()`. `JsonApi<T>` reads the body, so it comes last. The type registry is a
Laravel service, read with `Inject<TypeRegistry>` and passed to
`JsonApiQueryValidated::from_query`.

Handlers return `laravel::Result<http::Response<Body>>`. `respond::json_api` converts a
`JsonApiResponse` or a `JsonApiError` to that response type. Handlers lift a `JsonApiError`
into `laravel::Error` with `.map_err(respond::json_api_error)?`, which calls
`laravel::Error::new(status, error)`. A bare `?` would also compile, but the `laravel::Error`
it makes has no status, so Laravel's reporter counts it as a 500 and reports a 404 as a server
failure. With the status set, Laravel reports only the 5xx ones, to its log and to any
reporters. A renderer registered in `with_errors` sends the error back with its JSON:API body.

The models in `src/models.rs` and the resources in `src/resources.rs` are separate structs.
`#[model]` derives `Serialize` for Laravel's own JSON, and `#[derive(JsonApi)]` derives
`Serialize` for the JSON:API wire shape, so one struct cannot have both.

Validation uses a Laravel `#[derive(Validate)]` struct after `JsonApi<T>` has parsed the
document. `respond::invalid_input_to_json_api` turns Laravel's field errors into a JSON:API
`422` with `source.pointer` values.

## What works, what needs a workaround, and known gaps

| Area | Status | Detail |
|---|---|---|
| `jsonapi_axum` extractors and responses in Laravel handlers | Works | Extractors take state `()`; responses go through `respond::json_api`. |
| `jsonapi_http` layers on the `api` group | Works | Through `laravel::http::layer(..)`. |
| `JsonApiError` into `laravel::Error` | Needs a workaround | Lift it with `respond::json_api_error` so it keeps its status, and register the renderer in `app.rs`. A bare `?` reports every `JsonApiError` as a 500 failure. |
| Body and query reach the extractors untouched | Works | `TrimStrings` and `ConvertEmptyStringsToNull` act on Laravel's input loader, so `"  padded  "` stays padded. Laravel's own extractors would trim it. |
| Eager loading into `included` | Works | `.with(Article::author)` only when `include=author`. |
| Laravel pagination to JSON:API links | Needs a workaround | Laravel's paginator reads `?page=`, so the handler passes `page[number]` with `.page(Some(..))`, and links come from `PageNumberParams::links_with_base`. |
| `self` links | Works | `BaseUrl` is `APP_URL` plus `/api`. `resource_self_links` and `links_with_base` both use it. |
| Unknown `/api` route as JSON:API 404 | Needs a workaround | Group middleware only runs on matched routes, so `routes.rs` adds a fallback that returns `jsonapi_axum::not_found`. |
| 429 from `Throttle` | Not observed | `NormalizeErrorsLayer` keeps `Retry-After` and the `X-RateLimit-*` headers and uses Laravel's `message` as `detail` (covered by its unit tests). Not observed with Laravel's `Throttle`, which is not in the `api` group. |
| 405 and 413 as JSON:API | Known gap: [laravel/rust-framework#476](https://github.com/laravel/rust-framework/pull/476), an open PR adding `Errors::render_json` for custom global JSON error envelopes (it closes #465) | Laravel renders these outside the `api` group, and their error type is private, so no renderer can match them. Tests `wrong_method_is_json_api_405` and `oversized_body_is_json_api_413` are ignored. |
| Resources generated from models | Known gap: [laravel/rust-framework#690](https://github.com/laravel/rust-framework/pull/690) (PR) | Model metadata is not public yet, so resources are written by hand. |
| OpenAPI from Laravel's routes | Known gap: [laravel/rust-framework#369](https://github.com/laravel/rust-framework/pull/369) (PR) | Packages cannot read the route table or validation rules yet. |

### Observed behaviour

These come from running the server with `cargo run -- serve` and `curl`.

`GET /api/articles/999` answers `404` with `content-type: application/vnd.api+json` and
`{"errors":[{"status":"404","title":"Not Found","detail":"no article has the id \"999\""}]}`.
The console shows only the request line, `GET 404 /api/articles/999`. An earlier build that
used a bare `?` printed the same single line (with `LOG_LEVEL=info` and `debug`), so the
console does not show the difference. Laravel's reporter does: with a bare `?`, the test
`json_api_error_through_laravel_error_keeps_status_and_body` fails on `assert_not_reported`.
The test `server_json_api_error_reaches_laravel_reporters` checks that a 5xx `JsonApiError` is
still reported.

A CORS preflight, `OPTIONS /api/articles` with `Origin` and
`Access-Control-Request-Method: POST`, answers `200` with the `access-control-allow-*`
headers. Laravel's `HandleCors` is global middleware and answers before `JsonApiLayer` runs,
so the preflight never gets a 406, even with `Accept: text/html`.

`PUT /api/articles` answers `405` with `content-type: text/html` (or `application/json` when
the client asks for JSON). A 3 MB `POST /api/articles` answers `413` with
`{"message":"The POST data is too large."}`.

## Dependencies

The example's dependencies, including `laravel-rust` and its sub-crates, are checked by
`cargo audit` in the examples CI workflow, but not by the repository's `cargo deny` run, which
checks the root workspace only.
`laravel-rust` is pinned to `=0.2.0` because no lockfile is committed.
