//! Tests for the OpenAPI document wrappers and request/response helpers.
use jsonapi_core::ApiError;
use jsonapi_core::{ErrorLinks, ErrorSource, Link};
use jsonapi_openapi::{
    CollectionDocument, ErrorDocument, JSON_API_MEDIA_TYPE, NullableDocument, SingleDocument,
    ToManyDocument, ToOneDocument, error_response, json_api_request_body, json_api_response,
    register, schema_ref,
};
use serde_json::{Value, json};
use utoipa::openapi::ComponentsBuilder;
use utoipa::{PartialSchema, ToSchema};

#[derive(Debug, Clone, jsonapi_core::JsonApi, jsonapi_openapi::JsonApiSchema)]
#[jsonapi(type = "people")]
struct Person {
    #[jsonapi(id)]
    id: String,
    name: String,
}

fn schema_of<T: PartialSchema>() -> Value {
    serde_json::to_value(T::schema()).unwrap()
}

fn components_for<T: ToSchema>() -> Value {
    serde_json::to_value(register::<T>(ComponentsBuilder::new()).build()).unwrap()["schemas"]
        .clone()
}

#[test]
fn single_document_shape() {
    assert_eq!(SingleDocument::<Person>::name(), "PersonDocument");
    let s = schema_of::<SingleDocument<Person>>();
    assert_eq!(s["required"], json!(["data"]));
    assert_eq!(
        s["properties"]["data"]["$ref"],
        "#/components/schemas/Person"
    );
    assert_eq!(
        s["properties"]["included"]["items"]["$ref"],
        "#/components/schemas/JsonApiResource"
    );
    for k in ["links", "meta", "jsonapi"] {
        assert_eq!(s["properties"][k]["type"], "object");
    }
}

#[test]
fn collection_document_shape() {
    assert_eq!(
        CollectionDocument::<Person>::name(),
        "PersonCollectionDocument"
    );
    let s = schema_of::<CollectionDocument<Person>>();
    assert_eq!(s["properties"]["data"]["type"], "array");
    assert_eq!(
        s["properties"]["data"]["items"]["$ref"],
        "#/components/schemas/Person"
    );
}

#[test]
fn nullable_document_shape() {
    assert_eq!(NullableDocument::<Person>::name(), "PersonNullableDocument");
    let s = schema_of::<NullableDocument<Person>>();
    assert_eq!(s["required"], json!(["data"]));
    assert_eq!(
        s["properties"]["data"],
        json!({"anyOf": [{"$ref": "#/components/schemas/Person"}, {"type": "null"}]})
    );
    let schemas = components_for::<NullableDocument<Person>>();
    for k in ["PersonNullableDocument", "Person", "JsonApiResource"] {
        assert!(schemas.get(k).is_some(), "missing {k}");
    }
}

#[test]
fn schemas_collects_referenced_components() {
    let schemas = components_for::<SingleDocument<Person>>();
    for k in ["PersonDocument", "Person", "JsonApiResource"] {
        assert!(schemas.get(k).is_some(), "missing {k}");
    }
}

#[test]
fn register_error_document_collects_error_component() {
    let schemas = components_for::<ErrorDocument>();
    for k in ["JsonApiErrorDocument", "JsonApiError"] {
        assert!(schemas.get(k).is_some(), "missing {k}");
    }
}

#[test]
fn relationship_documents() {
    assert_eq!(ToOneDocument::<Person>::name(), "PersonToOneDocument");
    assert_eq!(ToManyDocument::<Person>::name(), "PersonToManyDocument");
    let one = schema_of::<ToOneDocument<Person>>();
    assert_eq!(one["required"], json!(["data"]));
    assert_eq!(
        one["properties"]["data"]["anyOf"][0]["allOf"][0]["properties"]["type"]["enum"],
        json!(["people"])
    );
    assert_eq!(
        one["properties"]["data"]["anyOf"][1],
        json!({"type": "null"})
    );
    let many = schema_of::<ToManyDocument<Person>>();
    assert_eq!(many["properties"]["data"]["type"], "array");
}

