//! `Option<Relationship<T>>` on a derived resource: one struct serves POST and
//! PATCH. These tests pin the wire behaviour described in
//! `docs/relationships.md#optional-relationships`.

#![cfg(feature = "derive")]

use jsonapi_core::{Document, Relationship, RelationshipData};
use serde_json::{Value, json};

#[derive(Debug, Clone, jsonapi_core::JsonApi)]
#[jsonapi(type = "people")]
struct Person {
    #[jsonapi(id)]
    id: String,
    name: String,
}

#[derive(Debug, Clone, jsonapi_core::JsonApi)]
#[jsonapi(type = "articles")]
struct Article {
    #[jsonapi(id)]
    id: String,
    title: String,
    #[jsonapi(relationship, type = "people")]
    author: Option<Relationship<Person>>,
}

#[derive(Debug, Clone, jsonapi_core::JsonApi)]
#[jsonapi(type = "articles")]
struct RequiredAuthorArticle {
    #[jsonapi(id)]
    id: String,
    title: String,
    #[jsonapi(relationship, type = "people")]
    author: Relationship<Person>,
}

fn parse(data: Value) -> jsonapi_core::Result<Article> {
    Document::<Article>::from_slice(json!({ "data": data }).to_string().as_bytes())
        .and_then(Document::into_single)
}

#[test]
fn absent_relationship_deserializes_to_none() {
    let article = parse(json!({
        "type": "articles", "id": "1", "attributes": {"title": "T"}
    }))
    .expect("parses");
    assert!(article.author.is_none());
}

#[test]
fn present_relationship_deserializes_to_some() {
    let article = parse(json!({
        "type": "articles", "id": "1", "attributes": {"title": "T"},
        "relationships": {"author": {"data": {"type": "people", "id": "9"}}}
    }))
    .expect("parses");
    let rel = article.author.expect("author is Some");
    match rel.data {
        RelationshipData::ToOne(Some(rid)) => {
            assert_eq!(rid.identity.as_id(), Some("9"));
            assert_eq!(rid.r#type, "people");
        }
        other => panic!("expected to-one linkage, got {other:?}"),
    }
}

#[test]
fn null_linkage_is_some_with_null_data() {
    let article = parse(json!({
        "type": "articles", "id": "1", "attributes": {"title": "T"},
        "relationships": {"author": {"data": null}}
    }))
    .expect("parses");
    let rel = article.author.expect("null linkage is Some, not None");
    assert!(matches!(rel.data, RelationshipData::ToOne(None)));
}

#[test]
fn none_is_omitted_on_serialize() {
    let article = Article {
        id: "1".into(),
        title: "T".into(),
        author: None,
    };
    let value = serde_json::to_value(&article).expect("serializes");
    // Guard against a vacuous pass: a `Some` author does appear.
    let with_author = Article {
        author: Some(Relationship::to_one_id("people", "9")),
        ..article.clone()
    };
    let with_value = serde_json::to_value(&with_author).expect("serializes");
    assert!(with_value["relationships"]["author"].is_object());
    let has_author = value
        .get("relationships")
        .and_then(|r| r.get("author"))
        .is_some();
    assert!(!has_author, "unexpected author member in {value}");
}

#[test]
fn required_relationship_missing_is_an_error() {
    let body = json!({"data": {
        "type": "articles", "id": "1", "attributes": {"title": "T"}
    }});
    let err = Document::<RequiredAuthorArticle>::from_slice(body.to_string().as_bytes())
        .and_then(Document::into_single)
        .expect_err("missing required relationship");
    // A missing required relationship has no typed variant yet, so it surfaces as a data
    // error from deserialization. Match the kind, not serde's message text.
    assert!(
        matches!(&err, jsonapi_core::Error::Json(e) if e.is_data()),
        "unexpected error: {err:?}"
    );

    // The same body with the relationship present parses, so the error above is about
    // `author` being absent and not about anything else in the body.
    let body = json!({"data": {
        "type": "articles", "id": "1", "attributes": {"title": "T"},
        "relationships": {"author": {"data": {"type": "people", "id": "9"}}}
    }});
    let article = Document::<RequiredAuthorArticle>::from_slice(body.to_string().as_bytes())
        .and_then(Document::into_single)
        .expect("required relationship present");
    assert_eq!(article.title, "T");
}
