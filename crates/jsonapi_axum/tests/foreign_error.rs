//! A `JsonApiError` carried through a foreign `Box<dyn Error + Send + Sync>`
//! (the shape a framework error type wraps) and converted back at the handler
//! still renders its original status and media type.

use std::error::Error;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use axum::routing::get;
use tower::ServiceExt;

use jsonapi_axum::JsonApiError;

fn inner() -> Result<(), Box<dyn Error + Send + Sync>> {
    Err(JsonApiError::not_found("x").into())
}

async fn handler() -> Result<(), JsonApiError> {
    inner().map_err(|e: Box<dyn Error + Send + Sync>| *e.downcast::<JsonApiError>().expect("ours"))
}

#[test]
fn boxed_error_converted_back_renders_original() {
    pollster::block_on(async {
        let app = Router::new().route("/", get(handler));
        let response = app
            .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(
            response
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok()),
            Some("application/vnd.api+json")
        );
    });
}
