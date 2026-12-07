//! Tests for attributes whose wire name is a reserved member name (`type`, `id`).
#![cfg(feature = "derive")]
// An `r#type` / `r#id` attribute without `rename` lands on the wire as the
// reserved member name `type` / `id`. The derive warns (through a
// `#[deprecated]` marker, see `tests/compile_fail/reserved_member_name.rs`)
// but still compiles, as on core 1.0. The warning is allowed here so this
// file builds under `-D warnings`.
#![allow(deprecated)]

use jsonapi_core::ResourceObject;

#[derive(Debug, Clone, PartialEq, jsonapi_core::JsonApi)]
#[jsonapi(type = "widgets")]
struct Widget {
    #[jsonapi(id)]
    id: String,
    r#type: String,
}

#[derive(Debug, Clone, PartialEq, jsonapi_core::JsonApi)]
#[jsonapi(type = "gadgets")]
struct Gadget {
    #[jsonapi(id)]
    id: String,
    #[jsonapi(rename = "kind")]
    r#type: String,
}

#[test]
fn reserved_raw_field_still_compiles_and_serializes_unraw() {
    let widget = Widget {
        id: "1".into(),
        r#type: "round".into(),
    };
    let v = serde_json::to_value(&widget).unwrap();
    assert_eq!(v["attributes"]["type"], "round");
    assert_eq!(Widget::field_names(), &["type"]);
}

#[test]
fn renamed_raw_field_uses_the_rename() {
    let gadget = Gadget {
        id: "1".into(),
        r#type: "square".into(),
    };
    let v = serde_json::to_value(&gadget).unwrap();
    assert_eq!(v["attributes"], serde_json::json!({"kind": "square"}));
}
