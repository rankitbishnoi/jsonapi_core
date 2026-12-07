//! Acceptance: a service layer returns `anyhow::Result` and the handler returns
//! `Result<_, JsonApiError>`. A `JsonApiError` raised inside the service keeps
//! its status and JSON:API body through the `anyhow` hop; any other error is a
//! `500`.

use axum::Router;
use axum::http::StatusCode;
use axum::routing::get;

use jsonapi_axum::testing::{RouterTestExt, TestRequest};
use jsonapi_axum::{JsonApiError, JsonApiLayer};

async fn missing_article() -> anyhow::Result<()> {
    Err(JsonApiError::not_found("no such article"))?;
    Ok(())
}

async fn broken_service() -> anyhow::Result<()> {
    anyhow::bail!("boom")
}

async fn show_missing() -> Result<(), JsonApiError> {
    missing_article().await?;
    Ok(())
}

async fn show_broken() -> Result<(), JsonApiError> {
    broken_service().await?;
    Ok(())
}

fn app() -> Router {
    Router::new()
        .route("/missing", get(show_missing))
        .route("/broken", get(show_broken))
        .layer(JsonApiLayer::new())
}

#[test]
fn service_layer_anyhow_error_keeps_json_api_status() {
    pollster::block_on(async {
        let response = app()
            .send(TestRequest::get("/missing").accept_json_api().build())
            .await
            .assert_status(StatusCode::NOT_FOUND)
            .assert_error_count(1);
        assert_eq!(response.errors()[0]["status"], "404");
    });
}

#[test]
fn plain_anyhow_error_is_500() {
    pollster::block_on(async {
        app()
            .send(TestRequest::get("/broken").accept_json_api().build())
            .await
            .assert_status(StatusCode::INTERNAL_SERVER_ERROR)
            .assert_error(500);
    });
}
