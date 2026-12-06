//! The test application: the example's own wiring and an in-memory SQLite
//! database, migrated and seeded for each test.

use jsonapi_axum::JsonApiError;
use laravel::Application;
use serde_json::Value;

/// `APP_URL` for tests. Pagination and `self` links start with it.
pub const APP_URL: &str = "http://jsonapi.test";

/// The JSON:API media type.
pub const JSON_API: &str = "application/vnd.api+json";

/// A fresh application with its own migrated in-memory database, seeded by
/// `app::seeders::database`.
pub fn create() -> Application {
    app::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            ("APP_URL", APP_URL),
            ("DB_CONNECTION", "sqlite"),
            ("DATABASE_URL", "sqlite::memory:"),
        ])
        .refresh_database()
        .seed(app::seeders::database)
        .with_routing(|routing, _| {
            routing.api(test_routes);
        })
        .create()
}

/// Routes that only the tests need.
fn test_routes(route: &mut laravel::routing::Router) {
    // A handler that fails with a 5xx `JsonApiError`, to check that Laravel's
    // reporters still see server failures.
    route.get("/test/internal-error", async || -> laravel::Result<()> {
        Err(app::respond::json_api_error(JsonApiError::internal(
            "the test route failed",
        )))
    });
}

/// A create document for an article written by person `author`.
pub fn new_article(title: &str, author: &str) -> Value {
    serde_json::json!({
        "data": {
            "type": "articles",
            "attributes": { "title": title },
            "relationships": {
                "author": { "data": { "type": "people", "id": author } }
            }
        }
    })
}
