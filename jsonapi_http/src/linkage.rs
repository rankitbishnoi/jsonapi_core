//! Relationship-linkage checks for relationship endpoints
//! (`/articles/1/relationships/tags`), as framework-agnostic functions producing
//! typed [`ApiError`]s.
//!
//! A relationship endpoint knows the one resource `type` it accepts. These
//! checks reject a member of another type with **409 Conflict** and a `lid`-only
//! member with **400 Bad Request**, each pointing at the offending entry.

use http::StatusCode;

use jsonapi_core::{ApiError, Error, ResourceIdentifier};

use crate::error::{ApiErrorExt, to_api_error, with_status};

/// Check one identifier against `expected_type` and return its server id.
/// `pointer` is the JSON pointer of the identifier within the request body.
fn check_identifier(
    identifier: &ResourceIdentifier,
    expected_type: &str,
    pointer: &str,
) -> Result<String, Box<ApiError>> {
    if identifier.r#type != expected_type {
        return Err(Box::new(
            with_status(StatusCode::CONFLICT)
                .pointer(format!("{pointer}/type"))
                .detail(format!(
                    "relationship linkage type \"{}\" does not match the expected type \"{expected_type}\"",
                    identifier.r#type
                )),
        ));
    }
    match identifier.identity.as_id() {
        Some(id) => Ok(id.to_owned()),
        None => Err(Box::new(
            to_api_error(&Error::LidNotAllowed {
                r#type: identifier.r#type.clone(),
                lid: identifier.identity.as_lid().unwrap_or_default().to_owned(),
            })
            .pointer(pointer),
        )),
    }
}

/// Validate a to-many linkage and return its server-assigned ids.
///
/// Each member must have type `expected_type` (else **409 Conflict**,
/// `source.pointer` `/data/{index}/type`) and a server-assigned `id` (a
/// `lid`-only member is **400**, `source.pointer` `/data/{index}`). An empty
/// slice is valid and yields an empty `Vec`.
///
/// # Errors
/// The first offending member's [`ApiError`], boxed like
/// [`check_id_matches`](crate::check_id_matches).
pub fn linkage_ids(
    identifiers: &[ResourceIdentifier],
    expected_type: &str,
) -> Result<Vec<String>, Box<ApiError>> {
    identifiers
        .iter()
        .enumerate()
        .map(|(index, identifier)| {
            check_identifier(identifier, expected_type, &format!("/data/{index}"))
        })
        .collect()
}

/// Validate a to-one linkage and return its server-assigned id.
///
/// `None` (a `null` linkage, clearing the relationship) is `Ok(None)`. A present
/// identifier must have type `expected_type` (else **409 Conflict**,
/// `source.pointer` `/data/type`) and a server-assigned `id` (a `lid`-only
/// identifier is **400**, `source.pointer` `/data`).
///
/// # Errors
/// The offending identifier's [`ApiError`], boxed.
pub fn linkage_id(
    identifier: Option<&ResourceIdentifier>,
    expected_type: &str,
) -> Result<Option<String>, Box<ApiError>> {
    identifier
        .map(|identifier| check_identifier(identifier, expected_type, "/data"))
        .transpose()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pointer(err: &ApiError) -> Option<&str> {
        err.source.as_ref().and_then(|s| s.pointer.as_deref())
    }

    #[test]
    fn ids_ok_for_matching_type() {
        let ids = [
            ResourceIdentifier::new("tags", "1"),
            ResourceIdentifier::new("tags", "2"),
        ];
        assert_eq!(linkage_ids(&ids, "tags").unwrap(), vec!["1", "2"]);
    }

    #[test]
    fn ids_empty_is_ok() {
        assert_eq!(linkage_ids(&[], "tags").unwrap(), Vec::<String>::new());
    }

    #[test]
    fn ids_type_mismatch_is_409_with_index_pointer() {
        let ids = [
            ResourceIdentifier::new("tags", "1"),
            ResourceIdentifier::new("authors", "x"),
        ];
        let err = linkage_ids(&ids, "tags").unwrap_err();
        assert_eq!(err.status.as_deref(), Some("409"));
        assert_eq!(pointer(&err), Some("/data/1/type"));
        let detail = err.detail.as_deref().unwrap();
        assert!(detail.contains("tags") && detail.contains("authors"));
    }

    #[test]
    fn ids_lid_only_is_400_with_index_pointer() {
        let ids = [ResourceIdentifier::with_lid("tags", "a")];
        let err = linkage_ids(&ids, "tags").unwrap_err();
        assert_eq!(err.status.as_deref(), Some("400"));
        assert_eq!(pointer(&err), Some("/data/0"));
    }

    #[test]
    fn id_null_is_ok_none() {
        assert_eq!(linkage_id(None, "authors").unwrap(), None);
    }

    #[test]
    fn id_type_mismatch_is_409() {
        let rid = ResourceIdentifier::new("tags", "1");
        let err = linkage_id(Some(&rid), "authors").unwrap_err();
        assert_eq!(err.status.as_deref(), Some("409"));
        assert_eq!(pointer(&err), Some("/data/type"));
    }
}
