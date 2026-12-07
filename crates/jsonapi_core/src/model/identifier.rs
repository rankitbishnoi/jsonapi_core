use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::Meta;

/// Server-assigned `id` vs client-local `lid` (JSON:API 1.1).
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Identity {
    /// Server-assigned identifier.
    Id(String),
    /// Client-generated local identifier (JSON:API 1.1).
    Lid(String),
}

impl Identity {
    /// `Some(&str)` for a server-assigned `Id`, `None` for `Lid` or future
    /// `#[non_exhaustive]` variants.
    #[must_use]
    pub fn as_id(&self) -> Option<&str> {
        match self {
            Identity::Id(id) => Some(id),
            _ => None,
        }
    }

    /// `Some(&str)` for a client-local `Lid`, `None` for `Id` or future
    /// `#[non_exhaustive]` variants.
    #[must_use]
    pub fn as_lid(&self) -> Option<&str> {
        match self {
            Identity::Lid(lid) => Some(lid),
            _ => None,
        }
    }
    /// The wire `(id, lid)` pair for this identity: exactly one is `Some`.
    pub(crate) fn as_id_lid(&self) -> (Option<&str>, Option<&str>) {
        match self {
            Identity::Id(id) => (Some(id), None),
            Identity::Lid(lid) => (None, Some(lid)),
        }
    }

    /// Build an identity from the wire `id` and `lid` members, enforcing the
    /// JSON:API 1.1 rule that exactly one is present. `subject` names the
    /// object in the error message (e.g. `"resource identifier"`).
    pub(crate) fn from_id_lid(
        id: Option<String>,
        lid: Option<String>,
        subject: &str,
    ) -> Result<Self, String> {
        match (id, lid) {
            (Some(_), Some(_)) => Err(format!("{subject} must not have both `id` and `lid`")),
            (Some(id), None) => Ok(Identity::Id(id)),
            (None, Some(lid)) => Ok(Identity::Lid(lid)),
            (None, None) => Err(format!("{subject} must have `id` or `lid`")),
        }
    }
}

impl Default for Identity {
    /// An empty server-assigned id — a scaffold for builder-style construction.
    fn default() -> Self {
        Identity::Id(String::new())
    }
}

/// JSON:API resource identifier object.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ResourceIdentifier {
    /// The JSON:API type string.
    pub r#type: String,
    /// Server-assigned id or client-local lid.
    pub identity: Identity,
    /// Optional meta information.
    pub meta: Option<Meta>,
}

impl ResourceIdentifier {
    /// Build a resource identifier for a server-assigned `id`.
    ///
    /// ```
    /// # use jsonapi_core::{ResourceIdentifier, Identity};
    /// let rid = ResourceIdentifier::new("authors", "42");
    /// assert_eq!(rid.r#type, "authors");
    /// assert_eq!(rid.identity, Identity::Id("42".into()));
    /// ```
    #[must_use]
    pub fn new(r#type: impl Into<String>, id: impl Into<String>) -> Self {
        Self {
            r#type: r#type.into(),
            identity: Identity::Id(id.into()),
            meta: None,
        }
    }

    /// Build a resource identifier for a client-local `lid` (JSON:API 1.1).
    ///
    /// ```
    /// # use jsonapi_core::{ResourceIdentifier, Identity};
    /// let rid = ResourceIdentifier::with_lid("authors", "local-1");
    /// assert_eq!(rid.identity, Identity::Lid("local-1".into()));
    /// ```
    #[must_use]
    pub fn with_lid(r#type: impl Into<String>, lid: impl Into<String>) -> Self {
        Self {
            r#type: r#type.into(),
            identity: Identity::Lid(lid.into()),
            meta: None,
        }
    }

    /// Attach `meta` to this identifier.
    ///
    /// ```
    /// # use jsonapi_core::{Meta, ResourceIdentifier};
    /// let rid = ResourceIdentifier::new("authors", "42").with_meta(Meta::new());
    /// assert!(rid.meta.is_some());
    /// ```
    #[must_use]
    pub fn with_meta(mut self, meta: Meta) -> Self {
        self.meta = Some(meta);
        self
    }

