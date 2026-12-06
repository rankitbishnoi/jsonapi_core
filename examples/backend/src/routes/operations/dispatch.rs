//! Per-type operation orchestration and request-parsing helpers.
//!
//! Each function receives a live transaction connection and calls
//! `crate::repo::atomic_repo` for the actual SQL. Nothing here touches the
//! HTTP layer beyond constructing `JsonApiError` values.

use axum::http::StatusCode;
use jsonapi_axum::{ApiErrorExt, JsonApiError, LidMap, SqlxResultExt, with_status};
use jsonapi_core::{Field, PrimaryData, Relationship, RelationshipData, Resource, ResourceObject};
use serde_json::Value;
use validator::Validate;

use crate::domain::Article;
use crate::repo::{atomic_repo, comment_repo, tag_repo};
use crate::resource::conv::article_resource_from_parts;
use crate::resource::{AuthorResource, NewArticleResource};
use crate::routes::articles::check_patch_fields;
use crate::util::{mint_id, now};

use super::AtomicResult;

// ── Result and error helpers ──────────────────────────────────────────────────

/// An operation result whose `data` is the typed resource `value`.
fn result_with<T: ResourceObject>(value: &T) -> Result<AtomicResult, JsonApiError> {
    let resource = Resource::from_typed(value)?;
    Ok(AtomicResult::default().with_data(PrimaryData::Single(Box::new(resource))))
}

/// An article result carrying its full relationship linkage.
async fn article_result(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    article: Article,
) -> Result<AtomicResult, JsonApiError> {
    let tag_ids = tag_repo::ids_for_article(&mut **tx, &article.id).await?;
    let comment_ids = comment_repo::ids_for_article(&mut **tx, &article.id).await?;
    result_with(&article_resource_from_parts(
        article,
        &tag_ids,
        &comment_ids,
    ))
}

/// 404 for a `ref` target that does not exist.
fn not_found(kind: &str, id: &str) -> JsonApiError {
    JsonApiError::not_found(format!("{kind} `{id}` not found"))
}

/// Map `RowNotFound` to [`not_found`]; any other error keeps its default mapping.
fn missing<'a>(kind: &'a str, id: &'a str) -> impl FnOnce(sqlx::Error) -> JsonApiError + 'a {
    move |e| match e {
        sqlx::Error::RowNotFound => not_found(kind, id),
        other => JsonApiError::from(other),
    }
}

// ── Per-type operation handlers ───────────────────────────────────────────────

pub(super) async fn add_author(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    resource: &Resource,
    lid_map: &mut LidMap,
) -> Result<AtomicResult, JsonApiError> {
    let name = string_attr(&resource.attributes, "name", "authors")?;
    let email = string_attr(&resource.attributes, "email", "authors")?;

    let id = mint_id();
    let ts = now();

    let author = atomic_repo::create_author(tx, &id, &name, &email, &ts).await?;

    // Record lid -> real id so later ops can reference it.
    if let Some(lid) = &resource.lid {
        lid_map.insert("authors", lid.clone(), author.id.clone());
    }

    result_with(&AuthorResource::from(author))
}

pub(super) async fn update_author(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    resource: &Resource,
    id: &str,
) -> Result<AtomicResult, JsonApiError> {
    let name = resource.attributes.get("name").and_then(Value::as_str);
    let email = resource.attributes.get("email").and_then(Value::as_str);

    let author = atomic_repo::update_author(tx, id, name, email)
        .await
        .map_err(missing("author", id))?;

    result_with(&AuthorResource::from(author))
}

pub(super) async fn remove_author(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    id: &str,
) -> Result<AtomicResult, JsonApiError> {
    atomic_repo::remove_author(tx, id)
        .await
        .map_err(missing("author", id))?;
    Ok(AtomicResult::default())
}

pub(super) async fn add_article(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    resource: &Resource,
    lid_map: &mut LidMap,
) -> Result<AtomicResult, JsonApiError> {
    let title = string_attr(&resource.attributes, "title", "articles")?;
    let body = string_attr(&resource.attributes, "body", "articles")?;

    // Resolve author identity from relationships.
    let author_id = resolve_author_id(resource, lid_map)?;

    // Run the same field rules `POST /articles` enforces. The pointers are
    // relative to the operation; the dispatcher scopes them.
    let new_article = NewArticleResource {
        id: resource.id.clone(),
        title,
        body,
        author: Relationship::to_one_id("authors", author_id.clone()),
    };
    new_article
        .validate()
        .map_err(|e| JsonApiError::from_validation_errors_for::<NewArticleResource>(&e))?;

    // Honour a client-supplied id; fall back to a server-minted one.
    let id = new_article.id.clone().unwrap_or_else(mint_id);
    let ts = now();

    // An unknown author fails the foreign key: answer 404, not the default 409.
    let article = atomic_repo::create_article(
        tx,
        &id,
        &new_article.title,
        &new_article.body,
        &author_id,
        &ts,
    )
    .await
    .fk_as_not_found()?;

    if let Some(lid) = &resource.lid {
        lid_map.insert("articles", lid.clone(), article.id.clone());
    }

    article_result(tx, article).await
}

