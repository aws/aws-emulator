// SPDX-License-Identifier: CC0-1.0

//! The event notification subscriptions the account holds: the record
//! `CreateEventSubscription` persists, `ModifyEventSubscription` changes,
//! `DescribeEventSubscriptions` reports and `DeleteEventSubscription` takes off the
//! account, plus the readings every one of them shares.
//!
//! A subscription is named: `SubscriptionName` is the ONLY handle the create, the modify and
//! the delete address one by, and `DescribeEventSubscriptions` narrows by it too
//! (`event-subscription-id`), so a name names at most one subscription of the account and the
//! subscription's ARN is built from it ([`EventSubscriptionRecord::arn`]), the way this
//! service already builds a replication subnet group's ARN out of the only handle that
//! addresses one.
//!
//! What a subscription SUBSCRIBES TO is read against two catalogs the service publishes
//! rather than against the model, which types both members as plain strings: the DMS resource
//! types that generate events ([`EVENT_SOURCE_TYPES`]) and the event categories each of those
//! types publishes ([`EVENT_CATEGORY_GROUPS`]) — "a list of event categories FOR A SOURCE
//! TYPE that you want to subscribe to" (`CreateEventSubscription$EventCategories`), so a
//! category belongs to the source type it was asked for and nowhere else.

use std::time::SystemTime;

use crate::ops::types::{EventSubscription, Tag};

use super::{Owed, Pending};

/// The resource-type field a DMS event subscription's ARN carries:
/// `arn:aws:dms:<region>:<account>:es:<subscription name>`, the `es` resource type the IAM
/// resource type for a DMS event subscription publishes.
pub const EVENT_SUBSCRIPTION_RESOURCE_TYPE: &str = "es";

/// The status a subscription `CreateEventSubscription` has accepted carries. One of the
/// values the `EventSubscription$Status` doc publishes ("Can be one of the following:
/// creating | modifying | deleting | active | no-permission | topic-not-exist").
pub const EVENT_SUBSCRIPTION_CREATING: &str = "creating";

/// The status a subscription carries once DMS has it in effect. One of the values the
/// `EventSubscription$Status` doc publishes.
pub const EVENT_SUBSCRIPTION_ACTIVE: &str = "active";

/// The status a subscription carries while a change `ModifyEventSubscription` accepted is
/// being applied to it. The record is owed [`EVENT_SUBSCRIPTION_ACTIVE`] again
/// ([`Owed::ToStatus`]), so a caller that reads straight after the modify still sees the
/// change being applied. One of the values the `EventSubscription$Status` doc publishes.
pub const EVENT_SUBSCRIPTION_MODIFYING: &str = "modifying";

/// The status a subscription `DeleteEventSubscription` has accepted carries: it is on its way
/// off the account, which is the last reading of it the delete answers with
/// ([`Pending::removal`]). One of the values the `EventSubscription$Status` doc publishes.
pub const EVENT_SUBSCRIPTION_DELETING: &str = "deleting";

/// Whether a subscription a request says nothing about is activated.
///
/// `CreateEventSubscription$Enabled` is "a Boolean value; set to true to activate the
/// subscription, or set to false to create the subscription but not activate it", and DMS
/// activates the subscription a request does not ask to be left inactive.
pub const DEFAULT_EVENT_SUBSCRIPTION_ENABLED: bool = true;

/// The longest `SubscriptionName` this service accepts: "This name must be less than 255
/// characters" (`CreateEventSubscription$SubscriptionName`), which the model's plain `String`
/// does not express.
pub const SUBSCRIPTION_NAME_MAX_LEN: usize = 254;

/// How many event subscriptions this emulator holds at once.
///
/// The emulator keeps every subscription in memory for the life of the process and
/// `CreateEventSubscription` is the only operation that adds one, so the store keeps a ceiling
/// on itself and reports reaching it as the quota the operation models
/// (`ResourceQuotaExceededFault`). The number is this emulator's own.
pub const MAX_EVENT_SUBSCRIPTIONS: usize = 100;

