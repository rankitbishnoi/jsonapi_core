# jsonapi_openapi

OpenAPI 3.1 schemas for `jsonapi_core` resources, built on `utoipa`.

Derive `JsonApiSchema` next to `JsonApi` and mark every relationship with `#[jsonapi_schema(to_one)]` or `#[jsonapi_schema(to_many)]`.
