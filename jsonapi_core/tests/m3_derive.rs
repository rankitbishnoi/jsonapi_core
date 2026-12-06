#![cfg(feature = "derive")]
// Some fixtures intentionally use camelCase field names to exercise the
// `#[jsonapi(case = "camelCase")]` conversion path. Allow non-snake-case at
// the module level so that rustc's default lints don't flag them.
#![allow(non_snake_case)]

use jsonapi_core::Relationship;
use jsonapi_core::model::{
    Document, Links, Meta, PrimaryData, RelationshipData, ResourceIdentifier, ResourceObject,
};

// ============================================================
// Test structs
// ============================================================

#[derive(Debug, Clone, PartialEq, jsonapi_core::JsonApi)]
#[jsonapi(type = "articles")]
struct Article {
    #[jsonapi(id)]
    id: String,
    title: String,
    body: String,
}

#[derive(Debug, Clone, PartialEq, jsonapi_core::JsonApi)]
#[jsonapi(type = "people")]
struct Person {
    #[jsonapi(id)]
    id: String,
    name: String,
}

#[derive(Debug, Clone, PartialEq, jsonapi_core::JsonApi)]
#[jsonapi(type = "comments")]
struct Comment {
    #[jsonapi(id)]
    id: String,
    body: String,
}

#[derive(Debug, Clone, PartialEq, jsonapi_core::JsonApi)]
#[jsonapi(type = "posts")]
struct Post {
    #[jsonapi(id)]
    id: String,
    title: String,
    #[jsonapi(relationship)]
    author: Relationship<Person>,
    #[jsonapi(relationship)]
    comments: Vec<Relationship<Comment>>,
}

#[derive(Debug, Clone, PartialEq, jsonapi_core::JsonApi)]
#[jsonapi(type = "drafts")]
struct Draft {
    #[jsonapi(id)]
    id: Option<String>,
    #[jsonapi(lid)]
    local_id: Option<String>,
    title: String,
    subtitle: Option<String>,
    #[jsonapi(meta)]
    extra: Option<Meta>,
    #[jsonapi(links)]
    resource_links: Option<Links>,
    #[jsonapi(skip)]
    internal_cache: Option<String>,
}

#[derive(Debug, Clone, PartialEq, jsonapi_core::JsonApi)]
#[jsonapi(type = "events")]
struct Event {
    #[jsonapi(id)]
    id: String,
    #[jsonapi(rename = "event-name")]
    name: String,
    #[jsonapi(rename = "start-date")]
    starts_at: String,
    location: String,
}

#[derive(Debug, Clone, PartialEq, jsonapi_core::JsonApi)]
#[jsonapi(type = "profiles")]
struct Profile {
    #[jsonapi(id)]
    id: String,
    first_name: String,
    last_name: String,
    phone_number: Option<String>,
}

#[derive(Debug, Clone, PartialEq, jsonapi_core::JsonApi)]
#[jsonapi(type = "users", case = "camelCase")]
struct CamelUser {
    #[jsonapi(id)]
    id: String,
    first_name: String,
    last_name: String,
}

#[derive(Debug, Clone, PartialEq, jsonapi_core::JsonApi)]
#[jsonapi(type = "users", case = "kebab-case")]
struct KebabUser {
    #[jsonapi(id)]
    id: String,
    first_name: String,
    last_name: String,
}

#[derive(Debug, Clone, PartialEq, jsonapi_core::JsonApi)]
#[jsonapi(type = "users", case = "snake_case")]
struct SnakeUser {
    #[jsonapi(id)]
    id: String,
    #[allow(non_snake_case)]
    firstName: String,
    #[allow(non_snake_case)]
    lastName: String,
}

#[derive(Debug, Clone, PartialEq, jsonapi_core::JsonApi)]
#[jsonapi(type = "users", case = "PascalCase")]
struct PascalUser {
    #[jsonapi(id)]
    id: String,
    first_name: String,
    last_name: String,
}

#[derive(Debug, Clone, PartialEq, jsonapi_core::JsonApi)]
#[jsonapi(type = "events", case = "camelCase")]
struct CamelEvent {
    #[jsonapi(id)]
    id: String,
    #[jsonapi(rename = "event-name")]
    name: String,
    start_date: String,
}

// ============================================================
// Task 5: Basic struct round-trip
// ============================================================

#[test]
fn basic_resource_object_trait() {
    let article = Article {
        id: "1".into(),
        title: "Hello".into(),
        body: "World".into(),
    };
    assert_eq!(article.resource_type(), "articles");
    assert_eq!(article.resource_id(), Some("1"));
    assert_eq!(article.resource_lid(), None);
    assert_eq!(Article::field_names(), &["title", "body"]);
}

#[test]
fn basic_serialize() {
    let article = Article {
        id: "1".into(),
        title: "Hello".into(),
        body: "World".into(),
    };
    let json = serde_json::to_value(&article).unwrap();
    assert_eq!(json["type"], "articles");
    assert_eq!(json["id"], "1");
    assert_eq!(json["attributes"]["title"], "Hello");
    assert_eq!(json["attributes"]["body"], "World");
    assert!(json.get("relationships").is_none());
    assert!(json.get("links").is_none());
    assert!(json.get("meta").is_none());
}

#[test]
fn basic_deserialize() {
    let json = r#"{
        "type": "articles",
        "id": "1",
        "attributes": {
            "title": "Hello",
            "body": "World"
        }
    }"#;
    let article: Article = serde_json::from_str(json).unwrap();
    assert_eq!(article.id, "1");
    assert_eq!(article.title, "Hello");
    assert_eq!(article.body, "World");
}

#[test]
fn basic_round_trip() {
    let article = Article {
        id: "1".into(),
        title: "Hello".into(),
        body: "World".into(),
    };
    let json = serde_json::to_string(&article).unwrap();
    let deserialized: Article = serde_json::from_str(&json).unwrap();
    assert_eq!(article, deserialized);
}

