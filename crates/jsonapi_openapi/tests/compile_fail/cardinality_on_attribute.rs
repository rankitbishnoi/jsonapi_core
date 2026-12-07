use jsonapi_core::JsonApi;
use jsonapi_openapi::JsonApiSchema;

#[derive(JsonApi, JsonApiSchema)]
#[jsonapi(type = "articles")]
struct Bad {
    #[jsonapi(id)]
    id: String,
    #[jsonapi_schema(to_one)]
    title: String,
}

fn main() {}
