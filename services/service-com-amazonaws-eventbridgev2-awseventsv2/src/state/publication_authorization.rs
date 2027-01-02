// SPDX-License-Identifier: CC0-1.0

//! Whether the policies in force on the caller let it publish the events a
//! request carries onto the bus that request addresses.
//!
//! Publishing is an action of this service ON an event bus, so it is authorized
//! the way every other call on a resource of this service is — against the
//! calling principal's identity-based policies, through the one gate this crate
//! keeps for that question ([`super::authorization`]). What is particular to a
//! publish is the CONDITION CONTEXT: the keys a statement about a publish action
//! can scope itself by are properties of the EVENT being published rather than of
//! the resource, so the decision is taken once per entry, with that entry's own
//! values.
//!
//! WHICH keys those are, and what each reads off an event, is the `events`
//! namespace's own vocabulary rather than this API's, so it is read through the
//! one reading of it this tree keeps
//! ([`::service_common::event_publication_conditions`]) — re-exported here so a
//! handler of this crate names its own state module for everything a publish is
//! decided from.
//!
//! The answer is about the whole BATCH: a request is authorized only when every
//! entry in it is, and the first entry the policies exclude refuses the request as
//! a whole. The per-entry failure channel of a publish
//! (`PutEventsResultEntry$ErrorCode`) reports what is wrong with an ENTRY; who may
//! publish is not a property of an entry, so an authorization verdict lands on the
//! request, and a refused publish stores nothing and delivers nothing — not even
//! the entries no statement excluded.
//!
//! Taken BEFORE this service's own store is touched, which is where AWS takes it:
//! ahead of the service resolving the bus a request names, so a caller the
//! policies do not permit learns nothing about this account's buses.

pub use ::service_common::event_publication_conditions::{
    publication_condition_context, PUBLICATION_CONDITION_KEYS,
};

use super::authorization::Caller;
use crate::service::types_local::AccessDeniedException;

/// The refusal the policies in force state against publishing `contexts` onto the
/// bus `bus_arn` with `operation`, or `None` when every one of them is a
/// publication this caller may make.
///
/// `operation` is the publish operation's own name
/// ([`smithy_server_runtime::Operation::NAME`]), which is what the action asked
/// about is spelled from, and `contexts` holds one condition context per entry of
/// the request, in the request's order ([`publication_condition_context`]) — so the
/// entry a statement's `Condition` excludes is the one that refuses the request,
/// and the refusal is the same whichever position in the batch it was in.
#[must_use]
pub fn publication_denial(
    caller: &Caller,
    operation: &str,
    bus_arn: &str,
    contexts: &[Vec<(String, String)>],
) -> Option<AccessDeniedException> {
    contexts.iter().find_map(|context| {
        caller
            .may_in_context(operation, bus_arn, context, &PUBLICATION_CONDITION_KEYS)
            .err()
    })
}
