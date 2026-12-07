use jsonapi_core::JsonApi;
use jsonapi_openapi::JsonApiSchema;

#[derive(JsonApi, JsonApiSchema)]
#[jsonapi(type = "articles")]
#[jsonapi_schema(name = "Blog Article")]
struct Spaced {
    #[jsonapi(id)]
    id: String,
}

#[derive(JsonApi, JsonApiSchema)]
#[jsonapi(type = "articles")]
#[jsonapi_schema(name = "")]
struct Empty {
    #[jsonapi(id)]
    id: String,
}

fn main() {}
