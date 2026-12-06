pub mod article_repo;
pub mod atomic_repo;
pub mod author_repo;
pub mod comment_repo;
pub mod seed;
pub mod tag_repo;

/// SQLite's default limit on bound variables in one statement (3.32 and
/// later). An `IN (...)` list over the related ids of a page is not bounded by
/// `page[size]`, so the `by_ids` loaders query in chunks of this many ids.
const MAX_BIND_VARS: usize = 32766;

/// `?, ?, ...` with `n` placeholders, for an `IN (...)` list.
fn placeholders(n: usize) -> String {
    std::iter::repeat_n("?", n).collect::<Vec<_>>().join(", ")
}
