// SPDX-License-Identifier: CC0-1.0

//! What the v2 metric endpoint REPORTS: the vocabulary one request may narrow, aggregate and
//! measure by, the window it may ask about, the intervals its results are cut into, and the
//! value each metric carries as far as the records an instance holds account for it.
//!
//! One concern, so one file, re-exported so a handler reaches it through `crate::state` like
//! everything else here. The rules a metric request's own `Filters` and `Groupings` members are
//! held to — the key it may not repeat, and how many dimensions it may aggregate by — stay in
//! [`super::metric_requests`], shared with the endpoints beside it; the contacts every report is
//! counted off stay in [`super::historical_metrics`], which is where the v1 report reads them.
//!
//! Seven rules make it up:
//!
//! * THE VOCABULARY ([`FILTER_KEYS`], [`AUTHORIZING_FILTER_KEYS`], [`GROUPING_KEYS`],
//!   [`METRIC_NAMES`]). Each of the four is the set this operation's own input member publishes,
//!   and a request naming anything outside one of them is refused rather than answered with a
//!   report of nothing.
//! * THE SCOPE ([`filter_scope_refusal`]). A request has to name at least one of the filter keys
//!   its own member publishes as the ones that authorize it, may carry at most
//!   [`FILTER_VALUES_MAXIMUM`] filter values across all of its keys, and every key it carries has
//!   to name values to narrow by.
//! * THE WINDOW ([`metric_window`]). The end follows the start and is no later than the call, the
//!   range is no longer than the interval period asked for admits, and the start reaches back no
//!   further than the history this endpoint keeps.
//! * THE INSTANTS ([`ReportTimes`]). A request names either the window or the instants to report
//!   the value AT, never both, and each instant is no later than the call, reaches back no further
//!   than [`SNAPSHOT_REACH`] and is counted once.
//! * THE INTERVALS ([`ReportInterval`]). The results of a window are cut into one row per interval
//!   period the request asked for, stepping from the start of the window, and into the one row of
//!   the whole window for the period this endpoint applies by default.
//! * THE DIMENSIONS ([`InstanceRecord::metric_v2_page`]). One result per combination of dimension
//!   values the CONTACTS of an interval carry for the request's groupings, narrowed by its
//!   filters: a result stands for metric DATA rather than for a resource, so a request about
//!   resources that saw no contact reports an empty result list rather than a row of zeroes per
//!   resource.
//! * THE VALUES ([`Basis`]). What this service records about a contact is that it arrived and
//!   that it was disconnected, so the metrics counting arrivals, disconnections, their waiting
//!   time and the contacts observed in a queue at one instant carry those counts; every metric
//!   that measures what an AGENT did with a contact has no record to count and is zero, and a
//!   ratio whose denominator is zero carries no value at all, which is what this operation
//!   documents for a calculation it cannot perform.
//!
//! Every value is derived from what is already stored, so answering this report changes nothing a
//! later caller sees.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::{Duration, SystemTime};

use sha2::{Digest, Sha256};

use crate::ops::types::{
    FilterV2, InvalidParameterException, InvalidRequestException, IntervalDetails, MetricDataV2,
    MetricInterval, MetricResultV2, MetricV2, ResourceNotFoundException,
};

use super::historical_metrics::ContactFacts;
use super::{InstanceRecord, MetricRequestRefusal, MetricWindow};

/// The filter keys this operation publishes as valid for a request of its own
/// (`smithy_query(query="doc",shape="GetMetricDataV2Request",member="Filters")` -> "The following
/// are valid filter keys for a `GetMetricDataV2` request"), in the order it lists them.
///
/// The member itself targets an unconstrained string (`ResourceArnOrId`), so this published set is
/// the whole rule for which keys a request may narrow by. Of them, this service holds a record for
/// the three a CONTACT of it carries ([`QUEUE_KEY`], [`CHANNEL_KEY`], [`SUBTYPE_KEY`]); the rest
/// name dimensions no record here carries, so a request narrowing by one of those is answered with
/// an empty report rather than refused.
pub const FILTER_KEYS: &[&str] = &[
    "AGENT",
    "AI_AGENT",
    "AI_AGENT_ID",
    "AI_AGENT_NAME",
    "AI_AGENT_NAME_VERSION",
    "AI_AGENT_TYPE",
    "AI_PROMPT",
    "AI_PROMPT_ID",
    "AI_PROMPT_NAME",
    "AI_PROMPT_TYPE",
    "AI_TOOL_ID",
    "AI_TOOL_NAME",
    "AI_TOOL_TYPE",
    "AI_USE_CASE",
    "AGENT_HIERARCHY_LEVEL_ONE",
    "AGENT_HIERARCHY_LEVEL_TWO",
    "AGENT_HIERARCHY_LEVEL_THREE",
    "AGENT_HIERARCHY_LEVEL_FOUR",
    "AGENT_HIERARCHY_LEVEL_FIVE",
    "ANSWERING_MACHINE_DETECTION_STATUS",
    "BOT_ALIAS",
    "BOT_ID",
    "BOT_INTENT_NAME",
    "BOT_LOCALE",
    "BOT_VERSION",
    "BROWSER_NAME",
    "CAMPAIGN",
    "CAMPAIGN_DELIVERY_EVENT_TYPE",
    "CAMPAIGN_EXCLUDED_EVENT_TYPE",
    "CASE_STATUS",
    "CASE_TEMPLATE_ARN",
    "CHANNEL",
    "contact/segmentAttributes/connect:Subtype",
    "contact/segmentAttributes/connect:ValidationTestType",
    "DEVICE_MODEL",
    "DEVICE_TYPE",
    "DISCONNECT_REASON",
    "EVALUATION_FORM",
    "EVALUATION_QUESTION",
    "EVALUATION_SECTION",
    "EVALUATION_SOURCE",
    "EVALUATOR_ID",
    "FEATURE",
    "FLOW_ACTION_ID",
    "FLOW_TYPE",
    "FLOWS_MODULE_RESOURCE_ID",
    "FLOWS_NEXT_RESOURCE_ID",
    "FLOWS_NEXT_RESOURCE_QUEUE_ID",
    "FLOWS_OUTCOME_TYPE",
    "FLOWS_RESOURCE_ID",
    "FORM_VERSION",
    "INITIATING_FLOW",
    "INITIATION_METHOD",
    "INVOKING_RESOURCE_PUBLISHED_TIMESTAMP",
    "INVOKING_RESOURCE_TYPE",
    "KNOWLEDGE_BASE_NAME",
    "LIFETIME_VALUE",
    "PARENT_FLOWS_RESOURCE_ID",
    "Q_CONNECT_ENABLED",
    "QUEUE",
    "REPEAT_CALLER",
    "RESOURCE_PUBLISHED_TIMESTAMP",
    "ROUTING_PROFILE",
    "ROUTING_STEP_EXPRESSION",
    "SESSION_ID",
    "TEST_CASE",
    "TEST_CASE_EXECUTION_FAILURE_REASON",
    "TEST_CASE_EXECUTION_RESULT",
    "TEST_CASE_EXECUTION_STATE",
    "WEB_NOTIFICATION_TYPE",
];

/// The filter keys that AUTHORIZE a request, from the same member: "The following filter keys
/// correspond to Connect Customer resources and are used for authorizing requests. A
/// `GetMetricDataV2` request requires at least one of these filters".
///
/// A request naming none of them narrows no resource this endpoint authorizes against, whatever
/// else it carries, so it is refused ([`filter_scope_refusal`]).
pub const AUTHORIZING_FILTER_KEYS: &[&str] = &[
    "QUEUE",
    "ROUTING_PROFILE",
    "AGENT",
    "AGENT_HIERARCHY_LEVEL_ONE",
    "AGENT_HIERARCHY_LEVEL_TWO",
    "AGENT_HIERARCHY_LEVEL_THREE",
    "AGENT_HIERARCHY_LEVEL_FOUR",
    "AGENT_HIERARCHY_LEVEL_FIVE",
    "CAMPAIGN",
    "EVALUATION_FORM",
    "EVALUATOR_ID",
];

/// How many filter VALUES one request may carry across all of its keys, from that same member:
/// "You can use up to 5 filter keys in a single request, and up to 100 filter values across all
/// filter keys."
///
/// The keys themselves are bounded by the list's own modelled `@length`
/// (`super::FILTERS_V2_MAXIMUM`). Channel values "do not count towards the limit of 100 filter
/// values", which the same paragraph states, so they are left out of the count.
pub const FILTER_VALUES_MAXIMUM: usize = 100;

/// The grouping keys this operation publishes as valid for a request of its own
/// (`smithy_query(query="doc",shape="GetMetricDataV2Request",member="Groupings")` -> "Valid
/// grouping keys"), in the order it lists them.
///
/// Its member targets an unconstrained string (`GroupingV2`) as well, so this published set is the
/// whole rule for which dimensions a request may aggregate by — and it is NOT the filter set: the
/// same note publishes two keys that group but do not filter.
pub const GROUPING_KEYS: &[&str] = &[
    "AGENT",
    "AI_AGENT",
    "AI_AGENT_ID",
    "AI_AGENT_NAME",
    "AI_AGENT_NAME_VERSION",
    "AI_AGENT_TYPE",
    "AI_PROMPT",
    "AI_PROMPT_ID",
    "AI_PROMPT_NAME",
    "AI_PROMPT_NAME_VERSION",
    "AI_PROMPT_TYPE",
    "AI_TOOL_ID",
    "AI_TOOL_NAME",
    "AI_TOOL_TYPE",
    "AI_USE_CASE",
    "AGENT_HIERARCHY_LEVEL_ONE",
    "AGENT_HIERARCHY_LEVEL_TWO",
    "AGENT_HIERARCHY_LEVEL_THREE",
    "AGENT_HIERARCHY_LEVEL_FOUR",
    "AGENT_HIERARCHY_LEVEL_FIVE",
    "ANSWERING_MACHINE_DETECTION_STATUS",
    "BOT_ID",
    "BOT_ALIAS",
    "BOT_VERSION",
    "BOT_LOCALE",
    "BOT_INTENT_NAME",
    "BROWSER_NAME",
    "CAMPAIGN",
    "CAMPAIGN_DELIVERY_EVENT_TYPE",
    "CAMPAIGN_EXCLUDED_EVENT_TYPE",
    "CAMPAIGN_EXECUTION_TIMESTAMP",
    "CASE_TEMPLATE_ARN",
    "CASE_STATUS",
    "CHANNEL",
    "contact/segmentAttributes/connect:Subtype",
    "DEVICE_MODEL",
    "DEVICE_TYPE",
    "DISCONNECT_REASON",
    "EVALUATION_FORM",
    "EVALUATION_SECTION",
    "EVALUATION_QUESTION",
    "EVALUATION_SOURCE",
    "EVALUATOR_ID",
    "FLOWS_RESOURCE_ID",
    "FLOWS_MODULE_RESOURCE_ID",
    "FLOW_ACTION_ID",
    "FLOW_TYPE",
    "FLOWS_OUTCOME_TYPE",
    "FORM_VERSION",
    "INITIATION_METHOD",
    "INVOKING_RESOURCE_PUBLISHED_TIMESTAMP",
    "INVOKING_RESOURCE_TYPE",
    "KNOWLEDGE_ARTICLE_NAME",
    "KNOWLEDGE_BASE_NAME",
    "LIFETIME_VALUE",
    "PARENT_FLOWS_RESOURCE_ID",
    "Q_CONNECT_ENABLED",
    "QUEUE",
    "REPEAT_CALLER",
    "RESOURCE_PUBLISHED_TIMESTAMP",
    "ROUTING_PROFILE",
    "ROUTING_STEP_EXPRESSION",
    "SESSION_ID",
    "TEST_CASE",
    "TEST_CASE_EXECUTION_FAILURE_REASON",
    "TEST_CASE_INVOCATION_METHOD",
    "WEB_NOTIFICATION_TYPE",
];

