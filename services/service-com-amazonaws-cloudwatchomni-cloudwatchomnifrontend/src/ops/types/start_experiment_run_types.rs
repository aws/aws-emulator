// SPDX-License-Identifier: CC0-1.0

//! Type definitions reached only by the `start_experiment_run` operation.
//!
//! The run the operation answers with — `ExperimentRunDetails` — and every shape a run is
//! defined from (`TargetConfig`, `ExperimentRunDataset`, `ExperimentEvaluator`,
//! `ExperimentRule`, `ControlSource`) are reached by every run operation, so they live in
//! `experiment_run_types`. Only this operation's own input and output are declared here.
#![allow(unused_imports)]

use super::*;

smithy_macros::smithy_model!("smithy-model/com-amazonaws-cloudwatchomni-cloudwatchomnifrontend.json");

#[smithy_macros::smithy(shape = "com.amazonaws.cloudwatchomni#StartExperimentRunInput")]
#[derive(Debug, Clone)]
pub struct StartExperimentRunInput {
    pub experiment_id: String,
    pub client_token: Option<String>,
    pub rule: Option<ExperimentRule>,
    pub evaluators: Vec<ExperimentEvaluator>,
    pub target: TargetConfig,
    pub dataset: ExperimentRunDataset,
    pub control: Option<ControlSource>,
    pub metadata: Option<std::collections::HashMap<String, String>>,
    pub description: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.cloudwatchomni#StartExperimentRunOutput")]
#[derive(Debug, Clone)]
pub struct StartExperimentRunOutput {
    pub run: ExperimentRunDetails,
}