/// The DMS resource types that generate the events a subscription can be created for, in the
/// order DMS announces them: "Valid values: replication-instance | replication-task"
/// (`CreateEventSubscription$SourceType`, and the same pair on
/// `ModifyEventSubscription$SourceType`). The model targets both members at a plain `String`,
/// so reading the value against this catalog is the service's job.
pub const EVENT_SOURCE_TYPES: &[&str] = &["replication-instance", "replication-task"];

/// What DMS answers a member whose value is not one of [`EVENT_SOURCE_TYPES`].
///
/// Recorded behaviour for the wording: all fixed text, naming the two types DMS announces and
/// not the value the request carried — "Invalid event source type. Valid types are
/// 'replication-instance', 'replication-task'".
pub const INVALID_EVENT_SOURCE_TYPE_MESSAGE: &str =
    "Invalid event source type. Valid types are 'replication-instance', 'replication-task'";

/// The event categories each source type publishes, which is what `DescribeEventCategories`
/// reports as an `EventCategoryGroup` per type ("lists categories of events subscribed to,
/// and generated by, the applicable DMS resource type").
///
/// Written out here because the model types `EventCategoriesList`'s member as a plain
/// `String`: the catalog is the one the DMS event-category tables publish per resource type —
/// a replication instance's events are grouped under low storage, configuration change,
/// maintenance, deletion, creation, failover, failure, availability and security patch, and a
/// replication task's under configuration change, state change, deletion, creation and
/// failure.
pub const EVENT_CATEGORY_GROUPS: &[(&str, &[&str])] = &[
    (
        "replication-instance",
        &[
            "availability",
            "configuration change",
            "creation",
            "deletion",
            "failover",
            "failure",
            "low storage",
            "maintenance",
            "security patch",
        ],
    ),
    (
        "replication-task",
        &[
            "configuration change",
            "creation",
            "deletion",
            "failure",
            "state change",
        ],
    ),
];

/// The event categories `source_type` publishes, or `None` when it is no source type this
/// service knows.
pub fn event_categories_of(source_type: &str) -> Option<&'static [&'static str]> {
    EVENT_CATEGORY_GROUPS
        .iter()
        .find(|(name, _)| *name == source_type)
        .map(|(_, categories)| *categories)
}

/// The first entry of `categories` that `source_type` does not publish, which is the one a
/// refusal names.
pub fn category_outside_source_type<'a>(
    source_type: &str,
    categories: &'a [String],
) -> Option<&'a String> {
    let published = event_categories_of(source_type)?;
    categories
        .iter()
        .find(|category| !published.contains(&category.as_str()))
}

/// What DMS answers an `EventCategories` entry the request's `SourceType` does not publish.
///
/// "A list of event categories for a source type that you want to subscribe to"
/// (`CreateEventSubscription$EventCategories`): a category belongs to one source type, so the
/// sentence names the category the request carried and the source type it was asked for,
/// which is the pair the caller has to fix one of.
pub fn invalid_event_category_message(category: &str, source_type: &str) -> String {
    format!("Invalid event category: {category} for source type: {source_type}")
}

/// What an `SnsTopicArn` has to name: a topic in Amazon SNS — "the Amazon Resource Name (ARN)
/// of the Amazon SNS topic created for event notification. The ARN is created by Amazon SNS
/// when you create a topic and subscribe to it". Only the vendor is fixed, since an SNS topic
/// ARN's resource field is the topic name itself and names no resource type.
const SNS_TOPIC: ::service_common::arn::Requirement = ::service_common::arn::Requirement {
    vendor: "sns",
    resource_type: None,
    label: "an Amazon SNS topic",
};

/// Why an `SnsTopicArn` was refused, or `None` when it is written as the ARN of an Amazon SNS
/// topic.
///
/// The member is the subscription's delivery target and the model targets it at a plain
/// `String` with no `@pattern`, so reading the ARN form is the service's job: text that is not
/// an SNS topic ARN names no topic at all, which is what the modelled `SNSInvalidTopicFault`
/// ("The SNS topic is invalid") is for. Whether the topic Amazon SNS holds under a well-formed
/// ARN still exists is a different fact, and one the subscription's own status reports rather
/// than a refusal — `EventSubscription$Status` publishes `topic-not-exist` for exactly that.
/// The sentence is the one this service answers every member value it will not accept with
/// ([`super::invalid_arn_value_message`]), so the two refusals of one kind read alike.
pub fn sns_topic_arn_refusal(value: &str) -> Option<String> {
    if SNS_TOPIC.admits(value) {
        return None;
    }
    Some(super::invalid_arn_value_message("SnsTopicArn", value))
}

