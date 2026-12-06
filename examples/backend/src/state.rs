use std::str::FromStr;
use std::sync::Arc;

use axum::extract::FromRef;
use sqlx::SqlitePool;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

use jsonapi_axum::{BaseUrl, IncludeLoaders, JsonApiError, TypeRegistry};

use crate::config::Config;
use crate::repo::{author_repo, comment_repo, tag_repo};
use crate::resource::{AuthorResource, CommentResource, TagResource};

static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

/// Shared application state threaded through the router.
#[derive(Clone)]
pub struct AppState {
    pub pool: SqlitePool,
    pub base_url: BaseUrl,
    pub type_registry: Arc<TypeRegistry>,
    pub includes: Arc<IncludeLoaders<JsonApiError>>,
    pub cors_origins: Vec<String>,
}

impl AppState {
    async fn init(
        pool: SqlitePool,
        base_url: impl Into<String>,
        cors_origins: Vec<String>,
    ) -> anyhow::Result<Self> {
        MIGRATOR.run(&pool).await?;
        let includes = build_includes(&pool);
        Ok(Self {
            pool,
            base_url: BaseUrl(base_url.into()),
            type_registry: Arc::new(crate::resource::type_registry()),
            includes: Arc::new(includes),
            cors_origins,
        })
    }

    /// Connect to an in-memory SQLite database. Used in tests.
    ///
    /// A single connection is required so the `:memory:` DB persists across queries.
    /// `foreign_keys` is set on the connect options because SQLite ignores the PRAGMA
    /// when issued inside a transaction (which is how sqlx runs migrations).
    pub async fn in_memory() -> anyhow::Result<Self> {
        let opts = SqliteConnectOptions::from_str("sqlite::memory:")?.foreign_keys(true);
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(opts)
            .await?;
        Self::init(pool, "http://api.test", Vec::new()).await
    }

    /// Build state from a [`Config`].
    pub async fn from_config(config: &Config) -> anyhow::Result<Self> {
        let opts = SqliteConnectOptions::from_str(&config.database_url)?.foreign_keys(true);
        let pool = SqlitePoolOptions::new()
            .max_connections(5)
            .connect_with(opts)
            .await?;
        let state = Self::init(pool, &config.base_url, config.cors_origins.clone()).await?;
        if config.seed {
            crate::repo::seed::seed(&state.pool).await?;
        }
        Ok(state)
    }
}

/// Typed include loaders backed by the repos' batch lookups.
fn build_includes(pool: &SqlitePool) -> IncludeLoaders<JsonApiError> {
    let authors = pool.clone();
    let tags = pool.clone();
    let comments = pool.clone();
    IncludeLoaders::new()
        .on::<AuthorResource, _, _>(move |ids: Vec<String>| {
            let pool = authors.clone();
            async move {
                Ok(author_repo::by_ids(&pool, &ids)
                    .await?
                    .into_iter()
                    .map(AuthorResource::from)
                    .collect())
            }
        })
        .on::<TagResource, _, _>(move |ids: Vec<String>| {
            let pool = tags.clone();
            async move {
                Ok(tag_repo::by_ids(&pool, &ids)
                    .await?
                    .into_iter()
                    .map(TagResource::from)
                    .collect())
            }
        })
        .on::<CommentResource, _, _>(move |ids: Vec<String>| {
            let pool = comments.clone();
            async move {
                Ok(comment_repo::by_ids(&pool, &ids)
                    .await?
                    .into_iter()
                    .map(CommentResource::from)
                    .collect())
            }
        })
}

impl FromRef<AppState> for BaseUrl {
    fn from_ref(state: &AppState) -> BaseUrl {
        state.base_url.clone()
    }
}

impl FromRef<AppState> for Arc<TypeRegistry> {
    fn from_ref(state: &AppState) -> Arc<TypeRegistry> {
        state.type_registry.clone()
    }
}
