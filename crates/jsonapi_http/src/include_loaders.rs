//! A typed [`IncludeResolver`] built from one closure per resource type.
//!
//! Implementing [`IncludeResolver`] by hand means matching on `type_name` and
//! converting each typed row with [`Resource::from_typed`]. [`IncludeLoaders`]
//! does both: register a loader per [`ResourceObject`] type with
//! [`on`](IncludeLoaders::on), and the resulting value is itself an
//! [`IncludeResolver`] that [`resolve_includes`](crate::resolve_includes)
//! accepts.
//!
//! ```
//! use jsonapi_core::JsonApi;
//! use jsonapi_http::IncludeLoaders;
//!
//! #[derive(Debug, JsonApi)]
//! #[jsonapi(type = "authors")]
//! struct AuthorResource {
//!     #[jsonapi(id)]
//!     id: String,
//!     name: String,
//! }
//!
//! #[derive(Debug)]
//! enum AppError {
//!     Convert(jsonapi_core::Error),
//! }
//!
//! impl From<jsonapi_core::Error> for AppError {
//!     fn from(err: jsonapi_core::Error) -> Self {
//!         AppError::Convert(err)
//!     }
//! }
//!
//! let loaders = IncludeLoaders::<AppError>::new()
//!     .on::<AuthorResource, _, _>(move |ids| async move {
//!         // Query your datastore for `ids` here.
//!         Ok(ids
//!             .into_iter()
//!             .map(|id| AuthorResource { id, name: "Dan".into() })
//!             .collect())
//!     });
//! # let _ = loaders;
//! ```
//!
//! Build the loaders once at startup and keep them in application state behind
//! an `Arc` (`IncludeLoaders<E>` is `Send + Sync`); every request then shares
//! them. A loader receives the deduped ids for its type, once per type per
//! include level.
//!
//! A type with no registered loader yields no resources and no error, so a
//! linkage to an unregistered type is simply dropped from `included`. A second
//! [`on`](IncludeLoaders::on) for the same type replaces the first.
//!
//! Mount `IncludeLimitLayer` to bound include fan-out; duplicate paths are
//! walked once.

use std::collections::HashMap;
use std::fmt;
use std::future::Future;
use std::pin::Pin;

use jsonapi_core::{Resource, ResourceObject, ResourceType};

use crate::include::IncludeResolver;

type LoadFuture<E> = Pin<Box<dyn Future<Output = Result<Vec<Resource>, E>> + Send>>;
type Loader<E> = Box<dyn Fn(Vec<String>) -> LoadFuture<E> + Send + Sync>;

/// An [`IncludeResolver`] assembled from per-type loader closures. See the
/// [module docs](self).
pub struct IncludeLoaders<E> {
    loaders: HashMap<&'static str, Loader<E>>,
}

impl<E> IncludeLoaders<E> {
    /// An empty set of loaders; every type resolves to no resources.
    #[must_use]
    pub fn new() -> Self {
        Self {
            loaders: HashMap::new(),
        }
    }

    /// Register the loader for resource type `T` (keyed by `T::TYPE`),
    /// replacing any earlier loader for that type.
    ///
    /// The loader gets the deduped ids and returns typed resources; each is
    /// converted with [`Resource::from_typed`], and the first conversion
    /// failure becomes `E::from(err)`.
    #[must_use]
    pub fn on<T, F, Fut>(mut self, loader: F) -> Self
    where
        T: ResourceObject + ResourceType + Send + 'static,
        F: Fn(Vec<String>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<Vec<T>, E>> + Send + 'static,
        E: From<jsonapi_core::Error> + Send + 'static,
    {
        let boxed: Loader<E> = Box::new(move |ids| {
            let fut = loader(ids);
            Box::pin(async move {
                fut.await?
                    .iter()
                    .map(|item| Resource::from_typed(item).map_err(E::from))
                    .collect()
            })
        });
        self.loaders.insert(T::TYPE, boxed);
        self
    }
}

impl<E> Default for IncludeLoaders<E> {
    fn default() -> Self {
        Self::new()
    }
}

impl<E> fmt::Debug for IncludeLoaders<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut types: Vec<&str> = self.loaders.keys().copied().collect();
        types.sort_unstable();
        f.debug_struct("IncludeLoaders")
            .field("types", &types)
            .finish()
    }
}

