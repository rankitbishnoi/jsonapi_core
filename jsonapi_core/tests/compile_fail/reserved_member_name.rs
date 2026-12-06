// The derive only warns for an `r#type` / `r#id` field (a deprecation
// warning at the field); `deny` turns that warning into an error so trybuild
// can pin its text. A renamed field (`Gadget`) does not warn.
#![deny(deprecated)]

use jsonapi_core::JsonApi;

#[derive(JsonApi)]
#[jsonapi(type = "widgets")]
struct Widget {
    #[jsonapi(id)]
    key: String,
    r#type: String,
    #[jsonapi(relationship, type = "widgets")]
    r#id: Option<jsonapi_core::Relationship<Widget>>,
}

#[derive(JsonApi)]
#[jsonapi(type = "gadgets")]
struct Gadget {
    #[jsonapi(id)]
    id: String,
    #[jsonapi(rename = "kind")]
    r#type: String,
}

fn main() {}
