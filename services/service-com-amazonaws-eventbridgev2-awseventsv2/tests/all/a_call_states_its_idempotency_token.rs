// SPDX-License-Identifier: CC0-1.0

//! Retired: the premise this suite was written on — that a call whose input declares
//! `ClientToken` is REFUSED when the request states that member not at all — is not this
//! service's rule. The member is the model's own optional `@idempotencyToken`, documented as
//! "The SDK generates one automatically when the field is omitted", so a request that reaches
//! the service without one is served as a call idempotent on nothing: an optional member a
//! request omits is not a parameter that "is missing or not valid", so there is nothing for
//! `InvalidInputException` to be stated about. A value the member CANNOT carry is refused by
//! its own `@length` 1..64 and `@pattern` `^[\u0021-\u007E]+$`, in AWS's constraint envelope
//! like every other bad value.
//!
//! Where this suite's cases live now:
//! `crate::a_call_omitting_the_idempotency_token_is_served` drives the whole rule over every
//! call whose input declares the member — the three creates and the rotation of a webhook
//! credential — over the payloads a create can carry, over a bus that is there and one that is
//! not, and over the operations the member does not appear on at all (the listing, the read,
//! the update and the delete this suite drove without a token);
//! `crate::idempotency_token_value_boundary` keeps the values the member may carry and the
//! envelope a value outside them earns; and `crate::modelled_input_refusal` keeps the refusals
//! the model's own constraints declare.
