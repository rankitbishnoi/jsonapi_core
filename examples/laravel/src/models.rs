use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

#[model(table = "people")]
pub struct Person {
    pub id: i64,
    pub name: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[model]
pub struct Article {
    pub id: i64,
    pub author_id: i64,
    pub title: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub author: BelongsTo<Person>,
}