#[test]
fn error_document_shape() {
    assert_eq!(ErrorDocument::name(), "JsonApiErrorDocument");
    let s = schema_of::<ErrorDocument>();
    assert_eq!(s["required"], json!(["errors"]));
    assert_eq!(
        s["properties"]["errors"]["items"]["$ref"],
        "#/components/schemas/JsonApiError"
    );
    let schemas = components_for::<ErrorDocument>();
    let source = schemas["JsonApiError"]["properties"]["source"]["properties"]
        .as_object()
        .unwrap();
    let mut keys: Vec<_> = source.keys().cloned().collect();
    keys.sort();
    assert_eq!(keys, ["header", "parameter", "pointer"]);
}

#[test]
fn error_schema_validates_core_error() {
    let schemas = components_for::<ErrorDocument>();
    let props = schemas["JsonApiError"]["properties"].as_object().unwrap();
    let mut meta = jsonapi_core::Meta::new();
    meta.insert("k".into(), json!(1));
    let err = ApiError::new()
        .with_id("1")
        .with_status("422")
        .with_code("c")
        .with_title("t")
        .with_detail("d")
        .with_source(ErrorSource::pointer("/data"))
        .with_links(
            ErrorLinks::new()
                .about(Link::String("https://e.x/a".into()))
                .r#type(Link::String("https://e.x/t".into())),
        )
        .with_meta(meta);
    let wire = serde_json::to_value(&err).unwrap();
    let wire = wire.as_object().unwrap();
    assert_eq!(wire.len(), 8, "fixture must fill every member");
    for (k, v) in wire {
        assert!(props.contains_key(k), "unknown member {k}");
        if let Some(inner) = v.as_object()
            && let Some(sub) = props[k].get("properties").and_then(Value::as_object)
        {
            for ik in inner.keys() {
                assert!(sub.contains_key(ik), "unknown {k}.{ik}");
            }
        }
    }
}

#[cfg(feature = "atomic-ops")]
#[test]
fn atomic_documents() {
    use jsonapi_openapi::{AtomicRequestDocument, AtomicResponseDocument};
    assert_eq!(AtomicRequestDocument::name(), "JsonApiAtomicRequest");
    assert_eq!(AtomicResponseDocument::name(), "JsonApiAtomicResponse");
    let req = schema_of::<AtomicRequestDocument>();
    assert_eq!(req["required"], json!(["atomic:operations"]));
    let ops = &req["properties"]["atomic:operations"];
    assert_eq!(ops["minItems"], 1);
    assert_eq!(
        ops["items"]["properties"]["op"]["enum"],
        json!(["add", "update", "remove"])
    );
    assert_eq!(ops["items"]["required"], json!(["op"]));
    assert_eq!(ops["items"]["properties"]["data"], json!({}));
    let res = schema_of::<AtomicResponseDocument>();
    assert_eq!(res["required"], json!(["atomic:results"]));
    assert_eq!(res["properties"]["atomic:results"]["type"], "array");
    assert_eq!(
        res["properties"]["atomic:results"]["items"]["properties"]["data"],
        json!({})
    );
}

/// Every member `jsonapi_core` serializes on an `AtomicResponse` and on each
/// `AtomicResult` is a declared property of the response schema.
#[cfg(feature = "atomic-ops")]
#[test]
fn atomic_response_schema_declares_every_core_member() {
    use jsonapi_openapi::AtomicResponseDocument;
    let wire = atomic_response_fixture();
    let wire = wire.as_object().unwrap();
    assert_eq!(wire.len(), 4, "fixture must fill every top-level member");
    let item = wire["atomic:results"][0].as_object().unwrap();
    assert_eq!(item.len(), 3, "fixture must fill every result member");

    let res = schema_of::<AtomicResponseDocument>();
    let props = res["properties"].as_object().unwrap();
    for k in wire.keys() {
        assert!(props.contains_key(k), "unknown top-level member {k}");
    }
    let item_props = props["atomic:results"]["items"]["properties"]
        .as_object()
        .unwrap();
    for k in item.keys() {
        assert!(item_props.contains_key(k), "unknown result member {k}");
    }
}

