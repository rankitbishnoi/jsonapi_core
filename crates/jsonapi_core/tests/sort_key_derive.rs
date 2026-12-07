//! Integration tests for `#[derive(SortKey)]`.
#![cfg(feature = "derive")]

use jsonapi_core::SortKey;

#[derive(Debug, PartialEq, SortKey)]
enum Default_ {
    CreatedAt,
    Title,
}

#[derive(Debug, PartialEq, SortKey)]
enum Renamed {
    #[sort(rename = "created", alias = "created_at", alias = "made")]
    CreatedAt,
    Title,
}

#[derive(Debug, PartialEq, SortKey)]
#[sort(case = "snake_case")]
enum Snake {
    CreatedAt,
}

#[test]
fn default_camel_case() {
    assert_eq!(Default_::fields(), ["createdAt", "title"]);
    assert_eq!(Default_::from_field("createdAt"), Some(Default_::CreatedAt));
    assert_eq!(Default_::from_field("title"), Some(Default_::Title));
    assert_eq!(Default_::from_field("created_at"), None);
}

#[test]
fn rename_and_alias() {
    assert_eq!(Renamed::fields(), ["created", "title"]);
    assert_eq!(Renamed::from_field("created"), Some(Renamed::CreatedAt));
    assert_eq!(Renamed::from_field("created_at"), Some(Renamed::CreatedAt));
    assert_eq!(Renamed::from_field("made"), Some(Renamed::CreatedAt));
    assert_eq!(Renamed::from_field("createdAt"), None);
}

#[test]
fn case_override() {
    assert_eq!(Snake::fields(), ["created_at"]);
    assert_eq!(Snake::from_field("created_at"), Some(Snake::CreatedAt));
}

#[derive(Debug, PartialEq, SortKey)]
#[allow(non_camel_case_types)]
enum Raw {
    r#type,
    r#Match,
}

#[test]
fn raw_identifiers_are_unrawed() {
    assert_eq!(Raw::fields(), ["type", "match"]);
    assert_eq!(Raw::from_field("type"), Some(Raw::r#type));
    assert_eq!(Raw::from_field("match"), Some(Raw::r#Match));
    assert_eq!(Raw::from_field("r#type"), None);
}

#[derive(Debug, PartialEq, SortKey)]
enum Dotted {
    #[sort(rename = "author.name")]
    AuthorName,
}

#[test]
fn dotted_rename_is_allowed() {
    assert_eq!(Dotted::fields(), ["author.name"]);
    assert_eq!(Dotted::from_field("author.name"), Some(Dotted::AuthorName));
}

#[derive(Debug, PartialEq, SortKey)]
enum Hyphenated {
    #[sort(rename = "created-at")]
    CreatedAt,
}

#[test]
fn a_dash_inside_a_name_is_not_the_descending_marker() {
    let query = jsonapi_core::Query::from_pairs(&[("sort", "-created-at")]).unwrap();
    assert_eq!(
        query.sort_keys::<Hyphenated>().unwrap(),
        vec![(Hyphenated::CreatedAt, jsonapi_core::SortDir::Desc)]
    );
}
