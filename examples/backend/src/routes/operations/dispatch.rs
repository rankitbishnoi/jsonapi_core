//! Per-type operation orchestration and request-parsing helpers.
//!
//! Each function receives a live transaction connection and calls
//! `crate::repo::atomic_repo` for the actual SQL. Nothing here touches the
//! HTTP layer beyond constructing `JsonApiError` values.

use axum::http::StatusCode;
use jsonapi_axum::{ApiErrorExt, JsonApiError, LidMap, SqlxResultExt, with_status};
use jsonapi_core::{PrimaryData, RelationshipData, Resource, ResourceIdentifier};
use serde_json::Value;

use crate::repo::atomic_repo;
use crate::util::{mint_id, now};

use super::AtomicResult;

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

    let mut attrs = serde_json::Map::new();
    attrs.insert("name".into(), Value::String(author.name));
    attrs.insert("email".into(), Value::String(author.email));
    attrs.insert("createdAt".into(), Value::String(author.created_at));

    Ok(
        AtomicResult::default().with_data(PrimaryData::Single(Box::new(
            Resource::new("authors")
                .with_id(author.id)
                .with_attributes(Value::Object(attrs)),
        ))),
    )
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
        .map_err(|e| match e {
            sqlx::Error::RowNotFound => JsonApiError::from_api_error(
                with_status(StatusCode::NOT_FOUND).detail(format!("author `{id}` not found")),
            ),
            other => JsonApiError::from(other),
        })?;

    let mut attrs = serde_json::Map::new();
    attrs.insert("name".into(), Value::String(author.name));
    attrs.insert("email".into(), Value::String(author.email));
    attrs.insert("createdAt".into(), Value::String(author.created_at));

    Ok(
        AtomicResult::default().with_data(PrimaryData::Single(Box::new(
            Resource::new("authors")
                .with_id(author.id)
                .with_attributes(Value::Object(attrs)),
        ))),
    )
}

pub(super) async fn remove_author(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    id: &str,
) -> Result<AtomicResult, JsonApiError> {
    atomic_repo::remove_author(tx, id)
        .await
        .map_err(|e| match e {
            sqlx::Error::RowNotFound => JsonApiError::from_api_error(
                with_status(StatusCode::NOT_FOUND).detail(format!("author `{id}` not found")),
            ),
            other => JsonApiError::from(other),
        })?;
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

    // Honour a client-supplied id; fall back to a server-minted one.
    let id = resource.id.clone().unwrap_or_else(mint_id);
    let ts = now();

    // An unknown author fails the foreign key: answer 404, not the default 409.
    let article = atomic_repo::create_article(tx, &id, &title, &body, &author_id, &ts)
        .await
        .fk_as_not_found()?;

    if let Some(lid) = &resource.lid {
        lid_map.insert("articles", lid.clone(), article.id.clone());
    }

    let mut attrs = serde_json::Map::new();
    attrs.insert("title".into(), Value::String(article.title));
    attrs.insert("body".into(), Value::String(article.body));
    attrs.insert("createdAt".into(), Value::String(article.created_at));
    attrs.insert("updatedAt".into(), Value::String(article.updated_at));

    // Build author relationship linkage in the response.
    let author_rid = ResourceIdentifier::new("authors", article.author_id);
    let author_rel =
        jsonapi_core::ResourceRelationship::new(RelationshipData::ToOne(Some(author_rid)));

    Ok(
        AtomicResult::default().with_data(PrimaryData::Single(Box::new(
            Resource::new("articles")
                .with_id(article.id)
                .with_attributes(Value::Object(attrs))
                .with_relationship("author", author_rel),
        ))),
    )
}

pub(super) async fn update_article(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    resource: &Resource,
    id: &str,
) -> Result<AtomicResult, JsonApiError> {
    let ts = now();
    let title = resource.attributes.get("title").and_then(Value::as_str);
    let body = resource.attributes.get("body").and_then(Value::as_str);

    let article = atomic_repo::update_article(tx, id, title, body, &ts)
        .await
        .map_err(|e| match e {
            sqlx::Error::RowNotFound => JsonApiError::from_api_error(
                with_status(StatusCode::NOT_FOUND).detail(format!("article `{id}` not found")),
            ),
            other => JsonApiError::from(other),
        })?;

    let mut attrs = serde_json::Map::new();
    attrs.insert("title".into(), Value::String(article.title));
    attrs.insert("body".into(), Value::String(article.body));
    attrs.insert("createdAt".into(), Value::String(article.created_at));
    attrs.insert("updatedAt".into(), Value::String(article.updated_at));

    let author_rid = ResourceIdentifier::new("authors", article.author_id);
    let author_rel =
        jsonapi_core::ResourceRelationship::new(RelationshipData::ToOne(Some(author_rid)));

    Ok(
        AtomicResult::default().with_data(PrimaryData::Single(Box::new(
            Resource::new("articles")
                .with_id(article.id)
                .with_attributes(Value::Object(attrs))
                .with_relationship("author", author_rel),
        ))),
    )
}

pub(super) async fn remove_article(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    id: &str,
) -> Result<AtomicResult, JsonApiError> {
    atomic_repo::remove_article(tx, id)
        .await
        .map_err(|e| match e {
            sqlx::Error::RowNotFound => JsonApiError::from_api_error(
                with_status(StatusCode::NOT_FOUND).detail(format!("article `{id}` not found")),
            ),
            other => JsonApiError::from(other),
        })?;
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

    // The pointer is relative to the operation; the dispatcher scopes it.
    lid_map
        .resolve(identifier)
        .map_err(|e| JsonApiError::from(Box::new(e.pointer("/data/relationships/author/data/lid"))))
}

/// Validate a client-supplied resource type string as a JSON:API member name.
/// Returns 400 when the name is syntactically invalid — distinct from the 422
/// returned for a valid-but-unsupported type. `pointer` is the operation-relative
/// location of the checked member (`/data/type` or `/ref/type`).
pub(super) fn validate_resource_type(
    type_str: &str,
    idx: usize,
    pointer: &str,
) -> Result<(), JsonApiError> {
    jsonapi_core::validate_member_name(type_str).map_err(|_| {
        JsonApiError::from_api_error(
            with_status(StatusCode::BAD_REQUEST)
                .pointer(pointer)
                .detail(format!(
                    "operation {idx}: `{type_str}` is not a valid JSON:API member name"
                )),
        )
    })?;
    Ok(())
}