#[test]
fn deserialize_wrong_type_errors() {
    let json = r#"{
        "type": "people",
        "id": "1",
        "attributes": {"title": "Hello", "body": "World"}
    }"#;
    let err = serde_json::from_str::<Article>(json).unwrap_err();
    assert!(err.to_string().contains("expected type \"articles\""));
}

#[test]
fn empty_attributes_struct() {
    #[derive(Debug, Clone, PartialEq, jsonapi_core::JsonApi)]
    #[jsonapi(type = "tags")]
    struct Tag {
        #[jsonapi(id)]
        id: String,
    }

    let tag = Tag { id: "1".into() };
    let json = serde_json::to_value(&tag).unwrap();
    assert_eq!(json["type"], "tags");
    assert_eq!(json["id"], "1");
    assert!(json.get("attributes").is_none());

    let deserialized: Tag = serde_json::from_value(json).unwrap();
    assert_eq!(deserialized, tag);
}

// ============================================================
// Task 6: Relationships, optional id, lid, meta, links, skip
// ============================================================

#[test]
fn serialize_with_relationships() {
    let post = Post {
        id: "1".into(),
        title: "Hello".into(),
        author: Relationship::new(RelationshipData::ToOne(Some(ResourceIdentifier::new(
            "people", "9",
        )))),
        comments: vec![],
    };
    let json = serde_json::to_value(&post).unwrap();
    assert_eq!(json["type"], "posts");
    assert_eq!(json["attributes"]["title"], "Hello");
    assert_eq!(json["relationships"]["author"]["data"]["type"], "people");
    assert_eq!(json["relationships"]["author"]["data"]["id"], "9");
}

#[test]
fn deserialize_with_relationships() {
    // comments is Vec<Relationship<Comment>>; each element is a relationship wrapper object
    let json = r#"{
        "type": "posts",
        "id": "1",
        "attributes": {"title": "Hello"},
        "relationships": {
            "author": {
                "data": {"type": "people", "id": "9"}
            },
            "comments": [
                {"data": {"type": "comments", "id": "1"}},
                {"data": {"type": "comments", "id": "2"}}
            ]
        }
    }"#;
    let post: Post = serde_json::from_str(json).unwrap();
    assert_eq!(post.id, "1");
    assert_eq!(post.title, "Hello");
    assert_eq!(post.comments.len(), 2);
}

#[test]
fn missing_to_many_defaults_to_empty() {
    let json = r#"{
        "type": "posts",
        "id": "1",
        "attributes": {"title": "Hello"},
        "relationships": {
            "author": {"data": {"type": "people", "id": "9"}}
        }
    }"#;
    let post: Post = serde_json::from_str(json).unwrap();
    assert!(post.comments.is_empty());
}

#[test]
fn optional_id_present() {
    let draft = Draft {
        id: Some("1".into()),
        local_id: None,
        title: "Hello".into(),
        subtitle: None,
        extra: None,
        resource_links: None,
        internal_cache: None,
    };
    let json = serde_json::to_value(&draft).unwrap();
    assert_eq!(json["id"], "1");
    assert!(json.get("lid").is_none());
}

#[test]
fn optional_id_absent() {
    let draft = Draft {
        id: None,
        local_id: Some("temp-1".into()),
        title: "Hello".into(),
        subtitle: None,
        extra: None,
        resource_links: None,
        internal_cache: None,
    };
    let json = serde_json::to_value(&draft).unwrap();
    assert!(json.get("id").is_none());
    assert_eq!(json["lid"], "temp-1");
}

#[test]
fn optional_id_resource_object_trait() {
    let draft = Draft {
        id: Some("1".into()),
        local_id: Some("temp-1".into()),
        title: "Hello".into(),
        subtitle: None,
        extra: None,
        resource_links: None,
        internal_cache: None,
    };
    assert_eq!(draft.resource_id(), Some("1"));
    assert_eq!(draft.resource_lid(), Some("temp-1"));
}

#[test]
fn optional_attribute_omitted_when_none() {
    let draft = Draft {
        id: Some("1".into()),
        local_id: None,
        title: "Hello".into(),
        subtitle: None,
        extra: None,
        resource_links: None,
        internal_cache: None,
    };
    let json = serde_json::to_value(&draft).unwrap();
    let attrs = json["attributes"].as_object().unwrap();
    assert!(attrs.contains_key("title"));
    assert!(!attrs.contains_key("subtitle"));
}

#[test]
fn optional_attribute_present_when_some() {
    let draft = Draft {
        id: Some("1".into()),
        local_id: None,
        title: "Hello".into(),
        subtitle: Some("Sub".into()),
        extra: None,
        resource_links: None,
        internal_cache: None,
    };
    let json = serde_json::to_value(&draft).unwrap();
    assert_eq!(json["attributes"]["subtitle"], "Sub");
}

#[test]
fn skip_field_not_in_json() {
    let draft = Draft {
        id: Some("1".into()),
        local_id: None,
        title: "Hello".into(),
        subtitle: None,
        extra: None,
        resource_links: None,
        internal_cache: Some("cached".into()),
    };
    let json = serde_json::to_string(&draft).unwrap();
    assert!(!json.contains("internal_cache"));
    assert!(!json.contains("cached"));
}

#[test]
fn skip_field_defaults_on_deserialize() {
    let json = r#"{
        "type": "drafts",
        "id": "1",
        "attributes": {"title": "Hello"}
    }"#;
    let draft: Draft = serde_json::from_str(json).unwrap();
    assert_eq!(draft.internal_cache, None);
}

#[test]
fn deserialize_optional_attribute_missing() {
    let json = r#"{
        "type": "drafts",
        "id": "1",
        "attributes": {"title": "Hello"}
    }"#;
    let draft: Draft = serde_json::from_str(json).unwrap();
    assert_eq!(draft.subtitle, None);
}

