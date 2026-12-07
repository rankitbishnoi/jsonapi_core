use serde::de::{self, DeserializeOwned};
use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::{ApiError, JsonApiObject, Links, Meta, Resource, ResourceObject};

/// Primary data: null (empty to-one), single resource, or collection.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq)]
pub enum PrimaryData<T> {
    /// Empty to-one relationship (`null` in JSON).
    Null,
    /// A single resource object.
    Single(Box<T>),
    /// A collection of resource objects.
    Many(Vec<T>),
}

impl<T: Serialize> Serialize for PrimaryData<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            PrimaryData::Null => serializer.serialize_none(),
            PrimaryData::Single(item) => item.serialize(serializer),
            PrimaryData::Many(items) => items.serialize(serializer),
        }
    }
}

impl<'de, T: DeserializeOwned> Deserialize<'de> for PrimaryData<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        match value {
            serde_json::Value::Null => Ok(PrimaryData::Null),
            serde_json::Value::Array(arr) => {
                let items: Vec<T> = arr
                    .into_iter()
                    .map(serde_json::from_value)
                    .collect::<Result<_, _>>()
                    .map_err(de::Error::custom)?;
                Ok(PrimaryData::Many(items))
            }
            other => {
                let item: T = serde_json::from_value(other).map_err(de::Error::custom)?;
                Ok(PrimaryData::Single(Box::new(item)))
            }
        }
    }
}

/// Top-level JSON:API document.
/// `data` and `errors` are mutually exclusive per the spec.
///
/// Generic over the primary type `P` and the included type `I`. The default
/// `I = Resource` keeps the included array open-set, which is what most
/// real-world payloads need — `included` in a compound document is typically
/// heterogeneous (authors, comments, tags, taxonomies, …). If you want a
/// fully-typed homogeneous document, write `Document<T, T>` explicitly.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq)]
pub enum Document<P, I = Resource> {
    /// A successful response containing primary data.
    Data {
        /// The primary resource data.
        data: PrimaryData<P>,
        /// Resources related to the primary data (compound document).
        included: Vec<I>,
        /// Top-level meta information.
        meta: Option<Meta>,
        /// The `jsonapi` member describing server implementation.
        jsonapi: Option<JsonApiObject>,
        /// Top-level links.
        links: Option<Links>,
    },
    /// An error response.
    Errors {
        /// One or more error objects.
        errors: Vec<ApiError>,
        /// Top-level meta information.
        meta: Option<Meta>,
        /// The `jsonapi` member describing server implementation.
        jsonapi: Option<JsonApiObject>,
        /// Top-level links.
        links: Option<Links>,
    },
    /// A meta-only response (no `data` or `errors`).
    Meta {
        /// The required meta object.
        meta: Meta,
        /// The `jsonapi` member describing server implementation.
        jsonapi: Option<JsonApiObject>,
        /// Top-level links.
        links: Option<Links>,
    },
}

impl<P: ResourceObject, I: Serialize> Serialize for Document<P, I> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;

        match self {
            Document::Data {
                data,
                included,
                meta,
                jsonapi,
                links,
            } => {
                map.serialize_entry("data", data)?;
                if !included.is_empty() {
                    map.serialize_entry("included", included)?;
                }
                if let Some(m) = meta {
                    map.serialize_entry("meta", m)?;
                }
                if let Some(j) = jsonapi {
                    map.serialize_entry("jsonapi", j)?;
                }
                if let Some(l) = links {
                    map.serialize_entry("links", l)?;
                }
            }
            Document::Errors {
                errors,
                meta,
                jsonapi,
                links,
            } => {
                map.serialize_entry("errors", errors)?;
                if let Some(m) = meta {
                    map.serialize_entry("meta", m)?;
                }
                if let Some(j) = jsonapi {
                    map.serialize_entry("jsonapi", j)?;
                }
                if let Some(l) = links {
                    map.serialize_entry("links", l)?;
                }
            }
            Document::Meta {
                meta,
                jsonapi,
                links,
            } => {
                map.serialize_entry("meta", meta)?;
                if let Some(j) = jsonapi {
                    map.serialize_entry("jsonapi", j)?;
                }
                if let Some(l) = links {
                    map.serialize_entry("links", l)?;
                }
            }
        }

        map.end()
    }
}

impl<'de, P, I> Deserialize<'de> for Document<P, I>
where
    P: ResourceObject + DeserializeOwned,
    I: DeserializeOwned,
{
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        let mut obj = match value {
            serde_json::Value::Object(map) => map,
            _ => return Err(de::Error::custom("document must be a JSON object")),
        };

        // Take ownership of the mutually-exclusive primary members up front so
        // their values can be moved into `from_value` without cloning. Presence
        // is decided here; parsing is deferred to the matching branch below so
        // error precedence (both-present > meta/jsonapi/links > data > included)
        // is preserved.
        let data_value = obj.remove("data");
        let errors_value = obj.remove("errors");
        let has_data = data_value.is_some();
        let has_errors = errors_value.is_some();

        if has_data && has_errors {
            return Err(de::Error::custom(
                "document must not contain both `data` and `errors`",
            ));
        }

        let meta: Option<Meta> = obj
            .remove("meta")
            .map(serde_json::from_value)
            .transpose()
            .map_err(de::Error::custom)?;
        let jsonapi: Option<JsonApiObject> = obj
            .remove("jsonapi")
            .map(serde_json::from_value)
            .transpose()
            .map_err(de::Error::custom)?;
        let links: Option<Links> = obj
            .remove("links")
            .map(serde_json::from_value)
            .transpose()
            .map_err(de::Error::custom)?;

        if let Some(data_value) = data_value {
            let data: PrimaryData<P> = serde_json::from_value(data_value)
                .map_err(|e| de::Error::custom(format!("in primary data: {e}")))?;
            // Deserialize each included entry individually so errors can name
            // the offending index.
            let included: Vec<I> = match obj.remove("included") {
                Some(serde_json::Value::Array(arr)) => {
                    let mut out = Vec::with_capacity(arr.len());
                    for (idx, entry) in arr.into_iter().enumerate() {
                        let parsed: I = serde_json::from_value(entry)
                            .map_err(|e| de::Error::custom(format!("in included[{idx}]: {e}")))?;
                        out.push(parsed);
                    }
                    out
                }
                Some(_) => {
                    return Err(de::Error::custom("`included` must be a JSON array"));
                }
                None => Vec::new(),
            };
            Ok(Document::Data {
                data,
                included,
                meta,
                jsonapi,
                links,
            })
        } else if let Some(errors_value) = errors_value {
            let errors: Vec<ApiError> =
                serde_json::from_value(errors_value).map_err(de::Error::custom)?;
            Ok(Document::Errors {
                errors,
                meta,
                jsonapi,
                links,
            })
        } else if let Some(m) = meta {
            Ok(Document::Meta {
                meta: m,
                jsonapi,
                links,
            })
        } else {
            Err(de::Error::custom(
                "document must contain `data`, `errors`, or `meta`",
            ))
        }
    }
}

