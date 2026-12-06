//! Validate documents that `jsonapi_core` serializes against the component
//! schemas this crate generates, with a real JSON Schema 2020-12 validator.

use jsonapi_core::{DocumentBuilder, Field, Relationship, ResourceIdentifier};
use jsonapi_openapi::utoipa::ToSchema;
use jsonapi_openapi::utoipa::openapi::ComponentsBuilder;
use jsonapi_openapi::utoipa::openapi::schema::Schema;
use jsonapi_openapi::{
    CollectionDocument, NullableDocument, SingleDocument, identifier_schema, register,
};
use serde_json::{Value, json};

#[derive(Debug, Clone, jsonapi_core::JsonApi, jsonapi_openapi::JsonApiSchema)]
#[jsonapi(type = "people")]
struct Person {
    #[jsonapi(id)]
    id: String,
    name: String,
}

#[derive(Debug, Clone, jsonapi_core::JsonApi, jsonapi_openapi::JsonApiSchema)]
#[jsonapi(type = "articles", case = "camelCase")]
struct Article {
    #[jsonapi(id)]
    id: String,
    #[jsonapi(lid)]
    lid: Option<String>,
    created_at: String,
    #[jsonapi(rename = "headline")]
    title: String,
    subtitle: Option<String>,
    #[jsonapi(relationship)]
    #[jsonapi_schema(to_one)]
    author: Relationship<Person>,
    #[jsonapi(relationship)]
    #[jsonapi_schema(to_one)]
    editor: Option<Relationship<Person>>,
    #[jsonapi(relationship)]
    #[jsonapi_schema(to_many)]
    co_authors: Relationship<Person>,
}

#[derive(Debug, Clone, jsonapi_core::JsonApi, jsonapi_openapi::JsonApiSchema)]
#[jsonapi(type = "patchy")]
struct Patchy {
    #[jsonapi(id)]
    id: String,
    extra: Field<Value>,
    other: Option<Value>,
}

/// A validator for component `S`, resolving `$ref`s against every component
/// that `register::<S>` collects (as `examples/backend/tests/openapi.rs` does).
fn validator_for<S: ToSchema>() -> jsonschema::Validator {
    let components = serde_json::to_value(register::<S>(ComponentsBuilder::new()).build()).unwrap();
    let schema = json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "$ref": format!("#/components/schemas/{}", S::name()),
        "components": components,
    });
    jsonschema::validator_for(&schema).expect("component schema compiles")
}

fn assert_valid(v: &jsonschema::Validator, instance: &Value) {
    let errors: Vec<String> = v
        .iter_errors(instance)
        .map(|e| format!("{e} at {}", e.instance_path()))
        .collect();
    assert!(errors.is_empty(), "{}\nbody: {instance}", errors.join("\n"));
}

fn article(id: &str) -> Article {
    Article {
        id: id.into(),
        lid: Some(format!("local-{id}")),
        created_at: "2026-01-01T00:00:00Z".into(),
        title: "Hello".into(),
        subtitle: None,
        author: Relationship::to_one(ResourceIdentifier::new("people", "9")),
        editor: None,
        co_authors: Relationship::to_many(ResourceIdentifier::many("people", ["7", "8"])),
    }
}

#[test]
fn single_document_matches_serialized_resource() {
    let doc = DocumentBuilder::single(article("1")).build();
    let wire = serde_json::to_value(&doc).unwrap();
    assert_eq!(wire["data"]["attributes"]["headline"], "Hello", "{wire}");
    assert_eq!(wire["data"]["lid"], "local-1", "{wire}");
    assert_valid(&validator_for::<SingleDocument<Article>>(), &wire);
}

#[test]
fn collection_document_matches() {
    let doc = DocumentBuilder::collection(vec![article("1"), article("2")]).build();
    let wire = serde_json::to_value(&doc).unwrap();
    assert_valid(&validator_for::<CollectionDocument<Article>>(), &wire);
}

#[test]
fn to_one_null_linkage_is_valid() {
    let v = validator_for::<SingleDocument<Article>>();
    let body = json!({"data": {"type": "articles", "id": "1",
        "relationships": {"author": {"data": null}}}});
    assert_valid(&v, &body);
}

#[test]
fn field_value_null_is_valid() {
    let v = validator_for::<SingleDocument<Patchy>>();
    assert_valid(
        &v,
        &json!({"data": {"type": "patchy", "id": "1", "attributes": {"extra": null}}}),
    );
    assert_valid(
        &v,
        &json!({"data": {"type": "patchy", "id": "1", "attributes": {"other": null}}}),
    );
    assert_valid(
        &v,
        &json!({"data": {"type": "patchy", "id": "1", "attributes": {"extra": {"k": [1]}}}}),
    );
}

#[test]
fn nullable_document_accepts_null() {
    assert_eq!(NullableDocument::<Person>::name(), "PersonNullableDocument");
    let nullable = validator_for::<NullableDocument<Person>>();
    assert_valid(&nullable, &json!({"data": null}));
    assert_valid(
        &nullable,
        &json!({"data": {"type": "people", "id": "1", "attributes": {"name": "Ann"}}}),
    );
    assert!(!nullable.is_valid(&json!({"data": {"type": "articles", "id": "1"}})));
    assert!(!validator_for::<SingleDocument<Person>>().is_valid(&json!({"data": null})));
}

#[test]
fn identifier_needs_id_or_lid_after_round_trip() {
    let s = identifier_schema(Some("people"));
    let back: Schema = serde_json::from_value(serde_json::to_value(&s).unwrap()).unwrap();
    let v = jsonschema::validator_for(&serde_json::to_value(&back).unwrap()).unwrap();
    assert!(!v.is_valid(&json!({"type": "people"})));
    assert!(!v.is_valid(&json!({"type": "articles", "id": "1"})));
    assert!(v.is_valid(&json!({"type": "people", "lid": "x"})));
    assert!(v.is_valid(&json!({"type": "people", "id": "1"})));
}

#[test]
fn heterogeneous_identifier_accepts_any_type() {
    let v =
        jsonschema::validator_for(&serde_json::to_value(identifier_schema(None)).unwrap()).unwrap();
    assert!(v.is_valid(&json!({"type": "anything", "id": "1"})));
    assert!(!v.is_valid(&json!({"type": "anything"})));
}

#[cfg(feature = "atomic-ops")]
#[test]
fn atomic_response_requires_results() {
    use jsonapi_openapi::AtomicResponseDocument;
    let v = validator_for::<AtomicResponseDocument>();
    assert!(!v.is_valid(&json!({})));
    assert_valid(&v, &json!({"atomic:results": [{"data": null}, {}]}));
}
