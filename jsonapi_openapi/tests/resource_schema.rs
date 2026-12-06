use jsonapi_openapi::identifier_schema;
use serde_json::{Value, json};
use utoipa::{PartialSchema, ToSchema};

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, utoipa::ToSchema)]
struct Address {
    city: String,
}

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
    summary: jsonapi_core::Field<String>,
    address: Address,
    #[jsonapi(relationship)]
    #[jsonapi_schema(to_one)]
    author: jsonapi_core::Relationship<Person>,
    #[jsonapi(relationship)]
    #[jsonapi_schema(to_many)]
    tags: jsonapi_core::Relationship<Person>,
    #[jsonapi(relationship)]
    #[jsonapi_schema(to_one)]
    anything: jsonapi_core::Relationship<jsonapi_core::Resource>,
    #[jsonapi(meta)]
    meta: Option<jsonapi_core::Meta>,
    #[jsonapi(skip)]
    #[allow(dead_code)]
    cache: Option<std::cell::Cell<u8>>,
}

#[derive(Debug, Clone, jsonapi_core::JsonApi, jsonapi_openapi::JsonApiSchema)]
#[jsonapi(type = "drafts")]
struct Draft {
    #[jsonapi(id)]
    id: Option<String>,
    body: String,
}

fn schema_of<T: PartialSchema>() -> Value {
    serde_json::to_value(T::schema()).unwrap()
}

fn contains(v: &Value, s: &str) -> bool {
    v.as_array().unwrap().iter().any(|x| x == s)
}

fn accepts_null(v: &Value) -> bool {
    let ty_null = match &v["type"] {
        Value::String(s) => s == "null",
        Value::Array(a) => a.iter().any(|t| t == "null"),
        _ => false,
    };
    ty_null
        || v["oneOf"]
            .as_array()
            .is_some_and(|a| a.iter().any(|m| m["type"] == "null"))
}

#[test]
fn component_name_is_rust_ident() {
    assert_eq!(<Article as ToSchema>::name(), "Article");
}

#[test]
fn type_is_single_value_enum_and_required() {
    let s = schema_of::<Article>();
    assert_eq!(s["properties"]["type"]["enum"], json!(["articles"]));
    assert!(contains(&s["required"], "type"));
    assert!(contains(&s["required"], "id"));
}

#[test]
fn optional_id_is_not_required() {
    let s = schema_of::<Draft>();
    assert!(contains(&s["required"], "type"));
    assert!(!contains(&s["required"], "id"));
}

#[test]
fn lid_property_present_only_with_lid_field() {
    assert!(schema_of::<Article>()["properties"]["lid"].is_object());
    assert!(schema_of::<Person>()["properties"]["lid"].is_null());
}

#[test]
fn attribute_wire_names_follow_case_and_rename() {
    let s = schema_of::<Article>();
    let mut keys: Vec<&str> = s["properties"]["attributes"]["properties"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort();
    assert_eq!(
        keys,
        ["address", "createdAt", "headline", "subtitle", "summary"]
    );
}

#[test]
fn no_attribute_is_required() {
    let s = schema_of::<Article>();
    assert!(s["properties"]["attributes"].get("required").is_none());
}

#[test]
fn option_and_field_attributes_allow_null() {
    let s = schema_of::<Article>();
    let attrs = &s["properties"]["attributes"]["properties"];
    assert!(accepts_null(&attrs["subtitle"]), "{}", attrs["subtitle"]);
    assert!(accepts_null(&attrs["summary"]), "{}", attrs["summary"]);
    assert!(!accepts_null(&attrs["headline"]));
}

#[test]
fn nested_attribute_type_uses_its_to_schema() {
    let s = schema_of::<Article>();
    let address = &s["properties"]["attributes"]["properties"]["address"];
    let mut collected = Vec::new();
    <Article as ToSchema>::schemas(&mut collected);
    match address.get("$ref") {
        Some(r) => {
            assert!(r.as_str().unwrap().ends_with("/Address"));
            assert!(collected.iter().any(|(n, _)| n == "Address"));
        }
        None => assert!(address["properties"]["city"].is_object()),
    }
}

#[test]
fn to_one_linkage() {
    let s = schema_of::<Article>();
    let data = &s["properties"]["relationships"]["properties"]["author"]["properties"]["data"];
    assert_eq!(
        data["oneOf"][0]["properties"]["type"]["enum"],
        json!(["people"])
    );
    assert_eq!(data["oneOf"][1], json!({"type": "null"}));
}

#[test]
fn to_many_linkage() {
    let s = schema_of::<Article>();
    let data = &s["properties"]["relationships"]["properties"]["tags"]["properties"]["data"];
    assert_eq!(data["type"], "array");
    assert_eq!(
        data["items"]["properties"]["type"]["enum"],
        json!(["people"])
    );
}

#[test]
fn heterogeneous_target_has_no_enum() {
    let s = schema_of::<Article>();
    let data = &s["properties"]["relationships"]["properties"]["anything"]["properties"]["data"];
    let ty = &data["oneOf"][0]["properties"]["type"];
    assert!(ty.get("enum").is_none());
    assert_eq!(ty["type"], "string");
}

#[test]
fn identifier_accepts_lid_or_id() {
    let s = serde_json::to_value(identifier_schema("people")).unwrap();
    assert_eq!(
        s["anyOf"],
        json!([{"required": ["id"]}, {"required": ["lid"]}])
    );
    assert_eq!(s["required"], json!(["type"]));
}

#[test]
fn meta_present_skip_absent() {
    let s = schema_of::<Article>();
    assert_eq!(s["properties"]["meta"]["type"], "object");
    assert!(!s.to_string().contains("\"cache\""));
}

#[derive(Debug, Clone, jsonapi_core::JsonApi, jsonapi_openapi::JsonApiSchema)]
#[jsonapi(type = "raws")]
struct Raw {
    #[jsonapi(id)]
    id: String,
    r#type: String,
}

#[test]
fn raw_identifier_attribute_uses_unraw_wire_name() {
    use jsonapi_core::{FieldKind, ResourceObject};
    // jsonapi_core serializes `r#type` as `type`; the schema must use the same
    // key and must not mention the raw `r#type` spelling.
    assert_eq!(
        Raw::wire_member("type"),
        Some((FieldKind::Attribute, "type"))
    );
    let s = schema_of::<Raw>();
    let attrs = &s["properties"]["attributes"];
    assert!(attrs["properties"]["type"].is_object(), "{s}");
    assert!(attrs["properties"].get("r#type").is_none(), "{s}");
}
