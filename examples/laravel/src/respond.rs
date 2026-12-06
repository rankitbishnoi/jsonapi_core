//! Glue between `jsonapi_axum` responses and errors and Laravel's.

use axum::body::Body;
use jsonapi_axum::{ApiErrorExt, JsonApiError, with_status};
use jsonapi_core::{FieldKind, ResourceObject};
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

/// Map Laravel validation errors to a JSON:API `422` document, one error per
/// message, each with a `source.pointer`.
///
/// The first dot segment of a key is looked up with `T::wire_member`, so the
/// pointer uses the member name that goes over the wire. A relationship gives
/// `/data/relationships/<wire>`. An attribute gives `/data/attributes/<wire>`,
/// and Laravel's dot notation for the rest (`address.city`) becomes further
/// pointer segments, each escaped as RFC 6901 requires (`~` to `~0`, `/` to
/// `~1`). A key `T` doesn't know keeps its own spelling as an
/// attribute path.
///
/// This is a prototype of a function a `jsonapi_laravel` adapter would own.
pub fn invalid_input_to_json_api<T: ResourceObject>(e: &InvalidInput) -> JsonApiError {
    let errors = e.errors().iter().flat_map(|(field, messages)| {
        let (first, rest) = field.split_once('.').unwrap_or((field.as_str(), ""));
        let pointer = match T::wire_member(first) {
            Some((FieldKind::Relationship, wire)) => {
                format!("/data/relationships/{}", escape_token(wire))
            }
            Some((FieldKind::Attribute, wire)) => {
                let mut pointer = format!("/data/attributes/{}", escape_token(wire));
                if !rest.is_empty() {
                    pointer.push('/');
                    pointer.push_str(&dotted_to_tokens(rest));
                }
                pointer
            }
            _ => format!("/data/attributes/{}", dotted_to_tokens(field)),
        };
        messages.iter().map(move |message| {
            with_status(http::StatusCode::UNPROCESSABLE_ENTITY)
                .pointer(pointer.clone())
                .detail(message.clone())
        })
    });
    JsonApiError::from_api_errors(errors)
}

/// Escape one JSON Pointer reference token (RFC 6901): `~` becomes `~0`, then
/// `/` becomes `~1`.
fn escape_token(token: &str) -> String {
    token.replace('~', "~0").replace('/', "~1")
}

/// Laravel's dot notation (`address.city`) as escaped pointer tokens joined
/// with `/`.
fn dotted_to_tokens(key: &str) -> String {
    key.split('.')
        .map(escape_token)
        .collect::<Vec<_>>()
        .join("/")
}

#[cfg(test)]
mod tests {
    use axum::response::IntoResponse;

    use super::*;
    use crate::resources::ArticleResource;

    /// A resource whose wire names differ from its Rust field names.
    #[derive(Debug, Clone, jsonapi_core::JsonApi)]
    #[jsonapi(type = "posts", case = "camelCase")]
    struct Fixture {
        #[jsonapi(id)]
        id: String,
        published_at: String,
        #[jsonapi(relationship, type = "people")]
        author: Option<jsonapi_core::Relationship<crate::resources::PersonResource>>,
    }

    async fn pointers(input: &InvalidInput) -> Vec<String> {
        pointers_for::<ArticleResource>(input).await
    }

    async fn pointers_for<T: ResourceObject>(input: &InvalidInput) -> Vec<String> {
        let response = invalid_input_to_json_api::<T>(input).into_response();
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

    #[tokio::test]
    async fn unknown_dotted_key_falls_back_to_a_nested_attribute_path() {
        let input = InvalidInput::new().with("nope.x", "bad");
        assert_eq!(
            pointers_for::<Fixture>(&input).await,
            ["/data/attributes/nope/x"]
        );
    }

    #[tokio::test]
    async fn invalid_input_uses_wire_names() {
        let input = InvalidInput::new()
            .with("published_at", "bad")
            .with("author", "required");
        assert_eq!(
            pointers_for::<Fixture>(&input).await,
            ["/data/attributes/publishedAt", "/data/relationships/author"]
        );
    }

    #[tokio::test]
    async fn pointer_tokens_are_escaped() {
        // RFC 6901: `~` becomes `~0` and `/` becomes `~1` in each token, so a
        // `/` inside a key does not split it into two tokens.
        let input = InvalidInput::new().with("address.a/b~c", "bad");
        assert_eq!(pointers(&input).await, ["/data/attributes/address/a~1b~0c"]);
        let input = InvalidInput::new().with("published_at.x/y", "bad");
        assert_eq!(
            pointers_for::<Fixture>(&input).await,
            ["/data/attributes/publishedAt/x~1y"]
        );
    }

    #[tokio::test]
    async fn nested_key_uses_the_wire_name_of_its_first_segment() {
        let input = InvalidInput::new().with("published_at.zone", "bad");
        assert_eq!(
            pointers_for::<Fixture>(&input).await,
            ["/data/attributes/publishedAt/zone"]
        );
    }
}
