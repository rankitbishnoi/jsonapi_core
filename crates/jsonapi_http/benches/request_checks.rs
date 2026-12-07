//! Micro-benchmarks for the per-request checks. Run manually:
//! `cargo bench -p jsonapi_http --bench request_checks`.

use bytes::Bytes;
use criterion::{Criterion, criterion_group, criterion_main};
use http::{Request, Response, StatusCode, Uri};
use http_body_util::Full;
use jsonapi_http::{IncludeLimitLayer, check_query_param_names};
use std::hint::black_box;
use tower::{Layer, Service};

const ATOMIC: &str = "https://jsonapi.org/ext/atomic";
const QUERY: &str = "include=author,comments.author&fields[articles]=title,body\
&page[number]=2&page[size]=20&sort=-createdAt&filter[author]=1";

fn negotiate_accept_with_ext(c: &mut Criterion) {
    let accept = format!(
        "text/html, application/vnd.api+json;ext=\"{ATOMIC}\";q=0.9, application/vnd.api+json;q=0.5"
    );
    c.bench_function("negotiate_accept_with_ext", |b| {
        b.iter(|| jsonapi_core::negotiate_accept(black_box(&accept), black_box(&[ATOMIC]), &[]))
    });
}

fn query_param_names(c: &mut Criterion) {
    let uri: Uri = format!("/articles?{QUERY}").parse().unwrap();
    c.bench_function("check_query_param_names", |b| {
        b.iter(|| check_query_param_names(black_box(&uri), &[]))
    });
}

fn include_limit(c: &mut Criterion) {
    let inner = tower::service_fn(|_req: Request<Full<Bytes>>| async {
        Ok::<_, std::convert::Infallible>(Response::new(Full::new(Bytes::new())))
    });
    let mut service = IncludeLimitLayer::new().layer(inner);
    let uri = format!("/articles?{QUERY}");
    c.bench_function("include_limit", |b| {
        b.iter(|| {
            let req = Request::builder()
                .uri(uri.as_str())
                .body(Full::new(Bytes::new()))
                .unwrap();
            let fut = service.call(black_box(req));
            let res = pollster::block_on(fut).unwrap();
            assert_eq!(res.status(), StatusCode::OK);
        })
    });
}

criterion_group!(
    benches,
    negotiate_accept_with_ext,
    query_param_names,
    include_limit
);
criterion_main!(benches);
