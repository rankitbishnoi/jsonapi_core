//! A JSON:API conformance kit: point it at a [`Router`], describe a collection
//! and a resource route, and it probes the protocol-level behaviours every
//! JSON:API server should get right (content negotiation, query validation,
//! error documents, `Vary`). Checks whose inputs you did not supply are
//! skipped, never failed. If the app serves JSON:API under a prefix, set the
//! unknown-route probe path with [`ConformanceCheck::unknown_route`].
//!
//! ```no_run
//! use axum::Router;
//! use jsonapi_axum::testing::ConformanceCheck;
//! use serde_json::json;
//!
//! # async fn run(app: Router) {
//! ConformanceCheck::new(app)
//!     .collection("/articles")
//!     .resource("/articles/{id}", "1")
//!     .create_body(json!({"data": {"type": "articles", "attributes": {"title": "x"}}}))
//!     .patch_body(json!({"data": {"type": "articles", "id": "1", "attributes": {"title": "y"}}}))
//!     .run()
//!     .await
//!     .assert_passed();
//! # }
//! ```

use std::collections::HashSet;
use std::fmt::Write as _;

use axum::Router;
use http::header;
use serde_json::{Value, json};

use jsonapi_http::JSON_API_MEDIA_TYPE;

use super::{JsonApiTestResponse, RouterTestExt, TestRequest, is_json_api_media_type};

const UNKNOWN_ROUTE: &str = "/__conformance_no_such_route__";
const UNKNOWN_PARAM: &str = "zzunknown";

/// One conformance probe.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Check {
    /// `POST` with `Content-Type: application/json` is answered `415`.
    BadContentType,
    /// `GET` with an unsupported media-type parameter in `Accept` is `406`.
    UnacceptableAccept,
    /// An unknown all-lowercase query parameter is `400` with `source.parameter`.
    UnknownQueryParam,
    /// A syntactically invalid body is `400`.
    MalformedBody,
    /// `PATCH` whose `data.id` differs from the URL id is `409`.
    PatchIdMismatch,
    /// An unknown route is a `404` JSON:API errors document. Probes
    /// `/__conformance_no_such_route__` unless
    /// [`ConformanceCheck::unknown_route`] sets another path.
    UnknownRoute,
    /// A successful `GET` carries a JSON:API `Content-Type`.
    SuccessContentType,
    /// Responses carry `Vary: Accept`.
    VaryAccept,
}

impl Check {
    const ALL: [Check; 8] = [
        Check::BadContentType,
        Check::UnacceptableAccept,
        Check::UnknownQueryParam,
        Check::MalformedBody,
        Check::PatchIdMismatch,
        Check::UnknownRoute,
        Check::SuccessContentType,
        Check::VaryAccept,
    ];
}

/// Builder describing the router under test. See the module docs for an example.
#[must_use = "call `.run().await` to execute the checks"]
pub struct ConformanceCheck {
    router: Router,
    collection: Option<String>,
    resource: Option<(String, String)>,
    create_body: Option<Value>,
    patch_body: Option<Value>,
    unknown_route: String,
    skipped: HashSet<Check>,
}

impl ConformanceCheck {
    /// Start a conformance run against `router`.
    pub fn new(router: Router) -> Self {
        Self {
            router,
            collection: None,
            resource: None,
            create_body: None,
            patch_body: None,
            unknown_route: UNKNOWN_ROUTE.to_owned(),
            skipped: HashSet::new(),
        }
    }

    /// A collection route that supports `GET` and `POST`, e.g. `/articles`.
    pub fn collection(mut self, path: &str) -> Self {
        self.collection = Some(path.to_owned());
        self
    }

    /// A resource route containing `{id}`, and the id of an existing resource.
    ///
    /// The path must use the `{id}` placeholder (axum 0.8 syntax); a path
    /// without it (such as `/articles/:id`) cannot be filled in, so the
    /// resource-based checks are skipped with a reason, not failed.
    pub fn resource(mut self, path: &str, existing_id: &str) -> Self {
        self.resource = Some((path.to_owned(), existing_id.to_owned()));
        self
    }

    /// A valid create document, used where a check needs a well-formed `POST`.
    pub fn create_body(mut self, body: Value) -> Self {
        self.create_body = Some(body);
        self
    }

