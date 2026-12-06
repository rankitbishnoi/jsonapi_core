#[path = "support.rs"]
mod support;

use jsonapi_axum::testing::ConformanceCheck;
use serde_json::json;

#[tokio::test]
async fn showcase_is_conformant() {
    let app = support::seeded_app().await;

    ConformanceCheck::new(app)
        .collection("/articles")
        .resource("/articles/{id}", "art-01")
        .create_body(json!({
            "data": {
                "type": "articles",
                "attributes": { "title": "New Article", "body": "Some body text." },
                "relationships": {
                    "author": { "data": { "type": "authors", "id": "a1" } }
                }
            }
        }))
        .patch_body(json!({
            "data": {
                "type": "articles",
                "id": "art-01",
                "attributes": { "title": "Patched" }
            }
        }))
        .run()
        .await
        .assert_passed();
}
