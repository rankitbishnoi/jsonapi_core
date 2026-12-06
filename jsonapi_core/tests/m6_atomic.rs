#![cfg(feature = "atomic-ops")]

use jsonapi_core::{
    Identity, JsonApiMediaType, PrimaryData, Resource,
    atomic::{
        ATOMIC_EXT_URI, AtomicOperation, AtomicRequest, AtomicResponse, AtomicResult, OperationRef,
        OperationTarget,
    },
    negotiate_accept,
};

fn make_resource(type_: &str, id: Option<&str>, lid: Option<&str>) -> Resource {
    let mut r = Resource::new(type_).with_attributes(serde_json::json!({}));
    if let Some(id) = id {
        r = r.with_id(id);
    }
    if let Some(lid) = lid {
        r = r.with_lid(lid);
    }
    r
}

#[test]
fn spec_add_resource_round_trip() {
    let wire = r#"{
        "atomic:operations": [
            {
                "op": "add",
                "data": {
                    "type": "articles",
                    "lid": "local-1",
                    "attributes": {"title": "Ember Hamster"}
                }
            }
        ]
    }"#;
    let req: AtomicRequest = serde_json::from_str(wire).unwrap();
    assert_eq!(req.operations.len(), 1);
    let re: serde_json::Value = serde_json::to_value(&req).unwrap();
    assert_eq!(re["atomic:operations"][0]["op"], "add");
    assert_eq!(re["atomic:operations"][0]["data"]["lid"], "local-1");
}

#[test]
fn spec_update_resource_round_trip() {
    let wire = r#"{
        "atomic:operations": [
            {
                "op": "update",
                "ref": {"type": "articles", "id": "1"},
                "data": {
                    "type": "articles",
                    "id": "1",
                    "attributes": {"title": "Ember Hamster Rename"}
                }
            }
        ]
    }"#;
    let req: AtomicRequest = serde_json::from_str(wire).unwrap();
    match &req.operations[0] {
        AtomicOperation::Update { target, data } => {
            assert_eq!(target.r#ref.as_ref().unwrap().r#type, "articles");
            assert!(matches!(data, PrimaryData::Single(_)));
        }
        _ => panic!("expected Update"),
    }
    let re: serde_json::Value = serde_json::to_value(&req).unwrap();
    assert_eq!(re["atomic:operations"][0]["op"], "update");
}

#[test]
fn spec_remove_resource_round_trip() {
    let wire = r#"{
        "atomic:operations": [
            {
                "op": "remove",
                "ref": {"type": "articles", "id": "13"}
            }
        ]
    }"#;
    let req: AtomicRequest = serde_json::from_str(wire).unwrap();
    assert!(matches!(req.operations[0], AtomicOperation::Remove { .. }));
    let re: serde_json::Value = serde_json::to_value(&req).unwrap();
    assert!(re["atomic:operations"][0].get("data").is_none());
}

#[test]
fn spec_add_to_to_many_round_trip() {
    let wire = r#"{
        "atomic:operations": [
            {
                "op": "add",
                "ref": {"type": "articles", "id": "1", "relationship": "tags"},
                "data": [
                    {"type": "tags", "id": "2"},
                    {"type": "tags", "id": "3"}
                ]
            }
        ]
    }"#;
    let req: AtomicRequest = serde_json::from_str(wire).unwrap();
    match &req.operations[0] {
        AtomicOperation::Add { target, data } => {
            assert_eq!(
                target.r#ref.as_ref().unwrap().relationship.as_deref(),
                Some("tags")
            );
            match data {
                PrimaryData::Many(v) => assert_eq!(v.len(), 2),
                _ => panic!("expected Many"),
            }
        }
        _ => panic!("expected Add"),
    }
}

#[test]
fn spec_replace_to_one_round_trip() {
    let wire = r#"{
        "atomic:operations": [
            {
                "op": "update",
                "ref": {"type": "articles", "id": "1", "relationship": "author"},
                "data": {"type": "people", "id": "9"}
            }
        ]
    }"#;
    let req: AtomicRequest = serde_json::from_str(wire).unwrap();
    let re: serde_json::Value = serde_json::to_value(&req).unwrap();
    assert_eq!(re["atomic:operations"][0]["data"]["id"], "9");
}

#[test]
fn spec_lid_reference_round_trip() {
    let wire = r#"{
        "atomic:operations": [
            {
                "op": "add",
                "data": {
                    "type": "people",
                    "lid": "author-1",
                    "attributes": {"name": "Dan"}
                }
            },
            {
                "op": "add",
                "data": {
                    "type": "articles",
                    "lid": "article-1",
                    "attributes": {"title": "Hello"},
                    "relationships": {
                        "author": {"data": {"type": "people", "lid": "author-1"}}
                    }
                }
            }
        ]
    }"#;
    let req: AtomicRequest = serde_json::from_str(wire).unwrap();
    assert_eq!(req.operations.len(), 2);
    req.validate_lid_refs().unwrap();
}

