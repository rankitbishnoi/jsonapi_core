//! Checks that `#[derive(JsonApi)]` and `#[derive(SortKey)]` compile in a crate
//! whose only dependency is `jsonapi_core`, as the README's install section
//! promises. Building this crate is the test; the unit tests below also run the
//! generated code.

use jsonapi_core::{JsonApi, Relationship, SortKey};

/// A resource with an attribute, an optional attribute and a to-one relationship.
#[derive(Debug, Clone, PartialEq, JsonApi)]
#[jsonapi(type = "articles")]
pub struct Article {
    /// The resource id.
    #[jsonapi(id)]
    pub id: String,
    /// A plain attribute.
    pub title: String,
    /// An optional attribute.
    pub subtitle: Option<String>,
    /// A to-one relationship.
    #[jsonapi(relationship, type = "people")]
    pub author: Relationship<Person>,
}

/// The relationship target.
#[derive(Debug, Clone, PartialEq, JsonApi)]
#[jsonapi(type = "people")]
pub struct Person {
    /// The resource id.
    #[jsonapi(id)]
    pub id: String,
    /// A plain attribute.
    pub name: String,
}

/// Typed sort keys.
#[derive(Debug, Clone, Copy, PartialEq, SortKey)]
pub enum ArticleSort {
    /// Sort by title.
    Title,
    /// Sort by creation time.
    CreatedAt,
}

#[cfg(test)]
mod tests {
    use super::{Article, ArticleSort};
    use jsonapi_core::{Document, SortKey};

    #[test]
    fn derived_deserialize_runs() {
        let json = br#"{"data": {"type": "articles", "id": "1",
            "attributes": {"title": "Hello", "subtitle": null},
            "relationships": {"author": {"data": {"type": "people", "id": "9"}}}}}"#;
        let article: Article = Document::<Article>::from_slice(json)
            .unwrap()
            .into_single()
            .unwrap();
        assert_eq!(article.title, "Hello");
        assert_eq!(article.subtitle, None);
    }

    #[test]
    fn derived_deserialize_reports_errors() {
        // The derive's own error paths (`serde::de::Error::custom`) must also resolve.
        let json = br#"{"data": {"type": "articles", "attributes": {"title": "x"}}}"#;
        assert!(Document::<Article>::from_slice(json).is_err());
    }

    #[test]
    fn derived_sort_key_runs() {
        assert_eq!(
            ArticleSort::from_field("createdAt"),
            Some(ArticleSort::CreatedAt)
        );
    }
}