/// A core `AtomicResponse` with every optional member set, serialized.
#[cfg(feature = "atomic-ops")]
fn atomic_response_fixture() -> Value {
    use jsonapi_core::atomic::{AtomicResponse, AtomicResult};
    use jsonapi_core::{JsonApiObject, Links, Meta, PrimaryData, Resource};

    let mut meta = Meta::new();
    meta.insert("k".into(), json!(1));
    let mut links = Links::new();
    links.insert("self", Some(Link::String("https://e.x/ops".into())));
    let mut jsonapi = JsonApiObject::default();
    jsonapi.version = Some("1.1".into());
    let result = AtomicResult::default()
        .with_data(PrimaryData::Single(Box::new(
            Resource::new("people").with_id("1"),
        )))
        .with_meta(meta.clone())
        .with_links(links.clone());
    let response = AtomicResponse::new(vec![result])
        .with_jsonapi(jsonapi)
        .with_meta(meta)
        .with_links(links);
    serde_json::to_value(&response).unwrap()
}

/// `ATOMIC_MEDIA_TYPE` is the Content-Type core builds for the atomic
/// extension, which `jsonapi_axum`'s atomic response sends.
#[cfg(feature = "atomic-ops")]
#[test]
fn atomic_media_type_matches_core_header_value() {
    use jsonapi_core::JsonApiMediaType;
    use jsonapi_core::atomic::ATOMIC_EXT_URI;
    assert_eq!(
        jsonapi_openapi::ATOMIC_MEDIA_TYPE,
        JsonApiMediaType::with_ext([ATOMIC_EXT_URI]).to_header_value()
    );
}

#[test]
fn media_helpers() {
    let resp = serde_json::to_value(json_api_response(
        "ok",
        schema_ref::<SingleDocument<Person>>(),
    ))
    .unwrap();
    assert_eq!(resp["description"], "ok");
    let content = resp["content"].as_object().unwrap();
    assert_eq!(content.len(), 1);
    assert_eq!(
        content[JSON_API_MEDIA_TYPE]["schema"]["$ref"],
        "#/components/schemas/PersonDocument"
    );
    let body = serde_json::to_value(json_api_request_body(schema_ref::<SingleDocument<Person>>()))
        .unwrap();
    assert_eq!(body["required"], true);
    assert!(body["content"].get("application/vnd.api+json").is_some());
    let err = serde_json::to_value(error_response("bad")).unwrap();
    assert_eq!(
        err["content"]["application/vnd.api+json"]["schema"]["$ref"],
        "#/components/schemas/JsonApiErrorDocument"
    );
    #[cfg(feature = "atomic-ops")]
    {
        let atomic = serde_json::to_value(jsonapi_openapi::atomic_request_body()).unwrap();
        assert!(
            atomic["content"]
                .get(jsonapi_openapi::ATOMIC_MEDIA_TYPE)
                .is_some()
        );
    }
}

#[cfg(feature = "atomic-ops")]
#[test]
fn atomic_response_is_keyed_by_atomic_media_type() {
    let v = serde_json::to_value(jsonapi_openapi::atomic_response("Applied")).unwrap();
    assert_eq!(v["description"], "Applied");
    let content = v["content"].as_object().unwrap();
    assert_eq!(content.len(), 1);
    assert_eq!(
        content[jsonapi_openapi::ATOMIC_MEDIA_TYPE]["schema"]["$ref"],
        "#/components/schemas/JsonApiAtomicResponse"
    );
}