impl<P, I> Document<P, I> {
    /// Build an error document from one or more [`ApiError`]s.
    #[must_use]
    pub fn errors(errors: impl IntoIterator<Item = ApiError>) -> Document<P, I> {
        Document::Errors {
            errors: errors.into_iter().collect(),
            meta: None,
            jsonapi: None,
            links: None,
        }
    }

    /// Build a meta-only document.
    #[must_use]
    pub fn meta_only(meta: Meta) -> Document<P, I> {
        Document::Meta {
            meta,
            jsonapi: None,
            links: None,
        }
    }
}

impl<P, I: ResourceObject> Document<P, I> {
    /// Build a [`Registry`](crate::registry::Registry) from this document's `included` resources.
    /// Returns an empty registry for `Errors` and `Meta` variants.
    ///
    /// The included type `I` must implement [`ResourceObject`]. The default
    /// `I = Resource` always satisfies that; if you override `I` with a custom
    /// type that doesn't implement `ResourceObject`, `.registry()` becomes
    /// unavailable and you'll need to build the registry manually.
    ///
    /// # Examples
    ///
    /// ```
    /// # use jsonapi_core::{Document, Resource, ResourceObject};
    /// let json = r#"{
    ///     "data": {"type": "articles", "id": "1", "attributes": {"title": "Hi"},
    ///         "relationships": {"author": {"data": {"type": "people", "id": "9"}}}},
    ///     "included": [{"type": "people", "id": "9", "attributes": {"name": "Dan"}}]
    /// }"#;
    /// let doc: Document<Resource> = serde_json::from_str(json).unwrap();
    /// let registry = doc.registry().unwrap();
    ///
    /// let author: Resource = registry.get_by_id("people", "9").unwrap();
    /// assert_eq!(author.resource_id(), Some("9"));
    /// ```
    pub fn registry(&self) -> crate::Result<crate::registry::Registry> {
        match self {
            Document::Data { included, .. } => crate::registry::Registry::from_included(included),
            _ => Ok(crate::registry::Registry::new()),
        }
    }
}

impl<P, I> Document<P, I> {
    /// Consume the document and return the single primary resource.
    ///
    /// Returns [`Error::UnexpectedDocumentShape`](crate::Error::UnexpectedDocumentShape)
    /// if the document is a collection, null, errors, or meta-only.
    ///
    /// This is the typed-primary fast path: write
    /// `let article = doc.into_single()?;` instead of pattern-matching on
    /// [`Document`] and [`PrimaryData`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use jsonapi_core::{Document, Resource, ResourceObject};
    /// let json = r#"{"data":{"type":"articles","id":"1","attributes":{"title":"Hi"}}}"#;
    /// let doc: Document<Resource> = serde_json::from_str(json).unwrap();
    ///
    /// let article = doc.into_single().unwrap();
    /// assert_eq!(article.resource_id(), Some("1"));
    /// ```
    pub fn into_single(self) -> crate::Result<P> {
        match self {
            Document::Data {
                data: PrimaryData::Single(boxed),
                ..
            } => Ok(*boxed),
            Document::Data {
                data: PrimaryData::Many(_),
                ..
            } => Err(unexpected_shape("single resource", "resource collection")),
            Document::Data {
                data: PrimaryData::Null,
                ..
            } => Err(unexpected_shape("single resource", "null primary data")),
            Document::Errors { .. } => Err(unexpected_shape("single resource", "errors document")),
            Document::Meta { .. } => Err(unexpected_shape("single resource", "meta-only document")),
        }
    }

    /// Consume the document and return the primary resources as a [`Vec`].
    ///
    /// Returns [`Error::UnexpectedDocumentShape`](crate::Error::UnexpectedDocumentShape)
    /// if the document is a single resource, null, errors, or meta-only.
    ///
    /// # Examples
    ///
    /// ```
    /// # use jsonapi_core::{Document, Resource};
    /// let json = r#"{"data":[
    ///     {"type":"articles","id":"1","attributes":{"title":"A"}},
    ///     {"type":"articles","id":"2","attributes":{"title":"B"}}
    /// ]}"#;
    /// let doc: Document<Resource> = serde_json::from_str(json).unwrap();
    ///
    /// let articles = doc.into_many().unwrap();
    /// assert_eq!(articles.len(), 2);
    /// ```
    pub fn into_many(self) -> crate::Result<Vec<P>> {
        match self {
            Document::Data {
                data: PrimaryData::Many(items),
                ..
            } => Ok(items),
            Document::Data {
                data: PrimaryData::Single(_),
                ..
            } => Err(unexpected_shape("resource collection", "single resource")),
            Document::Data {
                data: PrimaryData::Null,
                ..
            } => Err(unexpected_shape("resource collection", "null primary data")),
            Document::Errors { .. } => {
                Err(unexpected_shape("resource collection", "errors document"))
            }
            Document::Meta { .. } => Err(unexpected_shape(
                "resource collection",
                "meta-only document",
            )),
        }
    }

    /// Consume the document and return its meta block.
    ///
    /// Succeeds for [`Document::Meta`] (the meta-only variant) and for
    /// [`Document::Data`] / [`Document::Errors`] when the top-level `meta`
    /// member is present. Returns
    /// [`Error::UnexpectedDocumentShape`](crate::Error::UnexpectedDocumentShape)
    /// when no meta is available.
    pub fn into_meta(self) -> crate::Result<Meta> {
        match self {
            Document::Meta { meta, .. } => Ok(meta),
            Document::Data {
                meta: Some(meta), ..
            } => Ok(meta),
            Document::Errors {
                meta: Some(meta), ..
            } => Ok(meta),
            Document::Data { .. } => Err(unexpected_shape(
                "meta-only or data-with-meta",
                "data document without meta",
            )),
            Document::Errors { .. } => Err(unexpected_shape(
                "meta-only or errors-with-meta",
                "errors document without meta",
            )),
        }
    }

