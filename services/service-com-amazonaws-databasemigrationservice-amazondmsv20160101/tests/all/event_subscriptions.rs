// SPDX-License-Identifier: CC0-1.0

//! The DMS event-notification subscription slice over the real wire path (`POST /` with
//! `X-Amz-Target: AmazonDMSv20160101.<Op>`): `CreateEventSubscription`,
//! `DescribeEventSubscriptions`, `ModifyEventSubscription`, `DeleteEventSubscription`, and
//! `ListTagsForResource`, which is where the tags a create attached are read back from.
//!
//! The rules under test:
//!
//! 1. A create persists the subscription the request asked for and answers with it: every
//!    member the request named, the documented default of every member it did not
//!    (`Enabled` activated, both lists empty), the account id, the creation instant in the
//!    form the string member carries, and the `creating` status DMS puts a new subscription
//!    in before it settles into `active` on its own. Every later reading reports the same
//!    record.
//! 2. The tags the create attached are the resource's own: `ListTagsForResource` reports
//!    them at the subscription's `es` ARN, each carrying that ARN, and an ARN that names no
//!    resource of the account is refused rather than answered with an empty list.
//! 3. A describe narrows by `SubscriptionName` and by the two filter names the member doc
//!    publishes (`event-subscription-id`, `event-subscription-arn`); a narrowing that selects
//!    nothing is the resource DMS cannot find, and a filter name outside the published pair is
//!    refused.
//! 4. A modify applies every member the request NAMES and leaves every member it does not
//!    name as the subscription holds it.
//! 5. A subscription's event categories belong to its source type: a category the effective
//!    source type does not publish is refused — by the create and by the modify, whichever
//!    member the call changes — and every category the type DOES publish is accepted. A
//!    source type outside the pair DMS announces is refused with DMS's own sentence.
//! 6. A delete takes the subscription off the account: the answer is the record it removed in
//!    its `deleting` status, and from that call on the name is unreadable, unmodifiable and
//!    free to be taken again.
//! 7. A name another subscription of the account holds cannot be taken twice, and an
//!    `SnsTopicArn` that is not the ARN of an Amazon SNS topic names no topic at all.
//!
//! The rows span what the rules generalise over: which members a call names (each alone,
//! several at once, none beyond the required pair), which source type the subscription
//! carries, which category of which type's catalog it asks for, which handle a describe
//! narrows by, and why a name resolves to nothing.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_databasemigrationservice_amazondmsv20160101::state::{
    EVENT_CATEGORY_GROUPS, EVENT_SOURCE_TYPES, EVENT_SUBSCRIPTION_ACTIVE,
    EVENT_SUBSCRIPTION_CREATING, EVENT_SUBSCRIPTION_DELETING, EVENT_SUBSCRIPTION_MODIFYING,
    INVALID_EVENT_SOURCE_TYPE_MESSAGE, MAX_REQUEST_LIST_ENTRIES,
    NO_EVENT_SUBSCRIPTION_MATCHES_MESSAGE,
};

use crate::migration_task_slice::{error_code, text, Emulator, ACCOUNT, REGION};

/// How long one poll of a clock-owed transition waits before asking again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// How long a poll loop waits for a clock-owed transition before giving up. Far past every
/// span this emulator gives one, so a loaded machine does not fail a case the clock would
/// have settled.
const POLL_BUDGET: Duration = Duration::from_secs(60);

/// The error code every refusal in this suite that is not a modelled fault carries.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValueException";

/// The modelled fault a name that resolves to no subscription is answered with.
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundFault";

/// An Amazon SNS topic ARN in the Region every case signs for, which is what a
/// subscription's delivery target has to be written as.
fn topic_arn(topic: &str) -> String {
    format!("arn:aws:sns:{REGION}:{ACCOUNT}:{topic}")
}

/// The `es` ARN of the subscription named `name`, which is the handle the
/// `event-subscription-arn` filter selects it by and the one its tags carry.
fn subscription_arn(name: &str) -> String {
    format!("arn:aws:dms:{REGION}:{ACCOUNT}:es:{name}")
}

/// Create the subscription `body` asks for, asserting a 200, and answer the
/// `EventSubscription` it reported.
async fn create(emulator: &Emulator, case: &str, body: &Value) -> Value {
    emulator
        .ok(case, "CreateEventSubscription", body)
        .await
        .pointer("/EventSubscription")
        .cloned()
        .unwrap_or(Value::Null)
}

/// A subscription named `name` on the topic of the same name, with no member beyond the
/// required pair, as every case that does not vary the create's members uses.
async fn plain_subscription(emulator: &Emulator, name: &str) -> Value {
    create(
        emulator,
        name,
        &json!({ "SubscriptionName": name, "SnsTopicArn": topic_arn(name) }),
    )
    .await
}