    /// Build a `Vec` of server-assigned identifiers sharing one `type` from an
    /// iterator of ids — the common shape for a to-many relationship's linkage.
    ///
    /// ```
    /// # use jsonapi_core::{Relationship, ResourceIdentifier};
    /// let rel = Relationship::<()>::to_many(ResourceIdentifier::many("tags", ["1", "2"]));
    /// assert_eq!(rel.ids().collect::<Vec<_>>(), ["1", "2"]);
    /// ```
    #[must_use]
    pub fn many(
        r#type: impl Into<String>,
        ids: impl IntoIterator<Item = impl Into<String>>,
    ) -> Vec<Self> {
        let r#type = r#type.into();
        ids.into_iter()
            .map(|id| Self {
                r#type: r#type.clone(),
                identity: Identity::Id(id.into()),
                meta: None,
            })
            .collect()
    }

    /// The server-assigned `id`, or an error when this identifier carries only a
    /// client-local `lid`. Use at a relationship endpoint that maps linkage to
    /// datastore ids and must reject `lid`-only members rather than skip them.
    ///
    /// # Errors
    /// [`Error::LidNotAllowed`](crate::Error::LidNotAllowed) — naming the type
    /// and offending `lid` — when the identity is a client-local `lid`.
    pub fn require_id(&self) -> crate::Result<&str> {
        match self.identity.as_id() {
            Some(id) => Ok(id),
            None => Err(crate::Error::LidNotAllowed {
                r#type: self.r#type.clone(),
                lid: self.identity.as_lid().unwrap_or_default().to_string(),
            }),
        }
    }
}

/// Borrowing representation used for serialization.
#[derive(Serialize)]
struct ResourceIdentifierSerRepr<'a> {
    #[serde(rename = "type")]
    type_: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    lid: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    meta: Option<&'a Meta>,
}

/// Owned representation used for deserialization.
#[derive(Deserialize)]
struct ResourceIdentifierDeRepr {
    #[serde(rename = "type")]
    type_: String,
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    lid: Option<String>,
    #[serde(default)]
    meta: Option<Meta>,
}