    /// Borrow the single primary resource without consuming the document.
    ///
    /// See [`into_single`](Self::into_single) for the consuming version.
    pub fn try_as_single(&self) -> crate::Result<&P> {
        match self {
            Document::Data {
                data: PrimaryData::Single(boxed),
                ..
            } => Ok(boxed.as_ref()),
            Document::Data {
                data: PrimaryData::Many(_),
                ..
            } => Err(unexpected_shape("single resource", "resource collection")),
            Document::Data {
                data: PrimaryData::Null,
                ..
            } => Err(unexpected_shape("single resource", "null primary data")),
            Document::Errors { .. } => Err(unexpected_shape("single resource", "errors document")),
            Document::Meta { .. } => Err(unexpected_shape("single resource", "meta-only document")),
        }
    }

    /// Borrow the primary resource collection as a slice without consuming the document.
    ///
    /// See [`into_many`](Self::into_many) for the consuming version.
    pub fn try_as_many(&self) -> crate::Result<&[P]> {
        match self {
            Document::Data {
                data: PrimaryData::Many(items),
                ..
            } => Ok(items.as_slice()),
            Document::Data {
                data: PrimaryData::Single(_),
                ..
            } => Err(unexpected_shape("resource collection", "single resource")),
            Document::Data {
                data: PrimaryData::Null,
                ..
            } => Err(unexpected_shape("resource collection", "null primary data")),
            Document::Errors { .. } => {
                Err(unexpected_shape("resource collection", "errors document"))
            }
            Document::Meta { .. } => Err(unexpected_shape(
                "resource collection",
                "meta-only document",
            )),
        }
    }

    /// Borrow the primary data envelope without distinguishing single vs. many.
    ///
    /// Returns [`Error::UnexpectedDocumentShape`](crate::Error::UnexpectedDocumentShape)
    /// for [`Document::Errors`] and [`Document::Meta`].
    pub fn primary(&self) -> crate::Result<&PrimaryData<P>> {
        match self {
            Document::Data { data, .. } => Ok(data),
            Document::Errors { .. } => Err(unexpected_shape("data document", "errors document")),
            Document::Meta { .. } => Err(unexpected_shape("data document", "meta-only document")),
        }
    }

    /// Borrow the document's `included` slice. Returns an empty slice for
    /// [`Document::Errors`] and [`Document::Meta`] — cardinality is always
    /// "zero or more", never an error.
    #[must_use]
    pub fn included(&self) -> &[I] {
        match self {
            Document::Data { included, .. } => included.as_slice(),
            _ => &[],
        }
    }
}

#[inline]
fn unexpected_shape(expected: &'static str, found: &'static str) -> crate::Error {
    crate::Error::UnexpectedDocumentShape { expected, found }
}

impl<P, I> Document<P, I>
where
    P: ResourceObject + DeserializeOwned,
    I: DeserializeOwned,
{
    /// Parse a JSON:API document from a string with structural pre-validation.
    ///
    /// Identical in success cases to `serde_json::from_str::<Document<P, I>>(s)`,
    /// but surfaces structurally-detectable errors as typed
    /// [`Error`](crate::Error) variants —
    /// [`TypeMismatch`](crate::Error::TypeMismatch),
    /// [`MalformedRelationship`](crate::Error::MalformedRelationship),
    /// [`MissingAttribute`](crate::Error::MissingAttribute), and
    /// [`FullLinkageViolation`](crate::Error::FullLinkageViolation) —
    /// rather than opaque [`serde_json::Error`] strings. Consumers can map
    /// each typed error to the right HTTP status (e.g. 502 for type
    /// mismatch — upstream sent the wrong shape — vs. 422 for required
    /// attributes the consumer's schema declares but the upstream omitted).
    ///
    /// # Pre-pass walk order
    ///
    /// First error wins, in this order:
    ///
    /// 1. [`TypeMismatch`](crate::Error::TypeMismatch) on primary data.
    /// 2. [`MissingAttribute`](crate::Error::MissingAttribute) on primary data.
    /// 3. [`MalformedRelationship`](crate::Error::MalformedRelationship) on primary data.
    /// 4. [`FullLinkageViolation`](crate::Error::FullLinkageViolation) across the document.
    ///
    /// # `Document<Resource>` semantics
    ///
    /// When the primary type `P` is the dynamic [`Resource`](crate::Resource),
    /// the type check and required-attribute check are skipped (open-set
    /// primary type). The relationship walk and full-linkage check still run,
    /// so `Document::<Resource>::parse` is useful for validating compound
    /// documents with arbitrary primary shapes.
    ///
    /// # Full-linkage check
    ///
    /// When `included` is present and non-empty, every included resource must be
    /// referenced by at least one resource identifier object elsewhere in the
    /// document — whether in the primary data's relationship linkage or in
    /// another resource's — per JSON:API's full-linkage requirement for compound
    /// documents. An unreferenced included resource is a
    /// [`FullLinkageViolation`](crate::Error::FullLinkageViolation).
    ///
    /// This does *not* require that every relationship reference be present in
    /// `included`: partial-include responses, whose linkage points at resources
    /// the client did not request, are valid and parse cleanly. The check is a
    /// no-op when `included` is absent or empty. An included resource identified
    /// only by `lid` is matched against `lid` linkage.
    ///
    /// # Examples
    ///
    /// Happy path — parse, then take the typed primary:
    ///
    /// ```
    /// # use jsonapi_core::{Document, Resource, ResourceObject};
    /// let json = r#"{"data":{"type":"articles","id":"1","attributes":{"title":"Hi"}}}"#;
    /// let doc = Document::<Resource>::parse(json).unwrap();
    /// assert_eq!(doc.into_single().unwrap().resource_id(), Some("1"));
    /// ```
    ///
    /// Unlike `serde_json::from_str`, a structural defect surfaces as a typed
    /// [`Error`](crate::Error). Here `included` carries a `people:1` that no
    /// relationship references — a full-linkage violation:
    ///
    /// ```
    /// # use jsonapi_core::{Document, Error, Resource};
    /// let json = r#"{
    ///     "data": {"type": "articles", "id": "1", "attributes": {"title": "Hi"},
    ///         "relationships": {"author": {"data": {"type": "people", "id": "9"}}}},
    ///     "included": [
    ///         {"type": "people", "id": "9", "attributes": {"name": "Dan"}},
    ///         {"type": "people", "id": "1", "attributes": {"name": "Other"}}
    ///     ]
    /// }"#;
    /// let err = Document::<Resource>::parse(json).unwrap_err();
    /// assert!(matches!(err, Error::FullLinkageViolation { .. }));
    /// ```
    pub fn parse(s: &str) -> crate::Result<Self> {
        let value: serde_json::Value = serde_json::from_str(s)?;
        Self::from_value(value)
    }

    /// Parse a JSON:API document from a byte slice. See [`Document::parse`]
    /// for semantics.
    pub fn from_slice(bytes: &[u8]) -> crate::Result<Self> {
        let value: serde_json::Value = serde_json::from_slice(bytes)?;
        Self::from_value(value)
    }

    /// Parse bytes and return the single primary resource in one step — the
    /// fold of [`from_slice`](Self::from_slice) and
    /// [`into_single`](Self::into_single).
    ///
    /// Fails if the bytes aren't a valid JSON:API document (see
    /// [`from_slice`](Self::from_slice)) or the document isn't a single
    /// resource (see [`into_single`](Self::into_single)). Use
    /// [`from_slice`](Self::from_slice) directly when you also need the
    /// document's `included` or `meta`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use jsonapi_core::{Document, Resource, ResourceObject};
    /// let json = br#"{"data":{"type":"articles","id":"1","attributes":{"title":"Hi"}}}"#;
    /// let article = Document::<Resource>::parse_single(json).unwrap();
    /// assert_eq!(article.resource_id(), Some("1"));
    /// ```
    pub fn parse_single(bytes: &[u8]) -> crate::Result<P> {
        Self::from_slice(bytes)?.into_single()
    }

    /// Parse bytes and return the primary resources as a [`Vec`] in one step —
    /// the fold of [`from_slice`](Self::from_slice) and
    /// [`into_many`](Self::into_many).
    ///
    /// Fails if the bytes aren't a valid JSON:API document (see
    /// [`from_slice`](Self::from_slice)) or the document isn't a collection
    /// (see [`into_many`](Self::into_many)). Use
    /// [`from_slice`](Self::from_slice) directly when you also need the
    /// document's `included` or `meta`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use jsonapi_core::{Document, Resource};
    /// let json = br#"{"data":[
    ///     {"type":"articles","id":"1","attributes":{"title":"A"}},
    ///     {"type":"articles","id":"2","attributes":{"title":"B"}}
    /// ]}"#;
    /// let articles = Document::<Resource>::parse_many(json).unwrap();
    /// assert_eq!(articles.len(), 2);
    /// ```
    pub fn parse_many(bytes: &[u8]) -> crate::Result<Vec<P>> {
        Self::from_slice(bytes)?.into_many()
    }

    /// Parse a JSON:API document from a `serde_json::Value` with structural
    /// pre-validation. See [`Document::parse`] for semantics.
    pub fn from_value(value: serde_json::Value) -> crate::Result<Self> {
        prevalidate::<P>(&value)?;
        serde_json::from_value(value).map_err(crate::Error::Json)
    }
}

