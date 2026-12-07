//! Response-extension markers shared between responders and the guard layers.

/// Response extension a responder inserts when it chose its `Content-Type`
/// media type explicitly, so a guard layer's opt-in profile stamping (see
/// [`JsonApiLayer::stamp_negotiated_profiles`](crate::JsonApiLayer::stamp_negotiated_profiles))
/// leaves it untouched.
#[derive(Clone, Copy, Debug)]
pub struct ExplicitMediaType;