#[test]
fn meta_and_links_serialize() {
    let mut meta = serde_json::Map::new();
    meta.insert("version".into(), serde_json::json!(2));

    let draft = Draft {
        id: Some("1".into()),
        local_id: None,
        title: "Hello".into(),
        subtitle: None,
        extra: Some(meta),
        resource_links: None,
        internal_cache: None,
    };
    let json = serde_json::to_value(&draft).unwrap();
    assert_eq!(json["meta"]["version"], 2);
    assert!(json.get("links").is_none());
}

#[test]
fn lid_round_trip() {
    let json = r#"{"type":"drafts","lid":"temp-1","attributes":{"title":"Hello"}}"#;
    let draft: Draft = serde_json::from_str(json).unwrap();
    assert_eq!(draft.local_id.as_deref(), Some("temp-1"));
    assert_eq!(draft.id, None);
}

// ============================================================
// Task 7: Rename
// ============================================================

#[test]
fn rename_serialize() {
    let event = Event {
        id: "1".into(),
        name: "Conf".into(),
        starts_at: "2026-04-14".into(),
        location: "NYC".into(),
    };
    let json = serde_json::to_value(&event).unwrap();
    let attrs = json["attributes"].as_object().unwrap();
    assert!(attrs.contains_key("event-name"));
    assert!(attrs.contains_key("start-date"));
    assert!(attrs.contains_key("location"));
    assert!(!attrs.contains_key("name"));
    assert!(!attrs.contains_key("starts_at"));
}

#[test]
fn rename_deserialize() {
    let json = r#"{
        "type": "events",
        "id": "1",
        "attributes": {
            "event-name": "Conf",
            "start-date": "2026-04-14",
            "location": "NYC"
        }
    }"#;
    let event: Event = serde_json::from_str(json).unwrap();
    assert_eq!(event.name, "Conf");
    assert_eq!(event.starts_at, "2026-04-14");
    assert_eq!(event.location, "NYC");
}

#[test]
fn rename_in_field_names() {
    assert!(Event::field_names().contains(&"event-name"));
    assert!(Event::field_names().contains(&"start-date"));
    assert!(Event::field_names().contains(&"location"));
    assert!(!Event::field_names().contains(&"name"));
}

// ============================================================
// Task 8: Fuzzy case matching
// ============================================================

#[test]
fn fuzzy_deser_camel_case_input() {
    let json = r#"{
        "type": "profiles",
        "id": "1",
        "attributes": {
            "firstName": "John",
            "lastName": "Doe"
        }
    }"#;
    let profile: Profile = serde_json::from_str(json).unwrap();
    assert_eq!(profile.first_name, "John");
    assert_eq!(profile.last_name, "Doe");
}

#[test]
fn fuzzy_deser_kebab_case_input() {
    let json = r#"{
        "type": "profiles",
        "id": "1",
        "attributes": {
            "first-name": "Jane",
            "last-name": "Doe"
        }
    }"#;
    let profile: Profile = serde_json::from_str(json).unwrap();
    assert_eq!(profile.first_name, "Jane");
    assert_eq!(profile.last_name, "Doe");
}

#[test]
fn fuzzy_deser_snake_case_input() {
    let json = r#"{
        "type": "profiles",
        "id": "1",
        "attributes": {
            "first_name": "Alice",
            "last_name": "Smith"
        }
    }"#;
    let profile: Profile = serde_json::from_str(json).unwrap();
    assert_eq!(profile.first_name, "Alice");
}

#[test]
fn fuzzy_deser_pascal_case_input() {
    let json = r#"{
        "type": "profiles",
        "id": "1",
        "attributes": {
            "FirstName": "Bob",
            "LastName": "Jones"
        }
    }"#;
    let profile: Profile = serde_json::from_str(json).unwrap();
    assert_eq!(profile.first_name, "Bob");
}

#[test]
fn fuzzy_deser_mixed_case_input() {
    let json = r#"{
        "type": "profiles",
        "id": "1",
        "attributes": {
            "firstName": "Mixed",
            "last-name": "Cases",
            "phone_number": "555-1234"
        }
    }"#;
    let profile: Profile = serde_json::from_str(json).unwrap();
    assert_eq!(profile.first_name, "Mixed");
    assert_eq!(profile.last_name, "Cases");
    assert_eq!(profile.phone_number, Some("555-1234".into()));
}

#[test]
fn fuzzy_deser_optional_field_missing() {
    let json = r#"{
        "type": "profiles",
        "id": "1",
        "attributes": {
            "first_name": "John",
            "last_name": "Doe"
        }
    }"#;
    let profile: Profile = serde_json::from_str(json).unwrap();
    assert_eq!(profile.phone_number, None);
}

// ============================================================
// Task 9: Case convention on serialization
// ============================================================

#[test]
fn case_camel_serialize() {
    let user = CamelUser {
        id: "1".into(),
        first_name: "John".into(),
        last_name: "Doe".into(),
    };
    let json = serde_json::to_value(&user).unwrap();
    let attrs = json["attributes"].as_object().unwrap();
    assert!(attrs.contains_key("firstName"));
    assert!(attrs.contains_key("lastName"));
    assert!(!attrs.contains_key("first_name"));
}

#[test]
fn case_kebab_serialize() {
    let user = KebabUser {
        id: "1".into(),
        first_name: "John".into(),
        last_name: "Doe".into(),
    };
    let json = serde_json::to_value(&user).unwrap();
    let attrs = json["attributes"].as_object().unwrap();
    assert!(attrs.contains_key("first-name"));
    assert!(attrs.contains_key("last-name"));
}

