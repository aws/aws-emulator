// SPDX-License-Identifier: CC0-1.0

//! WHAT the `x-amzn-errortype` response header of this signaling endpoint carries, for each
//! layer that answers a failure.
//!
//! A `restJson1` client resolves a failure's error SHAPE from that header, and the value it
//! reads it off is not the same at both layers of this endpoint:
//!
//! * a modelled error one of the OPERATIONS answers — a `ChannelARN` the service cannot parse,
//!   a channel the registry does not hold — names its shape by the BARE name, with no
//!   namespace before it and no locator suffix after it, which is the value `restJson1`
//!   defines for the header and what the framework's renderers write:
//!
//!   ```text
//!   HTTP/1.1 404 Not Found
//!   x-amzn-errortype: ResourceNotFoundException
//!
//!   {"Message":"demo-channel channel does not exist !"}
//!   ```
//!
//! * a body the VALIDATOR AHEAD of the operations refuses — a member outside its modelled
//!   `@length`, a value outside an enumerated type's value set ([`super::body_rejection`]) —
//!   names the same modelled shape by the name QUALIFIED with the API namespace this
//!   endpoint's own wire declares its shapes under ([`API_NAMESPACE`]), which is the value
//!   recorded behaviour shows a client reading off that header for this class:
//!
//!   ```text
//!   HTTP/1.1 400 Bad Request
//!   x-amzn-errortype: com.amazon.kinesis.video.v20170930.InvalidArgumentException
//!
//!   {"message":"Invalid request body"}
//!   ```
//!
//! RULE: the identity is the SAME either way — the shape this model declares for the class
//! ([`super::error_type_locator`] owns which that is for each layer) — and only the FORM
//! differs, by the layer that answered: the operations' own errors bare, the refusal raised
//! before any operation ran qualified. That matters because a client branching on the code it
//! reads off this header (a non-SDK HTTP client, a proxy, a log-based alarm, SDK code
//! comparing `Error.Code`) matches the whole value: a bare name where the recording carries
//! the qualified one falls into that client's default branch, and the qualified one where the
//! recording carries a bare name does the same.
//!
//! The namespace is NOT a Smithy namespace and not a shape id: it is the Coral API namespace
//! the service's own wire announces, so it is written out here rather than derived from the
//! model's `com.amazonaws.kinesisvideosignaling` namespace, which the recorded value does not
//! carry.
//!
//! A success names no shape, so it carries no such header at all: the header belongs to the
//! RESPONSE and to no modelled shape, so no handler of this service sets it.

/// The API namespace this endpoint's wire qualifies an error shape with, for the layer that
/// qualifies one (see the module docs): the Kinesis Video API namespace and its version,
/// which is not this model's Smithy namespace.
pub const API_NAMESPACE: &str = "com.amazon.kinesis.video.v20170930";

/// The separator between that namespace and the shape's own name.
const NAMESPACE_SEPARATOR: char = '.';

/// `shape` qualified with [`API_NAMESPACE`] — the value the layer AHEAD of this endpoint's
/// operations names a refused body's shape by.
#[must_use]
pub fn qualified(shape: &str) -> String {
    format!("{API_NAMESPACE}{NAMESPACE_SEPARATOR}{shape}")
}

/// The bare SHAPE name a value of this header carries: the name with [`API_NAMESPACE`]
/// stripped, if it carried it, and otherwise the value itself.
///
/// The reading half of [`qualified`], so a reader of a failure this endpoint answered — a
/// test pinning the wire, a caller telling one refusal from another — resolves the modelled
/// shape whichever layer answered and whichever form that layer used.
#[must_use]
pub fn shape_named(header_value: &str) -> &str {
    let named = header_value.trim();
    named
        .strip_prefix(API_NAMESPACE)
        .and_then(|rest| rest.strip_prefix(NAMESPACE_SEPARATOR))
        .unwrap_or(named)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The API namespace a door-level refusal of this endpoint is announced under, written
    /// out here as the recorded value rather than read off [`API_NAMESPACE`], so a suite that
    /// composes an expectation from it pins the wire value and not the implementation's own
    /// spelling of it.
    const RECORDED_API_NAMESPACE: &str = "com.amazon.kinesis.video.v20170930";

    /// What a value of this header may NOT carry beside the shape's name: the separator a
    /// locator would hang off, a path separator, and the separator a Smithy shape id names a
    /// namespace with. A client reads the shape off the whole value, so any of these makes the
    /// announcement a value it classifies differently.
    const NOT_IN_AN_ANNOUNCED_NAME: [char; 3] = [':', '/', '#'];

    /// RULE: a qualified value carries the namespace and the shape's own name, and reading
    /// it back gives the bare shape — whichever form the value arrived in.
    #[test]
    fn a_qualified_name_carries_the_namespace_and_reads_back_as_the_shape() {
        // The rows span the shapes this model declares for the classes the layer ahead of
        // the operations and the operations themselves answer
        // (`smithy_query(query="digest")`: common_errors ClientLimitExceededException,
        // InvalidArgumentException, NotAuthorizedException, ResourceNotFoundException, plus
        // the viewer route's InvalidClientException and SessionExpiredException).
        let shapes = [
            "InvalidArgumentException",
            "ResourceNotFoundException",
            "ClientLimitExceededException",
            "NotAuthorizedException",
            "InvalidClientException",
            "SessionExpiredException",
        ];
        for shape in shapes {
            let qualified = qualified(shape);
            assert_eq!(
                qualified,
                format!("{RECORDED_API_NAMESPACE}.{shape}"),
                "case {shape:?}: expected the namespace before the shape, got {qualified:?}"
            );
            assert_eq!(
                shape_named(&qualified),
                shape,
                "case {shape:?}: a qualified value must read back as the bare shape"
            );
            assert_eq!(
                shape_named(shape),
                shape,
                "case {shape:?}: a bare value must read back as itself"
            );
        }
    }

    /// RULE: the value the layer AHEAD of the operations announces is the WHOLE token a
    /// client classifies that refusal by — the API namespace and the shape's own name, and
    /// nothing else — so it carries no locator, no path and no shape-id separator, and it is
    /// not the bare shape name the operations' own errors carry.
    ///
    /// The rows are the shapes that layer could name; each is checked as the whole value,
    /// because a client matching the value it reads matches all of it.
    #[test]
    fn a_door_refusals_value_is_the_one_token_a_client_classifies_it_by() {
        for shape in ["InvalidArgumentException", "ClientLimitExceededException"] {
            let announced = qualified(shape);
            let namespace_and_separator = format!("{RECORDED_API_NAMESPACE}.");
            assert!(
                !announced.contains(NOT_IN_AN_ANNOUNCED_NAME),
                "case {shape:?}: expected the namespace and the name alone, with none of \
                 {NOT_IN_AN_ANNOUNCED_NAME:?} in it, got {announced:?}"
            );
            assert_ne!(
                announced, shape,
                "case {shape:?}: the layer ahead of the operations names the qualified \
                 value, not the bare shape, got {announced:?}"
            );
            assert_eq!(
                announced.strip_suffix(shape),
                Some(namespace_and_separator.as_str()),
                "case {shape:?}: expected the shape's own name behind the namespace and its \
                 separator, got {announced:?}"
            );
        }
    }
}
