// SPDX-License-Identifier: CC0-1.0

//! What a HOSTED run is, and what a request to START one is judged by.
//!
//! It lives beside the run record for the same reason the rules a REPORT is judged by
//! ([`super::experiment_run_report`]) do: every one of these is a reading of the experiment the
//! run would belong to — the kind of target the experiment fixes, the runs it already holds and
//! the one a control may name — rather than a property of a single request.
//!
//! "Whether the run is reported by the caller's code or hosted by the service"
//! (`ExperimentRunDetails$source`) is the one difference that matters here: a hosted run is run
//! by the SERVICE, "with an Amazon Bedrock AgentCore batch evaluation"
//! (`StartExperimentRun`), so it can only be started against a target the service can reach by
//! itself — which is what the first rule below states.

use crate::ops::types::{
    ControlSource, ExperimentTarget, StartExperimentRunInput, TargetConfig, TargetDefinition,
};

use super::StoredExperiment;

/// `ExperimentRunSource`'s value for a run the service runs itself, against the experiment's
/// target, rather than one a producer reports results into.
pub const RUN_SOURCE_HOSTED: &str = "HOSTED";

/// The prefix every run id the SERVICE mints carries — `ExperimentRunId`'s model doc: "For a
/// hosted run, the service generates the ID: \"run-\" followed by 26 characters", and a
/// caller-chosen id "cannot start with \"run-\", which is reserved for service-generated IDs".
pub const HOSTED_RUN_ID_PREFIX: &str = "run-";

/// How many characters follow [`HOSTED_RUN_ID_PREFIX`] in a service-generated run id: the 26
/// that doc fixes.
pub const HOSTED_RUN_ID_SUFFIX_LENGTH: usize = 26;

/// `TargetConfig`'s and `TargetDefinition`'s member for an Amazon Bedrock AgentCore runtime —
/// "An AgentCore Runtime, identified by its ARN".
pub const TARGET_AGENT_CORE_RUNTIME: &str = "agentCoreRuntime";

/// Their member for a service reached over HTTPS — "A service reached over HTTPS, identified by
/// its base URL".
pub const TARGET_HTTPS_ENDPOINT: &str = "httpsEndpoint";

/// Their member for any other target — "Any other target, such as a prompt, a model, or a
/// script. Reported runs only".
pub const TARGET_CUSTOM: &str = "custom";

/// The dataset version an AgentCore dataset carries while it is still being edited, which a
/// hosted run may not test: `ExperimentRunDataset$version` — "For AGENTCORE datasets, a
/// published version number. Required for hosted runs (FIELD_REQUIRED without it), and DRAFT is
/// rejected."
pub const DRAFT_DATASET_VERSION: &str = "DRAFT";

/// The whole text a start whose `dataset` carries no version carries.
///
/// `StartExperimentRunInput$dataset`: "The dataset to run, with source AGENTCORE, an id and a
/// published version. Fails with FIELD_REQUIRED without a version". FIXED text: the error code
/// the model names, the member that was absent, and what needs it; nothing of the request
/// appears in it, so every such refusal reads the same way.
pub const DATASET_VERSION_REQUIRED: &str =
    "FIELD_REQUIRED: dataset.version is required for a hosted run";

/// The whole text a start whose `dataset.version` is the draft version carries.
///
/// The requirement is the rest of that same sentence — "and the version cannot be DRAFT" — so
/// the refusal states the member and the requirement every value of it has to satisfy, the way
/// this service's other member-level refusals do.
pub const DATASET_VERSION_NOT_PUBLISHED: &str =
    "dataset.version cannot be DRAFT: a hosted run tests a published version of the dataset";

/// The whole text a start whose rule needs a control, made without one, carries.
///
/// `StartExperimentRunInput$control`: "Required by rules that use vsControl or paired metrics
/// (RULE_CONTROL_REQUIRED)." FIXED text: the error code the model names, the member that was
/// absent, and the rules that need it.
pub const RULE_CONTROL_REQUIRED: &str = "RULE_CONTROL_REQUIRED: control is required by a rule \
     whose gates use vsControl bounds or paired metrics";

/// The member of `TargetConfig` a run's target is given under.
///
/// The union names exactly one kind of target, and that member's NAME is how the API itself
/// names the kind — which is what a refusal that states the kind has to say.
#[must_use]
pub fn target_config_member(target: &TargetConfig) -> &'static str {
    match target {
        TargetConfig::agentCoreRuntime(_) => TARGET_AGENT_CORE_RUNTIME,
        TargetConfig::httpsEndpoint(_) => TARGET_HTTPS_ENDPOINT,
        TargetConfig::Custom(_) => TARGET_CUSTOM,
    }
}