    /// A valid patch document; the kit overwrites `data.id` itself.
    pub fn patch_body(mut self, body: Value) -> Self {
        self.patch_body = Some(body);
        self
    }

    /// The path the [`Check::UnknownRoute`] probe requests. Defaults to
    /// `/__conformance_no_such_route__`.
    ///
    /// Set this when the app serves JSON:API under a prefix and only that
    /// prefix has the JSON:API fallback, so the default root path would get
    /// the framework's plain `404`.
    ///
    /// ```no_run
    /// # use axum::Router;
    /// # use jsonapi_axum::testing::ConformanceCheck;
    /// # async fn run(app: Router) {
    /// ConformanceCheck::new(app)
    ///     .collection("/api/articles")
    ///     .unknown_route("/api/__conformance_no_such_route__")
    ///     .run()
    ///     .await
    ///     .assert_passed();
    /// # }
    /// ```
    pub fn unknown_route(mut self, path: &str) -> Self {
        self.unknown_route = path.to_owned();
        self
    }

    /// Do not run `check`.
    pub fn skip(mut self, check: Check) -> Self {
        self.skipped.insert(check);
        self
    }

    /// Run every check that is not skipped and has its inputs.
    pub async fn run(self) -> ConformanceReport {
        let mut report = ConformanceReport::default();
        for check in Check::ALL {
            if self.skipped.contains(&check) {
                continue;
            }
            match self.probe(check).await {
                Probe::Missing(reason) => report.skipped.push((check, reason)),
                Probe::Result(Ok(())) => {}
                Probe::Result(Err(message)) => report.failures.push((check, message)),
            }
        }
        report
    }

    async fn probe(&self, check: Check) -> Probe {
        let need_collection = || {
            self.collection
                .as_deref()
                .ok_or_else(|| "no collection route configured".to_owned())
        };
        let outcome = match check {
            Check::BadContentType => match need_collection() {
                Ok(path) => self.bad_content_type(path).await,
                Err(reason) => return Probe::Missing(reason),
            },
            Check::UnacceptableAccept => match need_collection() {
                Ok(path) => self.unacceptable_accept(path).await,
                Err(reason) => return Probe::Missing(reason),
            },
            Check::UnknownQueryParam => match need_collection() {
                Ok(path) => self.unknown_query_param(path).await,
                Err(reason) => return Probe::Missing(reason),
            },
            Check::MalformedBody => match need_collection() {
                Ok(path) => self.malformed_body(path).await,
                Err(reason) => return Probe::Missing(reason),
            },
            Check::PatchIdMismatch => match (&self.resource, &self.patch_body) {
                (Some((path, _)), _) if !path.contains("{id}") => {
                    return Probe::Missing("resource path must contain `{id}`".to_owned());
                }
                (Some((path, id)), Some(body)) => self.patch_id_mismatch(path, id, body).await,
                (None, _) => return Probe::Missing("no resource route configured".to_owned()),
                (_, None) => return Probe::Missing("no patch body configured".to_owned()),
            },
            Check::UnknownRoute => self.check_unknown_route().await,
            Check::SuccessContentType => match need_collection() {
                Ok(path) => self.success_content_type(path).await,
                Err(reason) => return Probe::Missing(reason),
            },
            Check::VaryAccept => match need_collection() {
                Ok(path) => self.vary_accept(path).await,
                Err(reason) => return Probe::Missing(reason),
            },
        };
        Probe::Result(outcome)
    }

    async fn send(&self, request: TestRequest) -> JsonApiTestResponse {
        self.router.clone().send(request.build()).await
    }

    async fn bad_content_type(&self, path: &str) -> Result<(), String> {
        let body = self.create_body.clone().unwrap_or_else(|| json!({}));
        let response = self
            .send(
                TestRequest::post(path)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body_json(&body),
            )
            .await;
        expect_status(&response, 415, "POST with Content-Type: application/json")
    }

    async fn unacceptable_accept(&self, path: &str) -> Result<(), String> {
        let accept = format!("{JSON_API_MEDIA_TYPE}; foo=bar");
        let response = self
            .send(TestRequest::get(path).header(header::ACCEPT, &accept))
            .await;
        expect_status(&response, 406, "GET with an unsupported Accept parameter")
    }

