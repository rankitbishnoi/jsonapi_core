# jsonapi_http

Framework-agnostic [JSON:API v1.1](https://jsonapi.org/format/) HTTP integration for
[`jsonapi_core`](https://docs.rs/jsonapi_core) — request parsing, response building, and
[tower](https://docs.rs/tower) middleware over the [`http`](https://docs.rs/http) crate's
types, with **no** web-framework dependency.

**If you are building an axum service, use
[`jsonapi_axum`](https://docs.rs/jsonapi_axum) instead** — it provides the
`FromRequest` / `IntoResponse` glue on top of this crate. Depend on `jsonapi_http`
directly only when writing an adapter for another framework (actix, warp, …): the
same building blocks back every adapter.

## What you get

Plain functions and tower layers over `http::Request` / `http::Response`:

| Module | Item | Role |
|--------|------|------|
| `request` | `check_content_type` | Validate the request `Content-Type` is `application/vnd.api+json` (→ 415 / 400). |
| `request` | `check_content_type_with_ext` | Like `check_content_type`, and also reject a `Content-Type` `ext` the server does not advertise (→ 415). |
| `request` | `negotiate` | Negotiate a response media type from `Accept`: an entry asking for an unadvertised `ext` is not acceptable (406 if no other entry is), requested `profile` URIs are intersected. |
| `request` | `parse_query` | Parse the URI query into a typed `jsonapi_core::Query`. |
| `request` | `deserialize_body` | Deserialize collected body `Bytes` into a typed `Document<T>`, mapping failures to an `ApiError` with `source.pointer`. |
| `response` | `document_response` / `json_api_response` | Serialize a `Document` into a JSON:API `http::Response` (200, or any status). |
| `response` | `content_type_value` | Build a `Content-Type` header value carrying negotiated `ext`/`profile`. |
| `error` | `status_for` / `to_api_error` | Map a `jsonapi_core::Error` to an HTTP status and a JSON:API `ApiError`. |
| `error` | `error_response` / `error_response_for` / `error_response_for_status` | Build a spec-shaped JSON:API error-document response (from `ApiError`s, an `Error`, or a bare status). |
| `error` | `with_status` + `ApiErrorExt` / `ApiErrors` | Fluently build an `ApiError` from a status and accumulate several into one document. |
| `id` | `ClientIdPolicy` / `check_client_id` / `check_id_matches` / `id_conflict` | Enforce client-supplied `id` policy on create (`Assign`/`Accept`/`Forbid`) and PATCH id-matching. |
| `include` | `IncludeResolver` / `resolve_includes` | Assemble a deduped compound-document `included` array from `include` paths via a batch loader (one load per type per level — no N+1). |
| `include_loaders` | `IncludeLoaders<E>` | Build an `IncludeResolver` from one typed closure per resource type (`.on::<T, _, _>(loader)`); unregistered types yield nothing. `Send + Sync`, so share it behind an `Arc`. |
| `include_limit` | `IncludeLimitLayer` / `IncludeLimitService` | tower layer that rejects an `include` with too many paths (default 20) or too deep a path (default 3) with a 400 and `source.parameter` `include`. |
| crate root | `linkage_ids` / `linkage_id` | Read relationship-endpoint linkage ids, checking each `type` (→ 409 on mismatch). |
| `query_names` | `check_query_param_names` / `AllowedQueryParams` | Reject unknown all-lowercase query parameters, misused families (bare `page`) and names whose base or `[...]` segments are not valid member names (→ 400); the guard layers' `allow_query_params` allowlists custom names, a bare family and names like `_`, and `reject_unknown_query_params()` (opt in) enforces it in the layer for every request. |
| `layer` | `ContentTypeLayer::ext` | Advertise the `ext` URIs the server supports; a request `Content-Type` carrying an unlisted `ext` gets 415, also on a `DELETE` that carries a JSON:API `Content-Type`, which gets the same check as a `POST` (so `; charset=utf-8` is 415 too). |
| `query_names` | `QueryNamesChecked` | Request extension recording the query string that passed the name check; later extractors skip their own check while the URI query is unchanged. |
| crate root | `ExplicitMediaType` (`jsonapi_http::ExplicitMediaType`) | Response extension a responder sets when it chose its `Content-Type` explicitly, so `stamp_negotiated_profiles()` leaves that response alone. |
| `layer` | `ContentTypeLayer` / `AcceptLayer` / `JsonApiLayer` | tower layers that reject non-conforming requests (415 / 406, and opt in 400 for unknown query parameters) before they reach a handler. `AcceptLayer` and `JsonApiLayer` add `Vary: Accept`; `stamp_negotiated_profiles()` (opt in) stamps the negotiated `profile` onto bare JSON:API `Content-Type`s. |

Every failure — from an extractor, a layer, or a handler — funnels through
`error_response`, so the wire format of an error is identical no matter where it was raised.

## Install

```toml
[dependencies]
jsonapi_http = "0.5"
jsonapi_core = "1.1"
```

## Examples

`examples/tower_service.rs` serves `/articles` from a plain `tower::Service`
wrapped in `JsonApiLayer` and `IncludeLimitLayer`, with no web framework. It
drives the service in-process and prints the `200`, `201`, `400`, `406`, `415`
and `422` responses.

```sh
cargo run -p jsonapi_http --example tower_service
```

## Building an adapter

An adapter reads the relevant part of a request, calls into `jsonapi_http`, and turns
any `Error` into an error response. For example, a body extractor:

Sketch, not compiled: `todo!()` stands in for your handler.

```rust,ignore
use jsonapi_http::{check_content_type, deserialize_body, error_response, error_response_for};

fn extract_document<T>(req: &http::Request<bytes::Bytes>) -> http::Response<bytes::Bytes>
where
    T: jsonapi_core::ResourceObject + serde::de::DeserializeOwned,
{
    if let Err(err) = check_content_type(req.headers()) {
        return error_response_for(&err);
    }
    match deserialize_body::<T>(req.body()) {
        Ok(_document) => todo!("hand the typed document to the handler"),
        Err(err) => error_response(std::iter::once(*err)),
    }
}
```

The tower layers drop into any tower-based router unchanged:

```rust,ignore
use jsonapi_http::JsonApiLayer;
// service.layer(JsonApiLayer::new().ext(["https://jsonapi.org/ext/atomic"]))
```

`ext(..)` advertises the extensions the server supports for both `Accept`
negotiation and the `Content-Type` check: a request `Content-Type` carrying an
`ext` URI that is not listed gets `415` (see `check_content_type_with_ext`).
`ContentTypeLayer::ext(..)` does the same on its own.

## Features

| Feature | Adds |
|---------|------|
| `atomic-ops` | `jsonapi_http::atomic`: `deserialize_atomic_body` (400 with `/atomic:operations[/i]` pointers; 413 at `/atomic:operations` past `DEFAULT_MAX_ATOMIC_OPERATIONS`, 100), `deserialize_atomic_body_with_limit(body, max_operations)` (same with your own cap), `scope_error_pointers`, `scope_error_pointers_in_bytes`, `operation_pointer`, `ATOMIC_OPERATIONS_POINTER`, `LidMap` (resolve `lid`s to server ids, 400 on an unknown `lid`). Forwards to `jsonapi_core/atomic-ops`. |

## Scope

This crate parses and represents `sort` / `filter` / `page`; **applying** them to a
datastore is the consumer's job (a deliberate non-goal). It never buffers the request
body — the adapter drains the body into `Bytes` and enforces any body-size limit before
calling `deserialize_body`.

## License

Licensed under either of [Apache License, Version 2.0](http://www.apache.org/licenses/LICENSE-2.0)
or [MIT license](http://opensource.org/licenses/MIT) at your option.
