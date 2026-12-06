//! OpenAPI 3.1 description of the showcase API, served at `GET /openapi.json`.

use std::sync::OnceLock;

use axum::body::Bytes;
use axum::http::header::CONTENT_TYPE;
use axum::response::IntoResponse;
use jsonapi_openapi::utoipa::openapi::path::{
    HttpMethod, Operation, OperationBuilder, Parameter, ParameterBuilder, ParameterIn, PathItem,
    Paths, PathsBuilder,
};
use jsonapi_openapi::utoipa::openapi::schema::{Object, Schema, Type};
use jsonapi_openapi::utoipa::openapi::{
    ComponentsBuilder, InfoBuilder, OpenApi, OpenApiBuilder, RefOr, Required, ResponseBuilder,
};
use jsonapi_openapi::{
    AtomicRequestDocument, AtomicResponseDocument, CollectionDocument, ErrorDocument,
    SingleDocument, ToManyDocument, ToOneDocument, atomic_request_body, atomic_response,
    error_response, json_api_request_body, json_api_response, params, register, schema_ref,
};
use jsonapi_showcase_resources::{
    ArticlePatchResource, ArticleResource, AuthorResource, NewArticleResource, TagResource,
};

use crate::routes::articles::ArticleSortField;

type ArticleDoc = SingleDocument<ArticleResource>;
type ArticleList = CollectionDocument<ArticleResource>;

fn id_param() -> Parameter {
    ParameterBuilder::new()
        .name("id")
        .parameter_in(ParameterIn::Path)
        .required(Required::True)
        .schema(Some(Object::builder().schema_type(Type::String).build()))
        .build()
}

fn op(summary: &str) -> OperationBuilder {
    OperationBuilder::new().summary(Some(summary))
}

fn ok(schema: RefOr<Schema>) -> impl FnOnce(OperationBuilder) -> OperationBuilder {
    move |o| o.response("200", json_api_response("OK", schema))
}

fn err(o: OperationBuilder, codes: &[(&str, &str)]) -> OperationBuilder {
    codes
        .iter()
        .fold(o, |o, (code, desc)| o.response(*code, error_response(desc)))
}

fn with_params(o: OperationBuilder, ps: impl IntoIterator<Item = Parameter>) -> OperationBuilder {
    ps.into_iter().fold(o, |o, p| o.parameter(p))
}

fn item(method: HttpMethod, operation: Operation) -> PathItem {
    PathItem::new(method, operation)
}

fn merge(mut a: PathItem, b: PathItem) -> PathItem {
    // PathItem has no public merge; copy each operation slot that `b` fills.
    a.get = a.get.or(b.get);
    a.post = a.post.or(b.post);
    a.patch = a.patch.or(b.patch);
    a.delete = a.delete.or(b.delete);
    a
}

fn read_query() -> impl Iterator<Item = Parameter> {
    [params::include(), params::fields::<ArticleResource>()].into_iter()
}

