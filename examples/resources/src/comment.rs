use jsonapi_core::Relationship;

use crate::article::ArticleResource;
use crate::author::AuthorResource;

#[derive(Debug, Clone, jsonapi_core::JsonApi)]
#[cfg_attr(feature = "openapi", derive(jsonapi_openapi::JsonApiSchema))]
#[jsonapi(type = "comments", case = "camelCase")]
pub struct CommentResource {
    #[jsonapi(id)]
    pub id: String,
    pub body: String,
    pub created_at: String,
    #[jsonapi(relationship)]
    #[cfg_attr(feature = "openapi", jsonapi_schema(to_one))]
    pub author: Relationship<AuthorResource>,
    #[jsonapi(relationship)]
    #[cfg_attr(feature = "openapi", jsonapi_schema(to_one))]
    pub article: Relationship<ArticleResource>,
}