impl<E: Send + 'static> IncludeResolver for IncludeLoaders<E> {
    type Error = E;

    fn load(
        &self,
        type_name: &str,
        ids: &[String],
    ) -> impl Future<Output = Result<Vec<Resource>, E>> + Send {
        let fut = self
            .loaders
            .get(type_name)
            .map(|loader| loader(ids.to_vec()));
        async move {
            match fut {
                Some(fut) => fut.await,
                None => Ok(Vec::new()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::include::resolve_includes;
    use std::collections::BTreeMap;
    use std::sync::{Arc, Mutex};

    use jsonapi_core::model::{RelationshipData, ResourceIdentifier};
    use jsonapi_core::{JsonApi, ResourceRelationship};

    #[derive(Debug, JsonApi)]
    #[jsonapi(type = "authors")]
    struct Author {
        #[jsonapi(id)]
        id: String,
        name: String,
    }

    #[derive(Debug, JsonApi)]
    #[jsonapi(type = "tags")]
    struct Tag {
        #[jsonapi(id)]
        id: String,
        label: String,
    }

    #[derive(Debug, JsonApi)]
    #[jsonapi(type = "broken")]
    struct Broken {
        #[jsonapi(id)]
        id: String,
        // serde_json cannot serialize a map with non-string keys.
        bad: BTreeMap<(u8, u8), u8>,
    }

    #[derive(Debug, PartialEq)]
    enum TestError {
        Convert,
        Load(&'static str),
    }

    impl From<jsonapi_core::Error> for TestError {
        fn from(_: jsonapi_core::Error) -> Self {
            TestError::Convert
        }
    }

    type Calls = Arc<Mutex<Vec<Vec<String>>>>;

    fn author_loader(
        calls: Calls,
    ) -> impl Fn(Vec<String>) -> std::future::Ready<Result<Vec<Author>, TestError>> {
        move |ids| {
            calls.lock().unwrap().push(ids.clone());
            std::future::ready(Ok(ids
                .into_iter()
                .map(|id| Author {
                    name: format!("author {id}"),
                    id,
                })
                .collect()))
        }
    }

    fn tag_loader(
        calls: Calls,
    ) -> impl Fn(Vec<String>) -> std::future::Ready<Result<Vec<Tag>, TestError>> {
        move |ids| {
            calls.lock().unwrap().push(ids.clone());
            std::future::ready(Ok(ids
                .into_iter()
                .map(|id| Tag {
                    label: format!("tag {id}"),
                    id,
                })
                .collect()))
        }
    }

    fn rel(type_: &str, ids: &[&str]) -> ResourceRelationship {
        ResourceRelationship::new(RelationshipData::ToMany(
            ids.iter()
                .map(|id| ResourceIdentifier::new(type_, *id))
                .collect(),
        ))
    }

    fn primary(id: &str, author: &[&str], tags: &[&str]) -> Resource {
        let mut r = Resource::new("posts")
            .with_id(id)
            .with_attributes(serde_json::json!({}));
        r.relationships
            .insert("author".into(), rel("authors", author));
        r.relationships.insert("tags".into(), rel("tags", tags));
        r
    }

    #[test]
    fn loaders_dispatch_by_type() {
        let author_calls = Calls::default();
        let tag_calls = Calls::default();
        let loaders = IncludeLoaders::<TestError>::new()
            .on::<Author, _, _>(author_loader(author_calls.clone()))
            .on::<Tag, _, _>(tag_loader(tag_calls.clone()));
        let posts = [
            primary("1", &["a1"], &["t1", "t2"]),
            primary("2", &["a1"], &["t2"]),
        ];

        let included =
            pollster::block_on(resolve_includes(&posts, &["author", "tags"], &loaders)).unwrap();

        let mut keys: Vec<(String, String)> = included
            .iter()
            .map(|r| (r.r#type.clone(), r.id.clone().unwrap()))
            .collect();
        keys.sort();
        assert_eq!(
            keys,
            vec![
                ("authors".into(), "a1".into()),
                ("tags".into(), "t1".into()),
                ("tags".into(), "t2".into()),
            ]
        );
        assert_eq!(*author_calls.lock().unwrap(), vec![vec!["a1".to_owned()]]);
        let mut tag_ids = tag_calls.lock().unwrap().clone();
        assert_eq!(tag_ids.len(), 1);
        tag_ids[0].sort();
        assert_eq!(tag_ids[0], vec!["t1".to_owned(), "t2".to_owned()]);
    }

    #[test]
    fn unregistered_type_yields_nothing() {
        let calls = Calls::default();
        let loaders =
            IncludeLoaders::<TestError>::new().on::<Author, _, _>(author_loader(calls.clone()));

        let out = pollster::block_on(loaders.load("tags", &["t1".to_owned()])).unwrap();

        assert!(out.is_empty());
        assert!(calls.lock().unwrap().is_empty());
    }

    #[test]
    fn from_typed_failure_maps_into_error() {
        let loaders = IncludeLoaders::<TestError>::new().on::<Broken, _, _>(|ids| async move {
            Ok(ids
                .into_iter()
                .map(|id| Broken {
                    id,
                    bad: BTreeMap::from([((1, 2), 3)]),
                })
                .collect())
        });

        let out = pollster::block_on(loaders.load("broken", &["b1".to_owned()]));

        assert_eq!(out.unwrap_err(), TestError::Convert);
    }

    #[test]
    fn loader_error_passes_through() {
        let loaders = IncludeLoaders::<TestError>::new()
            .on::<Author, _, _>(|_ids| async { Err(TestError::Load("db down")) });

        let out = pollster::block_on(loaders.load("authors", &["a1".to_owned()]));

        assert_eq!(out.unwrap_err(), TestError::Load("db down"));
    }

    #[test]
    fn later_on_replaces_earlier() {
        let first = Calls::default();
        let second = Calls::default();
        let loaders = IncludeLoaders::<TestError>::new()
            .on::<Author, _, _>(author_loader(first.clone()))
            .on::<Author, _, _>(author_loader(second.clone()));

        let out = pollster::block_on(loaders.load("authors", &["a1".to_owned()])).unwrap();

        assert_eq!(out.len(), 1);
        assert!(first.lock().unwrap().is_empty());
        assert_eq!(second.lock().unwrap().len(), 1);
    }

    #[test]
    fn include_loaders_is_send_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<IncludeLoaders<TestError>>();
    }

    #[test]
    fn debug_lists_registered_types() {
        let calls = Calls::default();
        let loaders = IncludeLoaders::<TestError>::new()
            .on::<Tag, _, _>(tag_loader(calls.clone()))
            .on::<Author, _, _>(author_loader(calls));

        assert_eq!(
            format!("{loaders:?}"),
            r#"IncludeLoaders { types: ["authors", "tags"] }"#
        );
    }
}
