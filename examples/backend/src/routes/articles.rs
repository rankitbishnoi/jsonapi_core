//! Handlers for the `/articles` resource.
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use jsonapi_axum::{
    ApiErrorExt, CURSOR_PAGINATION_PROFILE, ClientIdPolicy, CursorParams, DocumentBuilder, JsonApi,
    JsonApiError, JsonApiQueryValidated, JsonApiResponse, JsonApiValidated, NegotiatedMediaType,
    OffsetParams, PageNumberParams, SqlxResultExt, resolve_includes, with_status,
};
use jsonapi_core::{
    Field, JsonApiMediaType, Link, Query, Resource, SortDir, SortKey, resource_self,
};
use sqlx::SqlitePool;

use crate::domain::{Article, ArticlePatch, NewArticle};
use crate::repo::article_repo::{self, ArticleQuery, ArticleSort};
use crate::repo::{comment_repo, tag_repo};
use crate::resource::conv::article_resource_from_parts;
use crate::resource::{ArticlePatchResource, ArticleResource, NewArticleResource};
use crate::state::AppState;
use crate::util::{mint_id, now};

/// Sortable fields for `GET /articles`.
#[derive(SortKey)]
pub(crate) enum ArticleSortField {
    #[sort(alias = "created_at")]
    CreatedAt,
    Title,
}

/// Map the typed sort keys onto the repo's whitelisted [`ArticleSort`],
/// defaulting to `createdAt` ascending when none were requested.
fn article_sorts(keys: Vec<(ArticleSortField, SortDir)>) -> Vec<ArticleSort> {
    if keys.is_empty() {
        return vec![ArticleSort::CreatedAt(SortDir::Asc)];
    }
    keys.into_iter()
        .map(|(field, dir)| match field {
            ArticleSortField::CreatedAt => ArticleSort::CreatedAt(dir),
            ArticleSortField::Title => ArticleSort::Title(dir),
        })
        .collect()
}

/// Reject `sort` on a route whose order is fixed by its pagination strategy.
fn reject_sort(query: &Query) -> Result<(), JsonApiError> {
    if query.sort.is_empty() {
        return Ok(());
    }
    Err(JsonApiError::from_api_error(
        with_status(StatusCode::BAD_REQUEST)
            .parameter("sort")
            .detail("this endpoint has a fixed order and does not support `sort`"),
    ))
}

/// Convert a page-window bound to the `i64` SQLite binds. A huge
/// `page[number]` saturates the offset at `u64::MAX`, and an `as` cast would
/// wrap it to a negative `OFFSET` that SQLite reads as 0, serving the first
/// page. Answer 400 at `parameter` instead.
fn sql_bound(value: u64, parameter: &str) -> Result<i64, JsonApiError> {
    i64::try_from(value).map_err(|_| {
        JsonApiError::from_api_error(
            with_status(StatusCode::BAD_REQUEST)
                .parameter(parameter)
                .detail(format!("`{parameter}` is too large")),
        )
    })
}

/// Build article primaries carrying their full tag and comment linkage, so
/// `include=tags` and `include=comments` have ids to follow.
async fn article_resources(
    pool: &SqlitePool,
    rows: Vec<Article>,
) -> Result<Vec<ArticleResource>, JsonApiError> {
    let ids: Vec<String> = rows.iter().map(|a| a.id.clone()).collect();
    let mut tags = tag_repo::ids_for_articles(pool, &ids).await?;
    let mut comments = comment_repo::ids_for_articles(pool, &ids).await?;
    Ok(rows
        .into_iter()
        .map(|a| {
            let tag_ids = tags.remove(&a.id).unwrap_or_default();
            let comment_ids = comments.remove(&a.id).unwrap_or_default();
            article_resource_from_parts(a, &tag_ids, &comment_ids)
        })
        .collect())
}

/// Resolve the request's `include` paths against `primaries`. Empty when
/// nothing was requested, so the document carries no `included` member.
async fn resolve_article_includes(
    state: &AppState,
    primaries: &[ArticleResource],
    include: &[String],
) -> Result<Vec<Resource>, JsonApiError> {
    if include.is_empty() {
        return Ok(Vec::new());
    }
    let primaries = primaries
        .iter()
        .map(Resource::from_typed)
        .collect::<Result<Vec<_>, _>>()?;
    let paths: Vec<&str> = include.iter().map(String::as_str).collect();
    resolve_includes(&primaries, &paths, &*state.includes).await
}

