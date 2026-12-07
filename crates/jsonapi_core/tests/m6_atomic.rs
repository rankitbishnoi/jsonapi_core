//! Integration tests for the Atomic Operations extension (`atomic-ops` feature).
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
fn lid_reused_across_types_is_accepted() {
    // A `lid` is scoped by type, so `articles`/`a` and `people`/`a` are two
    // different local identities.
    let req: AtomicRequest = serde_json::from_value(serde_json::json!({"atomic:operations": [
        {"op": "add", "data": {"type": "articles", "lid": "a", "attributes": {}}},
        {"op": "add", "data": {"type": "people", "lid": "a", "attributes": {}}},
        {"op": "update", "ref": {"type": "people", "lid": "a"},
         "data": {"type": "people", "lid": "a", "attributes": {}}}
    ]}))
    .unwrap();
    req.validate_lid_refs().unwrap();
}

#[test]
fn lid_reused_for_the_same_type_is_a_duplicate() {
    let req: AtomicRequest = serde_json::from_value(serde_json::json!({"atomic:operations": [
        {"op": "add", "data": {"type": "people", "lid": "a", "attributes": {}}},
        {"op": "add", "data": {"type": "people", "lid": "a", "attributes": {}}}
    ]}))
    .unwrap();
    match req.validate_lid_refs().unwrap_err() {
        jsonapi_core::Error::InvalidAtomicOperation { index, reason } => {
            assert_eq!(index, 1);
            assert_eq!(reason, "duplicate `lid` introduction: `people`/`a`");
        }
        other => panic!("expected InvalidAtomicOperation, got {other:?}"),
    }
}

#[test]
fn relationship_add_may_link_a_lid_introduced_earlier() {
    // Create a person by `lid`, then add that person to an existing
    // article's to-many relationship by the same `lid`.
    let req: AtomicRequest = serde_json::from_value(serde_json::json!({"atomic:operations": [
        {"op": "add", "data": {"type": "people", "lid": "p1",
                               "attributes": {"name": "Dan"}}},
        {"op": "add", "ref": {"type": "articles", "id": "1", "relationship": "authors"},
         "data": [{"type": "people", "lid": "p1"}]}
    ]}))
    .unwrap();
    req.validate_lid_refs().unwrap();
}

#[test]
fn href_relationship_add_may_link_a_lid_introduced_earlier() {
    // An `href` ending in `/relationships/<name>` targets a relationship, so
    // its linkage `lid`s are references, the same as a `ref` with a
    // `relationship`.
    for href in [
        "/articles/1/relationships/tags",
        "https://example.com/api/articles/1/relationships/tags",
        "/articles/1/relationships/tags/",
        "/articles/1/relationships/tags?x=1",
    ] {
        let req: AtomicRequest = serde_json::from_value(serde_json::json!({"atomic:operations": [
            {"op": "add", "data": {"type": "tags", "lid": "t1", "attributes": {}}},
            {"op": "add", "href": href, "data": [{"type": "tags", "lid": "t1"}]}
        ]}))
        .unwrap();
        req.validate_lid_refs()
            .unwrap_or_else(|e| panic!("{href}: {e:?}"));
    }
}

#[test]
fn href_relationship_add_linking_an_unknown_lid_is_rejected() {
    let req: AtomicRequest = serde_json::from_value(serde_json::json!({"atomic:operations": [
        {"op": "add", "href": "/articles/1/relationships/tags",
         "data": [{"type": "tags", "lid": "t1"}]}
    ]}))
    .unwrap();
    match req.validate_lid_refs().unwrap_err() {
        jsonapi_core::Error::InvalidAtomicOperation { index, reason } => {
            assert_eq!(index, 0);
            assert_eq!(
                reason,
                "`data` `tags`/`t1` not introduced by an earlier `add`"
            );
        }
        other => panic!("expected InvalidAtomicOperation, got {other:?}"),
    }
}

#[test]
fn href_resource_add_still_introduces_its_lid() {
    // An `href` that does not end in `/relationships/<name>` creates a
    // resource, so its `lid` is an introduction and a later reference to it
    // resolves.
    let req: AtomicRequest = serde_json::from_value(serde_json::json!({"atomic:operations": [
        {"op": "add", "href": "/tags", "data": {"type": "tags", "lid": "t1", "attributes": {}}},
        {"op": "add", "href": "/articles/1/relationships/tags",
         "data": [{"type": "tags", "lid": "t1"}]}
    ]}))
    .unwrap();
    req.validate_lid_refs().unwrap();
}