/// The metrics this operation publishes as retrievable, from its own catalog of them
/// (`smithy_query(query="doc",shape="GetMetricDataV2Request",member="Metrics")`, which states one
/// term per metric), in the order that catalog lists them.
///
/// `MetricNameV2` is an unconstrained string, so the catalog is the whole rule for which metrics a
/// request may ask for; what each of them is WORTH here is [`Basis`], which is a property of the
/// records this service holds rather than of the catalog.
pub const METRIC_NAMES: &[&str] = &[
    "ABANDONMENT_RATE",
    "AGENT_ADHERENT_TIME",
    "AGENT_ANSWER_RATE",
    "AGENT_NON_ADHERENT_TIME",
    "AGENT_NON_RESPONSE",
    "AGENT_NON_RESPONSE_WITHOUT_CUSTOMER_ABANDONS",
    "AGENT_OCCUPANCY",
    "AGENT_SCHEDULE_ADHERENCE",
    "AGENT_SCHEDULED_TIME",
    "AVG_ABANDON_TIME",
    "AVG_ACTIVE_TIME",
    "AVG_AFTER_CONTACT_WORK_TIME",
    "AVG_AGENT_CONCURRENCY",
    "AVG_AGENT_CONNECTING_TIME",
    "AVG_AGENT_PAUSE_TIME",
    "AVG_BOT_CONVERSATION_TIME",
    "AVG_BOT_CONVERSATION_TURNS",
    "AVG_CASE_RELATED_CONTACTS",
    "AVG_CASE_RESOLUTION_TIME",
    "AVG_CONNECTED_TO_AGENT_TIME_OBSERVED",
    "AVG_CONTACT_DURATION",
    "AVG_CONTACT_FIRST_RESPONSE_TIME_AGENT",
    "AVG_CONVERSATION_CLOSE_TIME",
    "AVG_CONVERSATION_DURATION",
    "AVG_DIALS_PER_MINUTE",
    "AVG_EVALUATION_SCORE",
    "AVG_EVALUATION_SCORE_BY_SUBMIT_TIME",
    "AVG_FIRST_RESPONSE_TIME_AGENT",
    "AVG_FLOW_TIME",
    "AVG_GREETING_TIME_AGENT",
    "AVG_HANDLE_TIME",
    "ACTIVE_AI_AGENTS",
    "AI_HANDOFF_RATE",
    "AI_HANDOFFS",
    "AI_AGENT_INVOCATION_SUCCESS",
    "AI_AGENT_INVOCATION_SUCCESS_RATE",
    "AI_AGENT_INVOCATIONS",
    "AI_AGENT_RESPONSE_HELPFUL",
    "AI_AGENT_RESPONSE_NOT_HELPFUL",
    "AI_RESPONSE_COMPLETION_RATE",
    "AI_INVOLVED_CONTACTS",
    "AI_PROMPT_INVOCATION_SUCCESS",
    "AI_PROMPT_INVOCATION_SUCCESS_RATE",
    "AI_PROMPT_INVOCATIONS",
    "AI_TOOL_INVOCATION_SUCCESS",
    "AI_TOOL_INVOCATION_SUCCESS_RATE",
    "AI_TOOL_INVOCATIONS",
    "AVG_AI_AGENT_CONVERSATION_TURNS",
    "AVG_AI_CONVERSATION_TURNS",
    "AVG_AI_PROMPT_INVOCATION_LATENCY",
    "AVG_AI_TOOL_INVOCATION_LATENCY",
    "AI_TOOL_PARAMETER_ACCURACY",
    "AI_TOOL_SELECTION_ACCURACY",
    "AI_TOOL_UTILIZATION_ACCURACY",
    "COMPLETENESS_SCORE",
    "FAITHFULNESS_SCORE",
    "GOAL_SUCCESS_RATE",
    "KNOWLEDGE_CONTENT_REFERENCES",
    "PROACTIVE_INTENT_ENGAGEMENT_RATE",
    "PROACTIVE_INTENT_RESPONSE_RATE",
    "PROACTIVE_INTENTS_ANSWERED",
    "PROACTIVE_INTENTS_DETECTED",
    "PROACTIVE_INTENTS_ENGAGED",
    "AVG_HOLD_TIME",
    "AVG_HOLD_TIME_ALL_CONTACTS",
    "AVG_HOLDS",
    "AVG_INTERACTION_AND_HOLD_TIME",
    "AVG_INTERACTION_TIME",
    "AVG_INTERRUPTIONS_AGENT",
    "AVG_INTERRUPTION_TIME_AGENT",
    "AVG_MESSAGE_LENGTH_AGENT",
    "AVG_MESSAGE_LENGTH_CUSTOMER",
    "AVG_MESSAGES",
    "AVG_MESSAGES_AGENT",
    "AVG_MESSAGES_BOT",
    "AVG_MESSAGES_CUSTOMER",
    "AVG_NON_TALK_TIME",
    "AVG_PAUSE_TIME_OBSERVED",
    "AVG_QUEUE_TIME_OBSERVED",
    "AVG_QUEUE_ANSWER_TIME",
    "AVG_QUEUE_ANSWER_TIME_CUSTOMER_FIRST_CALLBACK",
    "AVG_RESPONSE_TIME_AGENT",
    "AVG_RESPONSE_TIME_CUSTOMER",
    "AVG_RESOLUTION_TIME",
    "AVG_TALK_TIME",
    "AVG_TALK_TIME_AGENT",
    "AVG_TALK_TIME_CUSTOMER",
    "AVG_WAIT_TIME_AFTER_CUSTOMER_CONNECTION",
    "AVG_WAIT_TIME_AFTER_CUSTOMER_FIRST_CALLBACK_CONNECTION",
    "AVG_WEIGHTED_EVALUATION_SCORE",
    "BOT_CONVERSATIONS_COMPLETED",
    "BOT_INTENTS_COMPLETED",
    "CAMPAIGN_CONTACTS_ABANDONED_AFTER_X",
    "CAMPAIGN_CONTACTS_ABANDONED_AFTER_X_RATE",
    "CAMPAIGN_INTERACTIONS",
    "CAMPAIGN_PROGRESS_RATE",
    "CAMPAIGN_SEND_ATTEMPTS",
    "CAMPAIGN_SEND_EXCLUSIONS",
    "CASES_CREATED",
    "CONTACTS_CREATED",
    "CONTACTS_CONNECTED_TO_AGENT_OBSERVED",
    "CONTACTS_DEFERRED_SERVICE_LEVEL_OBSERVED",
    "CONTACTS_HANDLED",
    "CONTACTS_HANDLED_BY_CONNECTED_TO_AGENT",
    "CONTACTS_INITIATED_OBSERVED",
    "CONTACTS_IN_QUEUE_OBSERVED",
    "CONTACTS_HOLD_ABANDONS",
    "CONTACTS_ON_PAUSE_OBSERVED",
    "CONTACTS_ON_HOLD_AGENT_DISCONNECT",
    "CONTACTS_ON_HOLD_CUSTOMER_DISCONNECT",
    "CONTACTS_PUT_ON_HOLD",
    "CONTACTS_TRANSFERRED_OUT_EXTERNAL",
    "CONTACTS_TRANSFERRED_OUT_INTERNAL",
    "CONTACTS_QUEUED",
    "CONTACTS_QUEUED_BY_ENQUEUE",
    "CONTACTS_REMOVED_FROM_QUEUE_IN_X",
    "CONTACTS_RESOLVED_IN_X",
    "CONTACTS_TRANSFERRED_OUT",
    "CONTACTS_TRANSFERRED_OUT_BY_AGENT",
    "CONTACTS_TRANSFERRED_OUT_FROM_QUEUE",
    "CURRENT_CASES",
    "CONVERSATIONS_ABANDONED",
    "DELIVERY_ATTEMPTS",
    "DELIVERY_ATTEMPT_DISPOSITION_RATE",
    "EVALUATED_CHURN_PROPENSITY_RATE",
    "EVALUATED_CSAT_PERCENT",
    "EVALUATED_PARTIAL_SELF_SERVICE_SUCCESS_RATE",
    "EVALUATED_SELF_SERVICE_SUCCESS_RATE",
    "EVALUATED_SUCCESSFUL_SALE_RATE",
    "EVALUATIONS_PERFORMED",
    "EVALUATIONS_PERFORMED_BY_SUBMIT_TIME",
    "FLOWS_OUTCOME",
    "FLOWS_STARTED",
    "HUMAN_ANSWERED_CALLS",
    "MAX_FLOW_TIME",
    "MAX_QUEUED_TIME",
    "MIN_FLOW_TIME",
    "PERCENT_AUTOMATIC_FAILS",
    "PERCENT_BOT_CONVERSATIONS_OUTCOME",
    "PERCENT_BOT_INTENTS_OUTCOME",
    "PERCENT_CASES_FIRST_CONTACT_RESOLVED",
    "PERCENT_CONTACTS_STEP_EXPIRED",
    "PERCENT_CONTACTS_STEP_JOINED",
    "PERCENT_FLOWS_OUTCOME",
    "PERCENT_NON_TALK_TIME",
    "PERCENT_TALK_TIME",
    "PERCENT_TALK_TIME_AGENT",
    "PERCENT_TALK_TIME_CUSTOMER",
    "RECIPIENTS_ATTEMPTED",
    "RECIPIENTS_INTERACTED",
    "AI_AGENT_COLLABORATORS",
    "AI_AGENT_COLLABORATION_INVOCATIONS",
    "AI_AGENT_SELECTION_ACCURACY",
    "AVG_AI_AGENT_INVOCATION_LATENCY",
    "CONTEXT_FIDELITY_SCORE",
    "RECIPIENTS_TARGETED",
    "REOPENED_CASE_ACTIONS",
    "RESOLVED_CASE_ACTIONS",
    "SERVICE_LEVEL",
    "STEP_CONTACTS_QUEUED",
    "SUM_AFTER_CONTACT_WORK_TIME",
    "SUM_CONNECTING_TIME_AGENT",
    "CONTACTS_ABANDONED",
    "SUM_CONTACTS_ABANDONED_IN_X",
    "SUM_CONTACTS_ANSWERED_IN_X",
    "SUM_CONTACT_FLOW_TIME",
    "SUM_CONTACT_TIME_AGENT",
    "SUM_CONTACTS_DISCONNECTED",
    "SUM_ERROR_STATUS_TIME_AGENT",
    "SUM_HANDLE_TIME",
    "SUM_HOLD_TIME",
    "SUM_IDLE_TIME_AGENT",
    "SUM_INTERACTION_AND_HOLD_TIME",
    "SUM_INTERACTION_TIME",
    "SUM_NON_PRODUCTIVE_TIME_AGENT",
    "SUM_ONLINE_TIME_AGENT",
    "SUM_RETRY_CALLBACK_ATTEMPTS",
];

