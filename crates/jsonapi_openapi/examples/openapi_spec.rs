//! An OpenAPI 3.1 document for a small JSON:API service, printed as JSON.
//!
//! Three resources derive `JsonApi` and `JsonApiSchema`: an article with a
//! to-one `author` and a to-many `tags`, a person and a tag. The program
//! describes four operations with the crate's helpers:
//!
//! - `GET /articles`: a `CollectionDocument`, with the `include`, `fields`,
//!   `sort`, `filter` and `page` query parameters;
//! - `GET /articles/{id}`: a `SingleDocument`;
//! - `POST /articles`: a `SingleDocument` request body;
//! - every operation: a JSON:API error response (`ErrorDocument`).
//!
//! With the `atomic-ops` feature it also describes `POST /operations`, an
//! Atomic Operations endpoint.
//!
//! There is no server and no database: the program builds the spec and prints
//! it to stdout.
//!
//! Run:
//!
//! ```text
//! cargo run -p jsonapi_openapi --example openapi_spec
//! cargo run -p jsonapi_openapi --example openapi_spec --features atomic-ops
//! ```

use jsonapi_core::{JsonApi, Relationship, SortKey};
use jsonapi_openapi::utoipa::openapi::path::{
    HttpMethod, OperationBuilder, ParameterBuilder, ParameterIn, PathItem, PathsBuilder,
};
use jsonapi_openapi::utoipa::openapi::{
    ComponentsBuilder, InfoBuilder, ObjectBuilder, OpenApi, OpenApiBuilder, Required, Type,
};
use jsonapi_openapi::{
    CollectionDocument, ErrorDocument, JSON_API_MEDIA_TYPE, JsonApiSchema, SingleDocument,
    error_response, json_api_request_body, json_api_response, params, register, schema_ref,
};

#[derive(Debug, Clone, JsonApi, JsonApiSchema)]
#[jsonapi(type = "people")]
struct Person {
    #[jsonapi(id)]
    id: String,
    name: String,
}

#[derive(Debug, Clone, JsonApi, JsonApiSchema)]
#[jsonapi(type = "tags")]
struct Tag {
    #[jsonapi(id)]
    id: String,
    label: String,
}

#[derive(Debug, Clone, JsonApi, JsonApiSchema)]
#[jsonapi(type = "articles", case = "camelCase")]
struct Article {
    #[jsonapi(id)]
    id: String,
    title: String,
    // `Option` attributes are nullable in the schema.
    published_at: Option<String>,
    #[jsonapi(relationship)]
    #[jsonapi_schema(to_one)]
    author: Relationship<Person>,
    #[jsonapi(relationship)]
    #[jsonapi_schema(to_many)]
    tags: Vec<Relationship<Tag>>,
}

/// The fields a client may sort articles by. `params::sort` lists each key
/// ascending and descending (`title`, `-title`, ...).
#[derive(SortKey)]
enum ArticleSort {
    Title,
    PublishedAt,
}

/// `GET /articles`: a paginated, filterable, sortable collection.
fn list_articles() -> jsonapi_openapi::utoipa::openapi::path::Operation {
    OperationBuilder::new()
        .operation_id(Some("listArticles"))
        .summary(Some("List articles"))
        .parameter(params::include())
        .parameter(params::fields::<Article>())
        .parameter(params::fields::<Person>())
        .parameter(params::sort::<ArticleSort>())
        .parameter(params::filter("author"))
        // `page[number]` and `page[size]`: default size 20, clamped to 1..=100.
        .parameters(Some(params::page_number(20, 100)))
        .response(
            "200",
            json_api_response("The articles", schema_ref::<CollectionDocument<Article>>()),
        )
        .response("400", error_response("Invalid query parameter"))
        .build()
}

/// `GET /articles/{id}`: one article.
fn get_article() -> jsonapi_openapi::utoipa::openapi::path::Operation {
    let id = ParameterBuilder::new()
        .name("id")
        .parameter_in(ParameterIn::Path)
        .required(Required::True)
        .schema(Some(ObjectBuilder::new().schema_type(Type::String).build()))
        .build();
    OperationBuilder::new()
        .operation_id(Some("getArticle"))
        .summary(Some("Fetch an article"))
        .parameter(id)
        .parameter(params::include())
        .parameter(params::fields::<Article>())
        .response(
            "200",
            json_api_response("The article", schema_ref::<SingleDocument<Article>>()),
        )
        .response("404", error_response("No such article"))
        .build()
}

