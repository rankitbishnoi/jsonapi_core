//! Query parameter builders for the JSON:API query parameter families.

use jsonapi_core::{ResourceObject, ResourceType, SortKey};
use utoipa::openapi::path::{Parameter, ParameterBuilder, ParameterIn, ParameterStyle};
use utoipa::openapi::schema::{Array, Object, ObjectBuilder, Schema, Type};
use utoipa::openapi::{RefOr, Required};

fn base(name: impl Into<String>, schema: impl Into<RefOr<Schema>>) -> ParameterBuilder {
    ParameterBuilder::new()
        .name(name)
        .parameter_in(ParameterIn::Query)
        .required(Required::False)
        .schema(Some(schema))
}

fn csv_list(name: impl Into<String>, items: ObjectBuilder) -> ParameterBuilder {
    let array = Array::builder()
        .schema_type(Type::Array)
        .items(items.build());
    base(name, array.build())
        .style(Some(ParameterStyle::Form))
        .explode(Some(false))
}

fn string() -> ObjectBuilder {
    Object::builder().schema_type(Type::String)
}

fn integer() -> ObjectBuilder {
    Object::builder().schema_type(Type::Integer)
}

/// A page-size parameter. The runtime (`jsonapi_core` pagination `resolve`)
/// clamps any `u64` into `1..=max` rather than rejecting it, so the schema
/// sets no bounds beyond the `u64` floor and the description states the clamp.
fn size(name: &str, default: u64, max: u64) -> Parameter {
    // Mirror the runtime clamp (`max.max(1)`).
    let max = max.max(1);
    let default = default.clamp(1, max);
    base(
        name,
        integer()
            .minimum(Some(0u64))
            .default(Some(default.into()))
            .build(),
    )
    .description(Some(format!(
        "The server clamps the value to the range 1 to {max}: 0 is treated as 1 \
         and values above {max} as {max}."
    )))
    .build()
}

fn min_int(name: &str, minimum: u64) -> ParameterBuilder {
    base(name, integer().minimum(Some(minimum)).build())
}

/// The `include` parameter: comma-separated relationship paths.
pub fn include() -> Parameter {
    csv_list("include", string())
        .description(Some("Comma-separated relationship paths to include."))
        .build()
}

/// The `fields[TYPE]` sparse fieldset parameter for `T`.
pub fn fields<T: ResourceObject + ResourceType>() -> Parameter {
    csv_list(
        format!("fields[{}]", T::TYPE),
        string().enum_values(Some(T::field_names().iter().copied())),
    )
    .build()
}

/// The `sort` parameter, listing each key of `S` ascending and descending.
pub fn sort<S: SortKey>() -> Parameter {
    let values = S::fields()
        .iter()
        .flat_map(|f| [f.to_string(), format!("-{f}")]);
    csv_list("sort", string().enum_values(Some(values))).build()
}

/// A `filter[key]` string parameter.
pub fn filter(key: &str) -> Parameter {
    base(format!("filter[{key}]"), string().build()).build()
}

/// `page[number]` and `page[size]`.
///
/// `page[size]` defaults to `default` and has no `maximum`: the server clamps
/// it to `1..=max`, which its description states. `page[number]` accepts `0`,
/// which the server treats as page 1.
pub fn page_number(default: u64, max: u64) -> [Parameter; 2] {
    [
        min_int("page[number]", 0)
            .description(Some("1-based page number; 0 is treated as 1."))
            .build(),
        size("page[size]", default, max),
    ]
}

/// `page[offset]` and `page[limit]`.
///
/// `page[limit]` defaults to `default` and is clamped by the server to
/// `1..=max`, as for [`page_number`].
pub fn page_offset(default: u64, max: u64) -> [Parameter; 2] {
    [
        min_int("page[offset]", 0).build(),
        size("page[limit]", default, max),
    ]
}

/// `page[after]`, `page[before]` and `page[size]`.
///
/// `page[size]` is clamped by the server to `1..=max`, as for [`page_number`].
pub fn page_cursor(default: u64, max: u64) -> [Parameter; 3] {
    [
        base("page[after]", string().build()).build(),
        base("page[before]", string().build()).build(),
        size("page[size]", default, max),
    ]
}
