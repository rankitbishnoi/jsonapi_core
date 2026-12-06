use std::borrow::Cow;
use std::marker::PhantomData;

use jsonapi_core::{Cardinality, ResourceType};
use utoipa::openapi::ComponentsBuilder;
use utoipa::openapi::RefOr;
#[cfg(feature = "atomic-ops")]
use utoipa::openapi::schema::SchemaType;
use utoipa::openapi::schema::{Array, Object, ObjectBuilder, OneOfBuilder, Ref, Schema, Type};
use utoipa::{PartialSchema, ToSchema};

use crate::resource::{identifier_schema, or_null};

const RESOURCE: &str = "JsonApiResource";
const ERROR: &str = "JsonApiError";

fn string() -> ObjectBuilder {
    Object::builder().schema_type(Type::String)
}

fn object() -> ObjectBuilder {
    Object::builder().schema_type(Type::Object)
}

fn array_of(items: impl Into<RefOr<Schema>>) -> Array {
    Array::builder()
        .schema_type(Type::Array)
        .items(items.into())
        .build()
}

fn ref_to(name: &str) -> RefOr<Schema> {
    RefOr::Ref(Ref::from_schema_name(name))
}

/// A `$ref` to the component schema of `S`.
pub fn schema_ref<S: ToSchema>() -> RefOr<Schema> {
    ref_to(&S::name())
}

#[cfg(feature = "atomic-ops")]
fn any_value() -> Schema {
    Schema::Object(Object::builder().schema_type(SchemaType::AnyValue).build())
}

/// Register `S` and every component it references into `builder`.
///
/// utoipa 6's `ComponentsBuilder::schema_from` inserts only `S` itself and does
/// not call `ToSchema::schemas`, so the `$ref` targets (`T`, `JsonApiResource`,
/// `JsonApiError`) would be missing from the document. This inserts `S` plus
/// every `(name, schema)` that `S::schemas` pushes.
///
/// A component whose name is already in `builder` is replaced without a
/// warning. That includes the built-in `JsonApiResource`, `JsonApiError` and
/// `JsonApiErrorDocument`: a resource component with one of those names
/// collides with the built-in, and only one of the two is kept. Rename such a
/// resource with `#[jsonapi_schema(name = "...")]`.
pub fn register<S: ToSchema>(builder: ComponentsBuilder) -> ComponentsBuilder {
    let mut collected = Vec::new();
    S::schemas(&mut collected);
    let mut builder = builder.schema(S::name().into_owned(), S::schema());
    for (name, schema) in collected {
        builder = builder.schema(name, schema);
    }
    builder
}

fn link() -> Schema {
    Schema::OneOf(OneOfBuilder::new().item(string()).item(object()).build())
}

fn resource_component() -> RefOr<Schema> {
    RefOr::T(Schema::Object(
        object()
            .required("type")
            .property("type", string())
            .property("id", string())
            .property("lid", string())
            .property("attributes", object())
            .property("relationships", object())
            .property("links", object())
            .property("meta", object())
            .build(),
    ))
}

fn error_component() -> RefOr<Schema> {
    RefOr::T(Schema::Object(
        object()
            .property("id", string())
            .property("status", string())
            .property("code", string())
            .property("title", string())
            .property("detail", string())
            .property(
                "links",
                object().property("about", link()).property("type", link()),
            )
            .property(
                "source",
                object()
                    .property("pointer", string())
                    .property("parameter", string())
                    .property("header", string()),
            )
            .property("meta", object())
            .build(),
    ))
}

fn push_resource(schemas: &mut Vec<(String, RefOr<Schema>)>) {
    schemas.push((RESOURCE.to_owned(), resource_component()));
}

macro_rules! marker {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        pub struct $name<T>(PhantomData<fn() -> T>);
    };
}

marker!(
    /// Document with a single primary resource of type `T`.
    SingleDocument
);
marker!(
    /// Document with a collection of primary resources of type `T`.
    CollectionDocument
);
marker!(
    /// Document whose primary data is a single resource of type `T` or `null`.
    NullableDocument
);
marker!(
    /// To-one relationship document targeting `T`.
    ToOneDocument
);
marker!(
    /// To-many relationship document targeting `T`.
    ToManyDocument
);

fn resource_document(data: RefOr<Schema>) -> RefOr<Schema> {
    RefOr::T(Schema::Object(
        object()
            .required("data")
            .property("data", data)
            .property("included", array_of(ref_to(RESOURCE)))
            .property("links", object())
            .property("meta", object())
            .property("jsonapi", object())
            .build(),
    ))
}

fn collect_resource_deps<T: ToSchema>(schemas: &mut Vec<(String, RefOr<Schema>)>) {
    schemas.push((T::name().into_owned(), T::schema()));
    T::schemas(schemas);
    push_resource(schemas);
}

impl<T: ToSchema + ResourceType> PartialSchema for SingleDocument<T> {
    fn schema() -> RefOr<Schema> {
        resource_document(schema_ref::<T>())
    }
}

impl<T: ToSchema + ResourceType> ToSchema for SingleDocument<T> {
    fn name() -> Cow<'static, str> {
        Cow::Owned(format!("{}Document", T::name()))
    }

    fn schemas(schemas: &mut Vec<(String, RefOr<Schema>)>) {
        collect_resource_deps::<T>(schemas);
    }
}

impl<T: ToSchema + ResourceType> PartialSchema for CollectionDocument<T> {
    fn schema() -> RefOr<Schema> {
        resource_document(RefOr::T(Schema::Array(array_of(schema_ref::<T>()))))
    }
}

