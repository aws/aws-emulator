// SPDX-License-Identifier: CC0-1.0

//! What DURABILITY fixes about a function: the one property of it no update may introduce, the
//! asynchronous-invocation setting such a function does not take, the invocation mode a version
//! whose execution outlasts one invocation serves, and the deprecated entry point such a
//! function is not invoked through.
//!
//! `DurableConfig` "Enables durable execution for the function"
//! (`smithy_query(query="shape",shape="DurableConfig")`), and what it enables is a HANDLE on
//! each invocation that outlives it — an execution with its own history, its own payload
//! encryption and its own terminal status ([`super::durable_execution_record`]). That makes
//! durability a property of the function's whole invocation path rather than one more
//! configuration value, and several consequences follow, each of them a refusal AWS answers
//! rather than a setting it applies.
//!
//! # Durability is settled when the function is created
//!
//! A function is durable, or it is not, from the moment it exists: everything an invocation
//! of a durable function does is recorded against an execution, and a function that has been
//! invoked without that machinery holds none of it. So `UpdateFunctionConfiguration` — which
//! "modifies the version-specific settings of a Lambda Event Function" and carries a
//! `DurableConfig` member — may only CHANGE the durable configuration of a function that
//! already has one: a request that would give one to a function created with none is refused,
//! with the function left exactly as it stands
//! ([`durable_config_addition_refusal`]). A request carrying the member for a function that
//! already holds a durable configuration changes the members it names and nothing else
//! ([`super::effective_durable_config`]).
//!
//! # A durable function takes no asynchronous-invocation destination
//!
//! `DestinationConfig` is "a destination for events after they have been sent to a function
//! for processing"
//! (`smithy_query(query="doc",shape="FunctionEventInvokeConfig",member="DestinationConfig")`),
//! which is the record Lambda writes once an ASYNCHRONOUS invocation of a function has
//! finished. A durable function reports what its work came to through the execution instead —
//! its checkpoints, its result and the status the clock moved it to, every one of them
//! readable through the durable-execution operations — so there is no invocation record for
//! such a destination to be given, and a request that would configure one is refused rather
//! than stored as a delivery path nothing is ever written to
//! ([`durable_destination_refusal`]). The refusal belongs to the WRITES on that resource,
//! `PutFunctionEventInvokeConfig` and `UpdateFunctionEventInvokeConfig`, so neither of them
//! leaves a configuration behind that the reads would then report.
//!
//! Both of those sentences are AWS's own fixed text for their error class, carried by the
//! modelled `InvalidParameterValueException` (400, "One of the parameters in the request is not
//! valid"): neither has a variable part, because what each one refuses is the function being
//! durable at all rather than any value the request carries, so nothing of the request is
//! quoted into either.
//!
//! # A durable version whose execution may run past the synchronous cap is invoked asynchronously
//!
//! `ExecutionTimeout` bounds "the entire durable execution, not individual function
//! invocations", so a durable configuration may let an execution run far longer than a caller
//! waiting on a response is served inside. The cap on the SYNCHRONOUS path is thirty minutes
//! ([`MAX_SYNCHRONOUS_DURABLE_EXECUTION_SECONDS`]), inclusive: a version configured at or under
//! it is invoked synchronously and runs, and one configured above it is refused with the
//! modelled `InvalidParameterValueException` (400, "One of the parameters in the request is not
//! valid") carrying AWS's own fixed sentence for the class
//! ([`DURABLE_SYNCHRONOUS_EXECUTION_TIMEOUT_MESSAGE`]), with only an asynchronous start served
//! ([`durable_invocation_mode_refusal`]). The sentence names neither the version nor the span,
//! so nothing of the request or of the state is interpolated into it.
//!
//! # A durable function is not invoked through `InvokeAsync`
//!
//! `InvokeAsync` is the `@deprecated` entry point whose own documentation says "for
//! asynchronous function invocation, use `Invoke`"
//! (`smithy_query(query="operation",operation="InvokeAsync")`), and it carries nothing a
//! durable invocation is made with: no `InvocationType`, no `DurableExecutionName` to name the
//! execution it would start, and no header for the `DurableExecutionArn` the start answers. So
//! a durable function is not invoked that way at all: the request body names work this entry
//! point cannot start, which is the modelled `InvalidRequestContentException` (400) carrying the
//! sentence AWS words that refusal with ([`DURABLE_INVOKE_ASYNC_UNSUPPORTED_MESSAGE`], applied
//! by [`durable_invoke_async_refusal`]). An invocation Lambda refuses queues nothing and starts
//! no execution.