#[test]
fn mixed_type_payload_round_trips() {
    let req = AtomicRequest::new(vec![
        AtomicOperation::Add {
            target: OperationTarget::default(),
            data: PrimaryData::Single(Box::new(make_resource("people", None, Some("p1")))),
        },
        AtomicOperation::Add {
            target: OperationTarget::default(),
            data: PrimaryData::Single(Box::new(make_resource("articles", None, Some("a1")))),
        },
    ]);
    let json = serde_json::to_value(&req).unwrap();
    let round: AtomicRequest = serde_json::from_value(json).unwrap();
    assert_eq!(round, req);
}

#[test]
fn atomic_ext_propagates_through_negotiate_accept() {
    let mt = negotiate_accept(
        "application/vnd.api+json; ext=\"https://jsonapi.org/ext/atomic\"",
        &[ATOMIC_EXT_URI],
        &[],
    )
    .unwrap();
    assert!(mt.ext.iter().any(|e| e == ATOMIC_EXT_URI));

    let header = mt.to_header_value();
    let parsed = JsonApiMediaType::parse(&header).unwrap();
    assert!(parsed.ext.iter().any(|e| e == ATOMIC_EXT_URI));
}

#[test]
fn response_with_mixed_results_round_trips() {
    let wire = r#"{
        "atomic:results": [
            {"data": {"type": "articles", "id": "1", "attributes": {"title": "Hi"}}},
            {},
            {"data": null}
        ]
    }"#;
    let resp: AtomicResponse = serde_json::from_str(wire).unwrap();
    assert_eq!(resp.results.len(), 3);
    assert!(resp.results[1] == AtomicResult::default());
    // {"data": null} — serde's Option absorbs the JSON null, yielding None
    assert!(resp.results[2].data.is_none());
}

#[test]
fn validate_lid_refs_catches_dangling_ref() {
    let req = AtomicRequest::new(vec![AtomicOperation::Update {
        target: OperationTarget::reference(OperationRef::new(
            "people",
            Identity::Lid("ghost".into()),
        )),
        data: PrimaryData::Single(Box::new(make_resource("people", None, Some("ghost")))),
    }]);
    assert!(req.validate_lid_refs().is_err());
}

#[test]
fn lid_ref_with_wrong_type_is_rejected() {
    // A `lid` is scoped by type: `people`/`a` was never introduced, only
    // `articles`/`a`.
    let req: AtomicRequest = serde_json::from_value(serde_json::json!({"atomic:operations": [
        {"op": "add", "data": {"type": "articles", "lid": "a", "attributes": {}}},
        {"op": "update", "ref": {"type": "people", "lid": "a"},
         "data": {"type": "people", "lid": "a", "attributes": {}}}
    ]}))
    .unwrap();
    let err = req.validate_lid_refs().unwrap_err();
    match err {
        jsonapi_core::Error::InvalidAtomicOperation { index, reason } => {
            assert_eq!(index, 1);
            assert_eq!(
                reason,
                "ref `people`/`a` not introduced by an earlier `add`"
            );
        }
        other => panic!("expected InvalidAtomicOperation, got {other:?}"),
    }
}

#[test]
fn lid_ref_with_matching_type_is_accepted() {
    let req: AtomicRequest = serde_json::from_value(serde_json::json!({"atomic:operations": [
        {"op": "add", "data": {"type": "articles", "lid": "a", "attributes": {}}},
        {"op": "update", "ref": {"type": "articles", "lid": "a"},
         "data": {"type": "articles", "lid": "a", "attributes": {}}}
    ]}))
    .unwrap();
    req.validate_lid_refs().unwrap();
}

#[test]
fn lid_reused_across_types_is_still_a_duplicate() {
    // Duplicate detection stays keyed by `lid` alone (D7).
    let req: AtomicRequest = serde_json::from_value(serde_json::json!({"atomic:operations": [
        {"op": "add", "data": {"type": "articles", "lid": "a", "attributes": {}}},
        {"op": "add", "data": {"type": "people", "lid": "a", "attributes": {}}}
    ]}))
    .unwrap();
    let err = req.validate_lid_refs().unwrap_err();
    assert!(
        matches!(
            err,
            jsonapi_core::Error::InvalidAtomicOperation { index: 1, .. }
        ),
        "{err:?}"
    );
}