/// What DMS answers a `SubscriptionName` another event subscription of the account already
/// holds.
///
/// A name names ONE subscription — it is the handle the modify, the delete and the describe
/// resolve — so the sentence names the name the request carried and the subscription that
/// already answers to it, which is also what the fault's own `ResourceArn` member reports.
pub fn subscription_name_in_use_message(name: &str, existing_arn: &str) -> String {
    format!("event subscription {name} already exists as {existing_arn}")
}

/// Why a `SubscriptionName` was refused, as the sentence DMS answers a parameter whose value
/// it will not accept, or `None` when the name is one the service accepts.
///
/// Two readings, both of them the member's own: a request that carried no name at all is
/// answered with the missing-parameter template DMS words every blank required parameter with
/// ("The parameter ", the member as DMS spells it, " must be provided and must not be
/// blank."), and a name past the length the doc publishes — "This name must be less than 255
/// characters" — with the constraint it broke.
pub fn subscription_name_refusal(name: &str) -> Option<String> {
    if name.trim().is_empty() {
        return Some(
            "The parameter SubscriptionName must be provided and must not be blank.".to_string(),
        );
    }
    if name.chars().count() > SUBSCRIPTION_NAME_MAX_LEN {
        return Some(format!(
            "The parameter SubscriptionName must be less than {} characters.",
            SUBSCRIPTION_NAME_MAX_LEN + 1
        ));
    }
    None
}

/// What DMS answers a `SubscriptionName` that names no event subscription of the account,
/// which is the one verdict `ModifyEventSubscription` and `DeleteEventSubscription` both
/// answer.
///
/// The form this service words that verdict in about a resource addressed BY NAME: the
/// capitalised resource label, the name the request carried in single quotes, and the fixed
/// tail — the same sentence shape a replication subnet group that does not exist is refused
/// with ([`super::subnet_group_absent_message`]).
pub fn subscription_not_found_message(name: &str) -> String {
    format!("Event Subscription '{name}' does not exist.")
}

/// What DMS answers a `DescribeEventSubscriptions` that selects no event subscription of the
/// account — whether the request narrowed by `SubscriptionName` or by `Filters`.
///
/// Recorded behaviour for the wording: all fixed text with no variable part at all, and no
/// trailing period — the name or filters the request carried are not quoted back, and one
/// sentence covers both ways of narrowing, since both are "the subscriptions this request
/// selected".
pub const NO_EVENT_SUBSCRIPTION_MATCHES_MESSAGE: &str =
    "No Event Subscriptions found matching provided filters";

/// One event notification subscription.
#[derive(Debug, Clone)]
pub struct EventSubscriptionRecord {
    /// The name the caller gave the subscription, which is what `CustSubscriptionId` reports
    /// and the handle every later operation names it by.
    pub name: String,
    /// The Region the subscription was created in, which its ARN is scoped to.
    pub region: String,
    /// "The Amazon Resource Name (ARN) of the Amazon SNS topic created for event
    /// notification", as the request carried it.
    pub sns_topic_arn: String,
    /// The subscription's status, one of the values the `EventSubscription$Status` doc
    /// publishes.
    pub status: String,
    /// When `CreateEventSubscription` minted it, which is what `SubscriptionCreationTime`
    /// reports.
    pub create_time: SystemTime,
    /// "The type of DMS resource that generates the events", when the request named one. A
    /// subscription created without it is notified of events from every DMS source of the
    /// account, so it carries none.
    pub source_type: Option<String>,
    /// The identifiers of the sources the subscription is notified for. Empty where the
    /// request named none: "if you don't specify a value, notifications are provided for all
    /// sources".
    pub source_ids: Vec<String>,
    /// The event categories the subscription is notified for, each one the `source_type`
    /// publishes. Empty where the request named none, which subscribes to every category.
    pub event_categories: Vec<String>,
    /// Whether the subscription is activated.
    pub enabled: bool,
    /// The subscription's tags, as the create supplied them.
    pub tags: Vec<Tag>,
    /// Bumped once per created resource, so a describe can scan in creation order.
    pub sequence: u64,
    /// The transition this emulator owes the record, if any: the status it settles into after
    /// a create or a modify, or the removal a delete owes.
    pub pending: Option<Pending>,
}

