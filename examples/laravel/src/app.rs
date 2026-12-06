use axum::Extension;
use laravel::Application;
use laravel::foundation::ApplicationBuilder;
use laravel::http::layer;

use jsonapi_axum::{
    BaseUrl, IncludeLimitLayer, JsonApiError, JsonApiLayer, NormalizeErrorsLayer, TypeRegistry,
};

use crate::resources::{ArticleResource, PersonResource};
use crate::respond::json_api;
use crate::routes;

laravel::db::migrations!(fn migrations = "database/migrations");

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_migrations(migrations())
        .with_routing(|routing, _| {
            routing.api(routes::api);
        })
        .with_middleware(|middleware, config| {
            // `APP_URL` plus the `/api` prefix of the `api` routes: one value for
            // resource `self` links and pagination links.
            let base = BaseUrl(format!("{}/api", config.app.url.trim_end_matches('/')));
            // Outermost first. `NormalizeErrorsLayer` turns non-JSON:API error
            // responses from inside the group, such as a `Throttle` 429, into
            // JSON:API documents. Laravel renders a 405 or 413 outside the
            // group, so those stay Laravel JSON or HTML until
            // laravel/rust-framework PR #476 lands
            // (https://github.com/laravel/rust-framework/pull/476).
            middleware.api(|api| {
                api.append(layer(NormalizeErrorsLayer::new()))
                    .append(layer(JsonApiLayer::new()))
                    .append(layer(IncludeLimitLayer::new()))
                    .append(layer(Extension(base)));
            });
        })
        .with_errors(|errors, _| {
            // A `JsonApiError` already holds its status and body, so send it as
            // it is. Handlers lift it with `respond::json_api_error`, which
            // gives the `laravel::Error` the same status, so Laravel reports
            // only the 5xx ones.
            errors.render(|error: &JsonApiError, _request, _status| Some(json_api(error.clone())));
        })
        .with_services(|app| {
            let mut registry = TypeRegistry::new();
            registry
                .register::<ArticleResource>()
                .register::<PersonResource>();
            app.instance(registry);
        })
}

pub fn create() -> Application {
    configure().create()
}