/// The member of `TargetDefinition` an experiment's own target is defined under.
///
/// `TargetConfig` and `TargetDefinition` name the same three kinds of target
/// ([`super::target_config_of`]), under the same member names, so the two readings are
/// comparable — which is what decides whether a run tests the target its experiment declares.
#[must_use]
pub fn target_definition_member(target: &ExperimentTarget) -> &'static str {
    match &target.definition {
        TargetDefinition::agentCoreRuntime(_) => TARGET_AGENT_CORE_RUNTIME,
        TargetDefinition::httpsEndpoint(_) => TARGET_HTTPS_ENDPOINT,
        TargetDefinition::Custom(_) => TARGET_CUSTOM,
    }
}

/// Whether a run's target is the same KIND of target as the experiment's own.
#[must_use]
pub fn same_target_kind(run_target: &TargetConfig, target: &ExperimentTarget) -> bool {
    target_config_member(run_target) == target_definition_member(target)
}

/// `ExperimentRunSummary$targetVersion` — "The version of the run's target", as the run's own
/// target configuration declares it, whichever kind of target that is.
#[must_use]
pub fn target_version(target: &TargetConfig) -> Option<String> {
    match target {
        TargetConfig::agentCoreRuntime(runtime) => runtime.version.clone(),
        TargetConfig::httpsEndpoint(endpoint) => endpoint.version.clone(),
        TargetConfig::Custom(custom) => custom.version.clone(),
    }
}

/// The message a hosted run asked for against an experiment the service cannot run itself
/// carries: the kind of target a hosted run needs, then the kind the experiment under test
/// actually declares — the only variable, read off the stored experiment.
///
/// `StartExperimentRunInput$target`: "Hosted runs support only agentCoreRuntime", and
/// `TargetDefinition$custom` is "Reported runs only" — the service drives a hosted run's cases
/// against the target itself, which it can do only for the one kind of target it reaches on the
/// caller's behalf.
#[must_use]
pub fn hosted_target_unsupported_message(target_member: &str) -> String {
    format!(
        "HOSTED_TARGET_UNSUPPORTED: hosted runs need an experiment whose target is \
         {TARGET_AGENT_CORE_RUNTIME}, not {target_member}"
    )
}

/// The message a target of another kind than the experiment's own carries: the member it was
/// given under — the only variable — and the requirement that member has to satisfy.
///
/// `ControlSource$target`: "Must be the same kind as the experiment's target
/// (TARGET_MISMATCH)", which is the requirement every target a run names has to meet: a run
/// tests "The version of the experiment's target" (`StartExperimentRunInput$target`), so a
/// target of another kind is not a version of it.
#[must_use]
pub fn target_mismatch_message(member: &str) -> String {
    format!(
        "TARGET_MISMATCH: {member} must be the same kind of target as the experiment's own \
         target"
    )
}

/// Why `input` may not start a hosted run of `experiment`, or `None` when it may.
///
/// The rules the model states for a hosted run, each applied wherever it holds rather than to
/// one call: the kind of target the service can run itself, the requirement that a target named
/// by the run is a version of the experiment's own, the published dataset version a hosted run
/// tests, the evaluators the run's rule may name, and the control such a run may be compared
/// with. The kind of target comes first, because an experiment the service cannot run at all
/// has nothing for the rest of the request to be judged against.
#[must_use]
pub fn hosted_run_rejection(
    input: &StartExperimentRunInput,
    experiment: &StoredExperiment,
) -> Option<String> {
    let experiment_target = target_definition_member(&experiment.target);
    if experiment_target != TARGET_AGENT_CORE_RUNTIME {
        return Some(hosted_target_unsupported_message(experiment_target));
    }
    if !same_target_kind(&input.target, &experiment.target) {
        return Some(target_mismatch_message("target"));
    }
    match input.dataset.version.as_deref() {
        None => return Some(DATASET_VERSION_REQUIRED.to_string()),
        Some(DRAFT_DATASET_VERSION) => {
            return Some(DATASET_VERSION_NOT_PUBLISHED.to_string())
        }
        Some(_) => {}
    }
    // "The run's rule can reference only these evaluators"
    // (`StartExperimentRunInput$evaluators`): the same requirement the creating call of a
    // reported run is judged by, checked here against the evaluators this start declares.
    if let Some(rule) = &input.rule {
        if let Some(reason) = super::experiment_run_report::rule_evaluator_rejection(
            rule,
            &input.evaluators,
            "rule",
        ) {
            return Some(reason);
        }
    }
    match &input.control {
        // "A version of the experiment's target to run alongside the run as a live control.
        // Hosted runs only. Must be the same kind as the experiment's target (TARGET_MISMATCH)."
        Some(ControlSource::Target(control_target)) => {
            if !same_target_kind(control_target, &experiment.target) {
                return Some(target_mismatch_message("control.target"));
            }
        }
        // "The ID of an earlier run of this experiment": an id the experiment holds no run
        // under names none to compare with, which is the same miss the reported path reports.
        Some(ControlSource::runId(control_run_id)) => {
            if !experiment.runs.contains_key(control_run_id) {
                return Some(super::control_run_not_found_message(control_run_id));
            }
        }
        Some(ControlSource::latestPassed(_)) => {}
        None => {
            if input
                .rule
                .as_ref()
                .is_some_and(|rule| rule.gates.iter().any(super::gate_needs_control))
            {
                return Some(RULE_CONTROL_REQUIRED.to_string());
            }
        }
    }
    None
}