impl EventSubscriptionRecord {
    /// `arn:aws:dms:<region>:<account>:es:<subscription name>` — the handle
    /// `DescribeEventSubscriptions`' `event-subscription-arn` filter selects the subscription
    /// by, and the one a tag on it reports as its `ResourceArn`.
    pub fn arn(&self) -> String {
        super::dms_arn(&self.region, EVENT_SUBSCRIPTION_RESOURCE_TYPE, &self.name)
    }

    /// Whether `value` is one of the two handles `DescribeEventSubscriptions` publishes
    /// filters for: the subscription's id, which is its name (`event-subscription-id`), or its
    /// ARN (`event-subscription-arn`).
    pub fn named_by(&self, value: &str) -> bool {
        self.name == value || self.arn() == value
    }

    /// Record the transition this emulator owes the subscription out of a transient status:
    /// the record carries the status it was given now and [`EVENT_SUBSCRIPTION_ACTIVE`] once
    /// the span passes.
    pub fn owes_active(&mut self, now: SystemTime) {
        self.pending = Some(Pending::after(
            now,
            Owed::ToStatus(EVENT_SUBSCRIPTION_ACTIVE),
        ));
    }

    /// This record as the modelled `EventSubscription` shape: every member that shape
    /// declares, and nothing else.
    ///
    /// Both lists are reported even when the subscription holds none — an empty
    /// `SourceIdsList` is the subscription's answer to "which sources", not the absence of
    /// one — and `SourceType` is reported only where the subscription carries one.
    pub fn to_shape(&self) -> EventSubscription {
        EventSubscription {
            // "The Amazon Web Services customer account associated with the DMS event
            // notification subscription": the account every ARN this emulator mints carries.
            customer_aws_id: Some(emulator_server::emulator_account_id().to_string()),
            cust_subscription_id: Some(self.name.clone()),
            sns_topic_arn: Some(self.sns_topic_arn.clone()),
            status: Some(self.status.clone()),
            subscription_creation_time: Some(subscription_creation_time(self.create_time)),
            source_type: self.source_type.clone(),
            source_ids_list: Some(self.source_ids.clone()),
            event_categories_list: Some(self.event_categories.clone()),
            enabled: self.enabled,
        }
    }
}

/// The form an event subscription's `SubscriptionCreationTime` is rendered in: the calendar
/// date, then the time of day in 24-hour form to the MILLISECOND, separated by a space and
/// carrying no zone marker — `2026-12-09 10:41:26.123`, in UTC.
///
/// Read by `chrono`'s formatter, so the calendar, the zero padding and the fixed count of
/// fractional digits are library-rendered rather than written here.
const SUBSCRIPTION_CREATION_TIME_FORM: &str = "%Y-%m-%d %H:%M:%S%.3f";

/// The instant `at` as an `EventSubscription$SubscriptionCreationTime` carries it.
///
/// The member is a STRING rather than a timestamp, so its form is the service's own rather
/// than one the model's `@timestampFormat` picks. Every operation that answers with an event
/// subscription reports the stored instant through this one renderer, so the create, the
/// modify, the delete and the describe cannot disagree about one subscription's creation
/// time.
pub fn subscription_creation_time(at: SystemTime) -> String {
    let at = super::tstamp(at);
    ::chrono::DateTime::from_timestamp(at.secs(), at.subsec_nanos())
        .map(|utc| utc.format(SUBSCRIPTION_CREATION_TIME_FORM).to_string())
        .unwrap_or_default()
}
