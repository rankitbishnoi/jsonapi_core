//! A JSON:API endpoint as a plain `tower::Service`, with no web framework.
//!
//! `jsonapi_http` works on the `http` crate's types, so any tower-based server
//! (hyper, or a framework adapter such as `jsonapi_axum`) can use it. This
//! example wraps a `service_fn` handler for `/articles` in two of the crate's
//! guard layers:
//!
//! - `JsonApiLayer` checks `Content-Type` (`415`) and negotiates `Accept`
//!   (`406`), and records the allowlisted custom query parameter `search`;
//! - `IncludeLimitLayer` caps `include` at 2 levels (`400`).
//!
//! The handler itself:
//!
//! - on `GET`, checks query parameter names against the layer's allowlist
//!   (`check_query_param_names`), parses the query (`parse_query`), answers
//!   `400` to `include` or `sort` (this resource supports neither) and
//!   otherwise answers with the collection, trimmed by `fields[articles]`;
//! - on `POST`, deserializes the body (`deserialize_body`) and answers `201`
//!   with a `Location` header, or a JSON:API error document
//!   (`error_response`).
//!
//! `main` sends requests to the service in-process with
//! `tower::ServiceExt::oneshot`, prints each status and body, and asserts the
//! status (plus `source.parameter` on the `include` / `sort` errors and
//! `Location` on the `201`), so no network or server is involved.
//!
//! Run: `cargo run -p jsonapi_http --example tower_service`

use std::convert::Infallible;

use bytes::Bytes;
use http::{Method, Request, Response, StatusCode, header};
use http_body_util::{BodyExt, Full};
use jsonapi_core::{DocumentBuilder, Error, JsonApi, JsonApiMediaType};
use jsonapi_http::{
    AllowedQueryParams, IncludeLimitLayer, JsonApiLayer, check_query_param_names,
    content_type_value, deserialize_body, error_response, error_response_for,
    error_response_for_status, json_api_response, json_api_response_filtered, parse_query,
};
use tower::{ServiceBuilder, ServiceExt, service_fn};

#[derive(Debug, Clone, JsonApi)]
#[jsonapi(type = "articles")]
struct Article {
    #[jsonapi(id)]
    id: String,
    title: String,
    body: String,
}

fn articles() -> Vec<Article> {
    vec![
        Article {
            id: "1".into(),
            title: "JSON:API without a framework".into(),
            body: "tower services all the way down".into(),
        },
        Article {
            id: "2".into(),
            title: "Content negotiation".into(),
            body: "415 for Content-Type, 406 for Accept".into(),
        },
    ]
}

/// The application handler. The guard layers have already run, so the request
/// carries the negotiated media type and the merged query allowlist.
async fn handle(req: Request<Full<Bytes>>) -> Result<Response<Full<Bytes>>, Infallible> {
    let response = match *req.method() {
        Method::GET => list(&req),
        Method::POST => create(req).await,
        _ => error_response_for_status(StatusCode::METHOD_NOT_ALLOWED, None),
    };
    Ok(response.map(Full::new))
}

fn list(req: &Request<Full<Bytes>>) -> Response<Bytes> {
    // Unknown query parameters are 400. The layer put its allowlist on the
    // request, so the handler checks against the same list.
    let allowed: Vec<&str> = req
        .extensions()
        .get::<AllowedQueryParams>()
        .map(|allowed| allowed.0.iter().map(String::as_str).collect())
        .unwrap_or_default();
    if let Err(err) = check_query_param_names(req.uri(), &allowed) {
        return error_response_for(&err);
    }
    let query = match parse_query(req.uri()) {
        Ok(query) => query,
        Err(err) => return error_response_for(&err),
    };
    // This resource has no relationships and no sort order, and JSON:API says
    // a server that does not support `include` or `sort` must answer 400.
    for (param, unsupported) in [
        ("include", !query.include.is_empty()),
        ("sort", !query.sort.is_empty()),
    ] {
        if unsupported {
            return error_response_for(&Error::QueryParse {
                param: param.to_owned(),
                reason: format!("this endpoint does not support `{param}`"),
            });
        }
    }

    let media = req
        .extensions()
        .get::<JsonApiMediaType>()
        .cloned()
        .unwrap_or_else(JsonApiMediaType::plain);
    let document = DocumentBuilder::collection(articles()).build();
    json_api_response_filtered(
        StatusCode::OK,
        content_type_value(&media),
        &document,
        &query.fields,
    )
}