/// How many entries of one request may reference a metric by identifier rather than by name, from
/// that same member: "If using MetricId, the limit is 20 MetricId per request."
pub const METRIC_IDS_MAXIMUM: usize = 20;

/// The filter and grouping key a QUEUE is named by, as both published sets spell it.
pub const QUEUE_KEY: &str = "QUEUE";
/// The filter and grouping key a CHANNEL is named by.
pub const CHANNEL_KEY: &str = "CHANNEL";
/// The filter and grouping key a contact's channel SUBTYPE is named by — the segment attribute
/// path both published sets spell it as, which is the attribute every start of a contact records
/// the subtype under ([`super::CONTACT_SUBTYPE_SEGMENT_ATTRIBUTE`]).
pub const SUBTYPE_KEY: &str = "contact/segmentAttributes/connect:Subtype";

/// The one comparison a filter's `StringCondition` may carry
/// (`smithy_query(query="shape",shape="FilterV2StringConditionComparisonOperator")` -> NOT_EXISTS):
/// it selects the records that carry NO value for that filter's key, which is why such a filter
/// needs no values of its own.
pub const NOT_EXISTS_COMPARISON: &str = "NOT_EXISTS";

/// The member names this endpoint's refusals name, as the model spells them.
pub const FILTER_VALUES_PARAMETER: &str = "FilterValues";
/// See [`FILTER_VALUES_PARAMETER`].
pub const METRICS_PARAMETER: &str = "Metrics";
/// See [`FILTER_VALUES_PARAMETER`].
pub const GROUPINGS_PARAMETER: &str = "Groupings";
/// See [`FILTER_VALUES_PARAMETER`].
pub const INTERVAL_PARAMETER: &str = "Interval";
/// See [`FILTER_VALUES_PARAMETER`].
pub const START_TIME_PARAMETER: &str = "StartTime";
/// See [`FILTER_VALUES_PARAMETER`].
pub const END_TIME_PARAMETER: &str = "EndTime";
/// See [`FILTER_VALUES_PARAMETER`].
pub const SNAPSHOT_TIMES_PARAMETER: &str = "SnapshotTimes";

/// The result type a result covering a time RANGE carries
/// (`smithy_query(query="shape",shape="MetricResultType")` -> `INTERVAL` | `SNAPSHOT`):
/// "`INTERVAL` means that the result covers the time range from `StartTime` to `EndTime`"
/// (`MetricResultV2$MetricResultType`).
pub const INTERVAL_RESULT_TYPE: &str = "INTERVAL";

/// The result type a result reported AT ONE INSTANT carries: "`SNAPSHOT` means that the result is
/// the value at one timestamp from `SnapshotTimes`" (`MetricResultV2$MetricResultType`).
pub const SNAPSHOT_RESULT_TYPE: &str = "SNAPSHOT";

/// The metrics a snapshot request may ask for, as the member that admits them spells them: "The
/// following metrics support `SnapshotTimes`: `CONTACTS_IN_QUEUE_OBSERVED`,
/// `CONTACTS_CONNECTED_TO_AGENT_OBSERVED`, and `CONTACTS_ON_PAUSE_OBSERVED`. A request that
/// includes any other metric returns an error." (`GetMetricDataV2Request$SnapshotTimes`).
///
/// Every one of them is in the catalog the report's own `Metrics` member publishes
/// ([`METRIC_NAMES`]); this is the narrower set the SNAPSHOT form of the request admits.
pub const SNAPSHOT_METRIC_NAMES: &[&str] = &[
    "CONTACTS_IN_QUEUE_OBSERVED",
    "CONTACTS_CONNECTED_TO_AGENT_OBSERVED",
    "CONTACTS_ON_PAUSE_OBSERVED",
];

/// How far back an instant a snapshot request names may reach: "A timestamp cannot be in the
/// future, and the earliest timestamp must be within the last 30 days"
/// (`GetMetricDataV2Request$SnapshotTimes`).
pub const SNAPSHOT_REACH: Duration = Duration::from_secs(30 * 24 * 60 * 60);

/// The resource type an instance's own ARN names it by (`crate::state::instance_arn` ->
/// `arn:aws:connect:<region>:<account>:instance/<id>`), which is the resource a v2 metric request
/// addresses: "The Amazon Resource Name (ARN) of the resource. This includes the instanceId an
/// Connect Customer instance." (`GetMetricDataV2Request$ResourceArn`).
pub const INSTANCE_RESOURCE_TYPE: &str = "instance";

/// The sentence Amazon Connect states for a request addressed to a resource the caller may not
/// report on: it says that the REQUEST is invalid and that the caller has no access, and says
/// nothing at all about whether the resource exists.
///
/// Entirely fixed text, with no variable part: neither the ARN the request carried nor the kind of
/// resource it named appears in it, which is the point of the sentence — the refusal discloses
/// nothing about the resource it was addressed to.
pub const NO_ACCESS_TO_RESOURCE_MESSAGE: &str =
    "Invalid request. You do not have access to this resource.";

/// Connect's refusal for a report addressed to a resource this caller may not report on: the
/// modelled `InvalidRequestException` (HTTP 400) carrying [`NO_ACCESS_TO_RESOURCE_MESSAGE`].
#[must_use]
pub fn no_access_to_resource() -> InvalidRequestException {
    InvalidRequestException {
        message: Some(NO_ACCESS_TO_RESOURCE_MESSAGE.to_string()),
        reason: None,
    }
}

/// Which refusal a `ResourceArn` this report cannot be served for earns, since the two are
/// different conditions under different modelled errors ([`addressed_instance_refusal`]).
#[derive(Debug)]
pub enum AddressedResourceRefusal {
    /// The ARN names an instance IDENTIFIER of this service and this account holds no instance
    /// under it: the resource the report was addressed to does not resolve, reported as the
    /// modelled `ResourceNotFoundException` (HTTP 404) naming the identifier's owner.
    Unresolved(ResourceNotFoundException),
    /// The ARN names no instance of this service to report on at all, so there is no resource
    /// this caller is authorized on: the modelled `InvalidRequestException` (HTTP 400), which
    /// discloses nothing about what the ARN named.
    NotAuthorized(InvalidRequestException),
}

/// Connect's refusal for a `ResourceArn` this report cannot be addressed to.
///
/// The report is addressed to an INSTANCE, so which refusal a request earns follows what its ARN
/// names:
///
/// * an ARN naming one instance identifier of this service names a resource that can be resolved,
///   and this account holding no instance under it is reported by naming its owner
///   (`super::instance_not_owned`), with the identifier read off the ARN the request carried;
/// * an ARN naming no instance of this service — one of another vendor or resource, one that
///   reaches PAST the instance to a resource inside it, and a value that is no ARN at all — names
///   no instance this caller could be authorized to report on, so it is refused as the invalid
///   REQUEST it is ([`no_access_to_resource`]) rather than by confirming whether anything exists
///   under it.
#[must_use]
pub fn addressed_instance_refusal(resource_arn: &str) -> AddressedResourceRefusal {
    match ::service_common::arn::resource_id_of_type(resource_arn, INSTANCE_RESOURCE_TYPE) {
        Some(instance_id) if !instance_id.is_empty() && !instance_id.contains('/') => {
            AddressedResourceRefusal::Unresolved(super::instance_not_owned(
                ::engine::emulator_account_id(),
                instance_id,
            ))
        }
        _ => AddressedResourceRefusal::NotAuthorized(no_access_to_resource()),
    }
}

impl super::ComAmazonawsConnectAmazonconnectserviceState {
    /// The instance the `ResourceArn` of a v2 metric request addresses, or `None` when this
    /// account holds no instance under that ARN.
    ///
    /// The ARN is matched against the one each instance carries, which is the ARN its own create
    /// reported, so an identifier spelled as an ARN of another resource — or of an instance this
    /// account never held — resolves to nothing.
    #[must_use]
    pub fn metric_instance_of(&self, resource_arn: &str) -> Option<&InstanceRecord> {
        self.instances
            .values()
            .find(|instance| instance.arn == resource_arn)
    }
}

/// How this endpoint judges the SCOPE the filter list a request carries narrows to, or `None` for
/// a list it can report over.
///
/// Four rules, in the order the member publishes them, each answered under the modelled error this
/// service words a filter list it cannot act on with (`super::invalid_filter_list`, the sentence the
/// endpoint already states for a list outside its own bound — the list is named as the one thing
/// the request got wrong and nothing it carried is quoted back):
///
/// * every key is one of the published set ([`FILTER_KEYS`]);
/// * a key carries values to narrow by, unless its condition selects the records carrying NO value
///   for it ([`NOT_EXISTS_COMPARISON`]) — an empty list is refused by naming the member that
///   arrived with nothing to act on (`super::missing_required_parameter`), the sentence this metric
///   family states for exactly that;
/// * the values across all keys are within [`FILTER_VALUES_MAXIMUM`], counting no channel value;
///   and
/// * at least one key is one of the published set that authorizes a request
///   ([`AUTHORIZING_FILTER_KEYS`]).
///
/// The key a list may not REPEAT, and the list's own modelled bound, are judged before this by the
/// rule both metric planes share (`super::filters_refusal`).
#[must_use]
pub fn filter_scope_refusal(filters: &[FilterV2]) -> Option<InvalidRequestException> {
    let mut values = 0usize;
    for filter in filters {
        let Some(key) = filter.filter_key.as_deref() else {
            return Some(super::invalid_filter_list());
        };
        if !FILTER_KEYS.contains(&key) {
            return Some(super::invalid_filter_list());
        }
        let carried = filter.filter_values.as_ref().map_or(0, Vec::len);
        if carried == 0 && !selects_absent_values(filter) {
            return Some(super::missing_required_parameter(FILTER_VALUES_PARAMETER));
        }
        if key != CHANNEL_KEY {
            values += carried;
        }
    }
    if values > FILTER_VALUES_MAXIMUM {
        return Some(super::invalid_filter_list());
    }
    let authorized = filters.iter().any(|filter| {
        filter
            .filter_key
            .as_deref()
            .is_some_and(|key| AUTHORIZING_FILTER_KEYS.contains(&key))
    });
    (!authorized).then(super::invalid_filter_list)
}