impl<T: ToSchema + ResourceType> ToSchema for CollectionDocument<T> {
    fn name() -> Cow<'static, str> {
        Cow::Owned(format!("{}CollectionDocument", T::name()))
    }

    fn schemas(schemas: &mut Vec<(String, RefOr<Schema>)>) {
        collect_resource_deps::<T>(schemas);
    }
}

impl<T: ToSchema + ResourceType> PartialSchema for NullableDocument<T> {
    fn schema() -> RefOr<Schema> {
        resource_document(or_null(schema_ref::<T>()))
    }
}

impl<T: ToSchema + ResourceType> ToSchema for NullableDocument<T> {
    fn name() -> Cow<'static, str> {
        Cow::Owned(format!("{}NullableDocument", T::name()))
    }

    fn schemas(schemas: &mut Vec<(String, RefOr<Schema>)>) {
        collect_resource_deps::<T>(schemas);
    }
}

fn relationship_document(cardinality: Cardinality, target: Option<&str>) -> RefOr<Schema> {
    let data = match cardinality {
        Cardinality::ToMany => RefOr::T(Schema::Array(array_of(identifier_schema(target)))),
        _ => or_null(identifier_schema(target)),
    };
    RefOr::T(Schema::Object(
        object()
            .required("data")
            .property("data", data)
            .property("links", object())
            .property("meta", object())
            .build(),
    ))
}

impl<T: ToSchema + ResourceType> PartialSchema for ToOneDocument<T> {
    fn schema() -> RefOr<Schema> {
        relationship_document(Cardinality::ToOne, Some(T::TYPE))
    }
}

impl<T: ToSchema + ResourceType> ToSchema for ToOneDocument<T> {
    fn name() -> Cow<'static, str> {
        Cow::Owned(format!("{}ToOneDocument", T::name()))
    }

    fn schemas(schemas: &mut Vec<(String, RefOr<Schema>)>) {
        T::schemas(schemas);
    }
}

impl<T: ToSchema + ResourceType> PartialSchema for ToManyDocument<T> {
    fn schema() -> RefOr<Schema> {
        relationship_document(Cardinality::ToMany, Some(T::TYPE))
    }
}

impl<T: ToSchema + ResourceType> ToSchema for ToManyDocument<T> {
    fn name() -> Cow<'static, str> {
        Cow::Owned(format!("{}ToManyDocument", T::name()))
    }

    fn schemas(schemas: &mut Vec<(String, RefOr<Schema>)>) {
        T::schemas(schemas);
    }
}

/// Top-level error document (`errors` plus optional `meta`, `jsonapi`, `links`).
pub struct ErrorDocument;

impl PartialSchema for ErrorDocument {
    fn schema() -> RefOr<Schema> {
        RefOr::T(Schema::Object(
            object()
                .required("errors")
                .property("errors", array_of(ref_to(ERROR)))
                .property("meta", object())
                .property("jsonapi", object())
                .property("links", object())
                .build(),
        ))
    }
}

impl ToSchema for ErrorDocument {
    fn name() -> Cow<'static, str> {
        Cow::Borrowed("JsonApiErrorDocument")
    }

    fn schemas(schemas: &mut Vec<(String, RefOr<Schema>)>) {
        schemas.push((ERROR.to_owned(), error_component()));
    }
}

/// Atomic Operations request document.
#[cfg(feature = "atomic-ops")]
#[cfg_attr(docsrs, doc(cfg(feature = "atomic-ops")))]
pub struct AtomicRequestDocument;

#[cfg(feature = "atomic-ops")]
impl PartialSchema for AtomicRequestDocument {
    fn schema() -> RefOr<Schema> {
        let operation = object()
            .required("op")
            .property(
                "op",
                string().enum_values(Some(["add", "update", "remove"])),
            )
            .property(
                "ref",
                object()
                    .property("type", string())
                    .property("id", string())
                    .property("lid", string())
                    .property("relationship", string()),
            )
            .property("href", string())
            .property("data", any_value())
            .property("meta", object())
            .build();
        let operations = Array::builder()
            .schema_type(Type::Array)
            .items(RefOr::T(Schema::Object(operation)))
            .min_items(Some(1))
            .build();
        RefOr::T(Schema::Object(
            object()
                .required("atomic:operations")
                .property("atomic:operations", operations)
                .build(),
        ))
    }
}

#[cfg(feature = "atomic-ops")]
impl ToSchema for AtomicRequestDocument {
    fn name() -> Cow<'static, str> {
        Cow::Borrowed("JsonApiAtomicRequest")
    }
}

/// Atomic Operations response document (`atomic:results`, each with optional
/// `data`, `meta` and `links`, plus optional top-level `jsonapi`, `meta` and
/// `links`).
#[cfg(feature = "atomic-ops")]
#[cfg_attr(docsrs, doc(cfg(feature = "atomic-ops")))]
pub struct AtomicResponseDocument;

#[cfg(feature = "atomic-ops")]
impl PartialSchema for AtomicResponseDocument {
    fn schema() -> RefOr<Schema> {
        let result = object()
            .property("data", any_value())
            .property("meta", object())
            .property("links", object())
            .build();
        RefOr::T(Schema::Object(
            object()
                .required("atomic:results")
                .property("atomic:results", array_of(RefOr::T(Schema::Object(result))))
                .property("jsonapi", object())
                .property("meta", object())
                .property("links", object())
                .build(),
        ))
    }
}

#[cfg(feature = "atomic-ops")]
impl ToSchema for AtomicResponseDocument {
    fn name() -> Cow<'static, str> {
        Cow::Borrowed("JsonApiAtomicResponse")
    }
}
