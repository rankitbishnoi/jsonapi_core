use jsonapi_core::{Cardinality, TypeInfo};
use utoipa::openapi::RefOr;
use utoipa::openapi::schema::{AllOfBuilder, AnyOfBuilder, Object, ObjectBuilder, Schema, Type};

fn string() -> ObjectBuilder {
    Object::builder().schema_type(Type::String)
}

fn object() -> ObjectBuilder {
    Object::builder().schema_type(Type::Object)
}

fn null_schema() -> Schema {
    Schema::Object(Object::with_type(Type::Null))
}

/// `anyOf: [schema, {"type": "null"}]`. `anyOf`, not `oneOf`: a schema that
/// already accepts `null` (utoipa renders `serde_json::Value` as `{}`) would
/// match both `oneOf` branches and reject `null`.
pub(crate) fn or_null(schema: impl Into<RefOr<Schema>>) -> RefOr<Schema> {
    AnyOfBuilder::new().item(schema).item(null_schema()).into()
}

fn into_ref_or(schema: Schema) -> RefOr<Schema> {
    RefOr::T(schema)
}

/// `{"type": "object", "required": [member]}`. The `type` is redundant next to
/// the identifier object, but utoipa 6 cannot deserialize an `Object` without
/// one, so a typeless branch would break a serde round-trip of the schema.
fn requires(member: &str) -> Schema {
    Schema::Object(object().required(member).build())
}

/// Schema of a resource identifier object.
///
/// `Some(type)` pins `type` to that value; `None` (a heterogeneous target such
/// as `Relationship<Resource>`) accepts any string `type`. Either `id` or `lid`
/// satisfies the identifier:
// `allOf: [<object>, {anyOf: [{required: [id]}, {required: [lid]}]}]` (each
/// `anyOf` branch also carries `type: object`; see `requires`).
pub fn identifier_schema(target_type: Option<&str>) -> Schema {
    let type_prop = match target_type {
        None => string().build(),
        Some(t) => string().enum_values(Some([t])).build(),
    };
    let members = object()
        .property("type", type_prop)
        .property("id", string())
        .property("lid", string())
        .property("meta", object())
        .required("type")
        .build();
    let id_or_lid = AnyOfBuilder::new()
        .item(requires("id"))
        .item(requires("lid"))
        .build();
    Schema::AllOf(
        AllOfBuilder::new()
            .item(Schema::Object(members))
            .item(Schema::AnyOf(id_or_lid))
            .build(),
    )
}

/// Schema of a relationship object (`data`, `links`, `meta`) targeting
/// `target_type` (see [`identifier_schema`]) with the given cardinality. A
/// to-one `data` is an identifier or `null`; a to-many `data` is an array of
/// identifiers. No member is required.
pub fn relationship_schema(target_type: Option<&str>, cardinality: Cardinality) -> Schema {
    let identifier = identifier_schema(target_type);
    let data: RefOr<Schema> = match cardinality {
        Cardinality::ToMany => RefOr::T(Schema::Array(
            utoipa::openapi::schema::Array::builder()
                .schema_type(Type::Array)
                .items(into_ref_or(identifier))
                .build(),
        )),
        _ => or_null(identifier),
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
            or_null(schema)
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
                    .map(|(_, target)| *target)
                    .filter(|target| !target.is_empty());
                rels = rels.property(wire, relationship_schema(target, cardinality));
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
