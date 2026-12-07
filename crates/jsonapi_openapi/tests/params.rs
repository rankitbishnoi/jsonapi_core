//! Tests for the OpenAPI query-parameter helpers in `jsonapi_openapi::params`.
use jsonapi_openapi::params;
use serde_json::{Value, json};

#[derive(Debug, Clone, jsonapi_core::JsonApi)]
#[jsonapi(type = "people")]
struct Person {
    #[jsonapi(id)]
    id: String,
    name: String,
}

#[derive(jsonapi_core::SortKey)]
enum S {
    CreatedAt,
    Title,
}

fn j(p: impl serde::Serialize) -> Value {
    serde_json::to_value(p).unwrap()
}

fn names(ps: &[utoipa::openapi::path::Parameter]) -> Vec<String> {
    ps.iter().map(|p| p.name.clone()).collect()
}

#[test]
fn include_param() {
    let v = j(params::include());
    assert_eq!(v["name"], "include");
    assert_eq!(v["in"], "query");
    assert_eq!(v["style"], "form");
    assert_eq!(v["explode"], false);
    assert_eq!(v["schema"]["type"], "array");
    assert_eq!(
        v["description"],
        "Comma-separated relationship paths to include."
    );
}

#[test]
fn fields_param() {
    let v = j(params::fields::<Person>());
    assert_eq!(v["name"], "fields[people]");
    assert_eq!(v["style"], "form");
    assert_eq!(v["explode"], false);
    assert_eq!(
        v["schema"]["items"]["enum"],
        json!(<Person as jsonapi_core::ResourceObject>::field_names())
    );
}

#[test]
fn sort_param() {
    let v = j(params::sort::<S>());
    assert_eq!(v["name"], "sort");
    assert_eq!(v["style"], "form");
    assert_eq!(v["explode"], false);
    assert_eq!(
        v["schema"]["items"]["enum"],
        json!(["createdAt", "-createdAt", "title", "-title"])
    );
}

#[test]
fn filter_param() {
    let v = j(params::filter("author"));
    assert_eq!(v["name"], "filter[author]");
    assert_eq!(v["schema"]["type"], "string");
}

#[test]
fn page_number_params() {
    let ps = params::page_number(5, 50);
    assert_eq!(names(&ps), ["page[number]", "page[size]"]);
    let n = j(&ps[0]);
    assert_eq!(n["schema"]["type"], "integer");
    // The server treats 0 as page 1, so a client may send it.
    assert_eq!(n["schema"]["minimum"], 0);
    assert_eq!(n["description"], "1-based page number; 0 is treated as 1.");
    let s = j(&ps[1]);
    // The server clamps out-of-range sizes instead of rejecting them, so the
    // schema has no bounds beyond the u64 floor.
    assert_eq!(s["schema"]["minimum"], 0);
    assert!(s["schema"].get("maximum").is_none(), "{s}");
    assert_eq!(s["schema"]["default"], 5);
    assert_eq!(
        s["description"],
        "The server clamps the value to the range 1 to 50: 0 is treated as 1 and values above 50 as 50."
    );
}

#[test]
fn page_offset_params() {
    let ps = params::page_offset(10, 100);
    assert_eq!(names(&ps), ["page[offset]", "page[limit]"]);
    assert_eq!(j(&ps[0])["schema"]["minimum"], 0);
    let l = j(&ps[1]);
    assert_eq!(l["schema"]["minimum"], 0);
    assert!(l["schema"].get("maximum").is_none(), "{l}");
    assert_eq!(l["schema"]["default"], 10);
    assert_eq!(
        l["description"],
        "The server clamps the value to the range 1 to 100: 0 is treated as 1 and values above 100 as 100."
    );
}

#[test]
fn page_cursor_params() {
    let ps = params::page_cursor(5, 50);
    assert_eq!(names(&ps), ["page[after]", "page[before]", "page[size]"]);
    assert_eq!(j(&ps[0])["schema"]["type"], "string");
    assert_eq!(j(&ps[1])["schema"]["type"], "string");
    assert!(j(&ps[2])["schema"].get("maximum").is_none());
    assert_eq!(
        j(&ps[2])["description"],
        "The server clamps the value to the range 1 to 50: 0 is treated as 1 and values above 50 as 50."
    );
}

#[test]
fn all_params_optional_query() {
    let mut all = vec![
        params::include(),
        params::fields::<Person>(),
        params::sort::<S>(),
        params::filter("x"),
    ];
    all.extend(params::page_number(5, 50));
    all.extend(params::page_offset(5, 50));
    all.extend(params::page_cursor(5, 50));
    for p in all {
        let v = j(&p);
        assert_eq!(v["in"], "query", "{}", p.name);
        assert_eq!(v["required"], false, "{}", p.name);
    }
}

#[test]
fn zero_max_is_clamped_to_one() {
    let s = j(&params::page_number(0, 0)[1]);
    assert_eq!(s["schema"]["default"], 1);
    assert_eq!(
        s["description"],
        "The server clamps the value to the range 1 to 1: 0 is treated as 1 and values above 1 as 1."
    );
}

#[test]
fn default_above_max_is_clamped_to_max() {
    let s = j(&params::page_number(80, 50)[1]);
    assert_eq!(s["schema"]["default"], 50);
}