pub async fn list(
    State(state): State<AppState>,
    JsonApiQueryValidated { query, .. }: JsonApiQueryValidated<ArticleResource>,
    page: PageNumberParams<5, 50>,
) -> Result<impl IntoResponse, JsonApiError> {
    let w = page.window();

    query.check_filter_keys(&["author"])?;
    let sort = article_sorts(query.sort_keys::<ArticleSortField>()?);
    let author_id = query.filter_one("author").map(str::to_owned);

    let opts = ArticleQuery {
        limit: sql_bound(w.limit, "page[size]")?,
        offset: sql_bound(w.offset, "page[number]")?,
        sort,
        author_id: author_id.clone(),
    };

    let rows = article_repo::list(&state.pool, &opts).await?;
    let total = article_repo::count(&state.pool, author_id.as_deref()).await?;

    let resources = article_resources(&state.pool, rows).await?;
    let included = resolve_article_includes(&state, &resources, &query.include).await?;

    let l = page.links_with_base(&state.base_url.0, Some(total as u64));

    Ok(JsonApiResponse::new(
        DocumentBuilder::collection(resources)
            .links(l)
            .include_many(included)
            .build(),
    )
    .fields(query.fields))
}

pub async fn list_offset(
    State(state): State<AppState>,
    JsonApiQueryValidated { query, .. }: JsonApiQueryValidated<ArticleResource>,
    page: OffsetParams<5, 50>,
) -> Result<impl IntoResponse, JsonApiError> {
    reject_sort(&query)?;
    let w = page.window();

    let opts = ArticleQuery {
        limit: sql_bound(w.limit, "page[limit]")?,
        offset: sql_bound(w.offset, "page[offset]")?,
        sort: vec![ArticleSort::CreatedAt(SortDir::Asc)],
        author_id: None,
    };

    let rows = article_repo::list(&state.pool, &opts).await?;
    let total = article_repo::count(&state.pool, None).await?;

    let resources = article_resources(&state.pool, rows).await?;
    let included = resolve_article_includes(&state, &resources, &query.include).await?;

    let l = page.links_with_base(&state.base_url.0, Some(total as u64));

    Ok(JsonApiResponse::new(
        DocumentBuilder::collection(resources)
            .links(l)
            .include_many(included)
            .build(),
    )
    .fields(query.fields))
}

pub async fn list_cursor(
    State(state): State<AppState>,
    JsonApiQueryValidated { query, .. }: JsonApiQueryValidated<ArticleResource>,
    cursor: CursorParams<5, 50>,
) -> Result<impl IntoResponse, JsonApiError> {
    reject_sort(&query)?;
    let size = cursor.size();

    let rows =
        article_repo::list_after(&state.pool, cursor.page().after.as_deref(), size as i64).await?;

    // Only advertise a `next` link when a full page came back; a short page is
    // the end of the dataset.
    let next_cursor = if rows.len() as u64 == size {
        rows.last().map(|a| a.id.clone())
    } else {
        None
    };

    let resources = article_resources(&state.pool, rows).await?;
    let included = resolve_article_includes(&state, &resources, &query.include).await?;

    let l = cursor.links_with_base(&state.base_url.0, next_cursor, None);

    let media_type = JsonApiMediaType::with_profile([CURSOR_PAGINATION_PROFILE]);

    Ok(JsonApiResponse::new(
        DocumentBuilder::collection(resources)
            .links(l)
            .include_many(included)
            .build(),
    )
    .media_type(media_type)
    .fields(query.fields))
}

pub async fn get(
    State(state): State<AppState>,
    Path(id): Path<String>,
    NegotiatedMediaType(media): NegotiatedMediaType,
    JsonApiQueryValidated { query, .. }: JsonApiQueryValidated<ArticleResource>,
) -> Result<impl IntoResponse, JsonApiError> {
    let article = article_repo::get(&state.pool, &id).await?;
    let self_link = resource_self(&state.base_url.0, "articles", &article.id);

    let tag_ids = tag_repo::ids_for_article(&state.pool, &article.id).await?;
    let comment_ids = comment_repo::ids_for_article(&state.pool, &article.id).await?;

    let resource = article_resource_from_parts(article, &tag_ids, &comment_ids);
    let included =
        resolve_article_includes(&state, std::slice::from_ref(&resource), &query.include).await?;

    Ok(JsonApiResponse::new(
        DocumentBuilder::single(resource)
            .link("self", Link::String(self_link))
            .include_many(included)
            .build(),
    )
    // Echo only the negotiated profiles: the advertised atomic `ext` belongs
    // to `/operations`, and this is not an atomic document.
    .media_type(JsonApiMediaType::with_profile(media.profile))
    .fields(query.fields))
}

