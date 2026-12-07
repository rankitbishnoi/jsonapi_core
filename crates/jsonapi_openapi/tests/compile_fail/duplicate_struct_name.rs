use jsonapi_core::JsonApi;
use jsonapi_openapi::JsonApiSchema;

#[derive(JsonApi, JsonApiSchema)]
#[jsonapi(type = "users")]
#[jsonapi_schema(name = "AdminUser")]
#[jsonapi_schema(name = "OtherUser")]
struct User {
    #[jsonapi(id)]
    id: String,
}

fn main() {}