fn paths() -> Paths {
    let bad = ("400", "Invalid request");
    let missing = ("404", "Resource not found");
    let invalid = ("422", "Validation failed");
    // Every route sits under `JsonApiLayer`: an `Accept` with no supported
    // JSON:API media type is a 406, and a request body (or a DELETE's
    // `Content-Type`) with an unsupported media type is a 415.
    let not_acceptable = ("406", "No acceptable media type");
    let unsupported = ("415", "Unsupported media type");
    let conflict = ("409", "Conflict: type or id mismatch, or the id is taken");

    let list = with_params(
        err(
            ok(schema_ref::<ArticleList>())(op("List articles")),
            &[bad, not_acceptable],
        ),
        read_query()
            .chain([params::sort::<ArticleSortField>(), params::filter("author")])
            .chain(params::page_number(5, 50)),
    );
    let create = err(
        ok(schema_ref::<ArticleDoc>())(
            op("Create an article")
                .request_body(Some(json_api_request_body(schema_ref::<
                    SingleDocument<NewArticleResource>,
                >())))
                .response(
                    "201",
                    json_api_response("Created", schema_ref::<ArticleDoc>()),
                ),
        ),
        &[bad, missing, conflict, invalid, not_acceptable, unsupported],
    );
    // 201 replaces the generic 200 for create.
    let create = {
        let mut c = create.build();
        c.responses.responses.remove("200");
        c
    };

    let offset = with_params(
        err(
            ok(schema_ref::<ArticleList>())(op("List articles by offset")),
            &[bad, not_acceptable],
        ),
        read_query().chain(params::page_offset(5, 50)),
    );
    let cursor = with_params(
        err(
            ok(schema_ref::<ArticleList>())(op("List articles by cursor")),
            &[bad, not_acceptable],
        ),
        read_query().chain(params::page_cursor(5, 50)),
    );

    let get_one = with_params(
        err(
            ok(schema_ref::<ArticleDoc>())(op("Get an article")),
            &[bad, missing, not_acceptable],
        ),
        [id_param()].into_iter().chain(read_query()),
    );
    let patch_one = with_params(
        err(
            ok(schema_ref::<ArticleDoc>())(op("Update an article").request_body(Some(
                json_api_request_body(schema_ref::<SingleDocument<ArticlePatchResource>>()),
            ))),
            &[bad, missing, conflict, invalid, not_acceptable, unsupported],
        ),
        [id_param()],
    );
    let delete_one = with_params(
        err(
            op("Delete an article")
                .response("204", ResponseBuilder::new().description("Deleted").build()),
            &[bad, missing, not_acceptable, unsupported],
        ),
        [id_param()],
    );

    type TagsDoc = ToManyDocument<TagResource>;
    let tags_body = || json_api_request_body(schema_ref::<TagsDoc>());
    let tags_get = with_params(
        err(
            ok(schema_ref::<TagsDoc>())(op("Get an article's tag linkage")),
            &[bad, missing, not_acceptable],
        ),
        [id_param()],
    );
    let tags_patch = with_params(
        err(
            ok(schema_ref::<TagsDoc>())(op("Replace tag linkage").request_body(Some(tags_body()))),
            &[bad, missing, conflict, invalid, not_acceptable, unsupported],
        ),
        [id_param()],
    );
    let tags_post = with_params(
        err(
            ok(schema_ref::<TagsDoc>())(op("Add tag linkage").request_body(Some(tags_body()))),
            &[bad, missing, conflict, invalid, not_acceptable, unsupported],
        ),
        [id_param()],
    );
    let tags_delete = with_params(
        err(
            ok(schema_ref::<TagsDoc>())(op("Remove tag linkage").request_body(Some(tags_body()))),
            &[bad, missing, conflict, invalid, not_acceptable, unsupported],
        ),
        [id_param()],
    );

    type AuthorDoc = ToOneDocument<AuthorResource>;
    let author_get = with_params(
        err(
            ok(schema_ref::<AuthorDoc>())(op("Get an article's author linkage")),
            &[bad, missing, not_acceptable],
        ),
        [id_param()],
    );
    let author_patch = with_params(
        err(
            ok(schema_ref::<AuthorDoc>())(
                op("Set an article's author")
                    .request_body(Some(json_api_request_body(schema_ref::<AuthorDoc>()))),
            ),
            &[bad, missing, conflict, invalid, not_acceptable, unsupported],
        ),
        [id_param()],
    );

    let operations = err(
        op("Run atomic operations")
            .request_body(Some(atomic_request_body()))
            .response("200", atomic_response("Operations applied")),
        &[
            bad,
            missing,
            conflict,
            ("413", "Too many operations"),
            invalid,
            not_acceptable,
            unsupported,
        ],
    );

    let one = |m, o: OperationBuilder| item(m, o.build());
    PathsBuilder::new()
        .path(
            "/articles",
            merge(one(HttpMethod::Get, list), item(HttpMethod::Post, create)),
        )
        .path("/articles/offset", one(HttpMethod::Get, offset))
        .path("/articles/cursor", one(HttpMethod::Get, cursor))
        .path(
            "/articles/{id}",
            merge(
                merge(
                    one(HttpMethod::Get, get_one),
                    one(HttpMethod::Patch, patch_one),
                ),
                one(HttpMethod::Delete, delete_one),
            ),
        )
        .path(
            "/articles/{id}/relationships/tags",
            merge(
                merge(
                    one(HttpMethod::Get, tags_get),
                    one(HttpMethod::Patch, tags_patch),
                ),
                merge(
                    one(HttpMethod::Post, tags_post),
                    one(HttpMethod::Delete, tags_delete),
                ),
            ),
        )
        .path(
            "/articles/{id}/relationships/author",
            merge(
                one(HttpMethod::Get, author_get),
                one(HttpMethod::Patch, author_patch),
            ),
        )
        .path("/operations", one(HttpMethod::Post, operations))
        .build()
}

/// The showcase OpenAPI document.
pub fn spec() -> OpenApi {
    let mut components = ComponentsBuilder::new();
    components = register::<ArticleDoc>(components);
    components = register::<ArticleList>(components);
    components = register::<SingleDocument<NewArticleResource>>(components);
    components = register::<SingleDocument<ArticlePatchResource>>(components);
    components = register::<ToManyDocument<TagResource>>(components);
    components = register::<ToOneDocument<AuthorResource>>(components);
    components = register::<ErrorDocument>(components);
    components = register::<AtomicRequestDocument>(components);
    components = register::<AtomicResponseDocument>(components);

    OpenApiBuilder::new()
        .info(
            InfoBuilder::new()
                .title("jsonapi showcase")
                .version("0.1.0")
                .build(),
        )
        .paths(paths())
        .components(Some(components.build()))
        .build()
}

/// `GET /openapi.json`. The document is built once and reused.
pub async fn openapi_json() -> impl IntoResponse {
    // The serialized JSON is cached, so a request clones a refcounted `Bytes`
    // instead of re-serializing the document.
    static SPEC: OnceLock<Bytes> = OnceLock::new();
    let body = SPEC
        .get_or_init(|| Bytes::from(serde_json::to_vec(&spec()).expect("spec serializes")))
        .clone();
    ([(CONTENT_TYPE, "application/json")], body)
}
