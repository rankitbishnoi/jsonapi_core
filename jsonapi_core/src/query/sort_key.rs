//! Typed sort keys for [`Query`](super::Query).

/// A closed set of sortable fields, mapped from `sort` tokens.
///
/// Implement by hand or derive it with `#[derive(SortKey)]` (the `derive`
/// feature, on by default), then call
/// [`Query::sort_keys`](super::Query::sort_keys).
///
/// The derive names wire fields in `camelCase` by default, unlike
/// `#[derive(JsonApi)]`, whose default case is `none`. Use
/// `#[sort(case = "snake_case")]` on the enum to change it.
///
/// ```
/// # #[cfg(feature = "derive")]
/// # fn main() -> Result<(), jsonapi_core::Error> {
/// use jsonapi_core::{Query, SortDir, SortKey};
///
/// #[derive(SortKey, Debug, PartialEq)]
/// enum ArticleSort {
///     #[sort(alias = "created_at")]
///     CreatedAt,
///     Title,
/// }
///
/// let q = Query::from_query_string("sort=-createdAt,title")?;
/// assert_eq!(
///     q.sort_keys::<ArticleSort>()?,
///     vec![(ArticleSort::CreatedAt, SortDir::Desc), (ArticleSort::Title, SortDir::Asc)]
/// );
/// assert_eq!(ArticleSort::fields(), &["createdAt", "title"]);
/// # Ok(())
/// # }
/// # #[cfg(not(feature = "derive"))]
/// # fn main() {}
/// ```
pub trait SortKey: Sized {
    /// Map a wire field name (without the leading `-`) to a key.
    fn from_field(name: &str) -> Option<Self>;

    /// The canonical wire field names (aliases excluded), listed in error messages.
    fn fields() -> &'static [&'static str];
}

/// Sort direction of a parsed `sort` field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortDir {
    /// Ascending (no leading `-`).
    Asc,
    /// Descending (leading `-`).
    Desc,
}
