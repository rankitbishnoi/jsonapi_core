//! JSON:API resources for the models.
//!
//! These are separate structs from the models on purpose. `#[model]` derives
//! `Serialize` for Laravel's own JSON responses, and `#[derive(JsonApi)]`
//! derives `Serialize` for the JSON:API wire shape, so one struct can't carry
//! both. Keeping them apart also keeps the wire shape independent of the table:
//! the `id` is a string, `author_id` becomes the `author` relationship, and the
//! timestamps stay private.

use jsonapi_core::{JsonApi, Links, Relationship};

use crate::models::{Article, Person};

#[derive(Debug, Clone, JsonApi)]
#[jsonapi(type = "people")]
pub struct PersonResource {
    #[jsonapi(id)]
    pub id: String,
    pub name: String,
    #[jsonapi(links)]
    pub links: Option<Links>,
}

impl From<&Person> for PersonResource {
    fn from(person: &Person) -> Self {
        Self {
            id: person.id.to_string(),
            name: person.name.clone(),
            links: None,
        }
    }
}

/// An article. `id` is optional because a create request leaves it out and
/// the database assigns it. `author` is optional because a `PATCH` may leave
/// it out; a create must send it, and a `PATCH` that carries it gets a `403`.
///
/// The three wire states of an optional relationship are described in the
/// book's "Optional relationships" section (`docs/relationships.md`).
#[derive(Debug, Clone, JsonApi)]
#[jsonapi(type = "articles")]
pub struct ArticleResource {
    #[jsonapi(id)]
    pub id: Option<String>,
    pub title: String,
    #[jsonapi(relationship, type = "people")]
    pub author: Option<Relationship<PersonResource>>,
    #[jsonapi(links)]
    pub links: Option<Links>,
}

impl From<&Article> for ArticleResource {
    fn from(article: &Article) -> Self {
        Self {
            id: Some(article.id.to_string()),
            title: article.title.clone(),
            author: Some(Relationship::to_one_id(
                "people",
                article.author_id.to_string(),
            )),
            links: None,
        }
    }
}
