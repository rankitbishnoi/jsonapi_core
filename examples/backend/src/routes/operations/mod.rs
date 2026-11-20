//! Handler for `POST /operations` — JSON:API Atomic Operations extension.
//!
//! All operations in the request are executed inside a single SQLite transaction.
//! If any operation fails the whole transaction is rolled back.
//!
//! Per-type orchestration functions and request-parsing helpers live in
//! [`dispatch`].

mod dispatch;

use axum::extract::State;
use jsonapi_axum::{AtomicJsonApiResponse, JsonApiAtomic, JsonApiError, LidMap};
use jsonapi_core::PrimaryData;
use jsonapi_core::atomic::{AtomicOperation, AtomicResponse, AtomicResult};

use crate::state::AppState;

use dispatch::{
    add_article, add_author, remove_article, remove_author, update_article, update_author,
    validate_resource_type,
};

// ── Main handler ──────────────────────────────────────────────────────────────

pub async fn operations(
    State(state): State<AppState>,
    JsonApiAtomic(request): JsonApiAtomic,
) -> Result<AtomicJsonApiResponse, JsonApiError> {
    // 1. Begin transaction. Parsing and lid-ref validation happen in the extractor.
    let mut tx = state.pool.begin().await.map_err(JsonApiError::from)?;

    let mut lid_map = LidMap::new();
    let mut results: Vec<AtomicResult> = Vec::with_capacity(request.operations.len());

    for (idx, op) in request.operations.iter().enumerate() {
        let result = execute_op(&mut tx, op, &mut lid_map, idx)
            .await
            .map_err(|e| e.at_operation(idx));

        match result {
            Ok(atomic_result) => results.push(atomic_result),
            Err(err) => {
                // Roll back and surface the error.
                let _ = tx.rollback().await;
                return Err(err);
            }
        }
    }

    // 2. Commit.
    tx.commit().await.map_err(JsonApiError::from)?;

    // 3. Build response.
    let response_body = AtomicResponse::new(results);

    Ok(AtomicJsonApiResponse(response_body))
}

// ── Dispatcher ────────────────────────────────────────────────────────────────

/// Execute a single atomic operation on the transaction connection.
async fn execute_op(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    op: &AtomicOperation,
    lid_map: &mut LidMap,
    idx: usize,
) -> Result<AtomicResult, JsonApiError> {
    match op {
        AtomicOperation::Add { target, data } => {
            // We only support top-level creation (no target.ref and no target.href).
            if target.r#ref.is_some() {
                return Err(JsonApiError::unprocessable(format!(
                    "operation {idx}: `add` to a relationship target is not supported; \
                     only top-level resource creation (empty target) is supported"
                )));
            }
            if target.href.is_some() {
                return Err(JsonApiError::unprocessable(format!(
                    "operation {idx}: `href` targets are not supported"
                )));
            }

            let resource = match data {
                PrimaryData::Single(r) => r.as_ref(),
                _ => {
                    return Err(JsonApiError::unprocessable(format!(
                        "operation {idx}: `add` data must be a single resource"
                    )));
                }
            };

            // Validate the resource type string before dispatching.
            validate_resource_type(&resource.r#type, idx, "/data/type")?;

            match resource.r#type.as_str() {
                "authors" => add_author(tx, resource, lid_map).await,
                "articles" => add_article(tx, resource, lid_map).await,
                other => Err(JsonApiError::unprocessable(format!(
                    "operation {idx}: unsupported resource type `{other}` for `add`"
                ))),
            }
        }

        AtomicOperation::Update { target, data } => {
            let op_ref = target.r#ref.as_ref().ok_or_else(|| {
                JsonApiError::unprocessable(format!(
                    "operation {idx}: `update` requires a `ref` target"
                ))
            })?;

            if op_ref.relationship.is_some() {
                return Err(JsonApiError::unprocessable(format!(
                    "operation {idx}: `update` targeting a relationship is not supported"
                )));
            }

            let resource = match data {
                PrimaryData::Single(r) => r.as_ref(),
                _ => {
                    return Err(JsonApiError::unprocessable(format!(
                        "operation {idx}: `update` data must be a single resource"
                    )));
                }
            };

            // Validate the ref type string before resolving the target id.
            validate_resource_type(&op_ref.r#type, idx, "/ref/type")?;
            let id = lid_map.resolve_ref(op_ref)?;

            match op_ref.r#type.as_str() {
                "authors" => update_author(tx, resource, &id).await,
                "articles" => update_article(tx, resource, &id).await,
                other => Err(JsonApiError::unprocessable(format!(
                    "operation {idx}: unsupported resource type `{other}` for `update`"
                ))),
            }
        }

        AtomicOperation::Remove { target } => {
            let op_ref = target.r#ref.as_ref().ok_or_else(|| {
                if target.href.is_some() {
                    JsonApiError::unprocessable(format!(
                        "operation {idx}: `remove` with `href` target is not supported"
                    ))
                } else {
                    JsonApiError::unprocessable(format!(
                        "operation {idx}: `remove` requires a `ref` target"
                    ))
                }
            })?;

            if op_ref.relationship.is_some() {
                return Err(JsonApiError::unprocessable(format!(
                    "operation {idx}: `remove` targeting a relationship is not supported"
                )));
            }

            // Validate the ref type string before resolving the target id.
            validate_resource_type(&op_ref.r#type, idx, "/ref/type")?;
            let id = lid_map.resolve_ref(op_ref)?;

            match op_ref.r#type.as_str() {
                "authors" => remove_author(tx, &id).await,
                "articles" => remove_article(tx, &id).await,
                other => Err(JsonApiError::unprocessable(format!(
                    "operation {idx}: unsupported resource type `{other}` for `remove`"
                ))),
            }
        }

        // AtomicOperation is #[non_exhaustive]; future variants fall through here.
        _ => Err(JsonApiError::unprocessable(format!(
            "operation {idx}: unsupported operation type"
        ))),
    }
}