/// A set of `(type, identifier)` pairs borrowed from the wire payload.
type RefSet<'a> = std::collections::HashSet<(&'a str, &'a str)>;

/// Collect every resource identifier that appears in `relationships.*.data`
/// linkage across the primary data *and* the included resources. Per JSON:API's
/// full-linkage rule, an included resource counts as referenced if any such
/// identifier points at it — whether from primary data or from another resource.
///
/// The returned pair is `(id-references, lid-references)`, tracked separately so
/// that an included resource identified by `id` is only matched by `id` linkage,
/// and one identified by `lid` only by `lid` linkage.
fn collect_references(value: &serde_json::Value) -> (RefSet<'_>, RefSet<'_>) {
    let mut ref_ids = std::collections::HashSet::new();
    let mut ref_lids = std::collections::HashSet::new();

    fn add_identifier<'a>(
        identity: &'a serde_json::Value,
        ref_ids: &mut RefSet<'a>,
        ref_lids: &mut RefSet<'a>,
    ) {
        let Some(obj) = identity.as_object() else {
            return;
        };
        let Some(type_) = obj.get("type").and_then(|v| v.as_str()) else {
            return;
        };
        if let Some(id) = obj.get("id").and_then(|v| v.as_str()) {
            ref_ids.insert((type_, id));
        }
        if let Some(lid) = obj.get("lid").and_then(|v| v.as_str()) {
            ref_lids.insert((type_, lid));
        }
    }

    fn walk_resource<'a>(
        res: &'a serde_json::Value,
        ref_ids: &mut RefSet<'a>,
        ref_lids: &mut RefSet<'a>,
    ) {
        let Some(rels) = res.get("relationships").and_then(|v| v.as_object()) else {
            return;
        };
        for rel in rels.values() {
            let Some(data) = rel.get("data") else {
                continue;
            };
            match data {
                serde_json::Value::Object(_) => add_identifier(data, ref_ids, ref_lids),
                serde_json::Value::Array(arr) => {
                    for entry in arr {
                        add_identifier(entry, ref_ids, ref_lids);
                    }
                }
                _ => {}
            }
        }
    }

    if let Some(data) = value.get("data") {
        match data {
            serde_json::Value::Object(_) => walk_resource(data, &mut ref_ids, &mut ref_lids),
            serde_json::Value::Array(arr) => {
                for item in arr {
                    walk_resource(item, &mut ref_ids, &mut ref_lids);
                }
            }
            _ => {}
        }
    }
    if let Some(arr) = value.get("included").and_then(|v| v.as_array()) {
        for res in arr {
            walk_resource(res, &mut ref_ids, &mut ref_lids);
        }
    }

    (ref_ids, ref_lids)
}

/// Full-linkage check (JSON:API compound documents): every resource in a
/// non-empty `included` array must be referenced by at least one resource
/// identifier object elsewhere in the document. The empty/absent case is a
/// no-op — there is no compound resolution to validate.
fn check_full_linkage(value: &serde_json::Value) -> crate::Result<()> {
    let Some(included) = value.get("included").and_then(|v| v.as_array()) else {
        return Ok(());
    };
    if included.is_empty() {
        return Ok(());
    }

    let (ref_ids, ref_lids) = collect_references(value);

    for (idx, res) in included.iter().enumerate() {
        let Some(obj) = res.as_object() else {
            continue;
        };
        let Some(type_) = obj.get("type").and_then(|v| v.as_str()) else {
            continue;
        };
        let id = obj.get("id").and_then(|v| v.as_str());
        let lid = obj.get("lid").and_then(|v| v.as_str());

        // An included resource with no identifier at all is left to the regular
        // Deserialize impl to reject.
        if id.is_none() && lid.is_none() {
            continue;
        }

        let linked = id.is_some_and(|id| ref_ids.contains(&(type_, id)))
            || lid.is_some_and(|lid| ref_lids.contains(&(type_, lid)));

        if !linked {
            return Err(crate::Error::FullLinkageViolation {
                r#type: type_.to_string(),
                // At least one of `id`/`lid` is Some here: the no-identifier
                // case was skipped by the guard above.
                id: id
                    .or(lid)
                    .expect("guarded: id or lid is present")
                    .to_string(),
                location: format!("included[{idx}]"),
            });
        }
    }

    Ok(())
}