/// Whether `filter` selects the records that carry no value at all for its key.
#[must_use]
fn selects_absent_values(filter: &FilterV2) -> bool {
    filter
        .string_condition
        .as_ref()
        .and_then(|condition| condition.comparison.as_deref())
        == Some(NOT_EXISTS_COMPARISON)
}

/// How this endpoint judges the dimensions a request aggregates by, or `None` for a list it can
/// report by: the FIRST grouping outside the published set, in the order the request listed them,
/// refused as the parameter it is by naming that member (`super::invalid_parameter`), so neither
/// the value nor the whole published set is quoted back.
///
/// How MANY dimensions one request may aggregate by is judged before this, by the limit this
/// endpoint publishes its own sentence for (`super::groupings_v2_refusal`).
#[must_use]
pub fn grouping_keys_refusal(groupings: Option<&[String]>) -> Option<InvalidParameterException> {
    groupings?
        .iter()
        .find(|grouping| !GROUPING_KEYS.contains(&grouping.as_str()))
        .map(|_| super::invalid_parameter(GROUPINGS_PARAMETER))
}

/// Connect's refusal for a metric no catalog of this endpoint holds: the modelled
/// `InvalidRequestException` (HTTP 400) carrying `Invalid metric name: <name>`.
///
/// Fixed text (`Invalid metric name: `) plus one variable part — the metric the request named,
/// because WHICH entry to correct is what the caller has to know and a request may name many. The
/// catalog it is read against is the one this operation's own member publishes
/// ([`METRIC_NAMES`]).
#[must_use]
pub fn invalid_metric_name(name: &str) -> InvalidRequestException {
    InvalidRequestException {
        message: Some(format!("Invalid metric name: {name}")),
        reason: None,
    }
}

/// How many metric entries one v2 report counts.
///
/// The EMULATOR's own bound on the work and the answer one request can drive, not a claim about any
/// AWS limit — the sibling v1 report states the same bound for the same growth
/// (`super::HISTORICAL_METRICS_PER_REQUEST_MAXIMUM`): `com.amazonaws.connect#MetricsV2` carries no
/// modelled `@length` (`smithy_query(query="shape",shape="MetricsV2")`), one page holds up to
/// [`DEFAULT_PAGE_SIZE`] results and every result reports every metric asked for, so without a
/// bound here the product of the two is whatever fits in a request body.
///
/// It sits above what the model's own vocabulary can ask for — the whole published catalog
/// ([`METRIC_NAMES`], 169 entries) plus the [`METRIC_IDS_MAXIMUM`] entries that may reference a
/// metric by identifier — so no request the published vocabulary can express is refused by it.
pub const METRICS_PER_REQUEST_MAXIMUM: usize = 200;

/// How this endpoint judges the metric list a request carries, or `None` for a list it reports.
///
/// Four rules, in this order, each under the modelled 400 its own class is
/// ([`MetricRequestRefusal`]): a list that arrived empty carries no metric to report, so it is the
/// invalid request the member it left unfilled makes; then the list's length against the bound this
/// emulator counts up to, refused as the parameter it is by naming that member so neither the
/// length nor any metric in it is quoted back; then every entry has to name a metric the catalog
/// publishes ([`METRIC_NAMES`], refused by naming the metric it got wrong) or reference one by
/// identifier; and then the number of entries that reference one by identifier against the limit
/// the member publishes for that ([`METRIC_IDS_MAXIMUM`]).
#[must_use]
pub fn metrics_refusal(metrics: &[MetricV2]) -> Option<MetricRequestRefusal> {
    if metrics.is_empty() {
        return Some(MetricRequestRefusal::Request(
            super::missing_required_parameter(METRICS_PARAMETER),
        ));
    }
    if metrics.len() > METRICS_PER_REQUEST_MAXIMUM {
        return Some(MetricRequestRefusal::Parameter(super::invalid_parameter(
            METRICS_PARAMETER,
        )));
    }
    let mut referenced = 0usize;
    for metric in metrics {
        match (metric.name.as_deref(), metric.metric_id.as_deref()) {
            (Some(name), _) if METRIC_NAMES.contains(&name) => {}
            (Some(name), _) => {
                return Some(MetricRequestRefusal::Request(invalid_metric_name(name)))
            }
            (None, Some(_)) => referenced += 1,
            (None, None) => {
                return Some(MetricRequestRefusal::Parameter(super::invalid_parameter(
                    METRICS_PARAMETER,
                )))
            }
        }
    }
    (referenced > METRIC_IDS_MAXIMUM).then(|| {
        MetricRequestRefusal::Parameter(super::invalid_parameter(METRICS_PARAMETER))
    })
}

/// How this endpoint judges the metric list of a request asking for values at INSTANTS, or `None`
/// for a list it reports at one: every entry has to name one of the metrics that support snapshots
/// ([`SNAPSHOT_METRIC_NAMES`]), since "a request that includes any other metric returns an error".
///
/// Refused as the parameter it is by naming that member (`super::invalid_parameter`), so neither
/// the metric the request named nor the supported set is quoted back. An entry that references a
/// metric by identifier names none of the supported metrics, so it is refused by the same rule.
///
/// The catalog every metric list is read against, and the limits on its length, are judged before
/// this by [`metrics_refusal`], which both forms of the request share.
#[must_use]
pub fn snapshot_metrics_refusal(metrics: &[MetricV2]) -> Option<InvalidParameterException> {
    metrics
        .iter()
        .any(|metric| {
            metric
                .name
                .as_deref()
                .is_none_or(|name| !SNAPSHOT_METRIC_NAMES.contains(&name))
        })
        .then(|| super::invalid_parameter(METRICS_PARAMETER))
}

/// The interval period this endpoint aggregates a window by when the request asks for none: "By
/// default Connect Customer aggregates results based on the `TOTAL` interval period."
pub const DEFAULT_INTERVAL_PERIOD: &str = "TOTAL";

/// The longest window the interval periods under three days admit: "`FIFTEEN_MIN`: The difference
/// between `StartTime` and `EndTime` must be less than 3 days", and the same clause for
/// `THIRTY_MIN` and `HOUR`.
pub const SHORT_INTERVAL_WINDOW_MAXIMUM: Duration = Duration::from_secs(3 * 24 * 60 * 60);

/// The longest window every other interval period admits, which is also the range the window's own
/// member publishes as its default: "`DAY`: The difference between `StartTime` and `EndTime` must
/// be less than 35 days", the same clause for `WEEK` and `TOTAL`, and "By default the time range
/// between start and end time is 35 days".
pub const INTERVAL_WINDOW_MAXIMUM: Duration = Duration::from_secs(35 * 24 * 60 * 60);

/// How far back a window of this endpoint may reach: "Historical metrics are available for 3
/// months" (`GetMetricDataV2Request$StartTime`).
///
/// Counted as the longest three consecutive calendar months there are (92 days), so no window the
/// real service reports over is refused here for its reach.
pub const HISTORICAL_REACH: Duration = Duration::from_secs(92 * 24 * 60 * 60);

/// A day, in seconds: the unit the sentence below states an interval's longest window in.
const SECONDS_PER_DAY: u64 = 24 * 60 * 60;

/// The sentence Amazon Connect states for a reporting window whose end does not follow its start
/// ("The time must be before the end time timestamp", `GetMetricDataV2Request$StartTime`).
///
/// Entirely fixed text: it states the rule the two bounds broke TOGETHER, naming them in the order
/// the rule holds them, and quotes neither instant the request sent. It is the v2 endpoint's own
/// spelling of the sentence the historical report states for the same rule
/// (`super::METRIC_TIME_RANGE_MESSAGE`), which carries that report's five-minute clause beside it
/// — a rule this endpoint's own members state nothing of, so its sentence stops at the order of
/// the bounds.
pub const END_TIME_AFTER_START_TIME_MESSAGE: &str =
    "Time range not valid. The EndTime must be after the StartTime.";

/// Connect's refusal for a window whose end does not follow its start: the modelled
/// `InvalidParameterException` (HTTP 400) carrying [`END_TIME_AFTER_START_TIME_MESSAGE`].
#[must_use]
pub fn end_time_not_after_start_time() -> InvalidParameterException {
    InvalidParameterException {
        message: Some(END_TIME_AFTER_START_TIME_MESSAGE.to_string()),
    }
}

/// The sentence Amazon Connect states for a reporting window whose bounds do not lie within the
/// time this endpoint reports at the moment of the call — a bound later than the call itself ("It
/// cannot be later than the current timestamp", `GetMetricDataV2Request$EndTime`).
///
/// Entirely fixed text, with no variable part: it names neither bound's member, quotes neither
/// instant the request sent and states neither the instant the call was made at nor the span the
/// history reaches — the window as a WHOLE is what it refuses. Each of the window's other three
/// rules states its own sentence: the order of its bounds ([`END_TIME_AFTER_START_TIME_MESSAGE`]),
/// its LENGTH against the interval period selected ([`time_range_too_long_for_interval`], the one
/// sentence of the four that states anything the request chose) and its REACH back
/// ([`TIME_RANGE_EXCEEDS_LIMIT_MESSAGE`]).
pub const TIME_RANGE_NOT_VALID_MESSAGE: &str =
    "Time range not valid. Start and End Time must be within the current time";

/// Connect's refusal for a window whose bounds do not lie within the time this endpoint reports
/// at the moment of the call: the modelled `InvalidParameterException` (HTTP 400) carrying
/// [`TIME_RANGE_NOT_VALID_MESSAGE`].
#[must_use]
pub fn time_range_not_valid() -> InvalidParameterException {
    InvalidParameterException {
        message: Some(TIME_RANGE_NOT_VALID_MESSAGE.to_string()),
    }
}