#[test]
fn case_snake_serialize() {
    let user = SnakeUser {
        id: "1".into(),
        firstName: "John".into(),
        lastName: "Doe".into(),
    };
    let json = serde_json::to_value(&user).unwrap();
    let attrs = json["attributes"].as_object().unwrap();
    assert!(attrs.contains_key("first_name"));
    assert!(attrs.contains_key("last_name"));
}

#[test]
fn case_pascal_serialize() {
    let user = PascalUser {
        id: "1".into(),
        first_name: "John".into(),
        last_name: "Doe".into(),
    };
    let json = serde_json::to_value(&user).unwrap();
    let attrs = json["attributes"].as_object().unwrap();
    assert!(attrs.contains_key("FirstName"));
    assert!(attrs.contains_key("LastName"));
}

#[test]
fn case_does_not_affect_type_string() {
    let user = CamelUser {
        id: "1".into(),
        first_name: "John".into(),
        last_name: "Doe".into(),
    };
    let json = serde_json::to_value(&user).unwrap();
    assert_eq!(json["type"], "users");
}

#[test]
fn rename_overrides_case() {
    let event = CamelEvent {
        id: "1".into(),
        name: "Conf".into(),
        start_date: "2026-04-14".into(),
    };
    let json = serde_json::to_value(&event).unwrap();
    let attrs = json["attributes"].as_object().unwrap();
    assert!(attrs.contains_key("event-name"));
    assert!(attrs.contains_key("startDate"));
}

#[test]
fn case_camel_round_trip() {
    let user = CamelUser {
        id: "1".into(),
        first_name: "John".into(),
        last_name: "Doe".into(),
    };
    let json = serde_json::to_string(&user).unwrap();
    let deserialized: CamelUser = serde_json::from_str(&json).unwrap();
    assert_eq!(user, deserialized);
}

#[test]
fn case_camel_field_names() {
    assert!(CamelUser::field_names().contains(&"firstName"));
    assert!(CamelUser::field_names().contains(&"lastName"));
}

// ============================================================
// Task 10: Document integration
// ============================================================

#[test]
fn document_with_derived_type() {
    let json = r#"{
        "data": {
            "type": "articles",
            "id": "1",
            "attributes": {
                "title": "Hello",
                "body": "World"
            }
        }
    }"#;
    let doc: Document<Article> = serde_json::from_str(json).unwrap();
    match &doc {
        Document::Data { data, .. } => match data {
            PrimaryData::Single(article) => {
                assert_eq!(article.id, "1");
                assert_eq!(article.title, "Hello");
            }
            _ => panic!("expected single resource"),
        },
        _ => panic!("expected data document"),
    }
}

#[test]
fn document_collection_with_derived_type() {
    let json = r#"{
        "data": [
            {
                "type": "articles",
                "id": "1",
                "attributes": {"title": "First", "body": "One"}
            },
            {
                "type": "articles",
                "id": "2",
                "attributes": {"title": "Second", "body": "Two"}
            }
        ]
    }"#;
    let doc: Document<Article> = serde_json::from_str(json).unwrap();
    match &doc {
        Document::Data { data, .. } => match data {
            PrimaryData::Many(articles) => {
                assert_eq!(articles.len(), 2);
                assert_eq!(articles[0].id, "1");
                assert_eq!(articles[1].id, "2");
            }
            _ => panic!("expected collection"),
        },
        _ => panic!("expected data document"),
    }
}

// ============================================================
// Position-aware type-mismatch errors in Document (improvement #7b)
// ============================================================

#[test]
fn document_primary_type_mismatch_error_names_primary_position() {
    // Primary data is the wrong type — error should locate it in `primary data`.
    let json = r#"{
        "data": {
            "type": "people",
            "id": "1",
            "attributes": {"name": "Ada"}
        }
    }"#;
    let err = serde_json::from_str::<Document<Article>>(json)
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("primary data"),
        "error should locate mismatch in primary data, got: {err}"
    );
    assert!(
        err.contains("articles") && err.contains("people"),
        "error should still name the mismatched types, got: {err}"
    );
}

#[test]
fn document_included_type_mismatch_error_names_index_zero() {
    // Boundary: mismatch at included[0] must still be named correctly.
    let json = r#"{
        "data": {
            "type": "articles",
            "id": "1",
            "attributes": {"title": "t", "body": "b"}
        },
        "included": [
            {"type": "people", "id": "9", "attributes": {"name": "Ada"}}
        ]
    }"#;
    let err = serde_json::from_str::<Document<Article, Article>>(json)
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("included[0]"),
        "error should name the included index, got: {err}"
    );
}

#[test]
fn document_included_not_an_array_is_rejected() {
    let json = r#"{
        "data": {
            "type": "articles",
            "id": "1",
            "attributes": {"title": "t", "body": "b"}
        },
        "included": "not-an-array"
    }"#;
    let err = serde_json::from_str::<Document<Article>>(json)
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("`included` must be a JSON array"),
        "error should reject non-array included, got: {err}"
    );
}

#[test]
fn document_included_type_mismatch_error_names_included_index() {
    // Primary is fine; included[1] is a type that doesn't deserialize as
    // Article. With `Document<Article, Article>` (both positions typed), the
    // error should point at the exact index inside `included`.
    let json = r#"{
        "data": {
            "type": "articles",
            "id": "1",
            "attributes": {"title": "t", "body": "b"}
        },
        "included": [
            {"type": "articles", "id": "2", "attributes": {"title": "u", "body": "v"}},
            {"type": "people", "id": "9", "attributes": {"name": "Ada"}}
        ]
    }"#;
    let err = serde_json::from_str::<Document<Article, Article>>(json)
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("included[1]"),
        "error should name the included index, got: {err}"
    );
}