#[test]
fn relationship_add_linking_an_unknown_lid_is_rejected() {
    let req: AtomicRequest = serde_json::from_value(serde_json::json!({"atomic:operations": [
        {"op": "add", "data": {"type": "people", "lid": "p1", "attributes": {}}},
        {"op": "add", "ref": {"type": "articles", "id": "1", "relationship": "authors"},
         "data": [{"type": "people", "lid": "p1"}, {"type": "people", "lid": "ghost"}]}
    ]}))
    .unwrap();
    match req.validate_lid_refs().unwrap_err() {
        jsonapi_core::Error::InvalidAtomicOperation { index, reason } => {
            assert_eq!(index, 1);
            assert_eq!(
                reason,
                "`data` `people`/`ghost` not introduced by an earlier `add`"
            );
        }
        other => panic!("expected InvalidAtomicOperation, got {other:?}"),
    }
}

#[test]
fn relationship_linkage_lid_must_match_the_introduced_type() {
    let req: AtomicRequest = serde_json::from_value(serde_json::json!({"atomic:operations": [
        {"op": "add", "data": {"type": "people", "lid": "p1", "attributes": {}}},
        {"op": "add", "ref": {"type": "articles", "id": "1", "relationship": "tags"},
         "data": [{"type": "tags", "lid": "p1"}]}
    ]}))
    .unwrap();
    assert!(matches!(
        req.validate_lid_refs().unwrap_err(),
        jsonapi_core::Error::InvalidAtomicOperation { index: 1, .. }
    ));
}

#[test]
fn relationship_update_linkage_lid_is_checked_as_a_reference() {
    let ok: AtomicRequest = serde_json::from_value(serde_json::json!({"atomic:operations": [
        {"op": "add", "data": {"type": "people", "lid": "p1", "attributes": {}}},
        {"op": "update", "ref": {"type": "articles", "id": "1", "relationship": "author"},
         "data": {"type": "people", "lid": "p1"}}
    ]}))
    .unwrap();
    ok.validate_lid_refs().unwrap();

    let dangling: AtomicRequest = serde_json::from_value(serde_json::json!({"atomic:operations": [
        {"op": "update", "ref": {"type": "articles", "id": "1", "relationship": "author"},
         "data": {"type": "people", "lid": "p1"}}
    ]}))
    .unwrap();
    assert!(matches!(
        dangling.validate_lid_refs().unwrap_err(),
        jsonapi_core::Error::InvalidAtomicOperation { index: 0, .. }
    ));
}

#[test]
fn relationship_add_linkage_does_not_introduce_a_lid() {
    // Linkage only names resources; it cannot introduce one.
    let req: AtomicRequest = serde_json::from_value(serde_json::json!({"atomic:operations": [
        {"op": "add", "ref": {"type": "articles", "id": "1", "relationship": "authors"},
         "data": [{"type": "people", "lid": "p1"}]}
    ]}))
    .unwrap();
    assert!(matches!(
        req.validate_lid_refs().unwrap_err(),
        jsonapi_core::Error::InvalidAtomicOperation { index: 0, .. }
    ));
}

#[test]
fn resource_update_identified_by_data_lid_must_reference_an_introduced_lid() {
    // An `update` with no `ref` identifies its target by the `data`'s
    // `type` and `lid`, which must name a resource created earlier.
    let req: AtomicRequest = serde_json::from_value(serde_json::json!({"atomic:operations": [
        {"op": "update", "data": {"type": "people", "lid": "ghost",
                                  "attributes": {"name": "X"}}}
    ]}))
    .unwrap();
    match req.validate_lid_refs().unwrap_err() {
        jsonapi_core::Error::InvalidAtomicOperation { index, reason } => {
            assert_eq!(index, 0);
            assert_eq!(
                reason,
                "`data` `people`/`ghost` not introduced by an earlier `add`"
            );
        }
        other => panic!("expected InvalidAtomicOperation, got {other:?}"),
    }

    let ok: AtomicRequest = serde_json::from_value(serde_json::json!({"atomic:operations": [
        {"op": "add", "data": {"type": "people", "lid": "p1", "attributes": {}}},
        {"op": "update", "data": {"type": "people", "lid": "p1",
                                  "attributes": {"name": "X"}}}
    ]}))
    .unwrap();
    ok.validate_lid_refs().unwrap();
}
