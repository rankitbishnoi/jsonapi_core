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
            let base = BaseUrl(config.app.url.trim_end_matches('/').to_owned());
            // Outermost first. `NormalizeErrorsLayer` turns non-JSON:API error
            // responses from inside the group, such as a `Throttle` 429, into
            // JSON:API documents. Laravel renders a 405 or 413 outside the
            // group, so those stay Laravel JSON or HTML until
            // laravel/rust-framework#465.
            middleware.api(|api| {
                api.append(layer(NormalizeErrorsLayer::new()))
                    .append(layer(JsonApiLayer::new()))
                    .append(layer(IncludeLimitLayer::new()))
                    .append(layer(Extension(base)));
            });
        })
        .with_errors(|errors, _| {
            // A `JsonApiError` already holds its status and body, so send it as
            // it is. Laravel sets statuses per error type (`errors.status`),
            // not per value, so it would report every `JsonApiError`, a 404
            // included, as a 500 failure. Don't report them; log 5xx here.
            errors.dont_report::<JsonApiError>().render(
                |error: &JsonApiError, _request, _status| {
                    if error.status().is_server_error() {
                        tracing::error!(status = %error.status(), "{error}");
                    }
                    Some(json_api(error.clone()))
                },
            );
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