#[test]
fn document_serialize_derived_type() {
    let article = Article {
        id: "1".into(),
        title: "Hello".into(),
        body: "World".into(),
    };
    let doc = Document::<Article>::Data {
        data: PrimaryData::Single(Box::new(article)),
        included: vec![],
        meta: None,
        jsonapi: None,
        links: None,
    };
    let json = serde_json::to_value(&doc).unwrap();
    assert_eq!(json["data"]["type"], "articles");
    assert_eq!(json["data"]["attributes"]["title"], "Hello");
}

// ============================================================
// Option<T> with wire null (improvement #1)
// ============================================================

#[test]
fn option_string_attribute_accepts_wire_null() {
    let json = r#"{
        "type": "profiles",
        "id": "1",
        "attributes": {
            "first_name": "Ada",
            "last_name": "Lovelace",
            "phone_number": null
        }
    }"#;
    let profile: Profile = serde_json::from_str(json).unwrap();
    assert_eq!(profile.phone_number, None);
}

#[test]
fn option_string_attribute_preserves_present_value() {
    let json = r#"{
        "type": "profiles",
        "id": "1",
        "attributes": {
            "first_name": "Ada",
            "last_name": "Lovelace",
            "phone_number": "555-0100"
        }
    }"#;
    let profile: Profile = serde_json::from_str(json).unwrap();
    assert_eq!(profile.phone_number.as_deref(), Some("555-0100"));
}

#[test]
fn option_string_attribute_absent_field_stays_none() {
    let json = r#"{
        "type": "profiles",
        "id": "1",
        "attributes": {
            "first_name": "Ada",
            "last_name": "Lovelace"
        }
    }"#;
    let profile: Profile = serde_json::from_str(json).unwrap();
    assert_eq!(profile.phone_number, None);
}

// Option<serde_json::Value> must preserve Some(Value::Null) on the wire —
// otherwise pass-through fields lose the distinction between "absent" and
// "present but null". This is the edge case flagged in IMPROVEMENTS.md #1.
#[derive(Debug, Clone, PartialEq, jsonapi_core::JsonApi)]
#[jsonapi(type = "widgets")]
struct WidgetWithPassthrough {
    #[jsonapi(id)]
    id: String,
    payload: Option<serde_json::Value>,
}

// Option<Option<T>> is the canonical way to encode three-state fields
// (absent / explicit null / value). The derive must keep all three states
// distinguishable, otherwise double-Option users lose "explicit null".
#[derive(Debug, Clone, PartialEq, jsonapi_core::JsonApi)]
#[jsonapi(type = "tri_states")]
struct TriState {
    #[jsonapi(id)]
    id: String,
    // serde handles `Option<T>` with wire null → None, so the outer Option
    // wraps to `Some(None)` for explicit null.
    field: Option<Option<String>>,
}

// Option<Vec<T>> — a wire `null` should fall back to `None` (the Vec inner
// deserializer rejects null, our Option fix coerces to None).
#[derive(Debug, Clone, PartialEq, jsonapi_core::JsonApi)]
#[jsonapi(type = "taggables")]
struct Taggable {
    #[jsonapi(id)]
    id: String,
    tags: Option<Vec<String>>,
}

#[test]
fn option_value_passthrough_preserves_null_as_value() {
    let json = r#"{
        "type": "widgets",
        "id": "1",
        "attributes": {
            "payload": null
        }
    }"#;
    let widget: WidgetWithPassthrough = serde_json::from_str(json).unwrap();
    assert_eq!(widget.payload, Some(serde_json::Value::Null));
}

#[test]
fn option_value_passthrough_absent_field_is_none() {
    let json = r#"{
        "type": "widgets",
        "id": "1",
        "attributes": {}
    }"#;
    let widget: WidgetWithPassthrough = serde_json::from_str(json).unwrap();
    assert_eq!(widget.payload, None);
}

#[test]
fn option_option_string_preserves_explicit_null_as_some_none() {
    // Wire `null` for `Option<Option<String>>` must become `Some(None)` —
    // this is how double-Option users distinguish "explicit null" from
    // "absent". If the Option-null fix were too eager (collapsing any null
    // to outer None), this test would fail.
    let json = r#"{
        "type": "tri_states",
        "id": "1",
        "attributes": { "field": null }
    }"#;
    let tri: TriState = serde_json::from_str(json).unwrap();
    assert_eq!(tri.field, Some(None));
}

#[test]
fn option_option_string_absent_field_is_outer_none() {
    let json = r#"{
        "type": "tri_states",
        "id": "1",
        "attributes": {}
    }"#;
    let tri: TriState = serde_json::from_str(json).unwrap();
    assert_eq!(tri.field, None);
}

#[test]
fn option_option_string_with_value_is_some_some() {
    let json = r#"{
        "type": "tri_states",
        "id": "1",
        "attributes": { "field": "hello" }
    }"#;
    let tri: TriState = serde_json::from_str(json).unwrap();
    assert_eq!(tri.field, Some(Some("hello".into())));
}

#[test]
fn option_vec_with_wire_null_collapses_to_none() {
    let json = r#"{
        "type": "taggables",
        "id": "1",
        "attributes": { "tags": null }
    }"#;
    let t: Taggable = serde_json::from_str(json).unwrap();
    assert_eq!(t.tags, None);
}

#[test]
fn option_vec_with_array_is_some() {
    let json = r#"{
        "type": "taggables",
        "id": "1",
        "attributes": { "tags": ["red", "blue"] }
    }"#;
    let t: Taggable = serde_json::from_str(json).unwrap();
    assert_eq!(t.tags, Some(vec!["red".into(), "blue".into()]));
}

// ============================================================
// Field-name threaded into deserialization errors (improvement #7a)
// ============================================================

#[test]
fn deserialize_error_names_offending_attribute() {
    // Non-option attribute receives a type-incompatible value.
    let json = r#"{
        "type": "articles",
        "id": "1",
        "attributes": {
            "title": 123,
            "body": "World"
        }
    }"#;
    let err = serde_json::from_str::<Article>(json)
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("title"),
        "error should name the offending field, got: {err}"
    );
}

