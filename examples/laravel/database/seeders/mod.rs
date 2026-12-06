use laravel::db::seeder;
use laravel::model::create;

use crate::models::{Article, Person};

/// Two people and three articles. The tests use the same rows: the titles
/// `"a b"` and `"ab"` differ, so an exact `filter[title]` match picks one and
/// an ignored filter returns the other first.
///
/// | article | title     | author      |
/// |---------|-----------|-------------|
/// | 1       | `a b`     | 1 (Ada)     |
/// | 2       | `ab`      | 1 (Ada)     |
/// | 3       | `Engines` | 2 (Charles) |
#[seeder(default)]
pub async fn database() -> laravel::Result<()> {
    let ada = create!(Person { name: "Ada" }).await?;
    let charles = create!(Person { name: "Charles" }).await?;

    create!(Article {
        title: "a b",
        author: &ada,
    })
    .await?;
    create!(Article {
        title: "ab",
        author: &ada,
    })
    .await?;
    create!(Article {
        title: "Engines",
        author: &charles,
    })
    .await?;

    Ok(())
}
