use std::collections::BTreeMap;

use sqlx::SqlitePool;

use crate::domain::Comment;

/// Ids related to one article. Accepts a pool or a transaction connection, so
/// atomic operations can read linkage inside their transaction.
pub async fn ids_for_article<'e, E: sqlx::SqliteExecutor<'e>>(
    exec: E,
    article_id: &str,
) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar("SELECT id FROM comments WHERE article_id = ? ORDER BY id")
        .bind(article_id)
        .fetch_all(exec)
        .await
}

/// Comment ids for each of `article_ids`, keyed by article id. Articles
/// without comments are absent from the map.
pub async fn ids_for_articles(
    pool: &SqlitePool,
    article_ids: &[String],
) -> Result<BTreeMap<String, Vec<String>>, sqlx::Error> {
    if article_ids.is_empty() {
        return Ok(BTreeMap::new());
    }
    // Bounded: `article_ids` is one page of articles (`page[size]` <= 50), far
    // under SQLite's 32766 variables.
    let placeholders = std::iter::repeat_n("?", article_ids.len())
        .collect::<Vec<_>>()
        .join(", ");
    let sql = format!(
        "SELECT article_id, id FROM comments WHERE article_id IN ({placeholders}) ORDER BY id"
    );
    // Only `?` placeholders are interpolated; every id is bound.
    let mut query = sqlx::query_as::<_, (String, String)>(sqlx::AssertSqlSafe(sql));
    for id in article_ids {
        query = query.bind(id);
    }
    let rows = query.fetch_all(pool).await?;
    let mut map: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (article_id, comment_id) in rows {
        map.entry(article_id).or_default().push(comment_id);
    }
    Ok(map)
}

pub async fn by_ids(pool: &SqlitePool, ids: &[String]) -> Result<Vec<Comment>, sqlx::Error> {
    // `ids` holds every comment of every article on the page, so it is not
    // bounded by `page[size]`: query in chunks.
    let mut comments = Vec::new();
    for chunk in ids.chunks(super::MAX_BIND_VARS) {
        let placeholders = super::placeholders(chunk.len());
        let sql = format!(
            "SELECT id, article_id, author_id, body, created_at FROM comments WHERE id IN ({placeholders})"
        );
        // Only `?` placeholders are interpolated; every id is bound.
        let mut query = sqlx::query_as::<_, Comment>(sqlx::AssertSqlSafe(sql));
        for id in chunk {
            query = query.bind(id);
        }
        comments.extend(query.fetch_all(pool).await?);
    }
    Ok(comments)
}
