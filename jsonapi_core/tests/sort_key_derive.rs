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
