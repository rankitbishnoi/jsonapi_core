# Feature Flags

`jsonapi_core` exposes two Cargo features. `jsonapi_http`, `jsonapi_axum` and
`jsonapi_openapi` have their own, listed below.

## `derive` (default)

Re-exports the `#[derive(JsonApi)]` and `#[derive(SortKey)]` proc macros from
the companion crate `jsonapi_core_derive`. Without this feature, the macros are
unavailable and you must implement [`ResourceObject`] (and `SortKey`) by hand.

```toml
[dependencies]
jsonapi_core = "1.1"   # derive is on
```

To opt out:

```toml
[dependencies]
jsonapi_core = { version = "1.1", default-features = false }
```

When opting out, you keep all the runtime types — `Document`, `Resource`,
`Registry`, `QueryBuilder`, `JsonApiMediaType`, etc. You only lose the macro.

## `atomic-ops`

Enables the `jsonapi_core::atomic` module — types for the
[Atomic Operations extension](./atomic-operations.md):

- `AtomicRequest`, `AtomicResponse`, `AtomicResult`
- `AtomicOperation`, `OperationTarget`, `OperationRef`
- `ATOMIC_EXT_URI` constant

```toml
[dependencies]
jsonapi_core = { version = "1.1", features = ["atomic-ops"] }
```

This is off by default because most JSON:API consumers don't need batching.

`jsonapi_http` and `jsonapi_axum` have their own `atomic-ops` feature:

- `jsonapi_http`'s enables `jsonapi_core/atomic-ops` and adds the
  `jsonapi_http::atomic` module: `deserialize_atomic_body`,
  `deserialize_atomic_body_with_limit`, `DEFAULT_MAX_ATOMIC_OPERATIONS`,
  `scope_error_pointers`, `scope_error_pointers_in_bytes`, `operation_pointer`,
  `LidMap` and `ATOMIC_OPERATIONS_POINTER`.
- `jsonapi_axum`'s enables both `jsonapi_core/atomic-ops` and
  `jsonapi_http/atomic-ops` and adds the `AtomicJsonApiResponse` responder, the
  `JsonApiAtomic` extractor and `JsonApiError::at_operation`, and re-exports
  `LidMap`, `deserialize_atomic_body`, `deserialize_atomic_body_with_limit`,
  `DEFAULT_MAX_ATOMIC_OPERATIONS` and `operation_pointer`.

## `jsonapi_axum`

`jsonapi_axum` has seven features, all off by default:

| Feature | What it does |
|---------|--------------|
| `validator` | Maps `validator::ValidationErrors` into aggregated JSON:API 422 errors, and adds `JsonApiValidated`. |
| `anyhow` | `From<anyhow::Error> for JsonApiError`: a wrapped `JsonApiError` passes through unchanged, anything else is 500. |
| `sqlx` | `From<sqlx::Error> for JsonApiError` (sqlx 0.9): unique/exclusion/FK violation 409, not-null/check violation 422, `RowNotFound` 404, pool timeout/closed 503, else 500. `SqlxResultExt::fk_as_not_found` maps an FK violation to 404 for create/update handlers. |
| `uuid` | Lets `RequestIdLayer::generate` mint a UUID when no upstream request id exists. |
| `debug-errors` | Includes the raw error text in an `internal` 500's `detail`, appends the database message (with constraint and column names) to the 409 / 422 / 503 / 404 details mapped from `sqlx` errors, and lets `NormalizeErrorsLayer` fold a 5xx body into `detail`. Off by default so internal messages never leak to clients; enable only for local debugging. |
| `atomic-ops` | The `AtomicJsonApiResponse` responder, the `JsonApiAtomic` extractor and `JsonApiError::at_operation`; forwards to `jsonapi_core/atomic-ops` and `jsonapi_http/atomic-ops`. |
| `testing` | In-process test utilities (`jsonapi_axum::testing`); enable it in your `[dev-dependencies]`. |

```toml
[dependencies]
jsonapi_axum = { version = "0.5", features = ["validator", "sqlx"] }

[dev-dependencies]
jsonapi_axum = { version = "0.5", features = ["testing"] }
```

## `jsonapi_openapi`

`jsonapi_openapi` has one feature, `atomic-ops`, off by default. It adds
`AtomicRequestDocument`, `AtomicResponseDocument`, `ATOMIC_MEDIA_TYPE`,
`atomic_request_body` and `atomic_response`. It does not enable
`jsonapi_core/atomic-ops`.

```toml
[dependencies]
jsonapi_openapi = { version = "0.1", features = ["atomic-ops"] }
```

See [OpenAPI Generation](./openapi.md).

## Combining features

| Combo | What you get |
|-------|--------------|
| Default | Full type model + derive macro |
| `default-features = false` | Full type model, no macro |
| `features = ["atomic-ops"]` | Default plus the `atomic` module |
| `default-features = false, features = ["atomic-ops"]` | Type model + atomic, no macro |
