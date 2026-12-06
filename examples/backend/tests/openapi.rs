#[path = "support.rs"]
mod support;
use axum::http::{StatusCode, header};
use jsonapi_axum::testing::{RouterTestExt, TestRequest};
use jsonapi_showcase_backend::openapi::spec;
use serde_json::{Value, json};

const ATOMIC_CT: &str = "application/vnd.api+json; ext=\"https://jsonapi.org/ext/atomic\"";
const OAS_SCHEMA: &str = include_str!("fixtures/openapi-3.1-schema.json");

async fn fetch_spec() -> Value {
    let app = support::app().await;
    let res = app
        .send(
            TestRequest::get("/openapi.json")
                .header(header::ACCEPT, "application/json")
                .build(),
        )
        .await;
    res.assert_status(StatusCode::OK).json().clone()
}

/// Validate `instance` against component `name` of `spec`, returning every error.
fn validate_component(spec: &Value, name: &str, instance: &Value) -> Vec<String> {
    let schema = json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "$ref": format!("#/components/schemas/{name}"),
        "components": spec["components"],
    });
    let validator = jsonschema::validator_for(&schema).expect("component schema compiles");
    validator
        .iter_errors(instance)
        .map(|e| format!("{e} at {}", e.instance_path()))
        .collect()
}

fn assert_component_valid(spec: &Value, name: &str, instance: &Value) {
    let errors = validate_component(spec, name, instance);
    assert!(
        errors.is_empty(),
        "{name} rejected the wire body:\n{}\nbody: {instance}",
        errors.join("\n")
    );
}

#[tokio::test]
async fn openapi_json_is_served() {
    let app = support::app().await;
    let res = app
        .send(
            TestRequest::get("/openapi.json")
                .header(header::ACCEPT, "application/json")
                .build(),
        )
        .await;
    let res = res.assert_status(StatusCode::OK);
    let ct = res.header("content-type").expect("content-type");
    assert!(ct.starts_with("application/json"), "got {ct}");
}

#[tokio::test]
async fn openapi_json_accepts_plain_json_accept() {
    let app = support::app().await;
    let res = app
        .send(
            TestRequest::get("/openapi.json")
                .header(header::ACCEPT, "application/json")
                .build(),
        )
        .await;
    res.assert_status(StatusCode::OK);
}

#[tokio::test]
async fn json_api_routes_still_reject_bad_accept() {
    let app = support::seeded_app().await;
    let res = app
        .send(
            TestRequest::get("/articles")
                .header(header::ACCEPT, "application/json")
                .build(),
        )
        .await;
    res.assert_status(StatusCode::NOT_ACCEPTABLE);
}

#[tokio::test]
async fn openapi_validates_against_official_3_1_schema() {
    let schema: Value = serde_json::from_str(OAS_SCHEMA).expect("fixture parses");
    let validator = jsonschema::validator_for(&schema).expect("OAS 3.1 schema compiles");
    let doc = fetch_spec().await;
    let errors: Vec<String> = validator
        .iter_errors(&doc)
        .map(|e| format!("{e} at {}", e.instance_path()))
        .collect();
    assert!(
        errors.is_empty(),
        "spec is not valid OpenAPI 3.1:\n{}",
        errors.join("\n")
    );
    assert_eq!(doc["openapi"], "3.1.0");
    assert_eq!(doc["info"]["title"], "jsonapi showcase");
    // The in-process spec and the served body agree.
    assert_eq!(doc, serde_json::to_value(spec()).unwrap());
}

