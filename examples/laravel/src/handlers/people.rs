//! `/api/people/{person}`.

use axum::Extension;
use axum::body::Body;
use http::Response;
use jsonapi_axum::{BaseUrl, DocumentBuilder, JsonApiError, JsonApiResponse};
use jsonapi_core::resource_self_links;
use laravel::routing::Params;

use crate::models::Person;
use crate::resources::PersonResource;
use crate::respond::{api_base, json_api, json_api_error};

/// `GET /api/people/{person}`.
pub async fn show(
    Params(id): Params<String>,
    Extension(BaseUrl(base)): Extension<BaseUrl>,
) -> laravel::Result<Response<Body>> {
    let not_found = || {
        json_api_error(JsonApiError::not_found(format!(
            "no person has the id {id:?}"
        )))
    };
    let key: i64 = id.parse().map_err(|_| not_found())?;
    let person = Person::find(key).await?.ok_or_else(not_found)?;

    let mut resource = PersonResource::from(&person);
    resource.links = Some(resource_self_links(
        &api_base(&base),
        "people",
        &resource.id,
    ));
    Ok(json_api(JsonApiResponse::new(
        DocumentBuilder::single(resource).build(),
    )))
}