// ============================================================
// Relationship cardinality pinning (improvement #6)
//
// The docs previously implied `Vec<Relationship<T>>` was "to-many" in the
// JSON:API sense and "collapsed on the wire into a single { data: [...] }
// block." It does not. These tests pin down the actual behaviour so the
// docs stay honest:
//
// - Spec-standard to-many (`"rel": { "data": [rid, rid] }`) deserializes
//   into a single `Relationship<T>` with `data: ToMany(vec)`.
// - `Vec<Relationship<T>>` is for the non-standard array-of-wrappers
//   shape (`"rel": [ {data: rid}, {data: rid} ]`).
// - Handing the spec-standard to-many shape to `Vec<Relationship<T>>`
//   errors.
// ============================================================

#[derive(Debug, Clone, PartialEq, jsonapi_core::JsonApi)]
#[jsonapi(type = "posts")]
struct PostSpecToMany {
    #[jsonapi(id)]
    id: String,
    title: String,
    #[jsonapi(relationship)]
    comments: Relationship<Comment>,
}

#[test]
fn spec_standard_to_many_parses_into_single_relationship() {
    // JSON:API 1.1 spec shape: one `{ data: [rid, rid] }` object.
    let json = r#"{
        "type": "posts",
        "id": "1",
        "attributes": {"title": "Hello"},
        "relationships": {
            "comments": {
                "data": [
                    {"type": "comments", "id": "1"},
                    {"type": "comments", "id": "2"}
                ]
            }
        }
    }"#;
    let post: PostSpecToMany = serde_json::from_str(json).unwrap();
    match &post.comments.data {
        RelationshipData::ToMany(rids) => {
            assert_eq!(rids.len(), 2);
            assert_eq!(rids[0].r#type, "comments");
        }
        other => panic!("expected ToMany, got {other:?}"),
    }
}

#[test]
fn vec_relationship_rejects_spec_standard_to_many_shape() {
    // Hand the spec-standard `{ data: [rid, rid] }` to a
    // `Vec<Relationship<Comment>>` field: must error, because the derive
    // expects an *array* of relationship-wrapper objects at this key.
    let json = r#"{
        "type": "posts",
        "id": "1",
        "attributes": {"title": "Hello"},
        "relationships": {
            "author": {"data": {"type": "people", "id": "9"}},
            "comments": {
                "data": [
                    {"type": "comments", "id": "1"},
                    {"type": "comments", "id": "2"}
                ]
            }
        }
    }"#;
    let err = serde_json::from_str::<Post>(json).unwrap_err().to_string();
    // Error must name the offending field so users can find the mismatch.
    assert!(
        err.contains("comments"),
        "error should name the offending field, got: {err}"
    );
}

#[test]
fn vec_relationship_parses_non_standard_array_of_wrappers() {
    // The non-standard shape `Vec<Relationship<T>>` is designed for.
    let json = r#"{
        "type": "posts",
        "id": "1",
        "attributes": {"title": "Hello"},
        "relationships": {
            "author": {"data": {"type": "people", "id": "9"}},
            "comments": [
                {"data": {"type": "comments", "id": "1"}},
                {"data": {"type": "comments", "id": "2"}}
            ]
        }
    }"#;
    let post: Post = serde_json::from_str(json).unwrap();
    assert_eq!(post.comments.len(), 2);
    // Each outer Relationship carries a single ToOne(Some(rid)) — they do
    // not collapse into one ToMany.
    match &post.comments[0].data {
        RelationshipData::ToOne(Some(rid)) => assert_eq!(rid.r#type, "comments"),
        other => panic!("expected ToOne(Some), got {other:?}"),
    }
}

#[test]
fn deserialize_error_names_offending_option_attribute() {
    // Option<String> receives a non-null, non-string value.
    let json = r#"{
        "type": "profiles",
        "id": "1",
        "attributes": {
            "first_name": "Ada",
            "last_name": "Lovelace",
            "phone_number": 42
        }
    }"#;
    let err = serde_json::from_str::<Profile>(json)
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("phone_number"),
        "error should name the offending field, got: {err}"
    );
}

// ============================================================
// Required-attribute codegen — Task 4 of typed-parse-errors plan
// ============================================================

mod required_attributes_codegen {
    use jsonapi_core::Relationship;
    use jsonapi_core::model::ResourceObject;

    #[derive(jsonapi_core::JsonApi)]
    #[jsonapi(type = "widgets")]
    struct WidgetMixed {
        #[jsonapi(id)]
        id: String,
        title: String,
        subtitle: Option<String>,
        tags: Vec<String>,
        #[jsonapi(relationship)]
        author: Relationship<jsonapi_core::Resource>,
    }

    #[derive(jsonapi_core::JsonApi)]
    #[jsonapi(type = "all_optional")]
    struct AllOptional {
        #[jsonapi(id)]
        id: String,
        a: Option<String>,
        b: Option<u32>,
    }

    #[derive(jsonapi_core::JsonApi)]
    #[jsonapi(type = "vec_only")]
    struct VecOnly {
        #[jsonapi(id)]
        id: String,
        items: Vec<String>,
    }

    #[test]
    fn required_attribute_names_excludes_option_vec_and_relationships() {
        let info = WidgetMixed::type_info();
        assert_eq!(info.required_attribute_names, &["title"]);
    }

    #[test]
    fn required_attribute_names_empty_when_all_optional() {
        let info = AllOptional::type_info();
        assert_eq!(info.required_attribute_names, &[] as &[&str]);
    }

    #[test]
    fn required_attribute_names_empty_when_only_vecs() {
        let info = VecOnly::type_info();
        assert_eq!(info.required_attribute_names, &[] as &[&str]);
    }
}

// ============================================================
// wire_member: Rust field -> (kind, wire name)
// ============================================================