/// The sentence Amazon Connect states for a window reaching further back than the history this
/// endpoint keeps ("Historical metrics are available for 3 months",
/// `GetMetricDataV2Request$StartTime`, [`HISTORICAL_REACH`]).
///
/// Entirely fixed text: it states that a limit was exceeded without naming that limit's span, the
/// member whose rule it is, or the instant the request sent — which is what tells it from the
/// sentence this endpoint states for a window too long for the period selected, where the limit
/// DOES vary with the request and is stated ([`time_range_too_long_for_interval`]).
pub const TIME_RANGE_EXCEEDS_LIMIT_MESSAGE: &str =
    "The time range specified exceeds the specified limit.";

/// Connect's refusal for a window reaching further back than this endpoint's history: the modelled
/// `InvalidParameterException` (HTTP 400) carrying [`TIME_RANGE_EXCEEDS_LIMIT_MESSAGE`].
#[must_use]
pub fn time_range_exceeds_limit() -> InvalidParameterException {
    InvalidParameterException {
        message: Some(TIME_RANGE_EXCEEDS_LIMIT_MESSAGE.to_string()),
    }
}

/// Connect's refusal for a window LONGER than the interval period the request selected admits:
/// the modelled `InvalidRequestException` (HTTP 400) carrying `The time range specified is too
/// long for the interval selected. The maximum time range for the <period> interval is <days>
/// days.`
///
/// Fixed text with two variable parts, both of them about the INTERVAL rather than about the
/// window the request asked for: the period it selected, as that member spells it
/// ([`ReportInterval::period`], which is [`DEFAULT_INTERVAL_PERIOD`] for a request selecting
/// none), and the longest window that period admits ([`ReportInterval::window_maximum`]), in whole
/// days — the two facts a caller needs to cut its query into windows this endpoint reports over.
/// Neither bound the request sent, nor the length it asked for, is quoted back.
///
/// Both timestamps of such a window are well formed and lie within the time this endpoint reports
/// ([`TIME_RANGE_NOT_VALID_MESSAGE`]); it is their SPAN that no single report of that period
/// covers, so this is the invalid REQUEST its two members make together rather than a parameter
/// either of them got wrong.
#[must_use]
pub fn time_range_too_long_for_interval(period: &str, maximum: Duration) -> InvalidRequestException {
    let days = maximum.as_secs() / SECONDS_PER_DAY;
    InvalidRequestException {
        message: Some(format!(
            "The time range specified is too long for the interval selected. The maximum time \
             range for the {period} interval is {days} days."
        )),
        reason: None,
    }
}

/// The interval period one report is cut into: the period as the request named it, and the step
/// between two of its intervals, which the period that aggregates the whole window has none of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReportInterval {
    period: &'static str,
    step: Option<Duration>,
}

/// Every interval period the model declares, with the step between two of its intervals and the
/// longest window it admits (`smithy_query(query="shape",shape="IntervalPeriod")` for the set, and
/// `GetMetricDataV2Request$Interval` for the step and the window each publishes).
const INTERVAL_PERIODS: [(&str, Option<Duration>, Duration); 6] = [
    (
        "FIFTEEN_MIN",
        Some(Duration::from_secs(15 * 60)),
        SHORT_INTERVAL_WINDOW_MAXIMUM,
    ),
    (
        "THIRTY_MIN",
        Some(Duration::from_secs(30 * 60)),
        SHORT_INTERVAL_WINDOW_MAXIMUM,
    ),
    (
        "HOUR",
        Some(Duration::from_secs(60 * 60)),
        SHORT_INTERVAL_WINDOW_MAXIMUM,
    ),
    (
        "DAY",
        Some(Duration::from_secs(24 * 60 * 60)),
        INTERVAL_WINDOW_MAXIMUM,
    ),
    (
        "WEEK",
        Some(Duration::from_secs(7 * 24 * 60 * 60)),
        INTERVAL_WINDOW_MAXIMUM,
    ),
    (DEFAULT_INTERVAL_PERIOD, None, INTERVAL_WINDOW_MAXIMUM),
];

impl ReportInterval {
    /// The period `interval` asks results to be aggregated by, or `None` for a period outside the
    /// set the model declares — which the request boundary has already refused, the member's own
    /// enum being what it reads that value against.
    ///
    /// A request carrying no interval, and one carrying an interval with no period of its own, both
    /// ask for the period this endpoint applies by default ([`DEFAULT_INTERVAL_PERIOD`]).
    #[must_use]
    pub fn asked_for(interval: Option<&IntervalDetails>) -> Option<Self> {
        let period = interval
            .and_then(|interval| interval.interval_period.as_deref())
            .unwrap_or(DEFAULT_INTERVAL_PERIOD);
        INTERVAL_PERIODS
            .iter()
            .find(|(declared, _, _)| *declared == period)
            .map(|(declared, step, _)| Self {
                period: declared,
                step: *step,
            })
    }

    /// The period, as the response reports it under `MetricInterval$Interval`.
    #[must_use]
    pub fn period(self) -> &'static str {
        self.period
    }

    /// The longest window this period admits.
    #[must_use]
    pub fn window_maximum(self) -> Duration {
        INTERVAL_PERIODS
            .iter()
            .find(|(declared, _, _)| *declared == self.period)
            .map_or(INTERVAL_WINDOW_MAXIMUM, |(_, _, maximum)| *maximum)
    }

    /// The intervals `window` is cut into, in ascending order: one per step of this period from the
    /// start of the window, the last of them ending where the window does, and the whole window as
    /// the one interval for the period that aggregates it.
    #[must_use]
    fn intervals(self, window: MetricWindow) -> Vec<MetricWindow> {
        let Some(step) = self.step else {
            return vec![window];
        };
        let mut intervals = Vec::new();
        let mut start = window.start;
        while start < window.end {
            let end = start
                .checked_add(step)
                .map_or(window.end, |end| end.min(window.end));
            intervals.push(MetricWindow { start, end });
            start = end;
        }
        intervals
    }
}

/// The window a v2 metric request asks about, or the refusal of a window this endpoint cannot
/// report over.
///
/// The rules are the ones the request's own members publish, applied in the order they state them,
/// each under the modelled 400 its own class is ([`MetricRequestRefusal`]) and each in the
/// sentence Connect states for THAT rule:
///
/// * the end follows the start ("The time must be before the end time timestamp",
///   [`end_time_not_after_start_time`]);
/// * the end is no later than the call ("It cannot be later than the current timestamp",
///   [`time_range_not_valid`]);
/// * the range is no longer than the interval period asked for admits
///   ([`time_range_too_long_for_interval`], the one sentence of the four that states anything the
///   request chose); and
/// * the start reaches back no further than the history this endpoint keeps ([`HISTORICAL_REACH`],
///   [`time_range_exceeds_limit`]).
///
/// Both bounds come off the request, so every arithmetic here is checked: an instant the clock
/// cannot represent is one no window of this endpoint covers, and is refused by the rule it cannot
/// satisfy — the reach for a start, the call's own instant for an end — rather than reasoned
/// about.
pub fn metric_window(
    start: &::aws_smithy_types::DateTime,
    end: &::aws_smithy_types::DateTime,
    interval: ReportInterval,
    now: SystemTime,
) -> Result<MetricWindow, MetricRequestRefusal> {
    let not_valid = || MetricRequestRefusal::Parameter(time_range_not_valid());
    let out_of_reach = || MetricRequestRefusal::Parameter(time_range_exceeds_limit());
    let start_at = instant_of(start).ok_or_else(out_of_reach)?;
    let end_at = instant_of(end).ok_or_else(not_valid)?;
    if end_at <= start_at {
        return Err(MetricRequestRefusal::Parameter(
            end_time_not_after_start_time(),
        ));
    }
    if end_at > now {
        return Err(not_valid());
    }
    if end_at.duration_since(start_at).unwrap_or_default() > interval.window_maximum() {
        return Err(MetricRequestRefusal::Request(
            time_range_too_long_for_interval(interval.period(), interval.window_maximum()),
        ));
    }
    if start_at
        .checked_add(HISTORICAL_REACH)
        .is_none_or(|horizon| horizon < now)
    {
        return Err(out_of_reach());
    }
    Ok(MetricWindow {
        start: start_at,
        end: end_at,
    })
}

/// The instant a modelled timestamp names, or `None` for one the clock cannot represent — every
/// instant here comes off the request, so the arithmetic is checked rather than reasoned about.
#[must_use]
fn instant_of(value: &::aws_smithy_types::DateTime) -> Option<SystemTime> {
    let seconds = u64::try_from(value.secs()).ok()?;
    SystemTime::UNIX_EPOCH.checked_add(Duration::from_secs(seconds))
}

/// What a v2 metric request asks its report to COVER — the two forms its own time members publish:
///
/// * the WINDOW its bounds name, cut into the intervals the period it asks for admits; or
/// * the INSTANTS a snapshot request names, each reported as the value at that one timestamp
///   ("Specify `SnapshotTimes` instead of `StartTime`, `EndTime`, and `Interval`",
///   `GetMetricDataV2Request$SnapshotTimes`).
///
/// Which form a request takes is what every later rule of the report reads: the result type each
/// result carries ([`INTERVAL_RESULT_TYPE`], [`SNAPSHOT_RESULT_TYPE`]), the metrics it may ask for
/// ([`snapshot_metrics_refusal`]) and the rows it is cut into
/// ([`InstanceRecord::metric_v2_page`]).
#[derive(Debug, Clone)]
pub enum ReportTimes {
    /// The window to report over, with the period its results are aggregated by.
    Intervals {
        window: MetricWindow,
        interval: ReportInterval,
    },
    /// The instants to report the value at, in ascending order and each counted once.
    Snapshots(Vec<SystemTime>),
}

