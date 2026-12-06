//! Glue between `jsonapi_axum` responses and errors and Laravel's.

use axum::body::Body;
use jsonapi_axum::{ApiErrorExt, JsonApiError, with_status};
use jsonapi_core::ResourceObject;
use laravel::validation::InvalidInput;

/// Turn any axum response, such as a `JsonApiResponse` or a `JsonApiError`,
/// into the `http::Response` that Laravel handlers and error renderers return.
///
/// Laravel has its own `IntoResponse` trait and implements it for
/// `http::Response<B>`, but not for axum's `IntoResponse` types. Converting
/// once here keeps the JSON:API status, headers and body exactly as
/// `jsonapi_axum` built them.
pub fn json_api(r: impl axum::response::IntoResponse) -> http::Response<Body> {
    r.into_response()
}

/// Lift a `JsonApiError` into a `laravel::Error` that carries the same status.
///
/// A bare `?` also converts a `JsonApiError`, but the result has no status of
/// its own, so Laravel's reporter treats it as a `500` and reports a 404 as a
/// server failure. With the status set here, Laravel reports only 5xx errors,
/// as it does for its own. Use it as `.map_err(json_api_error)?`. The error
/// renderer in `app.rs` still sends the JSON:API body.
pub fn json_api_error(error: JsonApiError) -> laravel::Error {
    laravel::Error::new(error.status(), error)
}

/// The base for resource `self` links: the `APP_URL` origin plus the `/api`
/// prefix that Laravel puts on the `api` routes.
///
/// Pagination links need the origin alone, because `links_with_base` appends
/// the request path, which already starts with `/api`.
pub fn api_base(base: &str) -> String {
    format!("{base}/api")
}

/// Map Laravel validation errors to a JSON:API `422` document, one error per
/// message, each with a `source.pointer`.
///
/// A key that names one of `T`'s relationships points at
/// `/data/relationships/<name>`. Any other key is an attribute path: Laravel's
/// dot notation (`address.city`) becomes `/data/attributes/address/city`.
///
/// This is a prototype of a function a `jsonapi_laravel` adapter would own.
pub fn invalid_input_to_json_api<T: ResourceObject>(e: &InvalidInput) -> JsonApiError {
    let relationships = T::type_info().relationships;
    let errors = e.errors().iter().flat_map(|(field, messages)| {
        let pointer = if relationships.iter().any(|(name, _)| name == field) {
            format!("/data/relationships/{field}")
        } else {
            format!("/data/attributes/{}", field.replace('.', "/"))
        };
        messages.iter().map(move |message| {
            with_status(http::StatusCode::UNPROCESSABLE_ENTITY)
                .pointer(pointer.clone())
                .detail(message.clone())
        })
    });
    JsonApiError::from_api_errors(errors)
}

#[cfg(test)]
mod tests {
    use axum::response::IntoResponse;

    use super::*;
    use crate::resources::ArticleResource;

    async fn pointers(input: &InvalidInput) -> Vec<String> {
        let response = invalid_input_to_json_api::<ArticleResource>(input).into_response();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("the body is readable");
        let body: serde_json::Value = serde_json::from_slice(&bytes).expect("the body is JSON");
        body["errors"]
            .as_array()
            .expect("errors is an array")
            .iter()
            .map(|e| {
                e["source"]["pointer"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned()
            })
            .collect()
    }

    #[tokio::test]
    async fn relationship_key_points_at_the_relationship() {
        let input = InvalidInput::new().with("author", "bad author");
        assert_eq!(pointers(&input).await, ["/data/relationships/author"]);
    }

    #[tokio::test]
    async fn dotted_attribute_key_becomes_a_nested_pointer() {
        let input = InvalidInput::new().with("address.city", "bad city");
        assert_eq!(pointers(&input).await, ["/data/attributes/address/city"]);
    }
}