use super::*;

use crate::ops::types::DestinationConfig;

/// AWS's sentence for an update that would make a function durable: that durability is not
/// something a function created without it can be given.
///
/// Fixed text throughout, with no terminating period — as AWS words this refusal.
pub const DURABLE_CONFIG_NOT_ADDABLE_MESSAGE: &str =
    "You cannot add a durable configuration to a function that was originally created with \
     no durable configuration";

/// AWS's sentence for an asynchronous-invocation destination configured on a durable
/// function: that such a function takes none.
///
/// Fixed text throughout, as AWS words this refusal.
pub const DURABLE_DESTINATION_UNSUPPORTED_MESSAGE: &str =
    "You cannot add a destination configuration for a durable function.";

/// The invocation type a SYNCHRONOUS invocation carries, as the model spells it
/// (`smithy_query(query="shape",shape="InvocationType")`: `RequestResponse` is the default,
/// "Lambda invokes your function synchronously").
pub const SYNCHRONOUS_INVOCATION_TYPE: &str = "RequestResponse";

/// The longest a durable execution may be configured to run and still be invoked
/// SYNCHRONOUSLY, in seconds: thirty minutes, the cap AWS states in the sentence it refuses a
/// longer one with ([`DURABLE_SYNCHRONOUS_EXECUTION_TIMEOUT_MESSAGE`]).
///
/// INCLUSIVE: a configuration AT the cap is served on the synchronous path and only one
/// GREATER than it is refused — "an executionTimeout greater than 30 minutes".
///
/// Recorded behaviour: corpus `simparity-behavioral-aws-v1`, traces
/// `lambda.durable-sync-invoke-execution-timeout-over-30-minutes-rejected` (where a
/// `RequestResponse` invocation of a version configured at exactly 1800 s is SERVED and answers
/// the handler's payload) and `lambda.durable-sync-invoke-over-execution-limit-rejected` (where
/// one configured at 1801 s is refused).
pub const MAX_SYNCHRONOUS_DURABLE_EXECUTION_SECONDS: i32 = 30 * 60;

/// Whether `durable_config` — the durable configuration of the VERSION an invocation resolved
/// to — admits only ASYNCHRONOUS execution.
///
/// `ExecutionTimeout` is "the maximum time (in seconds) that a durable execution can run
/// before timing out. This timeout applies to the entire durable execution, not individual
/// function invocations" (`smithy_query(query="shape",shape="DurableConfig")`,
/// `@range(min: 1, max: 31622400)`), so a durable configuration states how long the execution
/// may run as a whole. An execution allowed to run past the synchronous cap
/// ([`MAX_SYNCHRONOUS_DURABLE_EXECUTION_SECONDS`]) is not served on a path that waits for its
/// outcome: such a version runs its work ACROSS invocations, which is what an asynchronous
/// start is for. A configuration naming no execution timeout runs under the longest the member
/// admits ([`super::MAX_DURABLE_EXECUTION_TIMEOUT_SECONDS`], the span
/// `created_timeout_seconds` reads it as), so it is asynchronous-only as well, and a version
/// configured for nothing durable is not.
#[must_use]
pub fn durable_async_only(durable_config: Option<&DurableConfig>) -> bool {
    durable_config.is_some_and(|config| {
        config
            .execution_timeout
            .unwrap_or(super::MAX_DURABLE_EXECUTION_TIMEOUT_SECONDS)
            > MAX_SYNCHRONOUS_DURABLE_EXECUTION_SECONDS
    })
}

/// The refusal an invocation owes for the mode it asked for, and `None` for every invocation
/// the resolved version serves in the mode it named.
///
/// `durable_config` is the durable configuration of the version the invocation RESOLVED and
/// `invocation_type` the mode the call asked for.
///
/// Only the SYNCHRONOUS mode is weighed: an asynchronous start hands the work on rather than
/// waiting for it, and the validating dry run runs nothing at all, so neither asks the
/// resolved version for an outcome the cap keeps off the response path.
///
/// A READ of both: it decides, and changes neither.
#[must_use]
pub fn durable_invocation_mode_refusal(
    durable_config: Option<&DurableConfig>,
    invocation_type: &str,
) -> Option<String> {
    let durable_config = durable_config?;
    (invocation_type == SYNCHRONOUS_INVOCATION_TYPE && durable_async_only(Some(durable_config)))
        .then(|| DURABLE_SYNCHRONOUS_EXECUTION_TIMEOUT_MESSAGE.to_string())
}