/// Structural pre-pass: catches type mismatches and malformed relationships
/// before the generated `Deserialize` runs and converts them to typed errors.
fn prevalidate<P: ResourceObject>(value: &serde_json::Value) -> crate::Result<()> {
    let info = P::type_info();
    let aliases = P::required_attribute_aliases();

    let obj = match value.as_object() {
        Some(obj) => obj,
        // Non-object payloads are caught by the regular Deserialize impl.
        None => return Ok(()),
    };

    // A document must not carry both `data` and `errors` (JSON:API 1.1 §7.1).
    if obj.contains_key("data") && obj.contains_key("errors") {
        return Err(crate::Error::Structure(
            "document must not contain both `data` and `errors`".into(),
        ));
    }

    let Some(data) = obj.get("data") else {
        // Errors / meta documents do not carry primary data; nothing to validate.
        return Ok(());
    };

    match data {
        serde_json::Value::Object(_) => {
            check_resource_full(data, &|| "data".to_string(), &info, aliases)?;
        }
        serde_json::Value::Array(arr) => {
            for (idx, item) in arr.iter().enumerate() {
                check_resource_full(item, &|| format!("data[{idx}]"), &info, aliases)?;
            }
        }
        // Null primary data is always valid structurally.
        _ => {}
    }

    // Full-linkage runs last: the per-resource shape checks above (type,
    // required attributes, malformed relationships) take precedence so their
    // errors win. Full linkage flags included resources nothing references; it
    // does *not* require that every reference be included, so partial-include
    // responses are accepted.
    check_full_linkage(value)?;

    Ok(())
}

fn check_resource_full(
    item: &serde_json::Value,
    location: &dyn Fn() -> String,
    info: &crate::TypeInfo,
    aliases: &[&[&str]],
) -> crate::Result<()> {
    let obj = match item.as_object() {
        Some(o) => o,
        None => return Ok(()),
    };

    // Only run the type check when P carries a known wire type — dynamic
    // resources (Resource) have an empty type_name, in which case any
    // wire-side `type` is acceptable.
    if !info.type_name.is_empty()
        && let Some(serde_json::Value::String(got)) = obj.get("type")
        && got != info.type_name
    {
        return Err(crate::Error::TypeMismatch {
            expected: info.type_name,
            got: got.clone(),
            location: location(),
        });
    }

    // Required-attribute check.
    if !info.type_name.is_empty() && !info.required_attribute_names.is_empty() {
        match obj.get("attributes") {
            Some(serde_json::Value::Object(attrs)) => {
                for (index, &required) in info.required_attribute_names.iter().enumerate() {
                    // Accept exactly the keys the derived deserializer accepts
                    // (its fuzzy aliases), or the wire name alone when there is
                    // no alias list for this name. A list that does not contain
                    // the name belongs to some other name (a manual `type_info`
                    // with different required attributes), so it is ignored.
                    let present = match aliases.get(index) {
                        Some(list) if list.contains(&required) => {
                            list.iter().any(|alias| attrs.contains_key(*alias))
                        }
                        _ => attrs.contains_key(required),
                    };
                    if !present {
                        return Err(crate::Error::MissingAttribute {
                            resource_type: info.type_name,
                            attribute: required,
                            location: location(),
                        });
                    }
                }
            }
            None => {
                return Err(crate::Error::MissingAttribute {
                    resource_type: info.type_name,
                    attribute: info.required_attribute_names[0],
                    location: location(),
                });
            }
            Some(_) => {
                // attributes present but not an object — let serde produce
                // the structural error.
            }
        }
    }

    if let Some(rels) = obj.get("relationships").and_then(|v| v.as_object()) {
        for (name, rel_value) in rels {
            check_relationship(name, rel_value, location)?;
        }
    }

    Ok(())
}

