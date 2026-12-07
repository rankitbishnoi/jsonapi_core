use jsonapi_openapi::JsonApiSchema;

#[derive(JsonApiSchema)]
struct G<T> {
    id: String,
    value: T,
}

fn main() {}