impl ReportTimes {
    /// What a request's own time members ask the report to cover, or the refusal of a request this
    /// endpoint cannot report for.
    ///
    /// The rules are the ones those members publish, each refused under the modelled 400 its own
    /// class is ([`MetricRequestRefusal`]):
    ///
    /// * a request naming instants names nothing else about time — "Specify `SnapshotTimes`
    ///   instead of `StartTime`, `EndTime`, and `Interval`", of which the interval repeats it as a
    ///   rule of its own ("You cannot specify `Interval` with `SnapshotTimes`") — so each of the
    ///   three is refused by naming that member;
    /// * the instants themselves are held to [`snapshot_instants`];
    /// * a request naming no instant has to name the window instead, since both of its bounds are
    ///   "required unless you specify `SnapshotTimes`", so a missing one is refused by naming the
    ///   member that arrived with nothing to report over
    ///   (`super::missing_required_parameter`); and
    /// * that window is held to the rules its own members publish ([`metric_window`]), aggregated
    ///   by the period the request asks for ([`ReportInterval::asked_for`]).
    pub fn asked_for(
        snapshot_times: Option<&[::aws_smithy_types::DateTime]>,
        start: Option<&::aws_smithy_types::DateTime>,
        end: Option<&::aws_smithy_types::DateTime>,
        interval: Option<&IntervalDetails>,
        now: SystemTime,
    ) -> Result<Self, MetricRequestRefusal> {
        let parameter = |member: &str| {
            MetricRequestRefusal::Parameter(super::invalid_parameter(member))
        };
        if let Some(times) = snapshot_times {
            for (member, named) in [
                (INTERVAL_PARAMETER, interval.is_some()),
                (START_TIME_PARAMETER, start.is_some()),
                (END_TIME_PARAMETER, end.is_some()),
            ] {
                if named {
                    return Err(parameter(member));
                }
            }
            return snapshot_instants(times, now)
                .map(Self::Snapshots)
                .map_err(MetricRequestRefusal::Parameter);
        }
        let interval = ReportInterval::asked_for(interval)
            .ok_or_else(|| parameter(INTERVAL_PARAMETER))?;
        let (Some(start), Some(end)) = (start, end) else {
            let missing = if start.is_none() {
                START_TIME_PARAMETER
            } else {
                END_TIME_PARAMETER
            };
            return Err(MetricRequestRefusal::Request(
                super::missing_required_parameter(missing),
            ));
        };
        metric_window(start, end, interval, now)
            .map(|window| Self::Intervals { window, interval })
    }

    /// The result type every result of this report carries
    /// (`MetricResultV2$MetricResultType`).
    #[must_use]
    pub fn result_type(&self) -> &'static str {
        match self {
            Self::Intervals { .. } => INTERVAL_RESULT_TYPE,
            Self::Snapshots(_) => SNAPSHOT_RESULT_TYPE,
        }
    }
}

/// The instants a snapshot request asks about, in ascending order and each counted once, or the
/// refusal of a list this endpoint cannot report at.
///
/// The rules the member publishes, each refused by naming it (`super::invalid_parameter`): "A
/// timestamp cannot be in the future, and the earliest timestamp must be within the last 30 days"
/// ([`SNAPSHOT_REACH`]), and "duplicate timestamps are removed". How MANY instants one request may
/// name is that member's own `@length`, which the request boundary walks.
fn snapshot_instants(
    times: &[::aws_smithy_types::DateTime],
    now: SystemTime,
) -> Result<Vec<SystemTime>, InvalidParameterException> {
    let mut instants: BTreeSet<SystemTime> = BTreeSet::new();
    for time in times {
        let at =
            instant_of(time).ok_or_else(|| super::invalid_parameter(SNAPSHOT_TIMES_PARAMETER))?;
        if at > now {
            return Err(super::invalid_parameter(SNAPSHOT_TIMES_PARAMETER));
        }
        if at
            .checked_add(SNAPSHOT_REACH)
            .is_none_or(|horizon| horizon < now)
        {
            return Err(super::invalid_parameter(SNAPSHOT_TIMES_PARAMETER));
        }
        instants.insert(at);
    }
    Ok(instants.into_iter().collect())
}

/// The page size this endpoint reports when the caller sends no `MaxResults`: the modelled maximum
/// of its page-size member (`MaxResult100`, range 1..100), as the metric endpoints beside it
/// explain for their own (`super::GET_METRIC_DATA_DEFAULT_PAGE_SIZE`).
pub const DEFAULT_PAGE_SIZE: usize = 100;

/// What one v2 metric request asks the report for, once the time it covers has been read: the
/// scope it narrows to, the dimensions it aggregates by, the metrics it wants, the page it is
/// resuming and the instant it is answered at.
///
/// One value, because every member of it shapes the same report and the token a page hands back
/// has to be checked against all of them ([`request_digest`]).
#[derive(Debug, Clone, Copy)]
pub struct MetricReportRequest<'request> {
    pub filters: &'request [FilterV2],
    pub groupings: &'request [String],
    pub metrics: &'request [MetricV2],
    /// The window and its period, or the instants a snapshot request named
    /// ([`ReportTimes::asked_for`]).
    pub times: &'request ReportTimes,
    /// The position a `NextToken` named, or `None` for the first page.
    pub cursor: Option<&'request str>,
    pub max_results: Option<i32>,
    pub now: SystemTime,
}

/// Whole seconds since the epoch, for a value that is digested or carried in a key.
fn epoch_seconds(at: SystemTime) -> u64 {
    at.duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

/// The digest of the parameters a request resuming from this report's token has to repeat, read
/// the way the metric family beside this one reads it
/// (`super::metric_request_digest`): every parameter of the request but its own `NextToken` goes
/// in, because every one of them shapes the report the token names a position in, and it is a
/// digest rather than the parameters themselves so the token carries nothing a caller sent back to
/// it.
#[must_use]
pub fn request_digest(resource_arn: &str, request: &MetricReportRequest<'_>) -> String {
    let mut canonical = format!("resource={resource_arn}\n");
    match request.times {
        ReportTimes::Intervals { window, interval } => canonical.push_str(&format!(
            "start={}\nend={}\ninterval={}\n",
            epoch_seconds(window.start),
            epoch_seconds(window.end),
            interval.period()
        )),
        ReportTimes::Snapshots(instants) => {
            for at in instants {
                canonical.push_str(&format!("snapshot={}\n", epoch_seconds(*at)));
            }
        }
    }
    for filter in request.filters {
        canonical.push_str("filter=");
        canonical.push_str(filter.filter_key.as_deref().unwrap_or_default());
        canonical.push('|');
        if let Some(values) = filter.filter_values.as_ref() {
            canonical.push_str(&values.join(","));
        }
        canonical.push('|');
        if selects_absent_values(filter) {
            canonical.push_str(NOT_EXISTS_COMPARISON);
        }
        canonical.push('\n');
    }
    canonical.push_str("groupings=");
    canonical.push_str(&request.groupings.join(","));
    canonical.push('\n');
    for metric in request.metrics {
        canonical.push_str("metric=");
        canonical.push_str(metric.name.as_deref().unwrap_or_default());
        canonical.push('|');
        canonical.push_str(metric.metric_id.as_deref().unwrap_or_default());
        canonical.push('\n');
    }
    canonical.push_str(&format!(
        "maxResults={}\n",
        request.max_results.unwrap_or_default()
    ));
    hex::encode(Sha256::digest(canonical.as_bytes()))
}

/// What the contacts of ONE result account for inside its interval: how many arrived, how many were
/// disconnected, how long those waited, and how many of them are still waiting at the instant the
/// result ends.
///
/// Counted once per result and then read by every metric of it, so a request naming many metrics
/// costs no second pass over the contacts.
#[derive(Debug, Clone, Copy, Default)]
struct Counted {
    arrived: f64,
    disconnected: f64,
    average_wait: f64,
    longest_wait: f64,
    in_queue: f64,
}

impl Counted {
    /// What `contacts` account for in `window` at `now`.
    fn of(contacts: &[&ContactFacts], window: MetricWindow, now: SystemTime) -> Self {
        let mut arrived = 0u32;
        let mut disconnected = 0u32;
        let mut waited = 0.0f64;
        let mut longest = 0.0f64;
        let mut in_queue = 0u32;
        for contact in contacts {
            if contact.arrived_in(window) {
                arrived += 1;
            }
            if contact.disconnected_in(window, now) {
                disconnected += 1;
                waited += contact.waited();
                longest = longest.max(contact.waited());
            }
            // What an OBSERVED metric reports is a value at ONE instant rather than over a range,
            // and the instant a result is observed at is the one it ends at — which for a result
            // of a snapshot request is the timestamp it was asked for, both of whose bounds equal
            // it.
            if contact.waiting_at(window.end) {
                in_queue += 1;
            }
        }
        Self {
            arrived: f64::from(arrived),
            disconnected: f64::from(disconnected),
            average_wait: if disconnected == 0 {
                0.0
            } else {
                waited / f64::from(disconnected)
            },
            longest_wait: longest,
            in_queue: f64::from(in_queue),
        }
    }
}

/// What a v2 metric counts, as far as the records this service holds account for it.
///
/// The names are the catalog's own ([`METRIC_NAMES`]); which of them a record here accounts for
/// follows from what this service stores about a contact — that it arrived and that it was
/// disconnected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Basis {
    /// The contacts that arrived in the interval and were put in a queue: `CONTACTS_QUEUED`, the
    /// same count by the instant they were enqueued (`CONTACTS_QUEUED_BY_ENQUEUE`, which is the
    /// same instant here: a contact of this service is queued by the flow that starts it), and the
    /// contacts created at all (`CONTACTS_CREATED`).
    ContactsArrived,
    /// The contacts disconnected inside the interval before an agent answered — which is every
    /// contact whose own window the clock has closed, since no operation of this service answers
    /// one: `CONTACTS_ABANDONED` and `SUM_CONTACTS_DISCONNECTED`.
    ContactsDisconnected,
    /// How long those contacts waited, averaged: `AVG_ABANDON_TIME`.
    AverageWait,
    /// The longest any contact of the interval waited in its queue: `MAX_QUEUED_TIME`.
    LongestWait,
    /// The share of the arriving contacts that were disconnected before an agent answered, as a
    /// percentage: `ABANDONMENT_RATE`. With no arrival to divide by there is no value to report at
    /// all, which is what this operation documents for a calculation it cannot perform ("Metric
    /// value is null: The calculation cannot be performed due to divide by zero or insufficient
    /// data").
    AbandonmentRate,
    /// The contacts still waiting in a queue at the instant the result is observed at:
    /// `CONTACTS_IN_QUEUE_OBSERVED`, one of the metrics a snapshot request may ask for
    /// ([`SNAPSHOT_METRIC_NAMES`]) and the one of them this service holds a record for. It is read
    /// off the same two stored instants every metric here is counted off, exactly as the real-time
    /// endpoint reads its own count of them (`super::current_metrics`).
    ContactsInQueue,
    /// Every other metric of the catalog: it measures what an AGENT, a bot, an AI agent, a campaign
    /// or an evaluation did with a contact, or a ratio over those, and no operation of this service
    /// records one, so no record accounts for it. The other two metrics a snapshot request may ask
    /// for are of that kind — nothing here hands a contact to an agent
    /// (`CONTACTS_CONNECTED_TO_AGENT_OBSERVED`) or pauses one (`CONTACTS_ON_PAUSE_OBSERVED`).
    Unrecorded,
}

