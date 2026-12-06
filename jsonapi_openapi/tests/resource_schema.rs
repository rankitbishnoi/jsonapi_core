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

/// A local newtype with serde impls but no `PartialSchema`: it needs `value_type`.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct ForeignId(String);

#[derive(Debug, Clone, jsonapi_core::JsonApi, jsonapi_openapi::JsonApiSchema)]
#[jsonapi(type = "articles", case = "camelCase")]
#[jsonapi_schema(name = "BlogArticle")]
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
    extra: Option<serde_json::Value>,
    #[jsonapi_schema(value_type = String)]
    external_id: ForeignId,
    tags_list: Vec<String>,
    #[jsonapi(relationship)]
    #[jsonapi_schema(to_one)]
    author: jsonapi_core::Relationship<Person>,
    #[jsonapi(relationship)]
    #[jsonapi_schema(to_many)]
    tags: jsonapi_core::Relationship<Person>,
    #[jsonapi(relationship)]
    #[jsonapi_schema(to_one)]
    anything: jsonapi_core::Relationship<jsonapi_core::Resource>,
    #[jsonapi(relationship)]
    #[jsonapi_schema(to_one)]
    editor: Option<jsonapi_core::Relationship<Person>>,
    #[jsonapi(relationship, type = "people")]
    #[jsonapi_schema(to_one)]
    reviewer: jsonapi_core::Relationship<jsonapi_core::Resource>,
    #[jsonapi(relationship)]
    #[jsonapi_schema(to_many)]
    co_authors: jsonapi_core::Relationship<Person>,
    #[jsonapi(meta)]
    meta: Option<jsonapi_core::Meta>,
    #[jsonapi(links)]
    links: Option<jsonapi_core::Links>,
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

/// True when `v` accepts `null`: a `null` type, or a `null` branch in `oneOf` /
/// `anyOf`.
fn allows_null_json(v: &Value) -> bool {
    let ty_null = match &v["type"] {
        Value::String(s) => s == "null",
        Value::Array(a) => a.iter().any(|t| t == "null"),
        _ => false,
    };
    ty_null
        || ["oneOf", "anyOf"].iter().any(|k| {
            v[*k]
                .as_array()
                .is_some_and(|a| a.iter().any(allows_null_json))
        })
}

#[test]
fn component_name_is_rust_ident() {
    assert_eq!(<Person as ToSchema>::name(), "Person");
}

#[test]
fn name_override() {
    assert_eq!(<Article as ToSchema>::name(), "BlogArticle");
}

#[test]
fn name_override_flows_into_registered_documents() {
    use jsonapi_openapi::{SingleDocument, register};
    use utoipa::openapi::ComponentsBuilder;
    let components =
        serde_json::to_value(register::<SingleDocument<Article>>(ComponentsBuilder::new()).build())
            .unwrap();
    let schemas = components["schemas"].as_object().unwrap();
    assert!(schemas.contains_key("BlogArticle"), "{schemas:?}");
    assert!(schemas.contains_key("BlogArticleDocument"), "{schemas:?}");
    assert!(!schemas.contains_key("Article"), "{schemas:?}");
    let text = components.to_string();
    assert!(
        text.contains("#/components/schemas/BlogArticle\""),
        "{text}"
    );
}

#[test]
fn option_value_compiles_and_allows_null() {
    let s = schema_of::<Article>();
    let extra = &s["properties"]["attributes"]["properties"]["extra"];
    assert!(allows_null_json(extra), "{extra}");
}

#[test]
fn option_value_validates_null() {
    // utoipa renders `Value` as `{}`; under `oneOf: [{}, null]` a `null` matched
    // both branches and was rejected. `anyOf` accepts it.
    let s = schema_of::<Article>();
    let extra = &s["properties"]["attributes"]["properties"]["extra"];
    let v = jsonschema::validator_for(extra).unwrap();
    assert!(v.is_valid(&Value::Null), "{extra}");
    assert!(v.is_valid(&json!({"any": ["thing"]})), "{extra}");
}

#[test]
fn value_type_override() {
    let s = schema_of::<Article>();
    assert_eq!(
        s["properties"]["attributes"]["properties"]["externalId"]["type"],
        "string"
    );
}

#[test]
fn vec_attribute_is_array() {
    let s = schema_of::<Article>();
    assert_eq!(
        s["properties"]["attributes"]["properties"]["tagsList"]["type"],
        "array"
    );
}

#[test]
fn relationship_branches() {
    let r = schema_of::<Article>()["properties"]["relationships"]["properties"].clone();
    assert!(r["editor"].is_object(), "{r}");
    assert!(r["editor"].to_string().contains("\"people\""), "{r}");
    assert!(r["reviewer"].to_string().contains("\"people\""), "{r}");
    assert!(
        r["coAuthors"]["properties"]["data"]["items"]
            .to_string()
            .contains("\"people\""),
        "{r}"
    );
}

#[test]
fn links_member() {
    assert!(schema_of::<Article>()["properties"]["links"].is_object());
    assert!(schema_of::<Person>()["properties"]["links"].is_null());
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
        [
            "address",
            "createdAt",
            "externalId",
            "extra",
            "headline",
            "subtitle",
            "summary",
            "tagsList"
        ]
    );
}

