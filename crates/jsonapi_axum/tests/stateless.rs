//! Apps with unit state (`Router<()>`): `BaseUrl` through `axum::Extension` and
//! include validation through `JsonApiQueryValidated::from_query` with a
//! registry from an extension.

use std::sync::Arc;

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use axum::routing::get;
use axum::{Extension, Router};
use tower::ServiceExt;

use jsonapi_axum::{
    BaseUrl, DocumentBuilder, JsonApiError, JsonApiQuery, JsonApiQueryValidated, JsonApiResponse,
    NormalizeErrorsLayer, PageNumberParams,
};
use jsonapi_core::{Links, Relationship, TypeRegistry, resource_self_links};
use serde_json::Value;

#[derive(Debug, Clone, jsonapi_core::JsonApi)]
#[jsonapi(type = "people")]
struct Person {
    #[jsonapi(id)]
    id: String,
    #[allow(dead_code)]
    name: String,
}

#[derive(Debug, Clone, jsonapi_core::JsonApi)]
#[jsonapi(type = "articles")]
struct Article {
    #[jsonapi(id)]
    id: String,
    title: String,
    #[jsonapi(relationship, type = "people")]
    #[allow(dead_code)]
    author: Relationship<Person>,
    #[jsonapi(links)]
    links: Option<Links>,
}

async fn fetch(app: Router, uri: &str) -> (StatusCode, Value) {
    let request = Request::builder().uri(uri).body(Body::empty()).unwrap();
    let response = app.oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

fn base() -> Extension<BaseUrl> {
    Extension(BaseUrl("https://api.example".into()))
}

#[test]
fn extension_base_url_builds_self_links() {
    pollster::block_on(async {
        async fn show(Extension(BaseUrl(base)): Extension<BaseUrl>) -> JsonApiResponse<Article> {
            let article = Article {
                id: "1".into(),
                title: "Hi".into(),
                author: Relationship::to_one_null(),
                links: Some(resource_self_links(&base, "articles", "1")),
            };
            JsonApiResponse::new(DocumentBuilder::single(article).build())
        }
        let app: Router = Router::new().route("/articles/1", get(show)).layer(base());
        let (status, json) = fetch(app, "/articles/1").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            json["data"]["links"]["self"],
            "https://api.example/articles/1"
        );
    });
}

#[test]
fn extension_base_url_feeds_pagination_links() {
    pollster::block_on(async {
        async fn list(
            Extension(BaseUrl(base)): Extension<BaseUrl>,
            page: PageNumberParams<5, 50>,
        ) -> axum::Json<Value> {
            let links = page.links_with_base(&base, Some(30));
            axum::Json(serde_json::to_value(&links).unwrap())
        }
        let app: Router = Router::new().route("/articles", get(list)).layer(base());
        let (status, json) = fetch(app, "/articles?page[number]=1&page[size]=5").await;
        assert_eq!(status, StatusCode::OK);
        let next = json["next"].as_str().expect("next link is a string");
        assert!(next.starts_with("https://api.example/articles?"), "{next}");
    });
}

async fn validated_list(
    Extension(reg): Extension<Arc<TypeRegistry>>,
    JsonApiQuery(q): JsonApiQuery,
) -> Result<StatusCode, JsonApiError> {
    JsonApiQueryValidated::<Article>::from_query(q, &reg)?;
    Ok(StatusCode::OK)
}

fn registry() -> Arc<TypeRegistry> {
    let mut registry = TypeRegistry::new();
    registry.register::<Article>().register::<Person>();
    Arc::new(registry)
}

#[test]
fn extension_registry_validates_includes() {
    pollster::block_on(async {
        let app = || {
            Router::new()
                .route("/articles", get(validated_list))
                .layer(Extension(registry()))
        };
        let (status, json) = fetch(app(), "/articles?include=bogus").await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(json["errors"][0]["source"]["parameter"], "include");
        assert!(
            json["errors"][0]["detail"]
                .as_str()
                .unwrap()
                .contains("bogus")
        );
        let (status, _) = fetch(app(), "/articles?include=author").await;
        assert_eq!(status, StatusCode::OK);
    });
}

#[test]
fn missing_extension_is_500_not_panic() {
    pollster::block_on(async {
        let app: Router = Router::new()
            .route("/articles", get(validated_list))
            .layer(NormalizeErrorsLayer::new());
        let (status, json) = fetch(app, "/articles?include=author").await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert!(json["errors"].is_array(), "{json}");
    });
}