/// A fresh run id for a run the SERVICE starts.
///
/// `ExperimentRunId`: "For a hosted run, the service generates the ID: \"run-\" followed by 26
/// characters", drawn — like every other 26-character identifier this backend mints
/// ([`super::mint_experiment_id`]) — from the base-32 rendering of a fresh v4 UUID's bits,
/// left-padded to that fixed width. The id is "never reused", which 128 bits of randomness is
/// what carries.
#[must_use]
pub fn mint_hosted_run_id() -> String {
    let encoded = super::experiment::base32_upper(super::fresh_uuid_bits());
    format!("{HOSTED_RUN_ID_PREFIX}{encoded:0>HOSTED_RUN_ID_SUFFIX_LENGTH$}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{AgentCoreRuntimeTarget, CustomTarget, HttpsEndpointTarget};

    /// Every kind of target is named by the member the API declares it under, on both unions,
    /// and the two readings agree — which is what the kind comparison is taken over.
    #[test]
    fn each_target_kind_is_named_by_its_own_member() {
        for (case, config, definition) in [
            (
                TARGET_AGENT_CORE_RUNTIME,
                TargetConfig::agentCoreRuntime(AgentCoreRuntimeTarget::default()),
                TargetDefinition::agentCoreRuntime(Default::default()),
            ),
            (
                TARGET_HTTPS_ENDPOINT,
                TargetConfig::httpsEndpoint(HttpsEndpointTarget::default()),
                TargetDefinition::httpsEndpoint(Default::default()),
            ),
            (
                TARGET_CUSTOM,
                TargetConfig::Custom(CustomTarget::default()),
                TargetDefinition::Custom(Default::default()),
            ),
        ] {
            let target = ExperimentTarget {
                name: None,
                service_name: "answers".to_string(),
                environment: "prod".to_string(),
                definition,
            };
            let read = target_config_member(&config);
            assert_eq!(
                read, case,
                "case {case:?}: expected the config member {case:?}, got {read:?}"
            );
            let declared = target_definition_member(&target);
            assert_eq!(
                declared, case,
                "case {case:?}: expected the definition member {case:?}, got {declared:?}"
            );
            assert!(
                same_target_kind(&config, &target),
                "case {case:?}: expected {case:?} to be the experiment's own kind of target"
            );
        }
    }

    /// A minted run id is the form the model fixes: the reserved prefix and exactly 26
    /// characters after it, drawn from the class a run id admits.
    #[test]
    fn a_minted_run_id_has_the_service_generated_form() {
        for attempt in 0..16 {
            let minted = mint_hosted_run_id();
            let suffix = minted
                .strip_prefix(HOSTED_RUN_ID_PREFIX)
                .unwrap_or_else(|| panic!("case {attempt}: {minted:?} has no reserved prefix"));
            assert_eq!(
                suffix.chars().count(),
                HOSTED_RUN_ID_SUFFIX_LENGTH,
                "case {attempt}: expected {HOSTED_RUN_ID_SUFFIX_LENGTH} characters after the \
                 prefix, got {minted:?}"
            );
            assert!(
                suffix
                    .chars()
                    .all(|held| held.is_ascii_digit() || held.is_ascii_uppercase()),
                "case {attempt}: expected digits and uppercase letters, got {minted:?}"
            );
        }
    }
}
