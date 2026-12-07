use jsonapi_core::JsonApi;
use jsonapi_openapi::JsonApiSchema;

#[derive(JsonApi, JsonApiSchema)]
#[jsonapi(type = "articles")]
#[jsonapi_schema(foo)]
struct Bad {
    #[jsonapi(id)]
    id: String,
}

fn main() {}