/// The WHOLE sentence a synchronous invocation of a version whose durable execution may run
/// past the synchronous cap is refused with: AWS's own fixed text for that class, which names
/// the cap in minutes and nothing else.
///
/// Entirely FIXED: it carries neither the function, nor the version the invocation resolved to,
/// nor the span that version is configured for, so there is no variable part to fill from the
/// request or from state — exactly as the two other refusals of a durable function this API date
/// words ([`DURABLE_CONFIG_NOT_ADDABLE_MESSAGE`] and
/// [`DURABLE_DESTINATION_UNSUPPORTED_MESSAGE`]) carry nothing of either.
///
/// Recorded behaviour: corpus `simparity-behavioral-aws-v1`, traces
/// `lambda.durable-sync-invoke-over-execution-limit-rejected`,
/// `lambda.durable-sync-invoke-execution-timeout-over-30-minutes-rejected` and
/// `lambda.durable-async-only-version-refuses-sync-invoke-rejected`, where a `RequestResponse`
/// invocation of a durable version configured above the cap is answered `400
/// InvalidParameterValueException` with `message` exactly this, and starts no execution.
pub const DURABLE_SYNCHRONOUS_EXECUTION_TIMEOUT_MESSAGE: &str =
    "You cannot synchronously invoke a durable function with an executionTimeout greater than \
     30 minutes.";

/// The sentence a durable function invoked through the deprecated `InvokeAsync` entry point is
/// refused with: AWS's own fixed text for this refusal, which names the entry point and the kind
/// of function it cannot invoke and nothing of the request — what it refuses is the function
/// being durable at all rather than any value the request names.
///
/// Recorded behaviour: corpus `simparity-behavioral-aws-v1`, trace
/// `lambda.invoke-async-of-durable-function-rejected`, where `InvokeAsync` of a function
/// configured with a `DurableConfig` — by bare name and as `<name>:$LATEST` alike — is answered
/// `400 InvalidRequestContentException` with `message` exactly this, rather than the deprecated
/// operation's own `202`.
pub const DURABLE_INVOKE_ASYNC_UNSUPPORTED_MESSAGE: &str =
    "You cannot invoke a durable function using InvokeAsync.";

/// The refusal an `InvokeAsync` owes for the function it addresses, and `None` when the
/// invocation may be queued.
///
/// `durable_config` is the durable configuration of the version the invocation RESOLVED: a
/// durable function is invoked through `Invoke`, which carries the members a durable invocation
/// is made with and answers the handle the execution is addressed by, so the deprecated entry
/// point invokes none of them at all ([`DURABLE_INVOKE_ASYNC_UNSUPPORTED_MESSAGE`], carried by
/// the modelled `InvalidRequestContentException`). Every other function takes the event as it
/// always did.
///
/// A READ of the configuration: it decides, and changes nothing.
#[must_use]
pub fn durable_invoke_async_refusal(durable_config: Option<&DurableConfig>) -> Option<String> {
    durable_config
        .is_some()
        .then(|| DURABLE_INVOKE_ASYNC_UNSUPPORTED_MESSAGE.to_string())
}

/// The refusal an update owes for the `DurableConfig` it carries, and `None` when the update
/// may be applied.
///
/// `stored` is the durable configuration the addressed function HOLDS and `requested` the one
/// the request carries: a request that states the member for a function holding none would
/// make a plain function durable, which is settled at creation
/// ([`DURABLE_CONFIG_NOT_ADDABLE_MESSAGE`]). A request that states no `DurableConfig` asks
/// nothing about durability, whatever the function holds.
///
/// A READ of both: it decides, and changes neither.
#[must_use]
pub fn durable_config_addition_refusal(
    stored: Option<&DurableConfig>,
    requested: Option<&DurableConfig>,
) -> Option<String> {
    (requested.is_some() && stored.is_none())
        .then(|| DURABLE_CONFIG_NOT_ADDABLE_MESSAGE.to_string())
}

