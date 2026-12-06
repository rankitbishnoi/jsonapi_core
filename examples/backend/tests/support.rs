//! Shared harness: an app over a fresh in-memory DB, optionally seeded.
//! Included via `#[path = "support.rs"] mod support;` in each test file.
#![allow(dead_code)]

use axum::Router;
use jsonapi_axum::testing::{IntoStatusCode, JsonApiTestResponse};
use jsonapi_showcase_backend::router::build_router;
use jsonapi_showcase_backend::state::AppState;

pub async fn app() -> Router {
    let state = AppState::in_memory().await.expect("state");
    build_router(state)
}

pub async fn seeded_app() -> Router {
    let state = AppState::in_memory().await.expect("state");
    jsonapi_showcase_backend::repo::seed::seed(&state.pool)
        .await
        .expect("seed");
    build_router(state)
}

/// Error assertions that check the HTTP status as well as the body.
///
/// `JsonApiTestResponse::assert_error` compares only `errors[0].status`, so a
/// response whose body says 400 but whose status line says otherwise would
/// pass it.
pub trait ErrorAssertExt: Sized {
    /// Assert the HTTP status and `errors[0].status` both equal `status`.
    fn assert_api_error(self, status: impl IntoStatusCode) -> Self;

    /// As [`assert_api_error`](Self::assert_api_error), and also assert
    /// `errors[0].source.parameter` equals `parameter`.
    fn assert_api_error_at(self, status: impl IntoStatusCode, parameter: &str) -> Self;
}

impl ErrorAssertExt for JsonApiTestResponse {
    fn assert_api_error(self, status: impl IntoStatusCode) -> Self {
        let status = status.into_status_code();
        self.assert_status(status).assert_error(status)
    }

    fn assert_api_error_at(self, status: impl IntoStatusCode, parameter: &str) -> Self {
        self.assert_api_error(status)
            .assert_error_parameter(parameter)
    }
}