impl Basis {
    /// What the metric `name` counts.
    fn of(name: Option<&str>) -> Self {
        match name.unwrap_or_default() {
            "CONTACTS_QUEUED" | "CONTACTS_QUEUED_BY_ENQUEUE" | "CONTACTS_CREATED" => {
                Self::ContactsArrived
            }
            "CONTACTS_ABANDONED" | "SUM_CONTACTS_DISCONNECTED" => Self::ContactsDisconnected,
            "AVG_ABANDON_TIME" => Self::AverageWait,
            "MAX_QUEUED_TIME" => Self::LongestWait,
            "ABANDONMENT_RATE" => Self::AbandonmentRate,
            "CONTACTS_IN_QUEUE_OBSERVED" => Self::ContactsInQueue,
            _ => Self::Unrecorded,
        }
    }

    /// The value this basis reports over `counted`, or `None` for a calculation the interval holds
    /// no data to perform.
    fn value(self, counted: Counted) -> Option<f64> {
        match self {
            Self::ContactsArrived => Some(counted.arrived),
            Self::ContactsDisconnected => Some(counted.disconnected),
            Self::AverageWait => Some(counted.average_wait),
            Self::LongestWait => Some(counted.longest_wait),
            Self::AbandonmentRate => (counted.arrived > 0.0)
                .then(|| counted.disconnected / counted.arrived * 100.0),
            Self::ContactsInQueue => Some(counted.in_queue),
            Self::Unrecorded => Some(0.0),
        }
    }
}

/// The dimension values one result is reported under: the grouping key the request aggregated by,
/// paired with the value the contacts of that result carry for it, in the order the request listed
/// its groupings.
#[derive(Debug, Clone, Default)]
struct DimensionRow {
    values: Vec<(String, String)>,
}

impl DimensionRow {
    /// The dimension values `contact` carries for `groupings`, or `None` when it carries none for
    /// one of them — which is every dimension this service keeps no record of, a subtype on a
    /// contact started without one, and a queue on a contact whose instance holds none. Such a
    /// contact is accounted for by no result of that report.
    fn of(contact: &ContactFacts, groupings: &[String]) -> Option<Self> {
        let mut values = Vec::new();
        for grouping in groupings {
            let value = match grouping.as_str() {
                QUEUE_KEY => contact.queue_id().map(ToString::to_string),
                CHANNEL_KEY => Some(contact.channel().to_string()),
                SUBTYPE_KEY => contact.subtype().map(ToString::to_string),
                _ => None,
            }?;
            values.push((grouping.clone(), value));
        }
        Some(Self { values })
    }

    /// The part of the page key these values make up.
    fn key(&self) -> String {
        self.values
            .iter()
            .map(|(_, value)| value.as_str())
            .collect::<Vec<&str>>()
            .join("/")
    }

    /// The modelled `Dimensions` map this result reports, or `None` for the summary of a request
    /// that aggregated by nothing, which this operation documents as a summary of all metrics
    /// rather than as a row of named dimensions.
    fn dimensions(&self) -> Option<HashMap<String, String>> {
        if self.values.is_empty() {
            return None;
        }
        Some(self.values.iter().cloned().collect())
    }
}

/// One result of a v2 metric report, as the store hands it over: the interval it reports, the
/// dimension values it is reported under, and what its contacts account for.
#[derive(Debug, Clone)]
struct CountedResult {
    interval: MetricWindow,
    dimensions: DimensionRow,
    counted: Counted,
}

/// One page of a v2 metric report: what each result of the page accounts for, the type and the
/// interval period the report was cut by, and the key the page was cut after while results remain
/// beyond it.
///
/// The page is cut under the store's guard and COUNTED after it is released
/// ([`MetricReportPage::results`]), so one caller's report never holds the shared store while its
/// metrics are reported, and the work is bounded by the page size rather than by the whole report.
#[derive(Debug)]
pub struct MetricReportPage {
    result_type: &'static str,
    /// The period the results were aggregated by, which a report of INSTANTS has none of: a
    /// snapshot request names no interval at all (`ReportTimes::asked_for`).
    period: Option<&'static str>,
    results: Vec<CountedResult>,
    cut_after: Option<String>,
}

impl MetricReportPage {
    /// The key this page was cut after, while results remain beyond it.
    #[must_use]
    pub fn cut_after(&self) -> Option<&str> {
        self.cut_after.as_deref()
    }

    /// The modelled results of this page: one `MetricDataV2` per requested metric inside each,
    /// carrying the metric exactly as the request named it and the value that result's contacts
    /// account for, under the interval that result reports and the type that interval is
    /// (`MetricResultV2$MetricResultType`). For a result of a snapshot request both of that
    /// interval's bounds are the timestamp it was asked for: "For a result with a
    /// `MetricResultType` of `SNAPSHOT`, `StartTime` and `EndTime` both equal the snapshot time."
    #[must_use]
    pub fn results(&self, metrics: &[MetricV2]) -> Vec<MetricResultV2> {
        self.results
            .iter()
            .map(|result| MetricResultV2 {
                metric_result_type: Some(self.result_type.to_string()),
                dimensions: result.dimensions.dimensions(),
                metric_interval: Some(MetricInterval {
                    interval: self.period.map(ToString::to_string),
                    start_time: Some(::aws_smithy_types::DateTime::from_secs(
                        i64::try_from(epoch_seconds(result.interval.start)).unwrap_or_default(),
                    )),
                    end_time: Some(::aws_smithy_types::DateTime::from_secs(
                        i64::try_from(epoch_seconds(result.interval.end)).unwrap_or_default(),
                    )),
                }),
                collections: Some(
                    metrics
                        .iter()
                        .map(|metric| MetricDataV2 {
                            metric: Some(metric.clone()),
                            value: Basis::of(metric.name.as_deref()).value(result.counted),
                        })
                        .collect(),
                ),
            })
            .collect()
    }
}

impl InstanceRecord {
    /// One page of the v2 metric report `request` asks this instance for.
    ///
    /// A result stands for metric DATA rather than for a resource: it exists because contacts of
    /// its interval carry its dimension values, so a request about resources that saw no contact
    /// reports an empty result list rather than a result of zeroes per resource. What each result
    /// accounts for is counted here, once per result; the metrics themselves are reported from it
    /// by [`MetricReportPage::results`], which needs no access to the store.
    ///
    /// The report is cut into one row per INTERVAL of the window the request asks about, or into
    /// one row per INSTANT a snapshot request named ([`ReportTimes`]). A row of a window accounts
    /// for the contacts that arrived or were disconnected inside it; a row of an instant accounts
    /// for the contacts that are waiting in a queue AT it, which is what a value "at one timestamp"
    /// is counted off.
    ///
    /// Reporting only: every result is derived from what is already stored and from the clock, so
    /// answering this changes nothing a later caller sees.
    #[must_use]
    pub fn metric_v2_page(&self, request: &MetricReportRequest<'_>) -> MetricReportPage {
        let contacts = self.contacts_in_filters(request.filters);
        let (period, intervals) = match request.times {
            ReportTimes::Intervals { window, interval } => {
                (Some(interval.period()), interval.intervals(*window))
            }
            ReportTimes::Snapshots(instants) => (
                None,
                instants
                    .iter()
                    .map(|at| MetricWindow {
                        start: *at,
                        end: *at,
                    })
                    .collect(),
            ),
        };
        let at_instants = matches!(request.times, ReportTimes::Snapshots(_));
        let mut rows: Vec<(String, CountedResult)> = Vec::new();
        for interval in intervals {
            let mut grouped: BTreeMap<String, (DimensionRow, Vec<&ContactFacts>)> = BTreeMap::new();
            let counted = contacts.iter().filter(|contact| {
                if at_instants {
                    contact.waiting_at(interval.end)
                } else {
                    contact.arrived_in(interval) || contact.disconnected_in(interval, request.now)
                }
            });
            for contact in counted {
                let Some(dimensions) = DimensionRow::of(contact, request.groupings) else {
                    continue;
                };
                grouped
                    .entry(dimensions.key())
                    .or_insert_with(|| (dimensions, Vec::new()))
                    .1
                    .push(contact);
            }
            for (key, (dimensions, held)) in grouped {
                rows.push((
                    // The page is walked in interval order and then in dimension order, so the
                    // key a token carries names one position in the whole report.
                    format!("{:020}/{key}", epoch_seconds(interval.start)),
                    CountedResult {
                        interval,
                        dimensions,
                        counted: Counted::of(&held, interval, request.now),
                    },
                ));
            }
        }
        let (page, cut_after) = super::paginate(
            rows,
            request.cursor,
            request.max_results,
            DEFAULT_PAGE_SIZE,
        );
        MetricReportPage {
            result_type: request.times.result_type(),
            period,
            results: page,
            cut_after: cut_after.as_deref().and_then(super::decode_page_token),
        }
    }

