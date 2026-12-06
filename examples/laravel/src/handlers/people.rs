//! `/api/people/{person}`.

use axum::Extension;
use axum::body::Body;
use http::Response;
use jsonapi_axum::{
    BaseUrl, DocumentBuilder, JsonApiError, JsonApiQuery, JsonApiQueryValidated, JsonApiResponse,
    TypeRegistry,
};
use jsonapi_core::resource_self_links;
use laravel::container::Inject;
use laravel::routing::Params;

use crate::models::Person;
use crate::resources::PersonResource;
use crate::respond::{json_api, json_api_error};

/// `GET /api/people/{person}`. `fields[people]` trims the resource. A person
/// has no relationships, so any `include` is a `400`, as is an unknown query
/// parameter.
pub async fn show(
    Params(id): Params<String>,
    JsonApiQuery(query): JsonApiQuery,
    registry: Inject<TypeRegistry>,
    Extension(BaseUrl(base)): Extension<BaseUrl>,
) -> laravel::Result<Response<Body>> {
    let query = JsonApiQueryValidated::<PersonResource>::from_query(query, &registry)
        .map_err(json_api_error)?
        .query;

    let not_found = || {
        json_api_error(JsonApiError::not_found(format!(
            "no person has the id {id:?}"
        )))
    };
    let key: i64 = id.parse().map_err(|_| not_found())?;
    let person = Person::find(key).await?.ok_or_else(not_found)?;

    let mut resource = PersonResource::from(&person);
    resource.links = Some(resource_self_links(&base, "people", &resource.id));
    Ok(json_api(
        JsonApiResponse::new(DocumentBuilder::single(resource).build()).fields(query.fields),
    ))
}