impl Serialize for ResourceIdentifier {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let (id, lid) = self.identity.as_id_lid();
        ResourceIdentifierSerRepr {
            type_: &self.r#type,
            id,
            lid,
            meta: self.meta.as_ref(),
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for ResourceIdentifier {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let repr = ResourceIdentifierDeRepr::deserialize(deserializer)?;
        let identity = Identity::from_id_lid(repr.id, repr.lid, "resource identifier")
            .map_err(serde::de::Error::custom)?;
        Ok(ResourceIdentifier {
            r#type: repr.type_,
            identity,
            meta: repr.meta,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_identity_as_id_variant() {
        let id = Identity::Id("42".into());
        assert_eq!(id.as_id(), Some("42"));
        assert_eq!(id.as_lid(), None);
    }

    #[test]
    fn test_identity_as_lid_variant() {
        let lid = Identity::Lid("local-1".into());
        assert_eq!(lid.as_id(), None);
        assert_eq!(lid.as_lid(), Some("local-1"));
    }

    #[test]
    fn test_resource_identifier_new_builds_id() {
        let rid = ResourceIdentifier::new("people", "1");
        assert_eq!(rid.r#type, "people");
        assert_eq!(rid.identity, Identity::Id("1".into()));
        assert_eq!(rid.meta, None);
        assert_eq!(
            serde_json::to_string(&rid).unwrap(),
            r#"{"type":"people","id":"1"}"#
        );
    }

    #[test]
    fn test_resource_identifier_with_lid_builds_lid() {
        let rid = ResourceIdentifier::with_lid("people", "local-1");
        assert_eq!(rid.r#type, "people");
        assert_eq!(rid.identity, Identity::Lid("local-1".into()));
        assert_eq!(rid.meta, None);
        assert_eq!(
            serde_json::to_string(&rid).unwrap(),
            r#"{"type":"people","lid":"local-1"}"#
        );
    }

    #[test]
    fn test_resource_identifier_many_builds_shared_type_ids() {
        let rids = ResourceIdentifier::many("tags", ["1", "2", "3"]);
        assert_eq!(rids.len(), 3);
        assert!(rids.iter().all(|r| r.r#type == "tags"));
        assert_eq!(rids[2].identity, Identity::Id("3".into()));
    }

    #[test]
    fn test_resource_identifier_require_id_ok_for_id() {
        let rid = ResourceIdentifier::new("people", "9");
        assert_eq!(rid.require_id().unwrap(), "9");
    }

    #[test]
    fn test_resource_identifier_require_id_errors_for_lid() {
        let rid = ResourceIdentifier::with_lid("people", "local-1");
        match rid.require_id() {
            Err(crate::Error::LidNotAllowed { r#type, lid }) => {
                assert_eq!(r#type, "people");
                assert_eq!(lid, "local-1");
            }
            other => panic!("expected LidNotAllowed, got {other:?}"),
        }
    }

    #[test]
    fn test_resource_identifier_with_id() {
        let json = r#"{"type":"people","id":"1"}"#;
        let rid: ResourceIdentifier = serde_json::from_str(json).unwrap();
        assert_eq!(rid.r#type, "people");
        assert_eq!(rid.identity, Identity::Id("1".into()));
        assert_eq!(rid.meta, None);

        let serialized = serde_json::to_string(&rid).unwrap();
        assert_eq!(serialized, json);
    }

    #[test]
    fn test_resource_identifier_with_lid() {
        let json = r#"{"type":"people","lid":"local-1"}"#;
        let rid: ResourceIdentifier = serde_json::from_str(json).unwrap();
        assert_eq!(rid.identity, Identity::Lid("local-1".into()));

        let serialized = serde_json::to_string(&rid).unwrap();
        assert_eq!(serialized, json);
    }

    #[test]
    fn test_resource_identifier_with_meta() {
        let json = r#"{"type":"articles","id":"5","meta":{"created":true}}"#;
        let rid: ResourceIdentifier = serde_json::from_str(json).unwrap();
        assert_eq!(rid.r#type, "articles");
        assert!(rid.meta.is_some());
        assert_eq!(
            rid.meta.as_ref().unwrap()["created"],
            serde_json::json!(true)
        );
    }

    #[test]
    fn test_resource_identifier_missing_identity() {
        let json = r#"{"type":"people"}"#;
        let result: std::result::Result<ResourceIdentifier, _> = serde_json::from_str(json);
        assert!(result.is_err());
    }

    #[test]
    fn test_resource_identifier_rejects_both_id_and_lid() {
        let json = r#"{"type":"people","id":"1","lid":"local-1"}"#;
        let result: std::result::Result<ResourceIdentifier, _> = serde_json::from_str(json);
        assert!(result.is_err());
    }

    #[test]
    fn test_resource_identifier_both_id_and_lid_message() {
        let err =
            serde_json::from_str::<ResourceIdentifier>(r#"{"type":"people","id":"1","lid":"l"}"#)
                .unwrap_err();
        assert!(
            err.to_string()
                .contains("resource identifier must not have both `id` and `lid`"),
            "{err}"
        );
    }

    #[test]
    fn test_resource_identifier_missing_identity_message() {
        let err = serde_json::from_str::<ResourceIdentifier>(r#"{"type":"people"}"#).unwrap_err();
        assert!(
            err.to_string()
                .contains("resource identifier must have `id` or `lid`"),
            "{err}"
        );
    }

    #[test]
    fn identity_from_id_lid_builds_id() {
        assert_eq!(
            Identity::from_id_lid(Some("1".into()), None, "x"),
            Ok(Identity::Id("1".into()))
        );
    }

    #[test]
    fn identity_from_id_lid_builds_lid() {
        assert_eq!(
            Identity::from_id_lid(None, Some("l".into()), "x"),
            Ok(Identity::Lid("l".into()))
        );
    }

    #[test]
    fn identity_from_id_lid_rejects_both() {
        assert_eq!(
            Identity::from_id_lid(Some("1".into()), Some("l".into()), "x"),
            Err("x must not have both `id` and `lid`".to_string())
        );
    }

    #[test]
    fn identity_from_id_lid_rejects_neither() {
        assert_eq!(
            Identity::from_id_lid(None, None, "x"),
            Err("x must have `id` or `lid`".to_string())
        );
    }

    #[test]
    fn identity_as_id_lid_splits() {
        assert_eq!(Identity::Id("1".into()).as_id_lid(), (Some("1"), None));
        assert_eq!(Identity::Lid("l".into()).as_id_lid(), (None, Some("l")));
    }

    #[test]
    fn test_resource_identifier_empty_id() {
        // JSON:API 1.1 does not forbid empty-string IDs at the wire level,
        // so deserialization should succeed. Validation is a separate concern.
        let json = r#"{"type":"people","id":""}"#;
        let rid: ResourceIdentifier = serde_json::from_str(json).unwrap();
        assert_eq!(rid.identity, Identity::Id("".into()));
    }
}