#[test]
fn wire_member_maps_renamed_attribute_and_relationship() {
    use jsonapi_core::FieldKind;

    assert_eq!(
        CamelEvent::wire_member("name"),
        Some((FieldKind::Attribute, "event-name"))
    );
    assert_eq!(
        CamelEvent::wire_member("start_date"),
        Some((FieldKind::Attribute, "startDate"))
    );
    assert_eq!(CamelEvent::wire_member("id"), None);
    assert_eq!(CamelEvent::wire_member("missing"), None);
    assert_eq!(
        Post::wire_member("author"),
        Some((FieldKind::Relationship, "author"))
    );
    assert_eq!(
        Post::wire_member("comments"),
        Some((FieldKind::Relationship, "comments"))
    );
}

// ============================================================
// Raw identifiers: the wire name drops the `r#` prefix
// ============================================================

#[derive(Debug, Clone, PartialEq, jsonapi_core::JsonApi)]
#[jsonapi(type = "games")]
struct Game {
    #[jsonapi(id)]
    id: String,
    r#match: String,
}

#[test]
fn raw_identifier_serializes_unraw() {
    let game = Game {
        id: "1".into(),
        r#match: "x".into(),
    };
    let v = serde_json::to_value(&game).unwrap();
    assert_eq!(v["attributes"]["match"], "x");
    assert!(v["attributes"].get("r#match").is_none(), "{v}");
    assert_eq!(Game::field_names(), &["match"]);
    assert_eq!(
        Game::wire_member("match"),
        Some((jsonapi_core::FieldKind::Attribute, "match"))
    );
}