fn check_relationship(
    name: &str,
    rel_value: &serde_json::Value,
    location: &dyn Fn() -> String,
) -> crate::Result<()> {
    let rel_obj = rel_value
        .as_object()
        .ok_or_else(|| crate::Error::MalformedRelationship {
            name: name.to_string(),
            location: location(),
            reason: "relationship value must be an object".into(),
        })?;

    // A relationship may omit `data` (links/meta only), but if `data` is
    // present it must be null, an object, or an array. Reference-to-included
    // resolution is validated separately by the full-linkage pass, which walks
    // the whole document rather than the primary data alone.
    if let Some(data) = rel_obj.get("data") {
        match data {
            serde_json::Value::Null
            | serde_json::Value::Object(_)
            | serde_json::Value::Array(_) => {}
            other => {
                let kind = match other {
                    serde_json::Value::Bool(_) => "boolean",
                    serde_json::Value::Number(_) => "number",
                    serde_json::Value::String(_) => "string",
                    _ => "unknown",
                };
                return Err(crate::Error::MalformedRelationship {
                    name: name.to_string(),
                    location: location(),
                    reason: format!("`data` must be null, an object, or an array; got {kind}"),
                });
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod prepass_helpers {
    use super::*;

    #[test]
    fn collect_references_gathers_primary_and_included_linkage() {
        let v: serde_json::Value = serde_json::from_str(
            r#"{
                "data": {
                    "type": "articles", "id": "1",
                    "relationships": {
                        "author": { "data": { "type": "people", "id": "9" } },
                        "tags": { "data": [{ "type": "tags", "id": "5" }] }
                    }
                },
                "included": [
                    {
                        "type": "people", "id": "9",
                        "relationships": {
                            "org": { "data": { "type": "orgs", "id": "42" } }
                        }
                    }
                ]
            }"#,
        )
        .unwrap();
        let (ref_ids, _ref_lids) = collect_references(&v);
        assert!(ref_ids.contains(&("people", "9")));
        assert!(ref_ids.contains(&("tags", "5")));
        // Transitive linkage from an included resource is collected too.
        assert!(ref_ids.contains(&("orgs", "42")));
    }

    #[test]
    fn collect_references_separates_id_and_lid() {
        let v: serde_json::Value = serde_json::from_str(
            r#"{
                "data": {
                    "type": "articles", "id": "1",
                    "relationships": {
                        "author": { "data": { "type": "people", "lid": "tmp-1" } }
                    }
                }
            }"#,
        )
        .unwrap();
        let (ref_ids, ref_lids) = collect_references(&v);
        assert!(ref_ids.is_empty());
        assert!(ref_lids.contains(&("people", "tmp-1")));
    }

    #[test]
    fn full_linkage_passes_when_every_included_is_referenced() {
        let v: serde_json::Value = serde_json::from_str(
            r#"{
                "data": {
                    "type": "articles", "id": "1",
                    "relationships": {
                        "author": { "data": { "type": "people", "id": "9" } }
                    }
                },
                "included": [ { "type": "people", "id": "9", "attributes": {} } ]
            }"#,
        )
        .unwrap();
        assert!(check_full_linkage(&v).is_ok());
    }

    #[test]
    fn full_linkage_accepts_partial_include_reference_not_in_included() {
        // `author` references people:9, which is NOT in `included`. Only the
        // requested comments are compiled, and they are referenced. Valid.
        let v: serde_json::Value = serde_json::from_str(
            r#"{
                "data": {
                    "type": "articles", "id": "1",
                    "relationships": {
                        "author": { "data": { "type": "people", "id": "9" } },
                        "comments": { "data": [{ "type": "comments", "id": "5" }] }
                    }
                },
                "included": [ { "type": "comments", "id": "5", "attributes": {} } ]
            }"#,
        )
        .unwrap();
        assert!(check_full_linkage(&v).is_ok());
    }

    #[test]
    fn full_linkage_fails_for_unreferenced_included_resource() {
        let v: serde_json::Value = serde_json::from_str(
            r#"{
                "data": {
                    "type": "articles", "id": "1",
                    "relationships": {
                        "author": { "data": { "type": "people", "id": "9" } }
                    }
                },
                "included": [
                    { "type": "people", "id": "9", "attributes": {} },
                    { "type": "tags", "id": "99", "attributes": {} }
                ]
            }"#,
        )
        .unwrap();
        let err = check_full_linkage(&v).unwrap_err();
        assert!(
            matches!(
                &err,
                crate::Error::FullLinkageViolation { r#type: type_, id, location }
                    if type_ == "tags" && id == "99" && location == "included[1]"
            ),
            "got: {err:?}",
        );
    }

    #[test]
    fn full_linkage_satisfied_by_transitive_reference_from_another_included() {
        // orgs:42 is referenced only by another included resource (people:9),
        // not by primary data. Full linkage is still satisfied.
        let v: serde_json::Value = serde_json::from_str(
            r#"{
                "data": {
                    "type": "articles", "id": "1",
                    "relationships": {
                        "author": { "data": { "type": "people", "id": "9" } }
                    }
                },
                "included": [
                    {
                        "type": "people", "id": "9",
                        "relationships": {
                            "org": { "data": { "type": "orgs", "id": "42" } }
                        }
                    },
                    { "type": "orgs", "id": "42", "attributes": {} }
                ]
            }"#,
        )
        .unwrap();
        assert!(check_full_linkage(&v).is_ok());
    }

    #[test]
    fn full_linkage_matches_lid_identified_included_against_lid_linkage() {
        let v: serde_json::Value = serde_json::from_str(
            r#"{
                "data": {
                    "type": "articles", "id": "1",
                    "relationships": {
                        "author": { "data": { "type": "people", "lid": "tmp-1" } }
                    }
                },
                "included": [ { "type": "people", "lid": "tmp-1", "attributes": {} } ]
            }"#,
        )
        .unwrap();
        assert!(check_full_linkage(&v).is_ok());
    }

    #[test]
    fn full_linkage_skips_absent_or_empty_included() {
        let absent: serde_json::Value = serde_json::from_str(r#"{ "data": null }"#).unwrap();
        assert!(check_full_linkage(&absent).is_ok());

        let empty: serde_json::Value =
            serde_json::from_str(r#"{ "data": null, "included": [] }"#).unwrap();
        assert!(check_full_linkage(&empty).is_ok());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Resource;

    /// An alias list is used only for the name it belongs to: a list that
    /// does not contain the required name (a manual `type_info` whose required
    /// names differ from the derive's) is ignored, so the exact key is needed.
    #[test]
    fn alias_list_for_another_name_is_ignored() {
        let info = crate::TypeInfo::new("users", &["firstName", "lastName"], &[])
            .with_required_attributes(&["lastName"]);
        // What `#[derive(JsonApi)]` emits for a camelCase `first_name`.
        let aliases: &[&[&str]] = &[&["firstName", "first_name", "first-name"]];

        let check = |attributes: serde_json::Value| {
            let item = serde_json::json!({"type": "users", "id": "1", "attributes": attributes});
            check_resource_full(&item, &|| "data".to_string(), &info, aliases)
        };
        // The exact name passes ...
        check(serde_json::json!({"lastName": "B"})).unwrap();
        // ... and an alias of another name does not stand in for it.
        assert!(matches!(
            check(serde_json::json!({"first_name": "A"})),
            Err(crate::Error::MissingAttribute {
                attribute: "lastName",
                ..
            })
        ));
    }

    /// An alias list that contains the required name widens it to the
    /// listed keys and no others.
    #[test]
    fn alias_list_for_the_name_accepts_exactly_its_keys() {
        let info = crate::TypeInfo::new("users", &["firstName"], &[])
            .with_required_attributes(&["firstName"]);
        let aliases: &[&[&str]] = &[&["firstName", "first_name", "first-name"]];
        let check = |attributes: serde_json::Value| {
            let item = serde_json::json!({"type": "users", "id": "1", "attributes": attributes});
            check_resource_full(&item, &|| "data".to_string(), &info, aliases)
        };
        for key in ["firstName", "first_name", "first-name"] {
            check(serde_json::json!({key: "A"})).unwrap();
        }
        assert!(check(serde_json::json!({"firstname": "A"})).is_err());
        // No alias list: exact key only, as in 1.0.
        let item =
            serde_json::json!({"type": "users", "id": "1", "attributes": {"first_name": "A"}});
        assert!(check_resource_full(&item, &|| "data".to_string(), &info, &[]).is_err());
    }

    #[test]
    fn test_primary_data_null() {
        let json = "null";
        let data: PrimaryData<Resource> = serde_json::from_str(json).unwrap();
        assert!(matches!(data, PrimaryData::Null));
        assert_eq!(serde_json::to_string(&data).unwrap(), json);
    }

    #[test]
    fn test_primary_data_single() {
        let json = r#"{"type":"articles","id":"1","attributes":{"title":"Hello"}}"#;
        let data: PrimaryData<Resource> = serde_json::from_str(json).unwrap();
        match &data {
            PrimaryData::Single(r) => assert_eq!(r.resource_type(), "articles"),
            _ => panic!("expected Single"),
        }
    }

    #[test]
    fn test_primary_data_many() {
        let json = r#"[{"type":"articles","id":"1","attributes":{}},{"type":"articles","id":"2","attributes":{}}]"#;
        let data: PrimaryData<Resource> = serde_json::from_str(json).unwrap();
        match &data {
            PrimaryData::Many(v) => assert_eq!(v.len(), 2),
            _ => panic!("expected Many"),
        }
    }

    #[test]
    fn test_document_data() {
        let json = r#"{
            "data": {"type":"articles","id":"1","attributes":{"title":"Hello"}},
            "jsonapi": {"version":"1.1"}
        }"#;
        let doc: Document<Resource> = serde_json::from_str(json).unwrap();
        match &doc {
            Document::Data { data, jsonapi, .. } => {
                assert!(matches!(data, PrimaryData::Single(_)));
                assert_eq!(jsonapi.as_ref().unwrap().version.as_deref(), Some("1.1"));
            }
            _ => panic!("expected Document::Data"),
        }
    }

    #[test]
    fn test_document_data_collection() {
        let json = r#"{"data":[{"type":"articles","id":"1","attributes":{}},{"type":"articles","id":"2","attributes":{}}]}"#;
        let doc: Document<Resource> = serde_json::from_str(json).unwrap();
        match &doc {
            Document::Data {
                data: PrimaryData::Many(v),
                ..
            } => assert_eq!(v.len(), 2),
            _ => panic!("expected Document::Data with Many"),
        }
    }

    #[test]
    fn test_document_data_null() {
        let json = r#"{"data":null}"#;
        let doc: Document<Resource> = serde_json::from_str(json).unwrap();
        match &doc {
            Document::Data {
                data: PrimaryData::Null,
                ..
            } => {}
            _ => panic!("expected Document::Data with Null"),
        }
    }

    #[test]
    fn test_document_errors() {
        let json = r#"{"errors":[{"status":"404","title":"Not Found"}]}"#;
        let doc: Document<Resource> = serde_json::from_str(json).unwrap();
        match &doc {
            Document::Errors { errors, .. } => {
                assert_eq!(errors.len(), 1);
                assert_eq!(errors[0].status.as_deref(), Some("404"));
            }
            _ => panic!("expected Document::Errors"),
        }
    }

    #[test]
    fn test_document_meta_only() {
        let json = r#"{"meta":{"total":0}}"#;
        let doc: Document<Resource> = serde_json::from_str(json).unwrap();
        assert!(matches!(doc, Document::Meta { .. }));
    }

    #[test]
    fn test_document_rejects_data_and_errors() {
        let json = r#"{"data":null,"errors":[]}"#;
        let result: std::result::Result<Document<Resource>, _> = serde_json::from_str(json);
        assert!(result.is_err());
    }

    #[test]
    fn test_document_with_included() {
        let json = r#"{
            "data": {"type":"articles","id":"1","attributes":{"title":"Hello"}},
            "included": [{"type":"people","id":"9","attributes":{"name":"Dan"}}]
        }"#;
        let doc: Document<Resource> = serde_json::from_str(json).unwrap();
        match &doc {
            Document::Data { included, .. } => {
                assert_eq!(included.len(), 1);
                assert_eq!(included[0].resource_type(), "people");
            }
            _ => panic!("expected Document::Data"),
        }
    }

    #[test]
    fn test_document_data_round_trip() {
        let doc: Document<Resource> = Document::Data {
            data: PrimaryData::Single(Box::new(Resource {
                r#type: "articles".into(),
                id: Some("1".into()),
                lid: None,
                attributes: serde_json::json!({"title": "Hello"}),
                relationships: std::collections::BTreeMap::new(),
                links: None,
                meta: None,
            })),
            included: vec![],
            meta: None,
            jsonapi: None,
            links: None,
        };
        let json = serde_json::to_string(&doc).unwrap();
        let deserialized: Document<Resource> = serde_json::from_str(&json).unwrap();
        match (&doc, &deserialized) {
            (Document::Data { data: d1, .. }, Document::Data { data: d2, .. }) => match (d1, d2) {
                (PrimaryData::Single(a), PrimaryData::Single(b)) => {
                    assert_eq!(a.r#type, b.r#type);
                    assert_eq!(a.id, b.id);
                }
                _ => panic!("mismatch"),
            },
            _ => panic!("mismatch"),
        }
    }

    #[test]
    fn test_document_errors_round_trip() {
        let doc: Document<Resource> = Document::Errors {
            errors: vec![ApiError {
                id: None,
                links: None,
                status: Some("500".into()),
                code: None,
                title: Some("Internal Server Error".into()),
                detail: None,
                source: None,
                meta: None,
            }],
            meta: None,
            jsonapi: None,
            links: None,
        };
        let json = serde_json::to_string(&doc).unwrap();
        let deserialized: Document<Resource> = serde_json::from_str(&json).unwrap();
        assert!(matches!(deserialized, Document::Errors { .. }));
    }

    #[test]
    fn test_document_registry_with_included() {
        let json = r#"{
            "data": {"type":"articles","id":"1","attributes":{"title":"Hello"}},
            "included": [{"type":"people","id":"9","attributes":{"name":"Dan"}}]
        }"#;
        let doc: Document<Resource> = serde_json::from_str(json).unwrap();
        let registry = doc.registry().unwrap();
        let person: Resource = registry.get_by_id("people", "9").unwrap();
        assert_eq!(person.attributes["name"], "Dan");
    }

    #[test]
    fn test_document_registry_empty_included() {
        let json = r#"{"data":{"type":"articles","id":"1","attributes":{}}}"#;
        let doc: Document<Resource> = serde_json::from_str(json).unwrap();
        let registry = doc.registry().unwrap();
        let result: std::result::Result<Resource, _> = registry.get_by_id("people", "9");
        assert!(result.is_err());
    }

    #[test]
    fn test_document_registry_errors_variant() {
        let json = r#"{"errors":[{"status":"404","title":"Not Found"}]}"#;
        let doc: Document<Resource> = serde_json::from_str(json).unwrap();
        let registry = doc.registry().unwrap();
        let result: std::result::Result<Resource, _> = registry.get_by_id("people", "9");
        assert!(result.is_err());
    }

    // ----- Document accessors (improvement #1) -----

    fn single_doc_json() -> &'static str {
        r#"{"data":{"type":"articles","id":"1","attributes":{"title":"Hello"}}}"#
    }

    fn many_doc_json() -> &'static str {
        r#"{"data":[{"type":"articles","id":"1","attributes":{}},{"type":"articles","id":"2","attributes":{}}]}"#
    }

    fn null_doc_json() -> &'static str {
        r#"{"data":null}"#
    }

    fn errors_doc_json() -> &'static str {
        r#"{"errors":[{"status":"404","title":"Not Found"}]}"#
    }

    fn meta_doc_json() -> &'static str {
        r#"{"meta":{"total":42}}"#
    }

    #[test]
    fn into_single_returns_resource() {
        let doc: Document<Resource> = serde_json::from_str(single_doc_json()).unwrap();
        let resource = doc.into_single().unwrap();
        assert_eq!(resource.resource_type(), "articles");
        assert_eq!(resource.resource_id(), Some("1"));
    }

    #[test]
    fn into_single_rejects_collection() {
        let doc: Document<Resource> = serde_json::from_str(many_doc_json()).unwrap();
        let err = doc.into_single().unwrap_err();
        match err {
            crate::Error::UnexpectedDocumentShape { expected, found } => {
                assert_eq!(expected, "single resource");
                assert_eq!(found, "resource collection");
            }
            other => panic!("unexpected error: {other:?}"),
        }
    }

    #[test]
    fn into_single_rejects_null() {
        let doc: Document<Resource> = serde_json::from_str(null_doc_json()).unwrap();
        let err = doc.into_single().unwrap_err();
        assert!(matches!(
            err,
            crate::Error::UnexpectedDocumentShape {
                found: "null primary data",
                ..
            }
        ));
    }

    #[test]
    fn into_single_rejects_errors() {
        let doc: Document<Resource> = serde_json::from_str(errors_doc_json()).unwrap();
        let err = doc.into_single().unwrap_err();
        assert!(matches!(
            err,
            crate::Error::UnexpectedDocumentShape {
                found: "errors document",
                ..
            }
        ));
    }

    #[test]
    fn into_single_rejects_meta() {
        let doc: Document<Resource> = serde_json::from_str(meta_doc_json()).unwrap();
        let err = doc.into_single().unwrap_err();
        assert!(matches!(
            err,
            crate::Error::UnexpectedDocumentShape {
                found: "meta-only document",
                ..
            }
        ));
    }

    #[test]
    fn into_many_returns_collection() {
        let doc: Document<Resource> = serde_json::from_str(many_doc_json()).unwrap();
        let resources = doc.into_many().unwrap();
        assert_eq!(resources.len(), 2);
        assert_eq!(resources[0].resource_id(), Some("1"));
        assert_eq!(resources[1].resource_id(), Some("2"));
    }

    #[test]
    fn into_many_rejects_single() {
        let doc: Document<Resource> = serde_json::from_str(single_doc_json()).unwrap();
        let err = doc.into_many().unwrap_err();
        assert!(matches!(
            err,
            crate::Error::UnexpectedDocumentShape {
                expected: "resource collection",
                found: "single resource",
            }
        ));
    }

    #[test]
    fn into_meta_returns_meta() {
        let doc: Document<Resource> = serde_json::from_str(meta_doc_json()).unwrap();
        let meta = doc.into_meta().unwrap();
        assert_eq!(meta["total"], 42);
    }

    #[test]
    fn into_meta_returns_meta_from_data_doc() {
        let json = r#"{"data":{"type":"articles","id":"1","attributes":{}},"meta":{"page":7}}"#;
        let doc: Document<Resource> = serde_json::from_str(json).unwrap();
        let meta = doc.into_meta().unwrap();
        assert_eq!(meta["page"], 7);
    }

    #[test]
    fn into_meta_rejects_data_without_meta() {
        let doc: Document<Resource> = serde_json::from_str(single_doc_json()).unwrap();
        let err = doc.into_meta().unwrap_err();
        assert!(matches!(
            err,
            crate::Error::UnexpectedDocumentShape {
                found: "data document without meta",
                ..
            }
        ));
    }

    #[test]
    fn as_single_borrows_without_consuming() {
        let doc: Document<Resource> = serde_json::from_str(single_doc_json()).unwrap();
        let r1 = doc.try_as_single().unwrap();
        assert_eq!(r1.resource_id(), Some("1"));
        // Doc is still usable.
        let r2 = doc.try_as_single().unwrap();
        assert_eq!(r2.resource_id(), Some("1"));
    }

    #[test]
    fn as_many_borrows_slice() {
        let doc: Document<Resource> = serde_json::from_str(many_doc_json()).unwrap();
        let slice = doc.try_as_many().unwrap();
        assert_eq!(slice.len(), 2);
        // Doc is still usable for further borrows.
        let _ = doc.try_as_many().unwrap();
    }

    #[test]
    fn primary_returns_envelope() {
        let doc: Document<Resource> = serde_json::from_str(many_doc_json()).unwrap();
        match doc.primary().unwrap() {
            PrimaryData::Many(v) => assert_eq!(v.len(), 2),
            _ => panic!("expected Many"),
        }
    }

    #[test]
    fn primary_rejects_errors() {
        let doc: Document<Resource> = serde_json::from_str(errors_doc_json()).unwrap();
        let err = doc.primary().unwrap_err();
        assert!(matches!(
            err,
            crate::Error::UnexpectedDocumentShape {
                expected: "data document",
                found: "errors document",
            }
        ));
    }

    #[test]
    fn included_returns_slice_for_data() {
        let json = r#"{
            "data": {"type":"articles","id":"1","attributes":{"title":"Hello"}},
            "included": [{"type":"people","id":"9","attributes":{"name":"Dan"}}]
        }"#;
        let doc: Document<Resource> = serde_json::from_str(json).unwrap();
        assert_eq!(doc.included().len(), 1);
        assert_eq!(doc.included()[0].resource_type(), "people");
    }

    #[test]
    fn included_returns_empty_for_errors_and_meta() {
        let errors: Document<Resource> = serde_json::from_str(errors_doc_json()).unwrap();
        assert!(errors.included().is_empty());

        let meta: Document<Resource> = serde_json::from_str(meta_doc_json()).unwrap();
        assert!(meta.included().is_empty());
    }

    // ----- Document constructors -----

    #[test]
    fn document_errors_constructor_builds_errors_variant() {
        let doc = Document::<Resource>::errors([ApiError {
            status: Some("404".into()),
            title: Some("Not Found".into()),
            ..Default::default()
        }]);
        assert!(matches!(doc, Document::Errors { .. }));
    }

    #[test]
    fn document_meta_only_constructor_builds_meta_variant() {
        let mut m = serde_json::Map::new();
        m.insert("total".into(), serde_json::json!(3));
        let doc = Document::<Resource>::meta_only(m);
        assert!(matches!(doc, Document::Meta { .. }));
    }
}
