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
    JsonApiMediaType, Link, Resource, SortDir as CoreSortDir, SortKey, resource_self,
};

use crate::domain::{ArticlePatch, NewArticle};
use crate::include_resolver::DbIncludeResolver;
use crate::repo::article_repo::{self, ArticleQuery, ArticleSort, SortDir};
use crate::repo::{comment_repo, tag_repo};
use crate::resource::conv::article_resource_from_parts;
use crate::resource::{ArticlePatchResource, ArticleResource, NewArticleResource};
use crate::state::AppState;
use crate::util::{mint_id, now};

/// Sortable fields for `GET /articles`.
#[derive(SortKey)]
enum ArticleSortField {
    #[sort(alias = "created_at")]
    CreatedAt,
    Title,
}

/// Map the typed sort keys onto the repo's whitelisted [`ArticleSort`],
/// defaulting to `createdAt` ascending when none were requested.
fn article_sorts(keys: Vec<(ArticleSortField, CoreSortDir)>) -> Vec<ArticleSort> {
    if keys.is_empty() {
        return vec![ArticleSort::CreatedAt(SortDir::Asc)];
    }
    keys.into_iter()
        .map(|(field, dir)| {
            let dir = match dir {
                CoreSortDir::Asc => SortDir::Asc,
                CoreSortDir::Desc => SortDir::Desc,
            };
            match field {
                ArticleSortField::CreatedAt => ArticleSort::CreatedAt(dir),
                ArticleSortField::Title => ArticleSort::Title(dir),
            }
        })
        .collect()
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
        limit: w.limit as i64,
        offset: w.offset as i64,
        sort,
        author_id: author_id.clone(),
    };

    let rows = article_repo::list(&state.pool, &opts).await?;
    let total = article_repo::count(&state.pool, author_id.as_deref()).await?;

    let resources: Vec<ArticleResource> = rows
        .into_iter()
        .map(|a| article_resource_from_parts(a, &[], &[]))
        .collect();

    let l = page.links_with_base(&state.base_url.0, Some(total as u64));

    Ok(
        JsonApiResponse::new(DocumentBuilder::collection(resources).links(l).build())
            .fields(query.fields),
    )
}

pub async fn list_offset(
    State(state): State<AppState>,
    page: OffsetParams<5, 50>,
) -> Result<impl IntoResponse, JsonApiError> {
    let w = page.window();

    let opts = ArticleQuery {
        limit: w.limit as i64,
        offset: w.offset as i64,
        sort: vec![ArticleSort::CreatedAt(SortDir::Asc)],
        author_id: None,
    };

    let rows = article_repo::list(&state.pool, &opts).await?;
    let total = article_repo::count(&state.pool, None).await?;

    let resources: Vec<ArticleResource> = rows
        .into_iter()
        .map(|a| article_resource_from_parts(a, &[], &[]))
        .collect();

    let l = page.links_with_base(&state.base_url.0, Some(total as u64));

    Ok(JsonApiResponse::new(
        DocumentBuilder::collection(resources).links(l).build(),
    ))
}

pub async fn list_cursor(
    State(state): State<AppState>,
    cursor: CursorParams<5, 50>,
) -> Result<impl IntoResponse, JsonApiError> {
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

    let resources: Vec<ArticleResource> = rows
        .into_iter()
        .map(|a| article_resource_from_parts(a, &[], &[]))
        .collect();

    let l = cursor.links_with_base(&state.base_url.0, next_cursor, None);

    let media_type = JsonApiMediaType::with_profile([CURSOR_PAGINATION_PROFILE]);

    Ok(
        JsonApiResponse::new(DocumentBuilder::collection(resources).links(l).build())
            .media_type(media_type),
    )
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

    // Clone the fieldset config before consuming `query` so we can use the
    // `include` list independently.
    let fieldset = query.fields.clone();

    if query.include.is_empty() {
        return Ok(JsonApiResponse::new(
            DocumentBuilder::single(resource)
                .link("self", Link::String(self_link))
                .build(),
        )
        .media_type(media)
        .fields(fieldset));
    }

    let primary = Resource::from_typed(&resource).map_err(|e| JsonApiError::from_core(&e))?;
    let paths: Vec<&str> = query.include.iter().map(String::as_str).collect();
    let resolver = DbIncludeResolver { state: &state };
    let included = resolve_includes(&[primary], &paths, &resolver).await?;

    Ok(JsonApiResponse::new(
        DocumentBuilder::single(resource)
            .link("self", Link::String(self_link))
            .include_many(included)
            .build(),
    )
    .media_type(media)
    .fields(fieldset))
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

pub async fn patch(
    State(state): State<AppState>,
    Path(id): Path<String>,
    document: JsonApi<ArticlePatchResource>,
) -> Result<impl IntoResponse, JsonApiError> {
    document.require_id(&id)?;

    let patch_res = document.0.into_single()?;

    // Verify the article exists before patching.
    article_repo::get(&state.pool, &id).await?;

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
