//! `/api/articles`: list, show, create, update and delete.

use axum::Extension;
use axum::body::Body;
use http::{Response, StatusCode};
use jsonapi_axum::{
    ApiErrorExt, BaseUrl, ClientIdPolicy, DocumentBuilder, JsonApi, JsonApiError, JsonApiQuery,
    JsonApiQueryValidated, JsonApiResponse, PageNumberParams, Query, TypeRegistry, with_status,
};
use jsonapi_core::{SortDir, SortKey, resource_self_links};
use laravel::container::Inject;
use laravel::model::{create, update};
use laravel::routing::Params;
use laravel::validation::{Validate, ValidationError};

use crate::models::{Article, Person};
use crate::resources::{ArticleResource, PersonResource};
use crate::respond::{invalid_input_to_json_api, json_api, json_api_error};

/// The Laravel validation rules for an article's attributes. They run after
/// `JsonApi<ArticleResource>` has parsed the document.
#[derive(Validate)]
struct ArticleAttributes {
    #[validate(required, max_length(255))]
    title: String,
}

/// The fields `GET /api/articles` sorts by (`sort=title`, `sort=-id`). Any
/// other `sort` field is a `400`.
#[derive(SortKey)]
enum ArticleSort {
    Id,
    Title,
}

/// `GET /api/articles`: one page of articles, filtered by `filter[title]` and
/// ordered by `sort`, with the authors in `included` when `include=author`.
/// `fields[articles]` and `fields[people]` trim the resources.
pub async fn index(
    page: PageNumberParams<10, 50>,
    JsonApiQuery(query): JsonApiQuery,
    registry: Inject<TypeRegistry>,
    Extension(BaseUrl(base)): Extension<BaseUrl>,
) -> laravel::Result<Response<Body>> {
    let query = JsonApiQueryValidated::<ArticleResource>::from_query(query, &registry)
        .map_err(json_api_error)?
        .query;
    query
        .check_filter_keys(&["title"])
        .map_err(|error| json_api_error(error.into()))?;
    let sort = query
        .sort_keys::<ArticleSort>()
        .map_err(|error| json_api_error(error.into()))?;
    let window = page.window();

    let mut articles = Article::query();
    for (field, dir) in sort {
        articles = articles.order_by(match (field, dir) {
            (ArticleSort::Id, SortDir::Asc) => Article::id.asc(),
            (ArticleSort::Id, SortDir::Desc) => Article::id.desc(),
            (ArticleSort::Title, SortDir::Asc) => Article::title.asc(),
            (ArticleSort::Title, SortDir::Desc) => Article::title.desc(),
        });
    }
    // Break ties, and order an unsorted request, by id so pages are stable.
    articles = articles.order_by(Article::id);
    if let Some(title) = query.filter_one("title") {
        articles = articles.filter(Article::title.eq(title.to_owned()));
    }
    if includes_author(&query) {
        articles = articles.with(Article::author);
    }
    let page_of_articles = articles
        .paginate(window.limit)
        .page(Some(window.number))
        .await?;

    let authors = loaded_authors(page_of_articles.items());
    let data = page_of_articles
        .items()
        .iter()
        .map(|article| with_self_link(article, &base))
        .collect();
    let document = DocumentBuilder::<ArticleResource, PersonResource>::new()
        .many(data)
        .include_many(authors)
        .links(page.links_with_base(&base, Some(page_of_articles.total())))
        .build();

    Ok(json_api(
        JsonApiResponse::new(document).fields(query.fields),
    ))
}

/// `GET /api/articles/{article}`. A missing article is a `JsonApiError` lifted
/// into `laravel::Error` by `json_api_error`, which keeps its 404 status for
/// Laravel's reporter; the error renderer in `app.rs` sends it back unchanged.
pub async fn show(
    Params(id): Params<String>,
    JsonApiQuery(query): JsonApiQuery,
    registry: Inject<TypeRegistry>,
    Extension(BaseUrl(base)): Extension<BaseUrl>,
) -> laravel::Result<Response<Body>> {
    let query = JsonApiQueryValidated::<ArticleResource>::from_query(query, &registry)
        .map_err(json_api_error)?
        .query;

    let mut articles =
        Article::query().filter(Article::id.eq(parse_id(&id).map_err(json_api_error)?));
    if includes_author(&query) {
        articles = articles.with(Article::author);
    }
    let article = articles
        .first()
        .await?
        .ok_or_else(|| json_api_error(not_found(&id)))?;

    let authors = loaded_authors(std::slice::from_ref(&article));
    let document = DocumentBuilder::<ArticleResource, PersonResource>::new()
        .data(with_self_link(&article, &base))
        .include_many(authors)
        .build();

    Ok(json_api(
        JsonApiResponse::new(document).fields(query.fields),
    ))
}