pub(super) async fn update_article(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    resource: &Resource,
    id: &str,
) -> Result<AtomicResult, JsonApiError> {
    // As `PATCH /articles/{id}`: a missing article is a 404 whatever the
    // body holds, so look it up before checking the fields.
    atomic_repo::article_exists(tx, id)
        .await
        .map_err(missing("article", id))?;

    let title = field_attr(&resource.attributes, "title");
    let body = field_attr(&resource.attributes, "body");
    // Same field rules as `PATCH /articles/{id}`; the dispatcher scopes the
    // pointers to this operation.
    check_patch_fields(&title, &body)?;

    let ts = now();
    let article = atomic_repo::update_article(
        tx,
        id,
        title.as_set().map(String::as_str),
        body.as_set().map(String::as_str),
        &ts,
    )
    .await
    .map_err(missing("article", id))?;

    article_result(tx, article).await
}

pub(super) async fn remove_article(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    id: &str,
) -> Result<AtomicResult, JsonApiError> {
    atomic_repo::remove_article(tx, id)
        .await
        .map_err(missing("article", id))?;
    Ok(AtomicResult::default())
}

// ── Request-parsing helpers ───────────────────────────────────────────────────

/// Extract a required string attribute from a `Resource`'s attributes `Value`.
pub(super) fn string_attr(
    attrs: &Value,
    key: &str,
    type_name: &str,
) -> Result<String, JsonApiError> {
    attrs
        .get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| {
            JsonApiError::from_api_error(
                with_status(StatusCode::UNPROCESSABLE_ENTITY)
                    .pointer(format!("/data/attributes/{key}"))
                    .detail(format!("`{key}` is required for {type_name}")),
            )
        })
}

/// Read an optional string attribute as a tri-state [`Field`]. A value that is
/// not a string counts as `Null`, so the field rules reject it.
fn field_attr(attrs: &Value, key: &str) -> Field<String> {
    match attrs.get(key) {
        None => Field::Absent,
        Some(Value::String(s)) => Field::Set(s.clone()),
        Some(_) => Field::Null,
    }
}

/// Resolve the author id from an article's relationships, honouring lid -> id mapping.
pub(super) fn resolve_author_id(
    resource: &Resource,
    lid_map: &LidMap,
) -> Result<String, JsonApiError> {
    let identifier = match resource
        .relationships
        .get("author")
        .and_then(|r| r.data.as_ref())
    {
        Some(RelationshipData::ToOne(Some(rid))) => rid,
        _ => {
            return Err(JsonApiError::unprocessable_with_pointer(
                "/data/relationships/author",
                "article requires an `author` to-one relationship",
            ));
        }
    };

    // As `POST /articles`: `LidMap::resolve` returns an `id` whatever its
    // type, so check the linkage names an author first. The pointers are
    // relative to the operation; the dispatcher scopes them.
    if identifier.r#type != "authors" {
        return Err(JsonApiError::from_api_error(
            with_status(StatusCode::CONFLICT)
                .pointer("/data/relationships/author/data/type")
                .detail(format!(
                    "relationship linkage type \"{}\" does not match the expected type \"authors\"",
                    identifier.r#type
                )),
        ));
    }
    lid_map
        .resolve(identifier)
        .map_err(|e| JsonApiError::from(Box::new(e.pointer("/data/relationships/author/data/lid"))))
}

/// Validate a client-supplied resource type string as a JSON:API member name.
/// Returns 400 when the name is syntactically invalid — distinct from the 422
/// returned for a valid-but-unsupported type. `pointer` is the operation-relative
/// location of the checked member (`/data/type` or `/ref/type`).
pub(super) fn validate_resource_type(type_str: &str, pointer: &str) -> Result<(), JsonApiError> {
    jsonapi_core::validate_member_name(type_str).map_err(|_| {
        JsonApiError::from_api_error(
            with_status(StatusCode::BAD_REQUEST)
                .pointer(pointer)
                .detail(format!("`{type_str}` is not a valid JSON:API member name")),
        )
    })?;
    Ok(())
}