/// The refusal a write on an asynchronous-invocation configuration owes for the
/// `DestinationConfig` it carries, and `None` when the write may be applied.
///
/// `durable_config` is the durable configuration of the function, version or alias the write
/// ADDRESSED — the one whose asynchronous invocations the configuration would govern — and
/// `destination_config` what the request carries. A destination is configured only by a
/// request that NAMES one ([`super::requested_destinations`], which reads the empty string the
/// member's pattern admits as no destination at all), so a request that names none — taking a
/// destination away, or setting one of the other settings of the resource — adds no
/// destination configuration and is not refused by this rule.
///
/// A READ of both: it decides, and changes neither.
#[must_use]
pub fn durable_destination_refusal(
    durable_config: Option<&DurableConfig>,
    destination_config: Option<&DestinationConfig>,
) -> Option<String> {
    let names_a_destination = !requested_destinations(destination_config).is_empty();
    (durable_config.is_some() && names_a_destination)
        .then(|| DURABLE_DESTINATION_UNSUPPORTED_MESSAGE.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::ops::types::{OnFailure, OnSuccess};

    /// One durable configuration, as a function configured for durable execution holds one.
    fn durable(retention_period_in_days: Option<i32>) -> DurableConfig {
        DurableConfig {
            retention_period_in_days,
            ..DurableConfig::default()
        }
    }

    /// One durable configuration carrying `execution_timeout`, as a function configured for a
    /// bounded durable execution holds one; `None` is the configuration that names no timeout.
    fn durable_for(execution_timeout: Option<i32>) -> DurableConfig {
        DurableConfig {
            execution_timeout,
            ..DurableConfig::default()
        }
    }

    /// A `DestinationConfig` naming `on_success` and `on_failure`, each slot stated only
    /// where a value is given for it.
    fn destinations(on_success: Option<&str>, on_failure: Option<&str>) -> DestinationConfig {
        DestinationConfig {
            on_success: on_success.map(|destination| OnSuccess {
                destination: Some(destination.to_string()),
            }),
            on_failure: on_failure.map(|destination| OnFailure {
                destination: Some(destination.to_string()),
            }),
        }
    }

    /// RULE: an update may change the durable configuration of a function that has one, and
    /// may not give one to a function created without one.
    ///
    /// The rows differ along what the rule generalises over: whether the function holds a
    /// durable configuration, whether the request states one, and which members either of
    /// them carries.
    #[test]
    fn a_durable_configuration_is_changed_by_an_update_and_never_added_by_one() {
        // (case, what the function holds, what the request states, whether it is refused)
        let rows: &[(&str, Option<DurableConfig>, Option<DurableConfig>, bool)] = &[
            (
                "a durable function, updated with a retention period",
                Some(durable(Some(1))),
                Some(durable(Some(30))),
                false,
            ),
            (
                "a durable function, updated with an empty durable configuration",
                Some(durable(None)),
                Some(DurableConfig::default()),
                false,
            ),
            (
                "a durable function, updated with nothing about durability",
                Some(durable(Some(90))),
                None,
                false,
            ),
            (
                "a function created with no durable configuration, left alone",
                None,
                None,
                false,
            ),
            (
                "a function created with no durable configuration, given one",
                None,
                Some(durable(Some(1))),
                true,
            ),
            (
                "a function created with no durable configuration, given an empty one",
                None,
                Some(DurableConfig::default()),
                true,
            ),
        ];
        for (case, stored, requested, refused) in rows {
            let stated = durable_config_addition_refusal(stored.as_ref(), requested.as_ref());
            assert_eq!(
                stated.is_some(),
                *refused,
                "case {case:?}: expected refused {refused}, got {stated:?}"
            );
            if *refused {
                assert_eq!(
                    stated.as_deref(),
                    Some(DURABLE_CONFIG_NOT_ADDABLE_MESSAGE),
                    "case {case:?}: expected AWS's own sentence, got {stated:?}"
                );
            }
        }
    }

    /// RULE: a write that names an asynchronous-invocation destination is refused for a
    /// durable function and served for every other function.
    ///
    /// The rows differ along what the rule generalises over: whether the addressed
    /// configuration is durable, which slot the request names, and whether it names a
    /// destination at all.
    #[test]
    fn a_durable_function_takes_no_asynchronous_invocation_destination() {
        let queue = "arn:aws:sqs:us-west-2:000000000000:records";
        let topic = "arn:aws:sns:us-west-2:000000000000:records";
        // (case, what the function holds, what the request states, whether it is refused)
        let rows: &[(&str, Option<DurableConfig>, Option<DestinationConfig>, bool)] = &[
            (
                "a durable function, given an on-success destination",
                Some(durable(Some(1))),
                Some(destinations(Some(topic), None)),
                true,
            ),
            (
                "a durable function, given an on-failure destination",
                Some(durable(None)),
                Some(destinations(None, Some(queue))),
                true,
            ),
            (
                "a durable function, given both slots",
                Some(durable(Some(90))),
                Some(destinations(Some(topic), Some(queue))),
                true,
            ),
            (
                "a durable function, given a configuration naming no destination",
                Some(durable(Some(1))),
                Some(destinations(None, None)),
                false,
            ),
            (
                "a durable function, given slots that clear their destinations",
                Some(durable(Some(1))),
                Some(destinations(Some(""), Some(""))),
                false,
            ),
            (
                "a durable function, given no destination configuration at all",
                Some(durable(Some(1))),
                None,
                false,
            ),
            (
                "a function that is not durable, given both slots",
                None,
                Some(destinations(Some(topic), Some(queue))),
                false,
            ),
            (
                "a function that is not durable, given no destination configuration",
                None,
                None,
                false,
            ),
        ];
        for (case, durable_config, destination_config, refused) in rows {
            let stated =
                durable_destination_refusal(durable_config.as_ref(), destination_config.as_ref());
            assert_eq!(
                stated.is_some(),
                *refused,
                "case {case:?}: expected refused {refused}, got {stated:?}"
            );
            if *refused {
                assert_eq!(
                    stated.as_deref(),
                    Some(DURABLE_DESTINATION_UNSUPPORTED_MESSAGE),
                    "case {case:?}: expected AWS's own sentence, got {stated:?}"
                );
            }
        }
    }

    /// RULE: the deprecated `InvokeAsync` entry point supports no invocation of a durable
    /// function, and every other function's event is queued through it as before.
    ///
    /// The rows differ along what the rule generalises over: whether the resolved version is
    /// durable, and which members its durable configuration carries.
    #[test]
    fn a_durable_function_is_not_invoked_through_the_deprecated_entry_point() {
        // (case, the durable configuration of the resolved version, whether it is refused)
        let rows: &[(&str, Option<DurableConfig>, bool)] = &[
            (
                "a durable function with a retention period",
                Some(durable(Some(30))),
                true,
            ),
            (
                "a durable function whose configuration carries nothing",
                Some(DurableConfig::default()),
                true,
            ),
            ("a function that is not durable", None, false),
        ];
        for (case, durable_config, refused) in rows {
            let stated = durable_invoke_async_refusal(durable_config.as_ref());
            assert_eq!(
                stated.is_some(),
                *refused,
                "case {case:?}: expected refused {refused}, got {stated:?}"
            );
            if *refused {
                assert_eq!(
                    stated.as_deref(),
                    Some("You cannot invoke a durable function using InvokeAsync."),
                    "case {case:?}: expected AWS's own sentence, got {stated:?}"
                );
            }
        }
    }

    /// The published bounds of `DurableConfig$ExecutionTimeout`
    /// (`smithy_query(query="shape",shape="DurableConfig")`: `@range(min: 1, max: 31622400)`).
    const EXECUTION_TIMEOUT_MIN: i32 = 1;
    /// See [`EXECUTION_TIMEOUT_MIN`].
    const EXECUTION_TIMEOUT_MAX: i32 = 31_622_400;

    /// The longest ONE invocation of a function may run, in seconds (the ceiling of
    /// `FunctionConfiguration$Timeout`): a durable configuration AT this span is served on the
    /// synchronous path, because what bounds this request is the thirty-minute durable cap and
    /// never the span one invocation may run for.
    const ONE_INVOCATIONS_LIMIT: i32 = 900;

    /// RULE: a `RequestResponse` invocation is refused exactly when the resolved version's
    /// durable `ExecutionTimeout` is GREATER than the thirty-minute synchronous cap, with AWS's
    /// own fixed sentence; every other mode, and every version at or under the cap or carrying
    /// no durable configuration, is served.
    ///
    /// The rows differ along what the rule generalises over: the span the durable
    /// configuration allows one execution (both published bounds of the member, the span one
    /// invocation may run for, either side of the cap and the cap itself, and a configuration
    /// naming no span at all) crossed with every `InvocationType` the model declares
    /// (`crate::ops::types::INVOCATION_TYPE_VALUES`), plus a function configured for nothing
    /// durable.
    #[test]
    fn only_a_synchronous_invocation_past_the_thirty_minute_cap_is_refused() {
        // (case, the resolved version's durable configuration, whether a SYNCHRONOUS
        //  invocation of it is refused)
        let rows: &[(&str, Option<DurableConfig>, bool)] = &[
            (
                "an execution timeout at the member's floor",
                Some(durable_for(Some(EXECUTION_TIMEOUT_MIN))),
                false,
            ),
            (
                "an execution timeout at the span one invocation may run for",
                Some(durable_for(Some(ONE_INVOCATIONS_LIMIT))),
                false,
            ),
            (
                "an execution timeout one second past the span one invocation may run for",
                Some(durable_for(Some(ONE_INVOCATIONS_LIMIT + 1))),
                false,
            ),
            (
                "an execution timeout one second inside the cap",
                Some(durable_for(Some(MAX_SYNCHRONOUS_DURABLE_EXECUTION_SECONDS - 1))),
                false,
            ),
            (
                "an execution timeout at the cap",
                Some(durable_for(Some(MAX_SYNCHRONOUS_DURABLE_EXECUTION_SECONDS))),
                false,
            ),
            (
                "an execution timeout one second past the cap",
                Some(durable_for(Some(MAX_SYNCHRONOUS_DURABLE_EXECUTION_SECONDS + 1))),
                true,
            ),
            (
                "an execution timeout of an hour",
                Some(durable_for(Some(3_600))),
                true,
            ),
            (
                "an execution timeout at the member's ceiling",
                Some(durable_for(Some(EXECUTION_TIMEOUT_MAX))),
                true,
            ),
            (
                "a durable configuration naming no execution timeout",
                Some(durable_for(None)),
                true,
            ),
            ("a function configured for nothing durable", None, false),
        ];
        for (case, durable_config, refused) in rows {
            for invocation_type in crate::ops::types::INVOCATION_TYPE_VALUES {
                let stated =
                    durable_invocation_mode_refusal(durable_config.as_ref(), invocation_type);
                let owed = *refused && *invocation_type == SYNCHRONOUS_INVOCATION_TYPE;
                assert_eq!(
                    stated.is_some(),
                    owed,
                    "case {case:?} / InvocationType {invocation_type:?}: expected refused \
                     {owed}, got {stated:?}"
                );
                if owed {
                    assert_eq!(
                        stated.as_deref(),
                        Some(
                            "You cannot synchronously invoke a durable function with an \
                             executionTimeout greater than 30 minutes."
                        ),
                        "case {case:?} / InvocationType {invocation_type:?}: expected AWS's own \
                         fixed sentence, got {stated:?}"
                    );
                }
            }
        }
    }

    /// RULE: the sentence has no variable part — it names neither the version nor the span — so
    /// every refused configuration is refused with one and the same text.
    #[test]
    fn the_refusal_carries_nothing_of_the_configuration_it_refuses() {
        let spans = [
            MAX_SYNCHRONOUS_DURABLE_EXECUTION_SECONDS + 1,
            ONE_INVOCATIONS_LIMIT * 4,
            EXECUTION_TIMEOUT_MAX,
        ];
        for span in spans {
            let stated = durable_invocation_mode_refusal(
                Some(&durable_for(Some(span))),
                SYNCHRONOUS_INVOCATION_TYPE,
            );
            assert_eq!(
                stated.as_deref(),
                Some(DURABLE_SYNCHRONOUS_EXECUTION_TIMEOUT_MESSAGE),
                "case an execution timeout of {span} seconds: expected the one fixed sentence, \
                 got {stated:?}"
            );
            assert!(
                stated
                    .as_deref()
                    .is_some_and(|sentence| !sentence.contains(&span.to_string())),
                "case an execution timeout of {span} seconds: the sentence quotes no span, got \
                 {stated:?}"
            );
        }
    }
}