    async fn unknown_query_param(&self, path: &str) -> Result<(), String> {
        let separator = if path.contains('?') { '&' } else { '?' };
        let response = self
            .send(TestRequest::get(format!(
                "{path}{separator}{UNKNOWN_PARAM}=1"
            )))
            .await;
        expect_status(&response, 400, "GET with an unknown query parameter")?;
        let parameter = first_error(&response)
            .and_then(|error| error.pointer("/source/parameter"))
            .and_then(Value::as_str);
        if parameter == Some(UNKNOWN_PARAM) {
            Ok(())
        } else {
            Err(format!(
                "expected errors[0].source.parameter == {UNKNOWN_PARAM:?}, got {parameter:?}"
            ))
        }
    }

    async fn malformed_body(&self, path: &str) -> Result<(), String> {
        let response = self.send(TestRequest::post(path).raw_body("{")).await;
        expect_status(&response, 400, "POST with a malformed body")
    }

    async fn patch_id_mismatch(&self, path: &str, id: &str, body: &Value) -> Result<(), String> {
        let mut body = body.clone();
        let Some(data) = body.get_mut("data").and_then(Value::as_object_mut) else {
            return Err("patch body has no `data` object".to_owned());
        };
        data.insert("id".to_owned(), json!(format!("{id}-mismatch")));
        let response = self
            .send(TestRequest::patch(path.replace("{id}", id)).body_json(&body))
            .await;
        expect_status(&response, 409, "PATCH with a mismatched data.id")
    }

    async fn check_unknown_route(&self) -> Result<(), String> {
        let response = self.send(TestRequest::get(&self.unknown_route)).await;
        expect_status(&response, 404, "GET of an unknown route")?;
        expect_json_api_content_type(&response)?;
        if first_error(&response).is_some() {
            Ok(())
        } else {
            Err(format!(
                "expected a JSON:API errors document, got {:?}",
                response.body
            ))
        }
    }

    async fn success_content_type(&self, path: &str) -> Result<(), String> {
        let response = self.send(TestRequest::get(path)).await;
        if !response.status.is_success() {
            return Err(format!("GET {path} returned {}", response.status));
        }
        expect_json_api_content_type(&response)
    }

    async fn vary_accept(&self, path: &str) -> Result<(), String> {
        let response = self.send(TestRequest::get(path)).await;
        let varies = response
            .headers
            .get_all(header::VARY)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .flat_map(|value| value.split(','))
            .map(str::trim)
            .any(|name| name.eq_ignore_ascii_case("accept") || name == "*");
        if varies {
            Ok(())
        } else {
            Err(format!(
                "expected `Vary` to include Accept, got {:?}",
                response.header("vary")
            ))
        }
    }
}

enum Probe {
    Missing(String),
    Result(Result<(), String>),
}

fn expect_status(response: &JsonApiTestResponse, expected: u16, what: &str) -> Result<(), String> {
    if response.status.as_u16() == expected {
        Ok(())
    } else {
        Err(format!(
            "{what}: expected {expected}, got {}",
            response.status
        ))
    }
}

fn expect_json_api_content_type(response: &JsonApiTestResponse) -> Result<(), String> {
    let content_type = response.header("content-type").unwrap_or("");
    if is_json_api_media_type(content_type) {
        Ok(())
    } else {
        Err(format!(
            "expected `Content-Type` {JSON_API_MEDIA_TYPE}, got {content_type:?}"
        ))
    }
}

fn first_error(response: &JsonApiTestResponse) -> Option<&Value> {
    response.body.as_ref()?.get("errors")?.as_array()?.first()
}

/// The outcome of a [`ConformanceCheck::run`].
#[derive(Debug, Clone, Default)]
pub struct ConformanceReport {
    /// Checks that ran and failed, with a message.
    pub failures: Vec<(Check, String)>,
    /// Checks that could not run because an input was not supplied.
    pub skipped: Vec<(Check, String)>,
}

impl ConformanceReport {
    /// Whether no check failed.
    #[must_use]
    pub fn is_ok(&self) -> bool {
        self.failures.is_empty()
    }

    /// Panic listing every failed check, if any. Skipped checks are not
    /// failures; list them via [`skipped`](Self::skipped).
    pub fn assert_passed(&self) {
        if self.is_ok() {
            return;
        }
        let mut message = String::from("JSON:API conformance failures:");
        for (check, reason) in &self.failures {
            let _ = write!(message, "\n  - {check:?}: {reason}");
        }
        panic!("{message}");
    }
}
