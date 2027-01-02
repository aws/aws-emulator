// SPDX-License-Identifier: CC0-1.0

//! The scaling configuration of one qualifier of a Lambda Managed Instances function: the
//! bounds in effect for it, and the bounds a `PutFunctionScalingConfig` call has asked for
//! and the clock has not yet brought into force.

use super::*;

/// How long after a `PutFunctionScalingConfig` the bounds it asked for become the ones in
/// effect.
///
/// An EMULATOR-CHOSEN span, like [`ACTIVATION_DELAY`]: AWS publishes no duration for it,
/// only the distinction the model's own two members draw between the configuration that
/// was requested and the one "that is currently applied to the function", which
/// "represents the actual scaling settings in effect". It is never zero, so a caller that
/// reads the configuration straight after setting it still sees bounds that are requested
/// and not yet applied.
pub const FUNCTION_SCALING_APPLY_DELAY: Duration = Duration::from_millis(500);

/// The minimum number of execution environments the service itself keeps a Lambda
/// Managed Instances function's qualifier at while nothing else has been asked for.
///
/// Scaling such a function is the SERVICE's job from the moment the function exists —
/// `PutFunctionScalingConfig` only "defines the minimum and maximum number of execution
/// environments that CAN be provisioned" on top of that — so a qualifier nobody has
/// configured already has a configuration in effect, and this floor is it. It sits inside
/// the model's `FunctionScalingConfigExecutionEnvironments` range (`0..15000`), and no
/// maximum goes with it, because nothing caps the function until a caller asks for a cap.
pub const DEFAULT_MIN_EXECUTION_ENVIRONMENTS: i32 = 3;

/// The refusal every function-scaling operation answers for a qualifier whose
/// configuration names no capacity provider.
///
/// Both operations are documented for a Lambda Managed Instances function — one that runs
/// on a capacity provider — so a function that runs on none is outside the surface they
/// serve: the call is refused rather than answered for, which is what lets a client tell
/// "this is not a Managed Instances function" from "this function has no scaling bounds".
/// The sentence names nothing of the request: the caller already names the function it
/// asked about.
pub const NO_CAPACITY_PROVIDER_MESSAGE: &str =
    "The function provided by the arn does not contain a capacity provider configuration";

/// The scaling configuration a Managed Instances function's qualifier carries until a
/// `PutFunctionScalingConfig` call stores one of its own: the service-managed floor of
/// [`DEFAULT_MIN_EXECUTION_ENVIRONMENTS`] environments, with no maximum.
#[must_use]
pub fn service_managed_function_scaling_config() -> FunctionScalingConfig {
    FunctionScalingConfig {
        min_execution_environments: Some(DEFAULT_MIN_EXECUTION_ENVIRONMENTS),
        max_execution_environments: None,
    }
}

/// The scaling configuration of one qualifier of a function: the execution-environment
/// bounds a `PutFunctionScalingConfig` call asked for, and the bounds in effect.
///
/// Held per qualifier on [`FunctionRecord::function_scaling_configs`], because the
/// operation takes a `Qualifier` to say which version or published view of the function
/// it sets the configuration for, so each of them holds its own.
///
/// Applying the bounds is owed by the CLOCK rather than by anybody calling: the record
/// stores the instant the requested bounds become the applied ones and
/// [`Self::materialize`] brings it up to whatever the clock has already made due.
#[derive(Debug, Clone, Default)]
pub struct FunctionScalingConfigRecord {
    /// "The scaling configuration to apply to the function", exactly as the most recent
    /// call stated it, while that call's bounds are still OUTSTANDING: a later call
    /// REPLACES it, because the operation sets the configuration rather than adding to one,
    /// and the clock CONSUMES it by bringing it into force ([`Self::materialize`]), because
    /// bounds that are in effect are no longer bounds that were asked for and not reached.
    pub requested: Option<FunctionScalingConfig>,
    /// The configuration in effect, absent while the service-managed one still is
    /// ([`service_managed_function_scaling_config`]): a qualifier is scaled by the service
    /// from the moment it exists, so what a request replaces is that configuration and not
    /// nothing at all, and nothing here reports bounds a caller asked for as in effect before
    /// the clock owes them.
    pub applied: Option<FunctionScalingConfig>,
    /// When [`Self::requested`] becomes the applied configuration, while it is still
    /// being applied; see [`FUNCTION_SCALING_APPLY_DELAY`].
    pub applied_due: Option<SystemTime>,
}

impl FunctionScalingConfigRecord {
    /// Record that `requested` was asked for at `now`: it replaces whatever the previous
    /// call asked for, the bounds in effect are unchanged until the clock makes the new
    /// ones due, and that instant is stored rather than waited for.
    pub fn request(&mut self, requested: FunctionScalingConfig, now: SystemTime) {
        self.requested = Some(requested);
        self.applied_due = Some(now + FUNCTION_SCALING_APPLY_DELAY);
    }

    /// Bring this record up to whatever the clock has already made due: bounds whose
    /// application instant has passed are the ones in effect, and would have been in
    /// effect at that same instant even if nobody had called.
    ///
    /// Coming into force CONSUMES the request: the bounds move out of the requested
    /// configuration and into the applied one, so nothing is left outstanding once the
    /// change has landed.
    pub fn materialize(&mut self, now: SystemTime) {
        if self.applied_due.is_some_and(|due| now >= due) {
            if let Some(requested) = self.requested.take() {
                self.applied = Some(requested);
            }
            self.applied_due = None;
        }
    }

