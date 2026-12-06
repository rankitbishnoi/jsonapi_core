use jsonapi_core::JsonApi;
use jsonapi_openapi::JsonApiSchema;

#[derive(JsonApi, JsonApiSchema)]
#[jsonapi(type = "orders")]
struct Order {
    #[jsonapi(id)]
    id: String,
    #[jsonapi_schema(value_type = String)]
    #[jsonapi_schema(value_type = u64)]
    tracking: String,
}

fn main() {}
