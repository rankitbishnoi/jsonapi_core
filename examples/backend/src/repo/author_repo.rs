use sqlx::SqlitePool;

use crate::domain::Author;

pub async fn get(pool: &SqlitePool, id: &str) -> Result<Author, sqlx::Error> {
    sqlx::query_as::<_, Author>("SELECT id, name, email, created_at FROM authors WHERE id = ?")
        .bind(id)
        .fetch_one(pool)
        .await
}

pub async fn by_ids(pool: &SqlitePool, ids: &[String]) -> Result<Vec<Author>, sqlx::Error> {
    // `ids` holds the authors of a page's articles and of their comments, so
    // it is not bounded by `page[size]`: query in chunks.
    let mut authors = Vec::new();
    for chunk in ids.chunks(super::MAX_BIND_VARS) {
        let placeholders = super::placeholders(chunk.len());
        let sql =
            format!("SELECT id, name, email, created_at FROM authors WHERE id IN ({placeholders})");
        // Only `?` placeholders are interpolated; every id is bound.
        let mut query = sqlx::query_as::<_, Author>(sqlx::AssertSqlSafe(sql));
        for id in chunk {
            query = query.bind(id);
        }
        authors.extend(query.fetch_all(pool).await?);
    }
    Ok(authors)
}