#[test]
fn no_attribute_is_required() {
    let s = schema_of::<Article>();
    assert!(s["properties"]["attributes"].get("required").is_none());
}

#[test]
fn nullable_attribute_uses_any_of() {
    let s = schema_of::<Article>();
    let subtitle = &s["properties"]["attributes"]["properties"]["subtitle"];
    assert_eq!(
        *subtitle,
        json!({"anyOf": [{"type": "string"}, {"type": "null"}]})
    );
}

#[test]
fn option_and_field_attributes_allow_null() {
    let s = schema_of::<Article>();
    let attrs = &s["properties"]["attributes"]["properties"];
    assert!(
        allows_null_json(&attrs["subtitle"]),
        "{}",
        attrs["subtitle"]
    );
    assert!(allows_null_json(&attrs["summary"]), "{}", attrs["summary"]);
    assert!(!allows_null_json(&attrs["headline"]));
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
        data["anyOf"][0]["allOf"][0]["properties"]["type"]["enum"],
        json!(["people"])
    );
    assert_eq!(data["anyOf"][1], json!({"type": "null"}));
    assert!(data.get("oneOf").is_none(), "{data}");
}

#[test]
fn to_many_linkage() {
    let s = schema_of::<Article>();
    let data = &s["properties"]["relationships"]["properties"]["tags"]["properties"]["data"];
    assert_eq!(data["type"], "array");
    assert_eq!(
        data["items"]["allOf"][0]["properties"]["type"]["enum"],
        json!(["people"])
    );
}

#[test]
fn heterogeneous_target_has_no_enum() {
    let s = schema_of::<Article>();
    let data = &s["properties"]["relationships"]["properties"]["anything"]["properties"]["data"];
    let ty = &data["anyOf"][0]["allOf"][0]["properties"]["type"];
    assert!(ty.get("enum").is_none());
    assert_eq!(ty["type"], "string");
}

#[test]
fn identifier_accepts_lid_or_id() {
    let s = serde_json::to_value(identifier_schema(Some("people"))).unwrap();
    assert_eq!(
        s["allOf"][1]["anyOf"],
        json!([
            {"type": "object", "required": ["id"]},
            {"type": "object", "required": ["lid"]}
        ])
    );
    assert_eq!(s["allOf"][0]["required"], json!(["type"]));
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
    // Not `r#type`: the derive warns for a field that lands on the wire as the
    // reserved member name `type`.
    r#match: String,
}

#[test]
fn raw_identifier_attribute_uses_unraw_wire_name() {
    use jsonapi_core::{FieldKind, ResourceObject};
    // jsonapi_core serializes `r#match` as `match`; the schema must use the
    // same key and must not mention the raw `r#match` spelling.
    assert_eq!(
        Raw::wire_member("match"),
        Some((FieldKind::Attribute, "match"))
    );
    let s = schema_of::<Raw>();
    let attrs = &s["properties"]["attributes"];
    assert!(attrs["properties"]["match"].is_object(), "{s}");
    assert!(attrs["properties"].get("r#match").is_none(), "{s}");
}

#[allow(non_camel_case_types)]
#[derive(Debug, Clone, jsonapi_core::JsonApi, jsonapi_openapi::JsonApiSchema)]
#[jsonapi(type = "matches")]
struct r#match {
    #[jsonapi(id)]
    id: String,
}

#[test]
fn raw_identifier_struct_name_is_unraw() {
    assert_eq!(<r#match as ToSchema>::name(), "match");
}

/// A user `concat!` in scope must not change what the derive generates.
mod shadowed_concat {
    #[allow(unused_macros)]
    macro_rules! concat {
        ($($t:tt)*) => {
            compile_error!("the derive used an unqualified concat!")
        };
    }

    #[derive(Debug, Clone, jsonapi_core::JsonApi, jsonapi_openapi::JsonApiSchema)]
    #[jsonapi(type = "shadows")]
    pub struct Shadow {
        #[jsonapi(id)]
        pub id: String,
        pub name: String,
    }
}

/// `ResourceObject` written by hand, keeping the default `wire_member` (`None`).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, jsonapi_openapi::JsonApiSchema)]
struct Manual {
    title: String,
}

impl jsonapi_core::ResourceType for Manual {
    const TYPE: &'static str = "manuals";
}

impl jsonapi_core::ResourceObject for Manual {
    fn resource_type(&self) -> &str {
        "manuals"
    }
    fn resource_id(&self) -> Option<&str> {
        None
    }
    fn field_names() -> &'static [&'static str] {
        &["title"]
    }
    fn type_info() -> jsonapi_core::TypeInfo {
        jsonapi_core::TypeInfo::new("manuals", &["title"], &[])
    }
}

#[test]
#[should_panic(expected = "`Manual::wire_member(\"title\")` returned None")]
fn manual_resource_object_without_wire_member_panics_naming_type_and_field() {
    let _ = schema_of::<Manual>();
}

#[test]
fn derive_ignores_a_user_concat_macro() {
    let s = schema_of::<shadowed_concat::Shadow>();
    assert!(s["properties"]["attributes"]["properties"]["name"].is_object());
}
