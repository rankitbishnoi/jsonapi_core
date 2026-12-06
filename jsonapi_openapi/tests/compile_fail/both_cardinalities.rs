use jsonapi_core::JsonApi;
use jsonapi_openapi::JsonApiSchema;

#[derive(JsonApi, JsonApiSchema)]
#[jsonapi(type = "articles")]
struct Bad {
    #[jsonapi(id)]
    id: String,
    #[jsonapi(relationship)]
    #[jsonapi_schema(to_one, to_many)]
    author: jsonapi_core::Relationship<jsonapi_core::Resource>,
}

fn main() {}