async fn create(req: Request<Full<Bytes>>) -> Response<Bytes> {
    // `Full<Bytes>` cannot fail; a streaming body would map its error here.
    let body = match req.into_body().collect().await {
        Ok(collected) => collected.to_bytes(),
        Err(never) => match never {},
    };
    // A parse failure comes back as an `ApiError` that already carries its
    // status and `source.pointer`.
    let document = match deserialize_body::<Article>(&body) {
        Ok(document) => document,
        Err(error) => return error_response([*error]),
    };
    // A valid document whose `data` is not one resource (a collection, or a
    // meta-only document) is a `jsonapi_core::Error`; map it the same way.
    let article = match document.into_single() {
        Ok(article) => article,
        Err(err) => return error_response_for(&err),
    };
    // A `201` carries a `Location` header naming the new resource.
    let location = header::HeaderValue::try_from(format!("/articles/{}", article.id));
    let created = DocumentBuilder::single(article).build();
    let mut response = json_api_response(
        StatusCode::CREATED,
        content_type_value(&JsonApiMediaType::plain()),
        &created,
    );
    if let Ok(location) = location {
        response.headers_mut().insert(header::LOCATION, location);
    }
    response
}

fn request(
    method: Method,
    uri: &str,
    headers: &[(header::HeaderName, &str)],
    body: &'static str,
) -> Request<Full<Bytes>> {
    let mut builder = Request::builder().method(method).uri(uri);
    for (name, value) in headers {
        builder = builder.header(name, *value);
    }
    builder
        .body(Full::new(Bytes::from_static(body.as_bytes())))
        .expect("a valid request")
}

fn main() {
    let service = ServiceBuilder::new()
        .layer(JsonApiLayer::new().allow_query_params(["search"]))
        .layer(IncludeLimitLayer::new().max_depth(2))
        .service(service_fn(handle));

    let json_api = "application/vnd.api+json";
    let new_article = r#"{"data":{"type":"articles","id":"3","attributes":{"title":"Hello","body":"From a tower service"}}}"#;
    let cases = [
        (
            "GET with a sparse fieldset",
            request(Method::GET, "/articles?fields[articles]=title", &[], ""),
            StatusCode::OK,
            None,
        ),
        (
            "GET with the allowlisted custom parameter",
            request(Method::GET, "/articles?search=tower", &[], ""),
            StatusCode::OK,
            None,
        ),
        (
            "GET with an unknown query parameter",
            request(Method::GET, "/articles?foo=1", &[], ""),
            StatusCode::BAD_REQUEST,
            None,
        ),
        (
            "GET with include, which this resource does not support",
            request(Method::GET, "/articles?include=author", &[], ""),
            StatusCode::BAD_REQUEST,
            Some("include"),
        ),
        (
            "GET with sort, which this resource does not support",
            request(Method::GET, "/articles?sort=title", &[], ""),
            StatusCode::BAD_REQUEST,
            Some("sort"),
        ),
        (
            "GET with an include path deeper than 2",
            request(Method::GET, "/articles?include=author.posts.tags", &[], ""),
            StatusCode::BAD_REQUEST,
            None,
        ),
        (
            "GET asking for an extension the server does not advertise",
            request(
                Method::GET,
                "/articles",
                &[(
                    header::ACCEPT,
                    r#"application/vnd.api+json; ext="https://example.com/ext/unknown""#,
                )],
                "",
            ),
            StatusCode::NOT_ACCEPTABLE,
            None,
        ),
        (
            "POST with a valid document",
            request(
                Method::POST,
                "/articles",
                &[(header::CONTENT_TYPE, json_api)],
                new_article,
            ),
            StatusCode::CREATED,
            None,
        ),
        (
            "POST with Content-Type: application/json",
            request(
                Method::POST,
                "/articles",
                &[(header::CONTENT_TYPE, "application/json")],
                new_article,
            ),
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            None,
        ),
        (
            "POST with a required attribute missing",
            request(
                Method::POST,
                "/articles",
                &[(header::CONTENT_TYPE, json_api)],
                r#"{"data":{"type":"articles","id":"4","attributes":{"title":"No body"}}}"#,
            ),
            StatusCode::UNPROCESSABLE_ENTITY,
            None,
        ),
        (
            "POST with a document that has no data",
            request(
                Method::POST,
                "/articles",
                &[(header::CONTENT_TYPE, json_api)],
                r#"{"meta":{}}"#,
            ),
            StatusCode::BAD_REQUEST,
            None,
        ),
    ];

    pollster::block_on(async {
        for (label, req, expected, parameter) in cases {
            let line = format!("{} {}", req.method(), req.uri());
            let response = service
                .clone()
                .oneshot(req)
                .await
                .expect("the service is infallible");
            let status = response.status();
            let location = response.headers().get(header::LOCATION).cloned();
            let body = response
                .into_body()
                .collect()
                .await
                .expect("the response body")
                .to_bytes();
            println!(
                "== {label}\n{line} -> {status}\n{}\n",
                String::from_utf8_lossy(&body)
            );
            assert_eq!(status, expected, "{label}");
            if let Some(parameter) = parameter {
                let doc: serde_json::Value =
                    serde_json::from_slice(&body).expect("a JSON:API error document");
                assert_eq!(
                    doc["errors"][0]["source"]["parameter"], parameter,
                    "{label}"
                );
            }
            if status == StatusCode::CREATED {
                assert_eq!(
                    location.as_ref().and_then(|v| v.to_str().ok()),
                    Some("/articles/3"),
                    "{label}: Location"
                );
            }
        }
    });
}
