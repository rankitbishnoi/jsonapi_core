use jsonapi_core::{Cardinality, TypeInfo};
use utoipa::openapi::RefOr;
use utoipa::openapi::extensions::Extensions;
use utoipa::openapi::schema::{Object, ObjectBuilder, OneOfBuilder, Schema, Type};

fn string() -> ObjectBuilder {
    Object::builder().schema_type(Type::String)
}

fn object() -> ObjectBuilder {
    Object::builder().schema_type(Type::Object)
}

fn null_schema() -> Schema {
    Schema::Object(Object::with_type(Type::Null))
}

fn into_ref_or(schema: Schema) -> RefOr<Schema> {
    RefOr::T(schema)
}

/// Schema of a resource identifier object whose `type` is `target_type`.
///
/// An empty `target_type` (a heterogeneous target such as
/// `Relationship<Resource>`) yields a plain string `type` with no enum. Either
/// `id` or `lid` satisfies the identifier.
pub fn identifier_schema(target_type: &str) -> Schema {
    let type_prop = if target_type.is_empty() {
        string().build()
    } else {
        string().enum_values(Some([target_type])).build()
    };
    // utoipa has no builder for an object that also carries `anyOf`; emit it as a
    // raw keyword through the schema's flattened extensions map.
    let any_of = serde_json::json!([{"required": ["id"]}, {"required": ["lid"]}]);
    let extensions: Extensions = [("anyOf", any_of)].into_iter().collect();
    Schema::Object(
        object()
            .property("type", type_prop)
            .property("id", string())
            .property("lid", string())
            .property("meta", object())
            .required("type")
            .extensions(Some(extensions))
            .build(),
    )
}

/// Schema of a relationship object (`data`, `links`, `meta`) targeting
/// `target_type` with the given cardinality. No member is required.
pub fn linkage_schema(target_type: &str, cardinality: Cardinality) -> Schema {
    let identifier = identifier_schema(target_type);
    let data: RefOr<Schema> = match cardinality {
        Cardinality::ToMany => RefOr::T(Schema::Array(
            utoipa::openapi::schema::Array::builder()
                .schema_type(Type::Array)
                .items(into_ref_or(identifier))
                .build(),
        )),
        _ => OneOfBuilder::new()
            .item(into_ref_or(identifier))
            .item(null_schema())
            .into(),
    };
    Schema::Object(
        object()
            .property("data", data)
            .property("links", object())
            .property("meta", object())
            .build(),
    )
}

fn allows_null(schema: &RefOr<Schema>) -> bool {
    fn walk(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Object(m) => {
                let ty_null = match m.get("type") {
                    Some(serde_json::Value::String(s)) => s == "null",
                    Some(serde_json::Value::Array(a)) => a.iter().any(|t| t == "null"),
                    _ => false,
                };
                ty_null
                    || ["oneOf", "anyOf"]
                        .iter()
                        .filter_map(|k| m.get(*k).and_then(|v| v.as_array()))
                        .flatten()
                        .any(walk)
            }
            _ => false,
        }
    }
    serde_json::to_value(schema).is_ok_and(|v| walk(&v))
}

/// Builder the `JsonApiSchema` derive calls. Not public API.
pub struct ResourceSchemaBuilder {
    type_name: String,
    id_required: bool,
    lid: bool,
    meta: bool,
    links: bool,
    attributes: Vec<(String, RefOr<Schema>)>,
    relationships: Vec<(String, Cardinality)>,
}

impl ResourceSchemaBuilder {
    /// Start a resource schema for `type_name`.
    pub fn new(type_name: &str, id_required: bool) -> Self {
        Self {
            type_name: type_name.to_owned(),
            id_required,
            lid: false,
            meta: false,
            links: false,
            attributes: Vec::new(),
            relationships: Vec::new(),
        }
    }

    /// Declare the `lid` member.
    pub fn lid(mut self) -> Self {
        self.lid = true;
        self
    }

    /// Declare an attribute. A `nullable` attribute is wrapped to accept `null`
    /// unless its schema already does.
    pub fn attribute(mut self, wire: &str, schema: RefOr<Schema>, nullable: bool) -> Self {
        let schema = if nullable && !allows_null(&schema) {
            OneOfBuilder::new().item(schema).item(null_schema()).into()
        } else {
            schema
        };
        self.attributes.push((wire.to_owned(), schema));
        self
    }

    /// Declare a relationship.
    pub fn relationship(mut self, wire: &str, cardinality: Cardinality) -> Self {
        self.relationships.push((wire.to_owned(), cardinality));
        self
    }

    /// Declare the `meta` member.
    pub fn meta(mut self) -> Self {
        self.meta = true;
        self
    }

    /// Declare the `links` member.
    pub fn links(mut self) -> Self {
        self.links = true;
        self
    }

    /// Build the schema, resolving relationship targets from `info`.
    pub fn build(self, info: &TypeInfo) -> RefOr<Schema> {
        let type_prop = if self.type_name.is_empty() {
            string().build()
        } else {
            string()
                .enum_values(Some([self.type_name.as_str()]))
                .build()
        };
        let mut obj = object()
            .property("type", type_prop)
            .property("id", string())
            .required("type");
        if self.id_required {
            obj = obj.required("id");
        }
        if self.lid {
            obj = obj.property("lid", string());
        }
        if !self.attributes.is_empty() {
            let mut attrs = object();
            for (wire, schema) in self.attributes {
                attrs = attrs.property(wire, schema);
            }
            obj = obj.property("attributes", attrs);
        }
        if !self.relationships.is_empty() {
            let mut rels = object();
            for (wire, cardinality) in self.relationships {
                let target = info
                    .relationships
                    .iter()
                    .find(|(name, _)| *name == wire)
                    .map_or("", |(_, target)| *target);
                rels = rels.property(wire, linkage_schema(target, cardinality));
            }
            obj = obj.property("relationships", rels);
        }
        if self.meta {
            obj = obj.property("meta", object());
        }
        if self.links {
            obj = obj.property("links", object());
        }
        RefOr::T(Schema::Object(obj.build()))
    }
}