/// The subscriptions a describe reports for `body`, asserting a 200.
async fn describe(emulator: &Emulator, case: &str, body: &Value) -> Vec<Value> {
    emulator
        .ok(case, "DescribeEventSubscriptions", body)
        .await
        .pointer("/EventSubscriptionsList")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The one subscription a describe narrowed to `name` reports, asserting that exactly one
/// matched.
async fn described(emulator: &Emulator, case: &str, name: &str) -> Value {
    let reported = describe(emulator, case, &json!({ "SubscriptionName": name })).await;
    assert_eq!(
        reported.len(),
        1,
        "case {case:?}: expected the describe of {name:?} to report exactly one subscription, \
         got {reported:?}"
    );
    reported[0].clone()
}

/// The `CustSubscriptionId` of every subscription in `reported`, in the order reported.
fn ids(reported: &[Value]) -> Vec<String> {
    reported
        .iter()
        .map(|record| text(record, "/CustSubscriptionId"))
        .collect()
}

/// The strings in the list at `pointer`, treating an absent list as an empty one.
fn list(value: &Value, pointer: &str) -> Vec<String> {
    value
        .pointer(pointer)
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .map(|entry| entry.as_str().unwrap_or("<not a string>").to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// Whether `Enabled` reports an activated subscription. The member is a plain boolean whose
/// model default is `false`, so an absent member reads as not activated.
fn enabled(value: &Value) -> bool {
    value
        .get("Enabled")
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

/// Whether `value` is written as an `EventSubscription$SubscriptionCreationTime`: the
/// calendar date, a space, then the time of day to the millisecond, in
/// `2026-12-09 10:41:26.123` form.
fn is_creation_time(value: &str) -> bool {
    const SEPARATORS: [(usize, char); 6] = [
        (4, '-'),
        (7, '-'),
        (10, ' '),
        (13, ':'),
        (16, ':'),
        (19, '.'),
    ];
    value.len() == 23
        && value.chars().enumerate().all(|(index, character)| {
            match SEPARATORS.iter().find(|(at, _)| *at == index) {
                Some((_, expected)) => character == *expected,
                None => character.is_ascii_digit(),
            }
        })
}

/// Poll the describe narrowed to `name` until the subscription it reports carries `status`,
/// and answer that subscription. A subscription that never reaches it fails the case.
async fn poll_until_status(emulator: &Emulator, case: &str, name: &str, status: &str) -> Value {
    let deadline = Instant::now() + POLL_BUDGET;
    loop {
        let reported = described(emulator, case, name).await;
        if text(&reported, "/Status") == status {
            return reported;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the subscription never reached {status:?}, last {reported}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One create the first rule is asserted over: what the request names beside the required
/// pair, and what the subscription must report for the members this row is about.
struct CreateRow {
    /// What this row varies.
    case: &'static str,
    /// The members the request carries beside `SubscriptionName` and `SnsTopicArn`.
    asks: Value,
    /// The source type the subscription must report, or `None` where it carries none.
    source_type: Option<&'static str>,
    /// The source ids it must report.
    source_ids: Vec<&'static str>,
    /// The event categories it must report.
    categories: Vec<&'static str>,
    /// Whether it must report an activated subscription.
    enabled: bool,
}

/// Every row: each optional member alone, all of them at once, none of them, and the second
/// source type with its own catalog's categories.
fn create_rows() -> Vec<CreateRow> {
    vec![
        CreateRow {
            case: "nothing beside the required pair",
            asks: json!({}),
            source_type: None,
            source_ids: Vec::new(),
            categories: Vec::new(),
            // "Set to true to activate the subscription, or set to false to create the
            // subscription but not activate it" — a request that says nothing is activated.
            enabled: true,
        },
        CreateRow {
            case: "a source type alone",
            asks: json!({ "SourceType": "replication-instance" }),
            source_type: Some("replication-instance"),
            source_ids: Vec::new(),
            categories: Vec::new(),
            enabled: true,
        },
        CreateRow {
            case: "source ids alone",
            asks: json!({ "SourceIds": ["rep-one", "rep-two"] }),
            source_type: None,
            source_ids: vec!["rep-one", "rep-two"],
            categories: Vec::new(),
            enabled: true,
        },
        CreateRow {
            case: "categories of the instance catalog",
            asks: json!({
                "SourceType": "replication-instance",
                "EventCategories": ["creation", "low storage"],
            }),
            source_type: Some("replication-instance"),
            source_ids: Vec::new(),
            categories: vec!["creation", "low storage"],
            enabled: true,
        },
        CreateRow {
            case: "categories of the task catalog",
            asks: json!({
                "SourceType": "replication-task",
                "EventCategories": ["state change"],
            }),
            source_type: Some("replication-task"),
            source_ids: Vec::new(),
            categories: vec!["state change"],
            enabled: true,
        },
        CreateRow {
            case: "created but not activated",
            asks: json!({ "Enabled": false }),
            source_type: None,
            source_ids: Vec::new(),
            categories: Vec::new(),
            enabled: false,
        },
        CreateRow {
            case: "every member at once",
            asks: json!({
                "SourceType": "replication-task",
                "SourceIds": ["task-one"],
                "EventCategories": ["configuration change", "failure"],
                "Enabled": true,
                "Tags": [{ "Key": "team", "Value": "migrations" }],
            }),
            source_type: Some("replication-task"),
            source_ids: vec!["task-one"],
            categories: vec!["configuration change", "failure"],
            enabled: true,
        },
    ]
}

#[tokio::test]
async fn a_create_answers_the_subscription_it_persisted_and_a_later_read_reports_it() {
    for row in create_rows() {
        // One account per row, so a row reads the subscription the row created and nothing a
        // previous row left behind.
        let emulator = Emulator::new();
        let case = row.case;
        let name = "es-created";
        let mut body = json!({ "SubscriptionName": name, "SnsTopicArn": topic_arn("es-topic") });
        for (member, value) in row.asks.as_object().into_iter().flatten() {
            body[member.clone()] = value.clone();
        }

        let created = create(&emulator, case, &body).await;
        assert_eq!(
            (
                text(&created, "/CustSubscriptionId"),
                text(&created, "/CustomerAwsId"),
                text(&created, "/SnsTopicArn"),
                text(&created, "/Status"),
            ),
            (
                name.to_string(),
                ACCOUNT.to_string(),
                topic_arn("es-topic"),
                EVENT_SUBSCRIPTION_CREATING.to_string(),
            ),
            "case {case:?}: expected the created subscription's envelope, got {created}"
        );
        assert_eq!(
            (
                created.get("SourceType").and_then(Value::as_str),
                list(&created, "/SourceIdsList"),
                list(&created, "/EventCategoriesList"),
                enabled(&created),
            ),
            (
                row.source_type,
                row.source_ids
                    .iter()
                    .map(|id| (*id).to_string())
                    .collect::<Vec<String>>(),
                row.categories
                    .iter()
                    .map(|category| (*category).to_string())
                    .collect::<Vec<String>>(),
                row.enabled,
            ),
            "case {case:?}: expected what the request asked to subscribe to, got {created}"
        );
        let reported_at = text(&created, "/SubscriptionCreationTime");
        assert!(
            is_creation_time(&reported_at),
            "case {case:?}: expected a subscription creation time, got {reported_at:?}"
        );

        // Stored, not computed per answer: the reading reports the same record, and the
        // status DMS owed it settles on its own.
        let settled = poll_until_status(&emulator, case, name, EVENT_SUBSCRIPTION_ACTIVE).await;
        let mut expected = created.clone();
        expected["Status"] = json!(EVENT_SUBSCRIPTION_ACTIVE);
        assert_eq!(
            settled, expected,
            "case {case:?}: expected the settled subscription to report the created record, got \
             {settled}"
        );
    }
}

#[tokio::test]
async fn the_tags_a_create_attached_are_read_back_at_the_subscriptions_arn() {
    let emulator = Emulator::new();

    // Two tagged subscriptions and one with no tags at all: a resource that carries no tags
    // answers with an empty list, which is a different answer from a resource the account
    // does not hold.
    let tagged = json!([
        { "Key": "team", "Value": "migrations" },
        { "Key": "stage", "Value": "test" },
    ]);
    create(
        &emulator,
        "a tagged subscription",
        &json!({
            "SubscriptionName": "es-tagged",
            "SnsTopicArn": topic_arn("es-topic"),
            "Tags": tagged,
        }),
    )
    .await;
    create(
        &emulator,
        "another tagged subscription",
        &json!({
            "SubscriptionName": "es-tagged-too",
            "SnsTopicArn": topic_arn("es-topic"),
            "Tags": [{ "Key": "team", "Value": "platform" }],
        }),
    )
    .await;
    plain_subscription(&emulator, "es-untagged").await;

    for (case, body, expected) in [
        (
            "the tags of one subscription",
            json!({ "ResourceArn": subscription_arn("es-tagged") }),
            json!([
                { "Key": "team", "Value": "migrations", "ResourceArn": subscription_arn("es-tagged") },
                { "Key": "stage", "Value": "test", "ResourceArn": subscription_arn("es-tagged") },
            ]),
        ),
        (
            "a subscription that carries no tags",
            json!({ "ResourceArn": subscription_arn("es-untagged") }),
            json!([]),
        ),
        (
            "the tags of several subscriptions at once",
            json!({
                "ResourceArnList": [
                    subscription_arn("es-tagged-too"),
                    subscription_arn("es-tagged"),
                ],
            }),
            json!([
                { "Key": "team", "Value": "platform", "ResourceArn": subscription_arn("es-tagged-too") },
                { "Key": "team", "Value": "migrations", "ResourceArn": subscription_arn("es-tagged") },
                { "Key": "stage", "Value": "test", "ResourceArn": subscription_arn("es-tagged") },
            ]),
        ),
    ] {
        let response = emulator.ok(case, "ListTagsForResource", &body).await;
        assert_eq!(
            response.pointer("/TagList"),
            Some(&expected),
            "case {case:?}: expected the tags attached to the resources named, got {response}"
        );
    }

    // An ARN of this service that names no resource of the account is the resource the
    // operation models as not found; text that is not an ARN of this service names no DMS
    // resource at all, which is a verdict on the parameter.
    for (case, arn, expected_code, expected_message) in [
        (
            "an es ARN nothing was created under",
            subscription_arn("es-nobody-holds"),
            RESOURCE_NOT_FOUND,
            format!(
                "Resource ARN:{} does not exist",
                subscription_arn("es-nobody-holds")
            ),
        ),
        (
            "another service's ARN",
            format!("arn:aws:sns:{REGION}:{ACCOUNT}:es-tagged"),
            INVALID_PARAMETER_VALUE,
            format!(
                "Invalid value arn:aws:sns:{REGION}:{ACCOUNT}:es-tagged for ResourceArn"
            ),
        ),
        (
            "text that is not an ARN",
            "es-tagged".to_string(),
            INVALID_PARAMETER_VALUE,
            "Invalid value es-tagged for ResourceArn".to_string(),
        ),
    ] {
        let (status, response) = emulator
            .call("ListTagsForResource", &json!({ "ResourceArn": arn }))
            .await;
        assert_eq!(
            (status, error_code(&response), text(&response, "/message")),
            (400, expected_code.to_string(), expected_message),
            "case {case:?}: expected the tags read to be refused, got {status} {response}"
        );
    }
}

#[tokio::test]
async fn a_describe_narrows_by_the_name_and_by_the_two_published_filter_names() {
    let emulator = Emulator::new();
    for name in ["es-first", "es-second", "es-third"] {
        plain_subscription(&emulator, name).await;
    }

    // Unnarrowed, a describe reports what the account holds, oldest first.
    let all = describe(&emulator, "what the account holds", &json!({})).await;
    assert_eq!(
        ids(&all),
        vec!["es-first", "es-second", "es-third"],
        "case \"what the account holds\": expected every subscription in creation order, got \
         {all:?}"
    );

    // Each handle the two published filter names select by, one value and several.
    for (case, body, expected) in [
        (
            "the name",
            json!({ "SubscriptionName": "es-second" }),
            vec!["es-second"],
        ),
        (
            "one id",
            json!({ "Filters": [{ "Name": "event-subscription-id", "Values": ["es-third"] }] }),
            vec!["es-third"],
        ),
        (
            "several ids",
            json!({
                "Filters": [{
                    "Name": "event-subscription-id",
                    "Values": ["es-third", "es-first"],
                }],
            }),
            vec!["es-first", "es-third"],
        ),
        (
            "one ARN",
            json!({
                "Filters": [{
                    "Name": "event-subscription-arn",
                    "Values": [subscription_arn("es-first")],
                }],
            }),
            vec!["es-first"],
        ),
        (
            "an ARN and a name that select the same subscription",
            json!({
                "SubscriptionName": "es-second",
                "Filters": [{
                    "Name": "event-subscription-arn",
                    "Values": [subscription_arn("es-second")],
                }],
            }),
            vec!["es-second"],
        ),
    ] {
        let reported = describe(&emulator, case, &body).await;
        assert_eq!(
            ids(&reported),
            expected,
            "case {case:?}: expected exactly the subscriptions named, got {reported:?}"
        );
    }

    // A narrowing that selects nothing is the resource DMS cannot find, and a filter name
    // outside the published pair is refused rather than ignored.
    for (case, body, expected_code, expected_message) in [
        (
            "a name nobody holds",
            json!({ "SubscriptionName": "es-nobody-holds" }),
            RESOURCE_NOT_FOUND,
            NO_EVENT_SUBSCRIPTION_MATCHES_MESSAGE.to_string(),
        ),
        (
            "an id nobody holds",
            json!({
                "Filters": [{ "Name": "event-subscription-id", "Values": ["es-nobody-holds"] }],
            }),
            RESOURCE_NOT_FOUND,
            NO_EVENT_SUBSCRIPTION_MATCHES_MESSAGE.to_string(),
        ),
        (
            "an ARN nothing was minted for",
            json!({
                "Filters": [{
                    "Name": "event-subscription-arn",
                    "Values": [subscription_arn("es-nobody-holds")],
                }],
            }),
            RESOURCE_NOT_FOUND,
            NO_EVENT_SUBSCRIPTION_MATCHES_MESSAGE.to_string(),
        ),
        (
            "a name and a filter that select different subscriptions",
            json!({
                "SubscriptionName": "es-first",
                "Filters": [{ "Name": "event-subscription-id", "Values": ["es-second"] }],
            }),
            RESOURCE_NOT_FOUND,
            NO_EVENT_SUBSCRIPTION_MATCHES_MESSAGE.to_string(),
        ),
        (
            "a filter name the report does not publish",
            json!({
                "Filters": [{ "Name": "event-subscription-topic", "Values": ["anything"] }],
            }),
            INVALID_PARAMETER_VALUE,
            "Unrecognized filter name: event-subscription-topic".to_string(),
        ),
    ] {
        let (status, response) = emulator.call("DescribeEventSubscriptions", &body).await;
        assert_eq!(
            (status, error_code(&response), text(&response, "/message")),
            (400, expected_code.to_string(), expected_message),
            "case {case:?}: expected the describe to be refused, got {status} {response}"
        );
    }
}

#[tokio::test]
async fn a_modify_applies_every_member_it_names_and_leaves_what_it_does_not() {
    // The rows span which member the call names: each alone, several at once, and none
    // beyond the name.
    for (case, asks, expected) in [
        (
            "a new topic",
            json!({ "SnsTopicArn": topic_arn("es-retargeted") }),
            json!({ "SnsTopicArn": topic_arn("es-retargeted") }),
        ),
        (
            "a new source type, with categories both catalogs publish",
            json!({ "SourceType": "replication-task" }),
            json!({ "SourceType": "replication-task" }),
        ),
        (
            "new categories",
            json!({ "EventCategories": ["deletion"] }),
            json!({ "EventCategoriesList": ["deletion"] }),
        ),
        (
            "the subscription deactivated",
            json!({ "Enabled": false }),
            json!({ "Enabled": false }),
        ),
        (
            "several members at once",
            json!({
                "SnsTopicArn": topic_arn("es-elsewhere"),
                "SourceType": "replication-instance",
                "EventCategories": ["low storage", "failover"],
                "Enabled": false,
            }),
            json!({
                "SnsTopicArn": topic_arn("es-elsewhere"),
                "SourceType": "replication-instance",
                "EventCategoriesList": ["low storage", "failover"],
                "Enabled": false,
            }),
        ),
        ("nothing beside the name", json!({}), json!({})),
    ] {
        let emulator = Emulator::new();
        let name = "es-modified";
        let before = create(
            &emulator,
            case,
            &json!({
                "SubscriptionName": name,
                "SnsTopicArn": topic_arn("es-topic"),
                "SourceType": "replication-instance",
                "SourceIds": ["rep-one"],
                "EventCategories": ["creation", "failure"],
            }),
        )
        .await;

        // What the modify must answer: the record as it stood, with every member this row
        // names replaced, in the status a modify puts the subscription in.
        let mut want = before.clone();
        for (member, value) in expected.as_object().into_iter().flatten() {
            want[member.clone()] = value.clone();
        }
        want["Status"] = json!(EVENT_SUBSCRIPTION_MODIFYING);

        let mut body = json!({ "SubscriptionName": name });
        for (member, value) in asks.as_object().into_iter().flatten() {
            body[member.clone()] = value.clone();
        }
        let modified = emulator
            .ok(case, "ModifyEventSubscription", &body)
            .await
            .pointer("/EventSubscription")
            .cloned()
            .unwrap_or(Value::Null);
        assert_eq!(
            modified, want,
            "case {case:?}: expected the subscription the modify left, got {modified}"
        );

        // Stored, not computed per answer: once the status the modify owed has settled, the
        // reading reports the same record.
        let settled = poll_until_status(&emulator, case, name, EVENT_SUBSCRIPTION_ACTIVE).await;
        want["Status"] = json!(EVENT_SUBSCRIPTION_ACTIVE);
        assert_eq!(
            settled, want,
            "case {case:?}: expected a later reading to report the modified subscription, got \
             {settled}"
        );
    }
}

#[tokio::test]
async fn a_category_belongs_to_the_source_type_the_subscription_carries() {
    let emulator = Emulator::new();

    // Every category each source type publishes is accepted, read from the catalog the
    // service publishes rather than listed again here.
    for (source_type, categories) in EVENT_CATEGORY_GROUPS {
        for category in *categories {
            let name = format!(
                "es-{}-{}",
                source_type,
                category.replace(' ', "-")
            );
            let created = create(
                &emulator,
                category,
                &json!({
                    "SubscriptionName": name,
                    "SnsTopicArn": topic_arn("es-topic"),
                    "SourceType": source_type,
                    "EventCategories": [category],
                }),
            )
            .await;
            assert_eq!(
                list(&created, "/EventCategoriesList"),
                vec![(*category).to_string()],
                "case {category:?}: expected {source_type} to publish the category, got {created}"
            );
        }
    }

    // A category one type publishes and the other does not is refused, whichever call puts
    // the pair out of step: the create that asks for both, the modify that changes the
    // categories, and the modify that changes the source type under the categories the
    // subscription already holds.
    let refusal = |category: &str, source_type: &str| {
        format!("Invalid event category: {category} for source type: {source_type}")
    };
    for (source_type, category) in [
        ("replication-task", "low storage"),
        ("replication-task", "failover"),
        ("replication-instance", "state change"),
    ] {
        let (status, response) = emulator
            .call(
                "CreateEventSubscription",
                &json!({
                    "SubscriptionName": "es-mismatched",
                    "SnsTopicArn": topic_arn("es-topic"),
                    "SourceType": source_type,
                    "EventCategories": [category],
                }),
            )
            .await;
        assert_eq!(
            (status, error_code(&response), text(&response, "/message")),
            (
                400,
                INVALID_PARAMETER_VALUE.to_string(),
                refusal(category, source_type)
            ),
            "case {source_type} {category:?}: expected the create to be refused, got {status} \
             {response}"
        );

        let held = format!("es-held-{}", category.replace(' ', "-"));
        create(
            &emulator,
            category,
            &json!({
                "SubscriptionName": held,
                "SnsTopicArn": topic_arn("es-topic"),
                "SourceType": source_type,
            }),
        )
        .await;
        let (status, response) = emulator
            .call(
                "ModifyEventSubscription",
                &json!({ "SubscriptionName": held, "EventCategories": [category] }),
            )
            .await;
        assert_eq!(
            (status, error_code(&response), text(&response, "/message")),
            (
                400,
                INVALID_PARAMETER_VALUE.to_string(),
                refusal(category, source_type)
            ),
            "case {source_type} {category:?}: expected the modify to be refused, got {status} \
             {response}"
        );
    }

    // The same rule read from the other side: the categories stay and the SOURCE TYPE moves
    // out from under them.
    create(
        &emulator,
        "a retargeted subscription",
        &json!({
            "SubscriptionName": "es-retarget",
            "SnsTopicArn": topic_arn("es-topic"),
            "SourceType": "replication-instance",
            "EventCategories": ["low storage"],
        }),
    )
    .await;
    let (status, response) = emulator
        .call(
            "ModifyEventSubscription",
            &json!({ "SubscriptionName": "es-retarget", "SourceType": "replication-task" }),
        )
        .await;
    assert_eq!(
        (status, error_code(&response), text(&response, "/message")),
        (
            400,
            INVALID_PARAMETER_VALUE.to_string(),
            refusal("low storage", "replication-task")
        ),
        "case \"a retargeted subscription\": expected the modify to be refused, got {status} \
         {response}"
    );

    // A source type outside the pair DMS announces is refused with DMS's own sentence, by
    // both operations that take one.
    for value in ["endpoint", "replication-server", "REPLICATION-INSTANCE", ""] {
        for (operation, body) in [
            (
                "CreateEventSubscription",
                json!({
                    "SubscriptionName": "es-bad-source-type",
                    "SnsTopicArn": topic_arn("es-topic"),
                    "SourceType": value,
                }),
            ),
            (
                "ModifyEventSubscription",
                json!({ "SubscriptionName": "es-retarget", "SourceType": value }),
            ),
        ] {
            let (status, response) = emulator.call(operation, &body).await;
            assert_eq!(
                (status, error_code(&response), text(&response, "/message")),
                (
                    400,
                    "ValidationException".to_string(),
                    INVALID_EVENT_SOURCE_TYPE_MESSAGE.to_string()
                ),
                "case {operation} {value:?}: expected the source type to be refused, got \
                 {status} {response}"
            );
        }
    }

    // Both announced types are accepted, which is the other half of the same catalog.
    assert_eq!(
        EVENT_SOURCE_TYPES,
        &["replication-instance", "replication-task"],
        "expected the two source types DMS announces"
    );
}

#[tokio::test]
async fn a_caller_sized_list_is_held_to_the_bound_on_every_member_that_carries_one() {
    let emulator = Emulator::new();

    /// `count` entries named after `prefix`, as a request's list member carries them.
    fn entries(prefix: &str, count: usize) -> Vec<String> {
        (0..count).map(|index| format!("{prefix}-{index}")).collect()
    }

    // At the bound every member is accepted; one entry past it is refused, naming the member,
    // the bound and the count the request carried.
    let at_bound = MAX_REQUEST_LIST_ENTRIES;
    let past_bound = MAX_REQUEST_LIST_ENTRIES + 1;
    create(
        &emulator,
        "lists at the bound",
        &json!({
            "SubscriptionName": "es-bounded",
            "SnsTopicArn": topic_arn("es-topic"),
            "SourceIds": entries("rep", at_bound),
            "Tags": entries("key", at_bound)
                .into_iter()
                .map(|key| json!({ "Key": key, "Value": "bounded" }))
                .collect::<Vec<Value>>(),
        }),
    )
    .await;

    let refusal = |member: &str, count: usize| {
        format!(
            "{member} must carry at most {MAX_REQUEST_LIST_ENTRIES} entries, and this request \
             carries {count}"
        )
    };
    for (case, operation, body, member) in [
        (
            "source ids past the bound",
            "CreateEventSubscription",
            json!({
                "SubscriptionName": "es-unbounded",
                "SnsTopicArn": topic_arn("es-topic"),
                "SourceIds": entries("rep", past_bound),
            }),
            "SourceIds",
        ),
        (
            "tags past the bound",
            "CreateEventSubscription",
            json!({
                "SubscriptionName": "es-unbounded",
                "SnsTopicArn": topic_arn("es-topic"),
                "Tags": entries("key", past_bound)
                    .into_iter()
                    .map(|key| json!({ "Key": key, "Value": "unbounded" }))
                    .collect::<Vec<Value>>(),
            }),
            "Tags",
        ),
        (
            "categories past the bound",
            "CreateEventSubscription",
            json!({
                "SubscriptionName": "es-unbounded",
                "SnsTopicArn": topic_arn("es-topic"),
                "EventCategories": entries("category", past_bound),
            }),
            "EventCategories",
        ),
        (
            "categories past the bound on a modify",
            "ModifyEventSubscription",
            json!({
                "SubscriptionName": "es-bounded",
                "EventCategories": entries("category", past_bound),
            }),
            "EventCategories",
        ),
        (
            "ARNs past the bound on a tags read",
            "ListTagsForResource",
            json!({
                "ResourceArnList": entries("es", past_bound)
                    .into_iter()
                    .map(|name| json!(subscription_arn(&name)))
                    .collect::<Vec<Value>>(),
            }),
            "ResourceArnList",
        ),
    ] {
        let (status, response) = emulator.call(operation, &body).await;
        assert_eq!(
            (status, error_code(&response), text(&response, "/message")),
            (
                400,
                "ValidationException".to_string(),
                refusal(member, past_bound)
            ),
            "case {case:?}: expected the over-long list to be refused, got {status} {response}"
        );
    }

    // The refused creates stored nothing: only the subscription that was accepted is held.
    let held = describe(&emulator, "what the account holds", &json!({})).await;
    assert_eq!(
        ids(&held),
        vec!["es-bounded"],
        "expected only the subscription whose lists were within the bound, got {held:?}"
    );
}

#[tokio::test]
async fn a_delete_takes_the_subscription_off_the_account_and_releases_its_name() {
    let emulator = Emulator::new();
    let kept = plain_subscription(&emulator, "es-kept").await;
    let doomed = create(
        &emulator,
        "the subscription to delete",
        &json!({
            "SubscriptionName": "es-doomed",
            "SnsTopicArn": topic_arn("es-topic"),
            "SourceType": "replication-task",
            "EventCategories": ["creation"],
            "Tags": [{ "Key": "team", "Value": "migrations" }],
        }),
    )
    .await;

    let deleted = emulator
        .ok(
            "the accepted delete",
            "DeleteEventSubscription",
            &json!({ "SubscriptionName": "es-doomed" }),
        )
        .await
        .pointer("/EventSubscription")
        .cloned()
        .unwrap_or(Value::Null);
    let mut want = doomed.clone();
    want["Status"] = json!(EVENT_SUBSCRIPTION_DELETING);
    assert_eq!(
        deleted, want,
        "case \"the accepted delete\": expected the record the delete removed, got {deleted}"
    );

    // From that call on the account does not hold it: it is unreadable, unmodifiable, and
    // cannot be deleted twice. Each refusal is the one verdict worded per operation.
    let (status, response) = emulator
        .call(
            "DescribeEventSubscriptions",
            &json!({ "SubscriptionName": "es-doomed" }),
        )
        .await;
    assert_eq!(
        (status, error_code(&response), text(&response, "/message")),
        (
            400,
            RESOURCE_NOT_FOUND.to_string(),
            NO_EVENT_SUBSCRIPTION_MATCHES_MESSAGE.to_string()
        ),
        "case \"the deleted subscription\": expected the describe to find nothing, got {status} \
         {response}"
    );
    for (operation, body) in [
        (
            "ModifyEventSubscription",
            json!({ "SubscriptionName": "es-doomed", "Enabled": false }),
        ),
        (
            "DeleteEventSubscription",
            json!({ "SubscriptionName": "es-doomed" }),
        ),
    ] {
        let (status, response) = emulator.call(operation, &body).await;
        assert_eq!(
            (status, error_code(&response), text(&response, "/message")),
            (
                400,
                RESOURCE_NOT_FOUND.to_string(),
                "Event Subscription 'es-doomed' does not exist.".to_string()
            ),
            "case {operation}: expected the call on the deleted subscription to be refused, got \
             {status} {response}"
        );
    }
    // Its tags left with it.
    let (status, response) = emulator
        .call(
            "ListTagsForResource",
            &json!({ "ResourceArn": subscription_arn("es-doomed") }),
        )
        .await;
    assert_eq!(
        (status, error_code(&response)),
        (400, RESOURCE_NOT_FOUND.to_string()),
        "case \"the deleted subscription's tags\": expected the read to be refused, got {status} \
         {response}"
    );

    // The subscription nothing deleted is untouched, and the name the deleted one held is
    // free: a new subscription takes it and is the subscription the new request asked for.
    let remaining = describe(&emulator, "what the account holds", &json!({})).await;
    assert_eq!(
        ids(&remaining),
        vec!["es-kept"],
        "expected only the subscription nothing deleted, got {remaining:?}"
    );
    assert_eq!(
        text(&remaining[0], "/SnsTopicArn"),
        text(&kept, "/SnsTopicArn"),
        "expected the kept subscription to be unchanged by the delete"
    );
    let again = create(
        &emulator,
        "the released name",
        &json!({
            "SubscriptionName": "es-doomed",
            "SnsTopicArn": topic_arn("es-again"),
            "SourceType": "replication-instance",
        }),
    )
    .await;
    assert_eq!(
        (
            text(&again, "/SnsTopicArn"),
            again.get("SourceType").and_then(Value::as_str),
            list(&again, "/EventCategoriesList"),
        ),
        (
            topic_arn("es-again"),
            Some("replication-instance"),
            Vec::<String>::new()
        ),
        "case \"the released name\": expected a new subscription rather than the deleted one, \
         got {again}"
    );
}

#[tokio::test]
async fn a_name_the_account_holds_and_a_topic_that_is_not_one_are_refused() {
    let emulator = Emulator::new();
    plain_subscription(&emulator, "es-taken").await;

    let (status, response) = emulator
        .call(
            "CreateEventSubscription",
            &json!({
                "SubscriptionName": "es-taken",
                "SnsTopicArn": topic_arn("es-elsewhere"),
            }),
        )
        .await;
    assert_eq!(
        (
            status,
            error_code(&response),
            text(&response, "/message"),
            text(&response, "/resourceArn"),
        ),
        (
            400,
            "ResourceAlreadyExistsFault".to_string(),
            format!(
                "event subscription es-taken already exists as {}",
                subscription_arn("es-taken")
            ),
            subscription_arn("es-taken"),
        ),
        "case \"a name the account holds\": expected the second create to be refused, got \
         {status} {response}"
    );
    // The refusal changed nothing: the subscription that holds the name still reports its own
    // topic.
    let held = described(&emulator, "the subscription that holds the name", "es-taken").await;
    assert_eq!(
        text(&held, "/SnsTopicArn"),
        topic_arn("es-taken"),
        "expected the held subscription to be unchanged by the refusal, got {held}"
    );

    // A delivery target that is not written as an Amazon SNS topic ARN names no topic at
    // all. The rows span how a value fails to be one: not an ARN, another service's
    // resource, and an ARN missing the fields.
    for (case, value) in [
        ("a bare topic name", "es-topic".to_string()),
        (
            "another service's ARN",
            format!("arn:aws:sqs:{REGION}:{ACCOUNT}:es-topic"),
        ),
        ("an ARN with missing fields", "arn:aws:sns:es-topic".to_string()),
        ("an empty value", String::new()),
    ] {
        for (operation, body) in [
            (
                "CreateEventSubscription",
                json!({ "SubscriptionName": "es-new", "SnsTopicArn": value }),
            ),
            (
                "ModifyEventSubscription",
                json!({ "SubscriptionName": "es-taken", "SnsTopicArn": value }),
            ),
        ] {
            let (status, response) = emulator.call(operation, &body).await;
            assert_eq!(
                (status, error_code(&response), text(&response, "/message")),
                (
                    400,
                    "SNSInvalidTopicFault".to_string(),
                    format!("Invalid value {value} for SnsTopicArn")
                ),
                "case {operation} {case:?}: expected the topic to be refused, got {status} \
                 {response}"
            );
        }
    }

    // A well-formed SNS topic ARN is accepted by both, which is the other side of the same
    // reading.
    let retargeted = emulator
        .ok(
            "a well-formed topic",
            "ModifyEventSubscription",
            &json!({
                "SubscriptionName": "es-taken",
                "SnsTopicArn": topic_arn("es-elsewhere"),
            }),
        )
        .await;
    assert_eq!(
        text(&retargeted, "/EventSubscription/SnsTopicArn"),
        topic_arn("es-elsewhere"),
        "case \"a well-formed topic\": expected the retargeted subscription, got {retargeted}"
    );
}