    /// The contacts of this instance the v2 filter list admits.
    ///
    /// Every contact the instance holds is read once (`InstanceRecord::metric_contacts`, the one
    /// set of facts every metric report of this service counts off) and then narrowed: a contact
    /// has to be admitted by EVERY filter the request carried, because filtering "selects records
    /// that match a set of specified criteria".
    ///
    /// A filter admits a contact when the contact's own value for that filter's key is one of the
    /// values it names — the queue it is waiting in, in either of the two forms a filter may name a
    /// queue by, the channel it was started on, or the channel subtype its segment attributes name.
    /// A filter naming a key no contact of this service carries a value for admits NONE of them,
    /// and one selecting the records that carry no value for such a key ([`NOT_EXISTS_COMPARISON`])
    /// admits every one of them.
    fn contacts_in_filters(&self, filters: &[FilterV2]) -> Vec<ContactFacts> {
        let mut contacts = self.metric_contacts();
        contacts.retain(|contact| {
            filters.iter().all(|filter| {
                let key = filter.filter_key.as_deref().unwrap_or_default();
                let carried = match key {
                    QUEUE_KEY => contact.queue_id().map(ToString::to_string),
                    CHANNEL_KEY => Some(contact.channel().to_string()),
                    SUBTYPE_KEY => contact.subtype().map(ToString::to_string),
                    _ => None,
                };
                if selects_absent_values(filter) {
                    return carried.is_none();
                }
                let named = |value: &String| {
                    if key == QUEUE_KEY {
                        contact.is_queue_named(value)
                    } else {
                        carried.as_deref() == Some(value.as_str())
                    }
                };
                filter
                    .filter_values
                    .as_ref()
                    .is_some_and(|values| values.iter().any(named))
            })
        });
        contacts
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    /// Every key one of the published sets carries, as a set: what a case below counts and tests
    /// membership in, where the report itself tests one key at a time.
    fn as_set(keys: &[&'static str]) -> BTreeSet<&'static str> {
        keys.iter().copied().collect()
    }

    /// The instant `seconds` since the epoch names.
    fn instant(seconds: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)
    }

    /// A modelled timestamp of `seconds`.
    fn timestamp(seconds: u64) -> ::aws_smithy_types::DateTime {
        ::aws_smithy_types::DateTime::from_secs(i64::try_from(seconds).expect("an instant"))
    }

    /// The instant every case below is placed relative to, so none of them depends on when it runs.
    const CALLED_AT: u64 = 1_700_000_000;

    /// RULE: the window's bounds are held to the rules their own members publish — the end follows
    /// the start and is no later than the call, the range is no longer than the interval period
    /// admits, and the start reaches back no further than the history this endpoint keeps.
    #[test]
    fn the_window_follows_the_interval_period_it_is_asked_for() {
        let now = instant(CALLED_AT);
        let total = ReportInterval::asked_for(None).expect("the default period");
        let quarter_hour = ReportInterval::asked_for(Some(&IntervalDetails {
            interval_period: Some("FIFTEEN_MIN".to_string()),
            ..IntervalDetails::default()
        }))
        .expect("a declared period");

        // (case, start, end, interval, served)
        let rows: Vec<(&str, u64, u64, ReportInterval, bool)> = vec![
            ("the hour before the call", CALLED_AT - 3600, CALLED_AT, total, true),
            ("an end at the start", CALLED_AT, CALLED_AT, total, false),
            ("an end before the start", CALLED_AT, CALLED_AT - 60, total, false),
            ("an end after the call", CALLED_AT - 60, CALLED_AT + 60, total, false),
            (
                "the longest range the default period admits",
                CALLED_AT - INTERVAL_WINDOW_MAXIMUM.as_secs(),
                CALLED_AT,
                total,
                true,
            ),
            (
                "one minute past that range",
                CALLED_AT - INTERVAL_WINDOW_MAXIMUM.as_secs() - 60,
                CALLED_AT,
                total,
                false,
            ),
            (
                "the longest range a fifteen-minute period admits",
                CALLED_AT - SHORT_INTERVAL_WINDOW_MAXIMUM.as_secs(),
                CALLED_AT,
                quarter_hour,
                true,
            ),
            (
                "one minute past the fifteen-minute period's range",
                CALLED_AT - SHORT_INTERVAL_WINDOW_MAXIMUM.as_secs() - 60,
                CALLED_AT,
                quarter_hour,
                false,
            ),
            (
                "a start at the far edge of the history kept",
                CALLED_AT - HISTORICAL_REACH.as_secs(),
                CALLED_AT - HISTORICAL_REACH.as_secs() + 3600,
                total,
                true,
            ),
            (
                "a start one minute past it",
                CALLED_AT - HISTORICAL_REACH.as_secs() - 60,
                CALLED_AT - HISTORICAL_REACH.as_secs(),
                total,
                false,
            ),
        ];
        for (case, start, end, interval, served) in rows {
            let window = metric_window(&timestamp(start), &timestamp(end), interval, now);
            assert_eq!(
                window.is_ok(),
                served,
                "case {case:?}: expected served={served}, got {window:?}"
            );
        }
    }

    /// RULE: the results of a window are cut into one interval per step of the period asked for,
    /// and into the one interval of the whole window for the period applied by default.
    #[test]
    fn a_window_is_cut_into_one_interval_per_step_of_its_period() {
        let window = MetricWindow {
            start: instant(CALLED_AT - 24 * 60 * 60),
            end: instant(CALLED_AT),
        };

        // (case, period, how many intervals one day is cut into) — the day the operation's own
        // example states for THIRTY_MIN ("StartTime and EndTime differs by 1 day, then ... returns
        // 48 results"), and the same arithmetic for every other period.
        let rows: Vec<(&str, &str, usize)> = vec![
            ("a quarter of an hour", "FIFTEEN_MIN", 96),
            ("half an hour", "THIRTY_MIN", 48),
            ("an hour", "HOUR", 24),
            ("a day", "DAY", 1),
            ("a week", "WEEK", 1),
            ("the whole window", "TOTAL", 1),
        ];
        for (case, period, expected) in rows {
            let interval = ReportInterval::asked_for(Some(&IntervalDetails {
                interval_period: Some(period.to_string()),
                ..IntervalDetails::default()
            }))
            .unwrap_or_else(|| panic!("case {case:?}: {period} is a declared period"));
            let intervals = interval.intervals(window);
            assert_eq!(
                intervals.len(),
                expected,
                "case {case:?}: expected {expected} intervals, got {}",
                intervals.len()
            );
            assert_eq!(
                (
                    intervals.first().map(|first| first.start),
                    intervals.last().map(|last| last.end)
                ),
                (Some(window.start), Some(window.end)),
                "case {case:?}: the intervals span the window"
            );
        }

        assert_eq!(
            ReportInterval::asked_for(Some(&IntervalDetails::default())).map(ReportInterval::period),
            Some(DEFAULT_INTERVAL_PERIOD),
            "case an interval naming no period: expected the period applied by default"
        );
        assert!(
            ReportInterval::asked_for(Some(&IntervalDetails {
                interval_period: Some("FORTNIGHT".to_string()),
                ..IntervalDetails::default()
            }))
            .is_none(),
            "case a period the model does not declare: expected no interval"
        );
    }

    /// RULE: every period the model declares is one this report can cut a window by, so no request
    /// the boundary admits reaches a period the table here says nothing about.
    #[test]
    fn the_interval_table_carries_every_period_the_model_declares() {
        for period in crate::ops::types::INTERVAL_PERIOD_VALUES {
            assert!(
                ReportInterval::asked_for(Some(&IntervalDetails {
                    interval_period: Some((*period).to_string()),
                    ..IntervalDetails::default()
                }))
                .is_some(),
                "period {period:?}: expected a step and a window maximum"
            );
        }
        assert_eq!(
            INTERVAL_PERIODS.len(),
            crate::ops::types::INTERVAL_PERIOD_VALUES.len(),
            "the table carries one entry per period the model declares, got {} against {}",
            INTERVAL_PERIODS.len(),
            crate::ops::types::INTERVAL_PERIOD_VALUES.len()
        );
    }

    /// RULE: a metric is worth what the records this service holds account for it — the contacts
    /// that arrived, the ones disconnected before an agent answered and how long those waited —
    /// every other metric of the catalog is zero, and a ratio with nothing to divide by has no
    /// value at all.
    #[test]
    fn a_metric_counts_only_what_a_record_accounts_for() {
        let counted = Counted {
            arrived: 4.0,
            disconnected: 2.0,
            average_wait: 30.0,
            longest_wait: 50.0,
            in_queue: 1.0,
        };

        // (case, metric name, the value its basis reports)
        let rows: Vec<(&str, &str, Option<f64>)> = vec![
            ("the contacts queued", "CONTACTS_QUEUED", Some(4.0)),
            ("the contacts created", "CONTACTS_CREATED", Some(4.0)),
            ("the contacts abandoned", "CONTACTS_ABANDONED", Some(2.0)),
            (
                "the contacts disconnected",
                "SUM_CONTACTS_DISCONNECTED",
                Some(2.0),
            ),
            ("how long those waited", "AVG_ABANDON_TIME", Some(30.0)),
            ("the longest of those waits", "MAX_QUEUED_TIME", Some(50.0)),
            ("the share abandoned", "ABANDONMENT_RATE", Some(50.0)),
            (
                "the contacts in queue at the instant observed",
                "CONTACTS_IN_QUEUE_OBSERVED",
                Some(1.0),
            ),
            (
                "a contact observed with an agent",
                "CONTACTS_CONNECTED_TO_AGENT_OBSERVED",
                Some(0.0),
            ),
            (
                "a contact observed on pause",
                "CONTACTS_ON_PAUSE_OBSERVED",
                Some(0.0),
            ),
            ("a contact an agent handled", "CONTACTS_HANDLED", Some(0.0)),
            ("an AI agent's invocations", "AI_AGENT_INVOCATIONS", Some(0.0)),
            ("the messages of a chat", "AVG_MESSAGES", Some(0.0)),
        ];
        for (case, name, expected) in rows {
            let value = Basis::of(Some(name)).value(counted);
            assert_eq!(
                value, expected,
                "case {case:?} ({name}): expected {expected:?}, got {value:?}"
            );
        }

        assert_eq!(
            Basis::of(Some("ABANDONMENT_RATE")).value(Counted::default()),
            None,
            "case a rate with no arrival to divide by: expected no value at all"
        );
    }

    /// RULE: the vocabulary a request narrows and aggregates by is the published set, and the keys
    /// this service holds a record for are members of it — a key outside the set is refused rather
    /// than answered with a report of nothing.
    #[test]
    fn the_published_vocabulary_carries_the_keys_this_service_reports_by() {
        let filters = as_set(FILTER_KEYS);
        let groupings = as_set(GROUPING_KEYS);
        for key in [QUEUE_KEY, CHANNEL_KEY, SUBTYPE_KEY] {
            assert!(
                filters.contains(key) && groupings.contains(key),
                "key {key:?}: expected it published as both a filter and a grouping"
            );
        }
        for key in AUTHORIZING_FILTER_KEYS {
            assert!(
                filters.contains(key),
                "authorizing key {key:?}: expected it published as a filter key"
            );
        }
        assert_eq!(
            filters.len(),
            FILTER_KEYS.len(),
            "the filter vocabulary names each key once"
        );
        assert_eq!(
            groupings.len(),
            GROUPING_KEYS.len(),
            "the grouping vocabulary names each key once"
        );
        assert_eq!(
            as_set(METRIC_NAMES).len(),
            METRIC_NAMES.len(),
            "the metric catalog names each metric once"
        );

        // A request asking for every metric the catalog publishes is one the report counts, and
        // one entry past the bound it counts up to is refused rather than expanded into every row
        // of a page.
        let catalog: Vec<MetricV2> = METRIC_NAMES
            .iter()
            .map(|name| MetricV2 {
                name: Some((*name).to_string()),
                ..MetricV2::default()
            })
            .collect();
        assert!(
            METRICS_PER_REQUEST_MAXIMUM >= METRIC_NAMES.len() + METRIC_IDS_MAXIMUM,
            "the bound admits the whole catalog and the entries that may reference a metric by \
             identifier, got {METRICS_PER_REQUEST_MAXIMUM} against {}",
            METRIC_NAMES.len() + METRIC_IDS_MAXIMUM
        );
        assert!(
            metrics_refusal(&catalog).is_none(),
            "case the whole published catalog: expected it reported, got {:?}",
            metrics_refusal(&catalog)
        );
        let over: Vec<MetricV2> = (0..=METRICS_PER_REQUEST_MAXIMUM)
            .map(|_| catalog[0].clone())
            .collect();
        assert!(
            matches!(
                metrics_refusal(&over),
                Some(MetricRequestRefusal::Parameter(_))
            ),
            "case one metric past the bound: expected the parameter class, got {:?}",
            metrics_refusal(&over)
        );
    }
}
