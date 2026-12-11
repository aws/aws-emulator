// SPDX-License-Identifier: CC0-1.0

//! The RESULT a recommendation job carries once it has run: what `GetRecommendation` reports
//! under `recommendationResult`.
//!
//! WHEN A JOB HAS ONE. A recommendation is the OUTPUT of the run, so a job reports a result
//! exactly once it has run to its end ([`RecommendationRecord::result_as_of`], read off the
//! same clock the job's status is): a `PENDING` or `IN_PROGRESS` job has produced nothing yet
//! and reports no result at all. Nothing is written by reporting one — the result is a
//! projection of the configuration the start stored, so two reads of one job report the same
//! result.
//!
//! WHAT IT CARRIES. NO LANGUAGE MODEL RUNS IN THIS EMULATOR, and nothing here pretends
//! otherwise: the optimized text is [`RECOMMENDATION_WITHOUT_A_MODEL`], which says in so many
//! words that nothing was generated, and the `explanation` beside it — "an explanation of why
//! the recommendation was generated and what patterns were identified in the agent traces"
//! (`smithy_query(query="shape", shape="SystemPromptRecommendationResult")`) — states the
//! same thing and then the facts about the job that was actually served: what it was asked to
//! optimize and the agent traces it was pointed at. It is never the caller's own text answered
//! back as if it had been optimized, and never a value derived from that text, so a client
//! reading a result can always tell that no inference happened. This is the stance the
//! Bedrock Runtime emulator's generation stage takes for the same reason.
//!
//! The system prompt and the tool descriptions a job optimizes are `@sensitive`, so no part of
//! either appears in a result: the explanation names where the text came from, not what it
//! said.
//!
//! WHAT IS DELIBERATELY ABSENT. `configurationBundle`, which carries "the configuration bundle
//! containing the recommended system prompt, if the input was sourced from a configuration
//! bundle": a bundle version containing the recommendation is a resource of the AgentCore
//! CONTROL plane, this run publishes none, and a reference to a version that does not exist is
//! worse than no reference at all. `errorCode` / `errorMessage` are absent too, because
//! nothing failed.

use std::time::SystemTime;

use crate::ops::types::{
    AgentTracesConfig, RecommendationConfig, RecommendationResult, SystemPromptConfig,
    SystemPromptRecommendationResult, ToolDescriptionOutput, ToolDescriptionRecommendationResult,
    ToolDescriptionSource,
};

use super::{RecommendationRecord, RECOMMENDATION_STATUS_COMPLETED};

/// The optimized text a finished recommendation carries in this emulator: a notice that no
/// model ran, in place of the text a model would have written.
///
/// Held well inside both members it is reported under (`SystemPromptText` is
/// `@length(1..20000)` and `ToolDescriptionText` the same, source: smithy_query
/// query="shape" shape="SystemPromptRecommendationResult,ToolDescriptionOutput").
pub const RECOMMENDATION_WITHOUT_A_MODEL: &str =
    "No language model runs in this emulator, so no optimized text was generated for this \
     recommendation.";

/// The longest `explanation` a result may carry: `RecommendationExplanation` is
/// `@length(max 4096)` (source: smithy_query query="shape"
/// shape="SystemPromptRecommendationResult"). The ARNs a job's trace source names are the
/// parts of the sentence whose length a request chooses, so the explanation is held to this
/// bound rather than reported past it.
pub const MAX_RECOMMENDATION_EXPLANATION: usize = 4096;

impl RecommendationRecord {
    /// The result this job has produced as of `now`, or `None` while it is still running.
    ///
    /// A recommendation is what the run produces, so it is reported from the moment the clock
    /// has carried the job to its end ([`RecommendationRecord::status_as_of`]) and not before.
    pub fn result_as_of(&self, now: SystemTime) -> Option<RecommendationResult> {
        if self.status_as_of(now) != RECOMMENDATION_STATUS_COMPLETED {
            return None;
        }
        Some(recommendation_result(self))
    }
}