pub async fn create(
    State(state): State<AppState>,
    document: JsonApiValidated<NewArticleResource>,
) -> Result<impl IntoResponse, JsonApiError> {
    // Server assigns id when the client omits it; accept a client-supplied one.
    document.check_client_id(ClientIdPolicy::Assign)?;

    // Field validation already ran in the extractor (aggregated 422).
    let new_res = document.into_inner().into_single()?;

    // The linkage must name an author; `first_id` alone would accept any type.
    if let Some(rid) = new_res
        .author
        .identifiers()
        .iter()
        .find(|rid| rid.r#type != "authors")
    {
        return Err(JsonApiError::from_api_error(
            with_status(StatusCode::CONFLICT)
                .pointer("/data/relationships/author/data/type")
                .detail(format!(
                    "relationship linkage type \"{}\" does not match the expected type \"authors\"",
                    rid.r#type
                )),
        ));
    }

    let author_id = new_res
        .author
        .first_id()
        .ok_or_else(|| {
            JsonApiError::from_api_error(
                with_status(StatusCode::UNPROCESSABLE_ENTITY)
                    .pointer("/data/relationships/author/data/id")
                    .detail("author relationship is required"),
            )
        })?
        .to_owned();

    let id = new_res.id.unwrap_or_else(mint_id);
    let ts = now();

    let new_article = NewArticle {
        id: Some(id.clone()),
        title: new_res.title,
        body: new_res.body,
        author_id,
    };

    // An unknown author fails the foreign key: answer 404, not the default 409.
    let article = article_repo::create(&state.pool, &new_article, &id, &ts)
        .await
        .fk_as_not_found()?;
    let resource = article_resource_from_parts(article, &[], &[]);
    let self_link = resource_self(&state.base_url.0, "articles", &id);

    Ok(JsonApiResponse::new(
        DocumentBuilder::single(resource)
            .link("self", Link::String(self_link.clone()))
            .build(),
    )
    .created(self_link))
}

/// Apply `POST /articles`' field rules to a partial update. `Field<T>` has no
/// validator impl, so the rules of [`NewArticleResource`] are repeated here:
/// a title that is sent must be 1..=200 chars, a body that is sent must not be
/// empty, and neither may be `null` (both columns are required). Errors are
/// aggregated and point at `/data/attributes/<field>`.
pub(crate) fn check_patch_fields(
    title: &Field<String>,
    body: &Field<String>,
) -> Result<(), JsonApiError> {
    let mut errors = Vec::new();
    let title_ok = match title {
        Field::Absent => true,
        Field::Null => false,
        Field::Set(t) => (1..=200).contains(&t.chars().count()),
    };
    if !title_ok {
        errors.push(
            with_status(StatusCode::UNPROCESSABLE_ENTITY)
                .code("length")
                .pointer("/data/attributes/title")
                .detail("title must be 1..=200 chars"),
        );
    }
    let body_ok = match body {
        Field::Absent => true,
        Field::Null => false,
        Field::Set(b) => !b.is_empty(),
    };
    if !body_ok {
        errors.push(
            with_status(StatusCode::UNPROCESSABLE_ENTITY)
                .code("length")
                .pointer("/data/attributes/body")
                .detail("body must not be empty"),
        );
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(JsonApiError::from_api_errors(errors))
    }
}

pub async fn patch(
    State(state): State<AppState>,
    Path(id): Path<String>,
    document: JsonApi<ArticlePatchResource>,
) -> Result<impl IntoResponse, JsonApiError> {
    document.require_id(&id)?;

    let patch_res = document.0.into_single()?;

    // Verify the article exists before validating, so a missing article is a
    // 404 whatever the body holds, as on GET.
    article_repo::get(&state.pool, &id).await?;

    check_patch_fields(&patch_res.title, &patch_res.body)?;

    let patch = ArticlePatch {
        title: patch_res.title,
        body: patch_res.body,
    };

    let ts = now();
    let article = article_repo::patch(&state.pool, &id, &patch, &ts).await?;
    let tag_ids = tag_repo::ids_for_article(&state.pool, &article.id).await?;
    let comment_ids = comment_repo::ids_for_article(&state.pool, &article.id).await?;
    let resource = article_resource_from_parts(article, &tag_ids, &comment_ids);
    let self_link = resource_self(&state.base_url.0, "articles", &id);

    Ok(JsonApiResponse::new(
        DocumentBuilder::single(resource)
            .link("self", Link::String(self_link))
            .build(),
    ))
}

pub async fn delete(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, JsonApiError> {
    let deleted = article_repo::delete(&state.pool, &id).await?;
    if deleted {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(JsonApiError::from_api_error(
            with_status(StatusCode::NOT_FOUND).detail(format!("article `{id}` does not exist")),
        ))
    }
}
