use jsonapi_openapi::JsonApiSchema;

// JsonApiSchema only, so the snapshot holds this crate's message and not the
// list of keys jsonapi_core's own derive accepts.
#[derive(JsonApiSchema)]
struct Bad {
    #[jsonapi(id)]
    id: String,
    #[jsonapi(colour = "red")]
    title: String,
}

fn main() {}
