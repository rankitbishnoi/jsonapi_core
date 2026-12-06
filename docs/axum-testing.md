# Testing axum Handlers

The `testing` feature (off by default) provides in-process helpers that cut the
`oneshot` + build-request + collect-body + parse-JSON boilerplate out of handler
tests. Enable it in your `[dev-dependencies]`:

```toml
[dev-dependencies]
jsonapi_axum = { version = "0.5", features = ["testing"] }
```

It keeps the default build lean and pulls in `tower`'s `util` (for `oneshot`)
only for tests.

## The three pieces

- **`TestRequest`** — a request builder with JSON:API defaults. Body-bearing
  methods (`post` / `patch`) get a `Content-Type: application/vnd.api+json`
  automatically at `build()` unless you override it.
- **`RouterTestExt`** — adds `Router::send(request)`, which drives the router
  in-process and collects the response.
- **`JsonApiTestResponse`** — the collected response, with fluent `assert_*`
  methods (each panics with a clear message and returns `self` for chaining) and
  raw accessors.

```rust
use jsonapi_axum::testing::{RouterTestExt, TestRequest};
use http::StatusCode;
use serde_json::json;
# #[derive(jsonapi_core::JsonApi, validator::Validate, Clone, Debug)]
# #[jsonapi(type = "articles")]
# struct NewArticle {
#     #[jsonapi(id)]
#     id: Option<String>,
#     #[validate(length(min = 1))]
#     title: String,
# }
# async fn create(_: jsonapi_axum::JsonApiValidated<NewArticle>) -> StatusCode {
#     StatusCode::CREATED
# }
# fn app() -> axum::Router {
#     axum::Router::new().route("/articles", axum::routing::post(create))
# }

# macro_rules! tokio_test { (#[tokio::test] $($item:tt)*) => { $($item)* }; }
# tokio_test! {
#[tokio::test]
async fn create_rejects_blank_title() {
    let body = json!({"data": {"type": "articles", "attributes": {"title": ""}}});
    let request = TestRequest::post("/articles").body_json(&body).build();

    app().send(request).await
        .assert_status(StatusCode::UNPROCESSABLE_ENTITY)
        .assert_error(422)
        .assert_error_pointer("/data/attributes/title");
}
# }
# fn main() {
#     tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(create_rejects_blank_title());
# }
```

## Building requests

```rust
# use jsonapi_axum::{DocumentBuilder, testing::TestRequest};
# #[derive(jsonapi_core::JsonApi, Clone, Debug)]
# #[jsonapi(type = "articles")]
# struct Article {
#     #[jsonapi(id)]
#     id: String,
#     title: String,
# }
# let document = DocumentBuilder::single(Article { id: "1".into(), title: "Hello".into() }).build();
# let value = serde_json::json!({"data": {"type": "articles", "attributes": {"title": "Hello"}}});
TestRequest::get("/articles?sort=-created").accept_json_api().build();
TestRequest::post("/articles").body_document(&document).build();  // serialize a typed Document
TestRequest::post("/articles").body_json(&value).build();         // a serde_json::Value body
TestRequest::post("/articles").raw_body(b"not json".as_ref()).build(); // deliberately malformed
```

`body_document` / `body_json` set the JSON:API `Content-Type`; `raw_body` plus an
explicit `header(..)` lets you construct deliberately-malformed requests to test
rejections.

## Asserting on the response

The `assert_*` set covers the common JSON:API checks and chains:

```rust
# use jsonapi_axum::testing::RouterTestExt;
# use http::StatusCode;
# fn app() -> axum::Router { axum::Router::new() }
# async fn demo(request: http::Request<axum::body::Body>) {
app().send(request).await
    .assert_status(StatusCode::OK)
    .assert_json_api_content_type()
    .assert_error(409)                 // errors[0].status == "409"
    .assert_error_pointer("/data/id")  // errors[0].source.pointer
    .assert_error_parameter("sort")    // errors[0].source.parameter
    .assert_error_count(2);
# }
# fn main() {}
```

Success-side assertions check resources, links and headers:

```rust
# use jsonapi_axum::testing::RouterTestExt;
# use http::StatusCode;
# fn app() -> axum::Router { axum::Router::new() }
# async fn demo(request: http::Request<axum::body::Body>) {
app().send(request).await
    .assert_status(StatusCode::OK)
    .assert_collection_len(2)                 // data is an array of 2
    .assert_contains_resource("articles", "1")
    .assert_included("people", "9")
    .assert_link("next")                      // top-level links.next present
    .assert_link_eq("self", "/articles?page%5Bnumber%5D=1")
    .assert_header("vary", "Accept");
// a single-resource response: .assert_resource("articles", "1")
# }
# fn main() {}
```

For anything the assertions don't cover, drop to the raw accessors —
`.json()`, `.data()`, `.errors()`, `.header(name)`, or the public
`status` / `headers` / `body` fields (`body` is `None` for an empty or non-JSON
response, e.g. a `204`):

```rust
# use jsonapi_axum::testing::RouterTestExt;
# use http::StatusCode;
# fn app() -> axum::Router { axum::Router::new() }
# async fn demo(request: http::Request<axum::body::Body>) {
let response = app().send(request).await;
assert_eq!(response.data()["attributes"]["title"], "Hello");
assert_eq!(response.header("location"), Some("/articles/1"));
# }
# fn main() {}
```

The helpers are async — bring your own runtime (`#[tokio::test]` here).

## Conformance kit

`ConformanceCheck` runs a fixed set of JSON:API probes against your router: wrong
`Content-Type` (`415`), unacceptable `Accept` (`406`), unknown query parameter
(`400` with `source.parameter`), malformed body (`400`), PATCH id mismatch
(`409`), unknown route (a JSON:API `404`), JSON:API `Content-Type` on success, and
`Vary: Accept`. Point it at a collection and a resource, give it valid create and
patch bodies, and call `assert_passed` (or inspect the `ConformanceReport`):

```rust,no_run
use jsonapi_axum::testing::{Check, ConformanceCheck};
use serde_json::json;
# fn app() -> axum::Router { axum::Router::new() }

# macro_rules! tokio_test { (#[tokio::test] $($item:tt)*) => { $($item)* }; }
# tokio_test! {
#[tokio::test]
async fn api_is_conformant() {
    ConformanceCheck::new(app())
        .collection("/articles")
        .resource("/articles/{id}", "1")
        .create_body(json!({"data": {"type": "articles", "attributes": {"title": "x"}}}))
        .patch_body(json!({"data": {"type": "articles", "id": "1", "attributes": {"title": "y"}}}))
        .skip(Check::VaryAccept) // opt out of a probe that does not apply
        .run()
        .await
        .assert_passed();
}
# }
# fn main() {
#     tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(api_is_conformant());
# }
```

The unknown-route probe requests `/__conformance_no_such_route__`. If your app
serves JSON:API under a prefix such as `/api`, that root path gets the
framework's plain `404`, so set a path inside the prefix with
`.unknown_route("/api/__conformance_no_such_route__")`.
