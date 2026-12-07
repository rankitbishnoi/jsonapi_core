//! Integration tests for typed sort keys and filter keys on a parsed `Query`.
use jsonapi_core::{Error, Query, SortDir, SortKey};

#[derive(Debug, PartialEq)]
enum S {
    Title,
    CreatedAt,
}

impl SortKey for S {
    fn from_field(name: &str) -> Option<Self> {
        match name {
            "title" => Some(S::Title),
            "createdAt" => Some(S::CreatedAt),
            _ => None,
        }
    }
    fn fields() -> &'static [&'static str] {
        &["title", "createdAt"]
    }
}

fn parse(qs: &str) -> jsonapi_core::Result<Query> {
    Query::from_query_string(qs)
}

fn sort_err(qs: &str) -> Error {
    parse(qs)
        .and_then(|q| q.sort_keys::<S>().map(|_| ()))
        .unwrap_err()
}

#[test]
fn maps_and_directions() {
    let q = parse("sort=-createdAt,title").unwrap();
    assert_eq!(
        q.sort_keys::<S>().unwrap(),
        vec![(S::CreatedAt, SortDir::Desc), (S::Title, SortDir::Asc)]
    );
}

#[test]
fn unknown_field_errors_with_param_sort() {
    match sort_err("sort=body") {
        Error::QueryParse { param, reason } => {
            assert_eq!(param, "sort");
            assert!(reason.contains("body"), "{reason}");
            assert!(reason.contains("title"), "{reason}");
        }
        other => panic!("unexpected error: {other:?}"),
    }
}

#[test]
fn empty_segment_errors() {
    for qs in ["sort=title,,-createdAt", "sort=-"] {
        match sort_err(qs) {
            Error::QueryParse { param, .. } => assert_eq!(param, "sort", "{qs}"),
            other => panic!("unexpected error for {qs}: {other:?}"),
        }
    }
}

#[test]
fn absent_sort_is_empty() {
    let q = parse("").unwrap();
    assert_eq!(q.sort_keys::<S>().unwrap(), vec![]);
}

#[test]
fn filter_allowlist() {
    let q = parse("filter[author]=1&filter[x]=2").unwrap();
    match q.check_filter_keys(&["author"]).unwrap_err() {
        Error::QueryParse { param, reason } => {
            assert_eq!(param, "filter[x]");
            assert_eq!(reason, "unknown filter");
        }
        other => panic!("unexpected error: {other:?}"),
    }
    assert!(q.check_filter_keys(&["author", "x"]).is_ok());
}

#[test]
fn filter_one_and_all() {
    let q = parse("filter[tag]=a&filter[tag]=b").unwrap();
    assert_eq!(q.filter_one("tag"), Some("a"));
    assert_eq!(q.filter_all("tag"), ["a", "b"]);
    assert!(q.filter_all("none").is_empty());
    assert_eq!(q.filter_one("none"), None);
}