#[test]
fn raw_identifier_old_spelling_still_deserializes() {
    // core 1.0 serialized raw-identifier fields as `r#match`; payloads written
    // by it must stay readable.
    let old = serde_json::json!({
        "type": "games",
        "id": "1",
        "attributes": {"r#match": "x"}
    });
    let game: Game = serde_json::from_value(old).unwrap();
    assert_eq!(game.r#match, "x");

    let new = serde_json::json!({
        "type": "games",
        "id": "1",
        "attributes": {"match": "y"}
    });
    let game: Game = serde_json::from_value(new).unwrap();
    assert_eq!(game.r#match, "y");
}

#[derive(Debug, Clone, PartialEq, jsonapi_core::JsonApi)]
#[jsonapi(type = "fixtures", case = "camelCase")]
struct Fixture {
    #[jsonapi(id)]
    id: String,
    r#match_day: String,
}

#[test]
fn raw_identifier_with_case_conversion_uses_unraw_name() {
    let fixture = Fixture {
        id: "1".into(),
        r#match_day: "x".into(),
    };
    let v = serde_json::to_value(&fixture).unwrap();
    assert_eq!(v["attributes"], serde_json::json!({"matchDay": "x"}));

    // core 1.0 ran the case conversion over the raw spelling, which gave
    // `rMatchDay`; that key still deserializes.
    for key in ["rMatchDay", "r#match_day", "match_day"] {
        let old = serde_json::json!({
            "type": "fixtures",
            "id": "1",
            "attributes": {key: "y"}
        });
        let fixture: Fixture = serde_json::from_value(old).unwrap();
        assert_eq!(fixture.r#match_day, "y", "key {key}");
    }
}

// Raw-identifier fields are required attributes under their unraw wire name,
// and their alias list includes the core 1.0 spellings, so the `Document`
// pre-pass accepts both.
#[test]
fn raw_identifier_fields_are_in_required_attribute_names() {
    let game = Game::type_info();
    assert_eq!(game.required_attribute_names, &["match"]);
    assert!(
        game.required_attribute_aliases[0].contains(&"r#match"),
        "{:?}",
        game.required_attribute_aliases
    );
    let fixture = Fixture::type_info();
    assert_eq!(fixture.required_attribute_names, &["matchDay"]);
    assert!(
        fixture.required_attribute_aliases[0].contains(&"rMatchDay"),
        "{:?}",
        fixture.required_attribute_aliases
    );
}

#[test]
fn raw_identifier_old_spelling_deserializes_through_document() {
    for body in [
        &br#"{"data":{"type":"games","id":"1","attributes":{"r#match":"x"}}}"#[..],
        &br#"{"data":{"type":"games","id":"1","attributes":{"match":"x"}}}"#[..],
    ] {
        let doc = Document::<Game>::from_slice(body).unwrap();
        match doc {
            Document::Data {
                data: PrimaryData::Single(game),
                ..
            } => assert_eq!(game.r#match, "x"),
            other => panic!("expected single resource, got {other:?}"),
        }
    }

    for body in [
        &br#"{"data":{"type":"fixtures","id":"1","attributes":{"rMatchDay":"y"}}}"#[..],
        &br#"{"data":{"type":"fixtures","id":"1","attributes":{"matchDay":"y"}}}"#[..],
    ] {
        let doc = Document::<Fixture>::from_slice(body).unwrap();
        match doc {
            Document::Data {
                data: PrimaryData::Single(fixture),
                ..
            } => assert_eq!(fixture.r#match_day, "y"),
            other => panic!("expected single resource, got {other:?}"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, jsonapi_core::JsonApi)]
#[jsonapi(type = "tournaments")]
struct Tournament {
    #[jsonapi(id)]
    id: String,
    #[jsonapi(relationship)]
    r#match: Relationship<Game>,
}

#[test]
fn raw_identifier_relationship_serializes_unraw_and_reads_both_spellings() {
    let tournament = Tournament {
        id: "t1".into(),
        r#match: Relationship::new(RelationshipData::ToOne(Some(ResourceIdentifier::new(
            "games", "1",
        )))),
    };
    let v = serde_json::to_value(&tournament).unwrap();
    assert_eq!(
        v["relationships"]["match"]["data"],
        serde_json::json!({"type": "games", "id": "1"})
    );
    assert!(v["relationships"].get("r#match").is_none(), "{v}");
    assert_eq!(Tournament::field_names(), &["match"]);
    assert_eq!(
        Tournament::wire_member("match"),
        Some((jsonapi_core::FieldKind::Relationship, "match"))
    );
    assert_eq!(Tournament::type_info().relationships, &[("match", "games")]);

    for key in ["match", "r#match"] {
        let body = serde_json::json!({
            "type": "tournaments",
            "id": "t1",
            "relationships": {key: {"data": {"type": "games", "id": "1"}}}
        });
        let parsed: Tournament = serde_json::from_value(body).unwrap();
        assert_eq!(parsed, tournament, "key {key}");
    }
}

#[test]
fn raw_identifier_missing_through_document_is_missing_attribute() {
    // The 422 `MissingAttribute` pre-pass, as in core 1.0 (which named the
    // attribute `r#match`).
    assert_missing(
        Document::<Game>::from_slice(br#"{"data":{"type":"games","id":"1","attributes":{}}}"#),
        "match",
    );
    assert_missing(
        Document::<Fixture>::from_slice(
            br#"{"data":{"type":"fixtures","id":"1","attributes":{}}}"#,
        ),
        "matchDay",
    );
}

// The `Document` required-attribute pre-pass accepts the same fuzzy aliases
// as the derived deserializer (README "Fuzzy deserialization").
#[test]
fn document_accepts_required_attribute_under_fuzzy_alias() {
    for body in [
        &br#"{"data":{"type":"users","id":"1","attributes":{"first_name":"A","last_name":"B"}}}"#[..],
        &br#"{"data":{"type":"users","id":"1","attributes":{"first-name":"A","last-name":"B"}}}"#[..],
        &br#"{"data":{"type":"users","id":"1","attributes":{"FirstName":"A","lastName":"B"}}}"#[..],
    ] {
        let doc = Document::<CamelUser>::from_slice(body).unwrap();
        match doc {
            Document::Data {
                data: PrimaryData::Single(user),
                ..
            } => assert_eq!(
                (user.first_name.as_str(), user.last_name.as_str()),
                ("A", "B")
            ),
            other => panic!("expected single resource, got {other:?}"),
        }
    }
    let value = serde_json::json!({
        "data": {"type": "users", "id": "1", "attributes": {"first_name": "A", "last_name": "B"}}
    });
    Document::<CamelUser>::from_value(value).unwrap();
}

#[test]
fn document_still_rejects_missing_required_attribute() {
    let err = Document::<CamelUser>::from_slice(
        br#"{"data":{"type":"users","id":"1","attributes":{"first_name":"A"}}}"#,
    )
    .unwrap_err();
    assert!(
        matches!(
            err,
            jsonapi_core::Error::MissingAttribute {
                attribute: "lastName",
                ..
            }
        ),
        "{err:?}"
    );
}

fn user_body(first_key: &str) -> String {
    format!(
        r#"{{"data":{{"type":"users","id":"1","attributes":{{"{first_key}":"A","lastName":"B"}}}}}}"#
    )
}

fn assert_missing(result: jsonapi_core::Result<impl std::fmt::Debug>, want: &str) {
    match result {
        Err(jsonapi_core::Error::MissingAttribute { attribute, .. }) => {
            assert_eq!(attribute, want);
        }
        other => panic!("expected MissingAttribute {want}, got {other:?}"),
    }
}

// The pre-pass accepts exactly the keys the derived deserializer accepts:
// every alias passes, and a spelling the deserializer would reject is a 422.
#[test]
fn document_pre_pass_accepts_every_derive_alias() {
    for key in ["firstName", "first_name", "first-name", "FirstName"] {
        Document::<CamelUser>::from_slice(user_body(key).as_bytes())
            .unwrap_or_else(|e| panic!("{key}: {e:?}"));
    }
}

#[test]
fn document_pre_pass_rejects_spellings_the_derive_does_not_accept() {
    for key in ["firstname", "FIRST_NAME", "first.name"] {
        assert_missing(
            Document::<CamelUser>::from_slice(user_body(key).as_bytes()),
            "firstName",
        );
    }
}

#[test]
fn document_pre_pass_has_no_aliases_for_a_renamed_field() {
    for key in ["eventName", "event_name", "EventName"] {
        let body = format!(
            r#"{{"data":{{"type":"events","id":"1","attributes":{{"{key}":"x","startDate":"d"}}}}}}"#
        );
        assert_missing(
            Document::<CamelEvent>::from_slice(body.as_bytes()),
            "event-name",
        );
    }
    let body =
        r#"{"data":{"type":"events","id":"1","attributes":{"event-name":"x","startDate":"d"}}}"#;
    Document::<CamelEvent>::from_slice(body.as_bytes()).unwrap();
}

// `TypeInfo` equality is derived, so the hidden alias lists take part: a
// derived value is unequal to a hand-built one with the same public fields
// unless the aliases match too (accepted; see the README's public-API notes).
#[test]
fn derived_type_info_equality_includes_the_hidden_alias_lists() {
    let derived = CamelUser::type_info();
    assert!(!derived.required_attribute_aliases.is_empty());
    let hand_built = jsonapi_core::TypeInfo::new("users", &["firstName", "lastName"], &[])
        .with_required_attributes(&["firstName", "lastName"]);
    assert_ne!(derived, hand_built);
    assert_eq!(
        derived,
        hand_built.with_required_attribute_aliases(derived.required_attribute_aliases)
    );
}

#[test]
fn replacing_required_attributes_drops_the_derived_alias_lists() {
    let derived = CamelUser::type_info();
    assert!(!derived.required_attribute_aliases.is_empty());
    let replaced = derived.with_required_attributes(&["lastName"]);
    assert!(replaced.required_attribute_aliases.is_empty());
}
