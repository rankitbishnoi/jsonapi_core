#[derive(Debug, Clone, jsonapi_core::JsonApi)]
#[cfg_attr(feature = "openapi", derive(jsonapi_openapi::JsonApiSchema))]
#[jsonapi(type = "tags")]
pub struct TagResource {
    #[jsonapi(id)]
    pub id: String,
    pub name: String,
}
