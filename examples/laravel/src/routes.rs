use laravel::prelude::*;

use crate::handlers::{articles, people};

pub fn api(route: &mut Router) {
    route.get("/articles", articles::index);
    route.post("/articles", articles::store);
    route.get("/articles/{article}", articles::show);
    route.patch("/articles/{article}", articles::update);
    route.delete("/articles/{article}", articles::destroy);
    route.get("/people/{person}", people::show);

    // Without a fallback, an unknown `/api` path never reaches the `api`
    // group, so its middleware can't turn Laravel's 404 into JSON:API.
    route.fallback(async || crate::respond::json_api(jsonapi_axum::not_found().await));
}