/// `POST /articles`: create an article from a JSON:API request body.
fn create_article() -> jsonapi_openapi::utoipa::openapi::path::Operation {
    OperationBuilder::new()
        .operation_id(Some("createArticle"))
        .summary(Some("Create an article"))
        .request_body(Some(json_api_request_body(schema_ref::<
            SingleDocument<Article>,
        >())))
        .response(
            "201",
            json_api_response("Created", schema_ref::<SingleDocument<Article>>()),
        )
        .response("409", error_response("Type or id conflict"))
        .response("415", error_response("Unsupported media type"))
        .response("422", error_response("Invalid attributes"))
        .build()
}

/// `POST /operations`: an Atomic Operations endpoint (feature `atomic-ops`).
#[cfg(feature = "atomic-ops")]
fn atomic_operations(
    paths: PathsBuilder,
    components: ComponentsBuilder,
) -> (PathsBuilder, ComponentsBuilder) {
    let operations = OperationBuilder::new()
        .operation_id(Some("atomicOperations"))
        .summary(Some("Apply Atomic Operations"))
        .request_body(Some(jsonapi_openapi::atomic_request_body()))
        .response(
            "200",
            jsonapi_openapi::atomic_response("Operations applied"),
        )
        .response("400", error_response("Invalid operation"))
        .build();
    let paths = paths.path("/operations", PathItem::new(HttpMethod::Post, operations));
    let components = register::<jsonapi_openapi::AtomicRequestDocument>(components);
    let components = register::<jsonapi_openapi::AtomicResponseDocument>(components);
    (paths, components)
}

fn build_spec() -> OpenApi {
    let articles = PathItem::new(HttpMethod::Get, list_articles());
    let mut articles_with_post = articles.clone();
    articles_with_post.post = Some(create_article());

    let paths = PathsBuilder::new()
        .path("/articles", articles_with_post)
        .path(
            "/articles/{id}",
            PathItem::new(HttpMethod::Get, get_article()),
        );

    // `register` inserts a schema and every schema it references, so the
    // `$ref` targets (`Article`, `JsonApiResource`, ...) are present. A
    // relationship is described by its linkage, so the related resources are
    // registered on their own for clients that request them with `include`.
    let mut components = ComponentsBuilder::new();
    components = register::<CollectionDocument<Article>>(components);
    components = register::<SingleDocument<Article>>(components);
    components = register::<Person>(components);
    components = register::<Tag>(components);
    components = register::<ErrorDocument>(components);

    #[cfg(feature = "atomic-ops")]
    let (paths, components) = atomic_operations(paths, components);

    OpenApiBuilder::new()
        .info(
            InfoBuilder::new()
                .title("Blog API")
                .version("1.0.0")
                .build(),
        )
        .paths(paths.build())
        .components(Some(components.build()))
        .build()
}

fn main() {
    let spec = build_spec();
    let json = serde_json::to_value(&spec).expect("the spec serializes to JSON");

    // The document carries what a client generator needs; fail loudly if a
    // helper ever stops producing it.
    let schemas = &json["components"]["schemas"];
    for name in [
        "Article",
        "Person",
        "Tag",
        "ArticleDocument",
        "ArticleCollectionDocument",
        "JsonApiResource",
        "JsonApiErrorDocument",
    ] {
        assert!(schemas[name].is_object(), "missing component {name}");
    }
    let list = &json["paths"]["/articles"]["get"];
    assert!(list["responses"]["200"]["content"][JSON_API_MEDIA_TYPE].is_object());
    let parameters: Vec<&str> = list["parameters"]
        .as_array()
        .expect("list has parameters")
        .iter()
        .filter_map(|p| p["name"].as_str())
        .collect();
    for name in [
        "include",
        "fields[articles]",
        "sort",
        "filter[author]",
        "page[number]",
        "page[size]",
    ] {
        assert!(parameters.contains(&name), "missing parameter {name}");
    }
    assert!(
        json["paths"]["/articles"]["post"]["requestBody"]["content"][JSON_API_MEDIA_TYPE]
            .is_object()
    );
    #[cfg(feature = "atomic-ops")]
    assert!(
        json["paths"]["/operations"]["post"]["responses"]["200"]["content"]
            [jsonapi_openapi::ATOMIC_MEDIA_TYPE]
            .is_object()
    );

    println!(
        "{}",
        serde_json::to_string_pretty(&json).expect("the spec prints")
    );
}