#[tokio::test]
async fn every_route_is_documented() {
    let doc = fetch_spec().await;
    let routes = [
        ("/articles", "get"),
        ("/articles", "post"),
        ("/articles/offset", "get"),
        ("/articles/cursor", "get"),
        ("/articles/{id}", "get"),
        ("/articles/{id}", "patch"),
        ("/articles/{id}", "delete"),
        ("/articles/{id}/relationships/tags", "get"),
        ("/articles/{id}/relationships/tags", "patch"),
        ("/articles/{id}/relationships/tags", "post"),
        ("/articles/{id}/relationships/tags", "delete"),
        ("/articles/{id}/relationships/author", "get"),
        ("/articles/{id}/relationships/author", "patch"),
        ("/operations", "post"),
    ];
    for (path, method) in routes {
        assert!(
            doc["paths"][path][method].is_object(),
            "missing {method} {path}"
        );
    }
    assert!(doc["paths"]["/health"].is_null());
    assert!(doc["paths"]["/openapi.json"].is_null());
}

#[tokio::test]
async fn article_component_matches_wire() {
    let doc = fetch_spec().await;
    let app = support::seeded_app().await;
    let list = app
        .clone()
        .send(TestRequest::get("/articles").accept_json_api().build())
        .await
        .assert_status(StatusCode::OK);
    assert_component_valid(&doc, "ArticleResourceCollectionDocument", list.json());
    let first = list.json()["data"][0]["id"]
        .as_str()
        .expect("id")
        .to_owned();

    let single = app
        .send(
            TestRequest::get(format!("/articles/{first}"))
                .accept_json_api()
                .build(),
        )
        .await
        .assert_status(StatusCode::OK);
    assert_component_valid(&doc, "ArticleResourceDocument", single.json());
}

#[tokio::test]
async fn error_component_matches_wire() {
    let doc = fetch_spec().await;
    let app = support::seeded_app().await;
    let res = app
        .send(
            TestRequest::get("/articles/does-not-exist")
                .accept_json_api()
                .build(),
        )
        .await
        .assert_status(StatusCode::NOT_FOUND);
    assert_component_valid(&doc, "JsonApiErrorDocument", res.json());
}

#[tokio::test]
async fn atomic_request_with_lid_validates() {
    let doc = fetch_spec().await;
    let body = json!({ "atomic:operations": [
        { "op": "add", "data": { "type": "authors", "lid": "auth-1",
            "attributes": { "name": "Grace Hopper", "email": "grace@example.com" } } },
        { "op": "add", "data": { "type": "articles",
            "attributes": { "title": "Atomic", "body": "Made atomically" },
            "relationships": { "author": { "data": { "type": "authors", "lid": "auth-1" } } } } }
    ] });
    assert_component_valid(&doc, "JsonApiAtomicRequest", &body);

    // The same body is accepted by the real endpoint.
    let app = support::seeded_app().await;
    let res = app
        .send(
            TestRequest::post("/operations")
                .header(header::CONTENT_TYPE, ATOMIC_CT)
                .header(header::ACCEPT, ATOMIC_CT)
                .body_json(&body)
                .build(),
        )
        .await
        .assert_status(StatusCode::OK);
    assert_component_valid(&doc, "JsonApiAtomicResponse", res.json());
}

#[tokio::test]
async fn list_params_documented() {
    let doc = fetch_spec().await;
    let params = doc["paths"]["/articles"]["get"]["parameters"]
        .as_array()
        .expect("parameters");
    let names: Vec<&str> = params.iter().filter_map(|p| p["name"].as_str()).collect();
    for want in [
        "include",
        "fields[articles]",
        "sort",
        "filter[author]",
        "page[number]",
        "page[size]",
    ] {
        assert!(names.contains(&want), "missing {want} in {names:?}");
    }
    let sort = params.iter().find(|p| p["name"] == "sort").unwrap();
    let allowed: Vec<&str> = sort["schema"]["items"]["enum"]
        .as_array()
        .expect("sort enum")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    for want in ["createdAt", "-createdAt", "title", "-title"] {
        assert!(allowed.contains(&want), "missing {want} in {allowed:?}");
    }
}

