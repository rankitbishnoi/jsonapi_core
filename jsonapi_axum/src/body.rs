//! The unified response body emitted by the response-rewriting layers
//! ([`NormalizeErrorsLayer`](crate::NormalizeErrorsLayer) and
//! [`RequestIdLayer`](crate::RequestIdLayer)). Kept in step with
//! `jsonapi_http::layer`'s private copy.

use bytes::Bytes;
use http_body::Body;
use http_body_util::{BodyExt, Full, combinators::UnsyncBoxBody};

/// Boxed error type shared by every response body the layers produce.
pub(crate) type BoxError = Box<dyn std::error::Error + Send + Sync>;

/// The unified response body type produced by the layers' services.
pub(crate) type ResponseBody = UnsyncBoxBody<Bytes, BoxError>;

/// Box a `Bytes` payload into the unified response body. `Full`'s error is
/// [`Infallible`](std::convert::Infallible), so the map closure is unreachable.
pub(crate) fn box_bytes(bytes: Bytes) -> ResponseBody {
    Full::new(bytes)
        .map_err(|never| match never {})
        .boxed_unsync()
}

/// Box an inner service's response body into the unified response body.
pub(crate) fn box_inner<B>(body: B) -> ResponseBody
where
    B: Body<Data = Bytes> + Send + 'static,
    B::Error: Into<BoxError>,
{
    body.map_err(Into::into).boxed_unsync()
}
