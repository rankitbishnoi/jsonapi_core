//! Acceptance: the `sqlx` and `validator` bullets of the CHANGELOG's
//! "Upgrading from http 0.4 / core 1.0" notes. No database is involved:
//! `sqlx::Error` values are built directly.

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::post;
use tower::ServiceExt;
use validator::Validate;

use jsonapi_axum::{JsonApiError, JsonApiValidated, SqlxResultExt};
use serde_json::{Value, json};

#[derive(Debug)]
struct FakeDbError {
    kind: sqlx::error::ErrorKind,
}

impl std::fmt::Display for FakeDbError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("constraint failed")
    }
}

impl std::error::Error for FakeDbError {}

impl sqlx::error::DatabaseError for FakeDbError {
    fn message(&self) -> &str {
        "constraint failed"
    }
    fn as_error(&self) -> &(dyn std::error::Error + Send + Sync + 'static) {
        self
    }
    fn as_error_mut(&mut self) -> &mut (dyn std::error::Error + Send + Sync + 'static) {
        self
    }
    fn into_error(self: Box<Self>) -> Box<dyn std::error::Error + Send + Sync + 'static> {
        self
    }
    fn kind(&self) -> sqlx::error::ErrorKind {
        match self.kind {
            sqlx::error::ErrorKind::UniqueViolation => sqlx::error::ErrorKind::UniqueViolation,
            sqlx::error::ErrorKind::ExclusionViolation => {
                sqlx::error::ErrorKind::ExclusionViolation
            }
            sqlx::error::ErrorKind::ForeignKeyViolation => {
                sqlx::error::ErrorKind::ForeignKeyViolation
            }
            sqlx::error::ErrorKind::NotNullViolation => sqlx::error::ErrorKind::NotNullViolation,
            sqlx::error::ErrorKind::CheckViolation => sqlx::error::ErrorKind::CheckViolation,
            _ => sqlx::error::ErrorKind::Other,
        }
    }
}

fn db(kind: sqlx::error::ErrorKind) -> sqlx::Error {
    sqlx::Error::Database(Box::new(FakeDbError { kind }))
}

fn status_of(error: impl Into<JsonApiError>) -> StatusCode {
    JsonApiError::into_response(error.into()).status()
}

#[test]
fn constraint_violations_map_to_409_and_422() {
    use sqlx::error::ErrorKind::*;
    assert_eq!(status_of(db(UniqueViolation)), StatusCode::CONFLICT);
    assert_eq!(status_of(db(ExclusionViolation)), StatusCode::CONFLICT);
    assert_eq!(status_of(db(ForeignKeyViolation)), StatusCode::CONFLICT);
    assert_eq!(
        status_of(db(NotNullViolation)),
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        status_of(db(CheckViolation)),
        StatusCode::UNPROCESSABLE_ENTITY
    );
}

#[test]
fn fk_as_not_found_is_404_and_leaves_other_errors_alone() {
    use sqlx::error::ErrorKind::*;
    let fk: Result<(), sqlx::Error> = Err(db(ForeignKeyViolation));
    assert_eq!(
        fk.fk_as_not_found().unwrap_err().into_response().status(),
        StatusCode::NOT_FOUND
    );
    let unique: Result<(), sqlx::Error> = Err(db(UniqueViolation));
    assert_eq!(
        unique
            .fk_as_not_found()
            .unwrap_err()
            .into_response()
            .status(),
        StatusCode::CONFLICT
    );
}

#[test]
fn pool_exhaustion_is_503() {
    assert_eq!(
        status_of(sqlx::Error::PoolTimedOut),
        StatusCode::SERVICE_UNAVAILABLE
    );
    assert_eq!(
        status_of(sqlx::Error::PoolClosed),
        StatusCode::SERVICE_UNAVAILABLE
    );
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, Validate)]
#[serde(rename_all = "camelCase")]
struct Address {
    #[validate(length(min = 5))]
    zip_code: String,
}

fn nick_check(profile: &Profile) -> Result<(), validator::ValidationError> {
    if profile.nick == "taken" {
        Err(validator::ValidationError::new("nick_taken"))
    } else {
        Ok(())
    }
}

#[derive(Debug, Clone, jsonapi_core::JsonApi, Validate)]
#[jsonapi(type = "profiles", case = "camelCase")]
#[validate(schema(function = "nick_check"))]
struct Profile {
    #[jsonapi(id)]
    id: String,
    nick: String,
    #[validate(nested)]
    home_address: Address,
}

async fn profile(_doc: JsonApiValidated<Profile>) -> StatusCode {
    StatusCode::OK
}

async fn post_profile(nick: &str, zip: &str) -> (StatusCode, Value) {
    let body = json!({"data": {"type": "profiles", "id": "1", "attributes": {
        "nick": nick, "homeAddress": {"zipCode": zip}}}});
    let request = Request::post("/profiles")
        .header(header::CONTENT_TYPE, "application/vnd.api+json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let response = Router::new()
        .route("/profiles", post(profile))
        .oneshot(request)
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

#[test]
fn nested_validation_error_points_at_nested_wire_member() {
    let (status, doc) = pollster::block_on(post_profile("ok", "1"));
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        doc["errors"][0]["source"]["pointer"], "/data/attributes/homeAddress/zipCode",
        "{doc}"
    );
}

#[test]
fn schema_level_validation_error_points_at_data() {
    let (status, doc) = pollster::block_on(post_profile("taken", "12345"));
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(doc["errors"][0]["source"]["pointer"], "/data", "{doc}");
}

#[derive(Debug, Clone, jsonapi_core::JsonApi)]
#[jsonapi(type = "people")]
struct Person {
    #[jsonapi(id)]
    id: String,
    #[allow(dead_code)]
    name: String,
}

#[derive(Debug, Clone, jsonapi_core::JsonApi)]
#[jsonapi(type = "articles")]
struct Article {
    #[jsonapi(id)]
    id: String,
    #[allow(dead_code)]
    title: String,
    #[jsonapi(relationship, type = "people")]
    #[allow(dead_code)]
    author: jsonapi_core::Relationship<Person>,
}

async fn validated_list(
    axum::Extension(registry): axum::Extension<std::sync::Arc<jsonapi_core::TypeRegistry>>,
    jsonapi_axum::JsonApiQuery(query): jsonapi_axum::JsonApiQuery,
) -> Result<StatusCode, JsonApiError> {
    jsonapi_axum::JsonApiQueryValidated::<Article>::from_query(query, &registry)?;
    Ok(StatusCode::OK)
}

#[test]
fn unknown_include_path_names_the_include_parameter() {
    let mut registry = jsonapi_core::TypeRegistry::new();
    registry.register::<Article>().register::<Person>();
    let registry = std::sync::Arc::new(registry);
    let get = |uri: &'static str| {
        let router = Router::new()
            .route("/articles", axum::routing::get(validated_list))
            .layer(axum::Extension(registry.clone()));
        pollster::block_on(async move {
            let response = router
                .oneshot(Request::get(uri).body(Body::empty()).unwrap())
                .await
                .unwrap();
            let status = response.status();
            let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
            (
                status,
                serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null),
            )
        })
    };
    let (status, doc) = get("/articles?include=bogus");
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(doc["errors"][0]["source"]["parameter"], "include", "{doc}");
    assert_eq!(get("/articles?include=author").0, StatusCode::OK);
}
