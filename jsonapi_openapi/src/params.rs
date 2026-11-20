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

fn size(name: &str, default: u64, max: u64) -> Parameter {
    // Mirror the runtime clamp (`max.max(1)`) so the bounds stay satisfiable.
    let max = max.max(1);
    let default = default.clamp(1, max);
    base(
        name,
        integer()
            .minimum(Some(1u64))
            .maximum(Some(max))
            .default(Some(default.into()))
            .build(),
    )
    .description(Some(format!("Values above {max} are clamped to {max}.")))
    .build()
}

fn min_int(name: &str, minimum: u64) -> Parameter {
    base(name, integer().minimum(Some(minimum)).build()).build()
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
pub fn page_number(default: u64, max: u64) -> [Parameter; 2] {
    [min_int("page[number]", 1), size("page[size]", default, max)]
}

/// `page[offset]` and `page[limit]`.
pub fn page_offset(default: u64, max: u64) -> [Parameter; 2] {
    [
        min_int("page[offset]", 0),
        size("page[limit]", default, max),
    ]
}

/// `page[after]`, `page[before]` and `page[size]`.
pub fn page_cursor(default: u64, max: u64) -> [Parameter; 3] {
    [
        base("page[after]", string().build()).build(),
        base("page[before]", string().build()).build(),
        size("page[size]", default, max),
    ]
}