/// `POST /api/articles`. Responds `201` with a `Location` header.
pub async fn store(
    Extension(BaseUrl(base)): Extension<BaseUrl>,
    document: JsonApi<ArticleResource>,
) -> laravel::Result<Response<Body>> {
    document
        .check_client_id(ClientIdPolicy::Forbid)
        .map_err(json_api_error)?;
    let resource = document
        .0
        .into_single()
        .map_err(|error| json_api_error(error.into()))?;

    validate_attributes(&resource).await?;
    let author = find_author(&resource).await?;

    let article = create!(Article {
        title: resource.title,
        author: &author,
    })
    .await?;

    let created = with_self_link(&article, &base);
    let location = resource_self(&base, &article);
    Ok(json_api(
        JsonApiResponse::new(DocumentBuilder::single(created).build()).created(location),
    ))
}

/// `PATCH /api/articles/{article}`. Updates the title and responds `204`.
/// Changing the author isn't supported, so a document that carries `author`
/// gets a `403`.
pub async fn update(
    Params(id): Params<String>,
    document: JsonApi<ArticleResource>,
) -> laravel::Result<Response<Body>> {
    document.require_id(&id).map_err(json_api_error)?;
    let resource = document
        .0
        .into_single()
        .map_err(|error| json_api_error(error.into()))?;

    if resource.author.is_some() {
        return Err(json_api_error(JsonApiError::from_api_error(
            with_status(StatusCode::FORBIDDEN)
                .pointer("/data/relationships/author")
                .detail("an article's author can't be changed".to_owned()),
        )));
    }
    validate_attributes(&resource).await?;
    let mut article = Article::find(parse_id(&id).map_err(json_api_error)?)
        .await?
        .ok_or_else(|| json_api_error(not_found(&id)))?;
    update!(article {
        title: resource.title,
    })
    .await?;

    Ok(no_content())
}

/// `DELETE /api/articles/{article}`. Responds `204`.
pub async fn destroy(Params(id): Params<String>) -> laravel::Result<Response<Body>> {
    let article = Article::find(parse_id(&id).map_err(json_api_error)?)
        .await?
        .ok_or_else(|| json_api_error(not_found(&id)))?;
    article.delete().await?;

    Ok(no_content())
}

fn includes_author(query: &Query) -> bool {
    query.include.iter().any(|path| path == "author")
}

/// The eager-loaded authors of `articles`, for `included`. Empty when the
/// query didn't load them.
fn loaded_authors(articles: &[Article]) -> Vec<PersonResource> {
    articles
        .iter()
        .filter_map(|article| article.author.try_loaded())
        .map(PersonResource::from)
        .collect()
}

/// `base` is `APP_URL` plus `/api`, as set in `app.rs`.
fn with_self_link(article: &Article, base: &str) -> ArticleResource {
    let mut resource = ArticleResource::from(article);
    resource.links = Some(resource_self_links(
        base,
        "articles",
        &article.id.to_string(),
    ));
    resource
}

fn resource_self(base: &str, article: &Article) -> String {
    jsonapi_core::resource_self(base, "articles", &article.id.to_string())
}

/// Article ids are integers. Any other path segment can't name an article.
fn parse_id(id: &str) -> Result<i64, JsonApiError> {
    id.parse().map_err(|_| not_found(id))
}

fn not_found(id: &str) -> JsonApiError {
    JsonApiError::not_found(format!("no article has the id {id:?}"))
}

async fn validate_attributes(resource: &ArticleResource) -> laravel::Result<()> {
    let attributes = ArticleAttributes {
        title: resource.title.clone(),
    };
    match attributes.validate().await {
        Ok(()) => Ok(()),
        Err(ValidationError::Invalid(errors)) => Err(json_api_error(invalid_input_to_json_api::<
            ArticleResource,
        >(&errors))),
        Err(ValidationError::Failed(error)) => Err(error),
    }
}

/// The person that the `author` relationship names. A create must name one,
/// and it must exist. A missing linkage is a `422`, a linkage of the wrong
/// type is a `409`, and an id that names no person is a `404`.
async fn find_author(resource: &ArticleResource) -> laravel::Result<Person> {
    let fail = |status: StatusCode, pointer: &str, detail: &str| {
        json_api_error(JsonApiError::from_api_error(
            with_status(status)
                .pointer(pointer.to_owned())
                .detail(detail.to_owned()),
        ))
    };
    let missing = || {
        fail(
            StatusCode::UNPROCESSABLE_ENTITY,
            "/data/relationships/author/data",
            "an article needs an author",
        )
    };
    let author = resource.author.as_ref().ok_or_else(missing)?;
    let identifier = author.identifiers().first().ok_or_else(missing)?;
    if identifier.r#type != "people" {
        return Err(fail(
            StatusCode::CONFLICT,
            "/data/relationships/author/data/type",
            "an article's author must be of type \"people\"",
        ));
    }
    let no_such_person = || {
        fail(
            StatusCode::NOT_FOUND,
            "/data/relationships/author/data/id",
            "no person has this id",
        )
    };
    let id = author
        .first_id()
        .and_then(|id| id.parse::<i64>().ok())
        .ok_or_else(no_such_person)?;
    let author: Option<Person> = Person::find(id).await?;
    author.ok_or_else(no_such_person)
}

fn no_content() -> Response<Body> {
    let mut response = Response::new(Body::empty());
    *response.status_mut() = StatusCode::NO_CONTENT;
    response
}