/// The negotiation, conflict and size errors the server can emit are
/// documented on the operations that emit them.
#[tokio::test]
async fn documents_negotiation_conflict_and_size_errors() {
    let doc = fetch_spec().await;
    let codes = |path: &str, method: &str| -> Vec<String> {
        doc["paths"][path][method]["responses"]
            .as_object()
            .unwrap_or_else(|| panic!("{method} {path} has responses"))
            .keys()
            .cloned()
            .collect()
    };
    let expect = [
        ("/articles", "get", &["400", "406"][..]),
        ("/articles", "post", &["400", "406", "409", "415"][..]),
        ("/articles/{id}", "delete", &["400", "406", "415"][..]),
        ("/articles/{id}", "patch", &["406", "409", "415"][..]),
        (
            "/articles/{id}/relationships/tags",
            "get",
            &["400", "406"][..],
        ),
        (
            "/articles/{id}/relationships/tags",
            "post",
            &["406", "409", "415"][..],
        ),
        (
            "/articles/{id}/relationships/author",
            "patch",
            &["406", "409", "415"][..],
        ),
        ("/operations", "post", &["406", "409", "413", "415"][..]),
    ];
    for (path, method, want) in expect {
        let got = codes(path, method);
        for code in want {
            assert!(
                got.iter().any(|c| c == code),
                "{method} {path}: missing {code} in {got:?}"
            );
        }
    }
}

#[tokio::test]
async fn request_media_type_is_json_api() {
    let doc = fetch_spec().await;
    let create = &doc["paths"]["/articles"]["post"]["requestBody"]["content"];
    assert!(create.get("application/vnd.api+json").is_some(), "{create}");
    let ops = &doc["paths"]["/operations"]["post"]["requestBody"]["content"];
    assert!(ops.get(ATOMIC_CT).is_some(), "{ops}");
    let ok = &doc["paths"]["/operations"]["post"]["responses"]["200"]["content"];
    assert!(ok.get(ATOMIC_CT).is_some(), "{ok}");
    assert!(ok.get("application/vnd.api+json").is_none(), "{ok}");
}

#[tokio::test]
async fn write_bodies_accepted_by_server_match_request_components() {
    let doc = fetch_spec().await;
    let app = support::seeded_app().await;

    let create = json!({ "data": {
        "type": "articles",
        "attributes": { "title": "New Article", "body": "Some body text." },
        "relationships": { "author": { "data": { "type": "authors", "id": "a1" } } }
    } });
    assert_component_valid(&doc, "NewArticleResourceDocument", &create);
    app.clone()
        .send(TestRequest::post("/articles").body_json(&create).build())
        .await
        .assert_status(StatusCode::CREATED);

    let patch = json!({ "data": {
        "type": "articles",
        "id": "art-01",
        "attributes": { "title": "Updated Title" }
    } });
    assert_component_valid(&doc, "ArticlePatchResourceDocument", &patch);
    app.send(
        TestRequest::patch("/articles/art-01")
            .body_json(&patch)
            .build(),
    )
    .await
    .assert_status(StatusCode::OK);
}

#[tokio::test]
async fn relationship_endpoint_components_match_wire() {
    let doc = fetch_spec().await;
    let app = support::seeded_app().await;
    let tags = app
        .clone()
        .send(
            TestRequest::get("/articles/art-01/relationships/tags")
                .accept_json_api()
                .build(),
        )
        .await
        .assert_status(StatusCode::OK);
    assert_component_valid(&doc, "TagResourceToManyDocument", tags.json());
    let author = app
        .send(
            TestRequest::get("/articles/art-01/relationships/author")
                .accept_json_api()
                .build(),
        )
        .await
        .assert_status(StatusCode::OK);
    assert_component_valid(&doc, "AuthorResourceToOneDocument", author.json());
}

#[tokio::test]
async fn openapi_is_stable_across_requests() {
    use tower::ServiceExt;
    let app = support::app().await;
    let get = || async {
        let response = app
            .clone()
            .oneshot(
                axum::http::Request::get("/openapi.json")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap()
    };
    let first = get().await;
    let second = get().await;
    // Byte for byte: the cached document is served unchanged.
    assert_eq!(first, second);
    // And it is the document `spec()` builds now.
    let fresh = serde_json::to_vec(&spec()).unwrap();
    assert_eq!(&first[..], &fresh[..]);
}
