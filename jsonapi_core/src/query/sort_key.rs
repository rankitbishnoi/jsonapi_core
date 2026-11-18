//! Typed sort keys for [`Query`](super::Query).

/// A closed set of sortable fields, mapped from `sort` tokens.
///
/// Implement by hand or derive it with `#[derive(SortKey)]` (the `derive`
/// feature, on by default), then call
/// [`Query::sort_keys`](super::Query::sort_keys).
pub trait SortKey: Sized {
    /// Map a wire field name (without the leading `-`) to a key.
    fn from_field(name: &str) -> Option<Self>;

    /// Every accepted wire field name, used in error messages.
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