/// The result a finished `record` carries, one variant of `RecommendationResult` per shape of
/// job: the stored configuration decides which, so a job that optimizes tool descriptions
/// never reports a system-prompt result.
#[must_use]
pub fn recommendation_result(record: &RecommendationRecord) -> RecommendationResult {
    match &record.recommendation_config {
        RecommendationConfig::systemPromptRecommendationConfig(config) => {
            RecommendationResult::systemPromptRecommendationResult(
                SystemPromptRecommendationResult {
                    recommended_system_prompt: Some(RECOMMENDATION_WITHOUT_A_MODEL.to_string()),
                    configuration_bundle: None,
                    explanation: Some(explanation(
                        &format!("the system prompt {}", prompt_source(&config.system_prompt)),
                        &config.agent_traces,
                    )),
                    error_code: None,
                    error_message: None,
                },
            )
        }
        RecommendationConfig::toolDescriptionRecommendationConfig(config) => {
            // One result per tool the job was given, named as the job names it: a caller
            // reads the recommendation of a tool by that name.
            let tools = tool_names(&config.tool_description)
                .into_iter()
                .map(|tool_name| ToolDescriptionOutput {
                    recommended_tool_description: Some(RECOMMENDATION_WITHOUT_A_MODEL.to_string()),
                    explanation: Some(explanation(
                        &format!("the description of tool {tool_name}"),
                        &config.agent_traces,
                    )),
                    tool_name,
                })
                .collect();
            RecommendationResult::toolDescriptionRecommendationResult(
                ToolDescriptionRecommendationResult {
                    tools: Some(tools),
                    configuration_bundle: None,
                    error_code: None,
                    error_message: None,
                },
            )
        }
    }
}

/// Why this recommendation says what it says: that no model ran, what the job was asked to
/// optimize (`subject`) and the agent traces it was pointed at.
fn explanation(subject: &str, traces: &AgentTracesConfig) -> String {
    let sentence = format!(
        "{RECOMMENDATION_WITHOUT_A_MODEL} The job read {subject} and was pointed at {}.",
        traces_read(traces)
    );
    if sentence.chars().count() <= MAX_RECOMMENDATION_EXPLANATION {
        return sentence;
    }
    sentence
        .chars()
        .take(MAX_RECOMMENDATION_EXPLANATION)
        .collect()
}

/// Where the thing to optimize came from, as the stored configuration names it. The prompt
/// text itself is `@sensitive` and is not part of the answer.
fn prompt_source(system_prompt: &SystemPromptConfig) -> String {
    match system_prompt {
        SystemPromptConfig::Text(_) => "given as inline text".to_string(),
        SystemPromptConfig::configurationBundle(bundle) => format!(
            "at {} of version {} of configuration bundle {}",
            bundle.system_prompt_json_path, bundle.version_id, bundle.bundle_arn
        ),
    }
}

/// The tools a tool-description job was given, in the order it was given them.
fn tool_names(source: &ToolDescriptionSource) -> Vec<String> {
    match source {
        ToolDescriptionSource::toolDescriptionText(inline) => inline
            .tools
            .iter()
            .map(|tool| tool.tool_name.clone())
            .collect(),
        ToolDescriptionSource::configurationBundle(bundle) => bundle
            .tools
            .iter()
            .map(|entry| entry.tool_name.clone())
            .collect(),
    }
}

/// The agent traces the job was pointed at, as the stored configuration names them: how many
/// spans a caller supplied inline, or the resource the traces were to be read from.
fn traces_read(traces: &AgentTracesConfig) -> String {
    match traces {
        AgentTracesConfig::sessionSpans(spans) => match spans.len() {
            1 => "1 session span supplied inline".to_string(),
            count => format!("{count} session spans supplied inline"),
        },
        AgentTracesConfig::cloudwatchLogs(config) => format!(
            "the agent traces of {} in CloudWatch log groups {}",
            config.service_names.join(", "),
            config.log_group_arns.join(", ")
        ),
        AgentTracesConfig::batchEvaluation(config) => format!(
            "the agent traces of batch evaluation {}",
            config.batch_evaluation_arn
        ),
        AgentTracesConfig::onlineEvaluation(config) => format!(
            "the agent traces of online evaluation configuration {}",
            config.online_evaluation_config_arn
        ),
    }
}