    /// What a reader of one configuration reports, built entirely out of what is stored;
    /// `function_arn` is the ARN of the qualifier the configuration was set on.
    ///
    /// "The scaling configuration that is currently applied to the function", which
    /// "represents the actual scaling settings in effect", is reported at every instant: the
    /// service-managed bounds until the clock has applied a request, the requested ones from
    /// then on. "The scaling configuration that was requested for the function" reports a
    /// change that is still OUTSTANDING, so it is reported only while one is — a request the
    /// clock has brought into force is reported by the applied configuration alone, and a
    /// reader sees the member not at all once the qualifier has settled.
    ///
    /// Read it only after [`Self::materialize`], so bounds the clock has already applied
    /// are reported as in effect and not only as asked for.
    #[must_use]
    pub fn reported(&self, function_arn: String) -> GetFunctionScalingConfigOutput {
        GetFunctionScalingConfigOutput {
            function_arn: Some(function_arn),
            applied_function_scaling_config: Some(
                self.applied
                    .clone()
                    .unwrap_or_else(service_managed_function_scaling_config),
            ),
            requested_function_scaling_config: self.requested.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    use super::{
        service_managed_function_scaling_config, FunctionScalingConfigRecord,
        FUNCTION_SCALING_APPLY_DELAY,
    };
    use crate::ops::types::FunctionScalingConfig;

    /// The ARN a report is built against; nothing in these rows turns on it.
    const ARN: &str = "arn:aws:lambda:us-east-1:000000000000:function:scaled:1";

    /// The bounds one request asks for, as the pair of members `FunctionScalingConfig` carries.
    fn bounds(minimum: Option<i32>, maximum: Option<i32>) -> FunctionScalingConfig {
        FunctionScalingConfig {
            min_execution_environments: minimum,
            max_execution_environments: maximum,
        }
    }

    /// One reported configuration as the pair of bounds it carries, so a row compares the values
    /// rather than the generated shape.
    fn carried(config: Option<&FunctionScalingConfig>) -> Option<(Option<i32>, Option<i32>)> {
        config.map(|config| {
            (
                config.min_execution_environments,
                config.max_execution_environments,
            )
        })
    }

    /// RULE: `RequestedFunctionScalingConfig` reports a scaling change that is OUTSTANDING, so
    /// a record carries it from the instant a request is stored until the clock brings those
    /// bounds into force, and not afterwards; `AppliedFunctionScalingConfig` reports the bounds
    /// in force at every instant — the service-managed ones until a request has landed.
    ///
    /// The rows differ along what the rule generalises over: the bounds the request asks for
    /// (the published floor and ceiling of the modelled `0..15000` range, values between, equal
    /// bounds, one bound alone and neither).
    #[test]
    fn the_requested_configuration_is_reported_only_while_the_request_is_outstanding() {
        // (case, the minimum the request asks for, the maximum it asks for)
        let rows: &[(&str, Option<i32>, Option<i32>)] = &[
            ("the published bounds of the range", Some(0), Some(15_000)),
            ("values between the bounds", Some(2), Some(40)),
            ("equal bounds", Some(7), Some(7)),
            ("the minimum alone", Some(5), None),
            ("the maximum alone", None, Some(9)),
            ("neither bound", None, None),
        ];
        let managed = carried(Some(&service_managed_function_scaling_config()));
        for (case, minimum, maximum) in rows.iter().copied() {
            let asked_for = Some((minimum, maximum));
            let mut record = FunctionScalingConfigRecord::default();

            // Nothing asked for: the service's own bounds are in force and nothing is
            // outstanding.
            let fresh = record.reported(ARN.to_string());
            let reported = carried(fresh.requested_function_scaling_config.as_ref());
            assert_eq!(
                reported, None,
                "case {case:?}: a record nobody has configured must report no requested \
                 configuration, got {reported:?}"
            );
            let in_force = carried(fresh.applied_function_scaling_config.as_ref());
            assert_eq!(
                in_force, managed,
                "case {case:?}: expected the service-managed bounds {managed:?} in force, got \
                 {in_force:?}"
            );

            // Asked for, not yet due: the request is what is outstanding, and the bounds in
            // force have not moved.
            let now = SystemTime::now();
            record.request(bounds(minimum, maximum), now);
            record.materialize(now);
            let outstanding = record.reported(ARN.to_string());
            let reported = carried(outstanding.requested_function_scaling_config.as_ref());
            assert_eq!(
                reported, asked_for,
                "case {case:?}: an outstanding request {asked_for:?} must be reported, got \
                 {reported:?}"
            );
            let in_force = carried(outstanding.applied_function_scaling_config.as_ref());
            assert_eq!(
                in_force, managed,
                "case {case:?}: bounds that are not in force yet must not be applied, got \
                 {in_force:?}"
            );

            // Due: the clock consumes the request, so the bounds are in force and nothing is
            // outstanding any more — however often the record is read afterwards.
            record.materialize(now + FUNCTION_SCALING_APPLY_DELAY + Duration::from_millis(1));
            for reading in 1..=2 {
                let applied = record.reported(ARN.to_string());
                let reported = carried(applied.requested_function_scaling_config.as_ref());
                assert_eq!(
                    reported, None,
                    "case {case:?}, reading {reading}: an applied request is no longer \
                     outstanding, got {reported:?}"
                );
                let in_force = carried(applied.applied_function_scaling_config.as_ref());
                assert_eq!(
                    in_force, asked_for,
                    "case {case:?}, reading {reading}: expected the asked-for bounds \
                     {asked_for:?} in force, got {in_force:?}"
                );
            }
        }
    }
}
