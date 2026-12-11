// SPDX-License-Identifier: CC0-1.0

//! The ONE 64-bit value this crate derives from a string.
//!
//! Two sides of this service need "the same string always yields the same 64-bit value":
//! a listing's `nextToken` carries the digest of the key its page resumes at
//! ([`super::encode_cursor`] and [`super::resume_index`]), and a published endpoint's data
//! plane turns the id of the response it is answering into the draw that picks the
//! revision's share of the traffic the request falls in
//! ([`super::Endpoint::routed_revision`]). Both want the same property — a value
//! determined by the string and by nothing else, equal in every build and every process —
//! so the derivation is stated here once rather than in each of them, where a change to one
//! (another digest, another byte window, another byte order) would silently leave the other
//! behind.

use ::sha2::{Digest as _, Sha256};

/// The first 8 bytes of SHA-256 over `value`, read as a big-endian `u64`.
///
/// The digest is the maintained `sha2` crate's, so nothing is hand-rolled; truncated to 8
/// bytes it is an OPAQUE value, not an unguessable one, so nothing may authenticate on it.
#[must_use]
pub fn stable_u64(value: &str) -> u64 {
    let digest = Sha256::digest(value.as_bytes());
    let mut head = [0_u8; 8];
    head.copy_from_slice(&digest[..8]);
    u64::from_be_bytes(head)
}
