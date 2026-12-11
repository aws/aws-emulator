// SPDX-License-Identifier: CC0-1.0

//! WHICH resource a stored event destination's records are handed to.
//!
//! RULE: the target of an event destination is resolved from the VALUE its members carry — the
//! records go to whichever ARN-bearing member of the destination names a resource of the kind
//! that destination publishes into (a `deliverystream` ARN for Amazon Data Firehose, a
//! `log-group` ARN for CloudWatch Logs), in the order the model declares those members — because
//! a member's NAME is no evidence of what its value is. The model's own documentation of
//! `KinesisFirehoseDestination` says so by crossing its two members over
//! (`smithy_query(query="shape",shape="KinesisFirehoseDestination,CloudWatchLogsDestination,SnsDestination",model_path="services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/smithy-model/com-amazonaws-pinpointsmsvoice-pinpointsmsvoice.json")`
//! documents `DeliveryStreamArn` as "the ARN of an IAM role" and `IamRoleArn` as "the Amazon
//! Kinesis Data Firehose destination that you want to use in the event destination"), and it is
//! the reading this crate already applies to the same members when it decides a cross-account
//! passed role.
//!
//! The rows span what the rule generalises over: WHICH member carries the target (the one whose
//! name suggests it, the other one, both, neither), the destination KIND (all three, including
//! the single-member Amazon SNS one, where the scan is that member), and the FORM of the value
//! (both separators a resource field is written with, the log-group ARN form that names
//! everything under the group, an ARN of another service, an ARN of the right service naming
//! another resource type, an empty resource name, a value that is no ARN, a blank value and an
//! absent member).

use service_com_amazonaws_pinpointsmsvoice_pinpointsmsvoice::state::{
    voice_events, CloudWatchLogsDest, KinesisFirehoseDest, SnsDest,
};

/// The Region the ARNs of this suite name, and the one a send is signed for.
const REGION: &str = "us-east-1";

/// A Region OTHER than [`REGION`], so a row can tell which ARN the publication read: the Region
/// it is addressed in is the resolved ARN's own.
const OTHER_REGION: &str = "eu-west-1";

/// The account this emulator serves, which every ARN below names.
fn account() -> &'static str {
    engine::emulator_account_id()
}

/// A delivery stream's ARN as Amazon Data Firehose writes one, in `region`.
fn stream_arn(region: &str, name: &str) -> String {
    format!("arn:aws:firehose:{region}:{}:deliverystream/{name}", account())
}

/// A log group's ARN as CloudWatch Logs writes one, in `region`.
fn log_group_arn(region: &str, name: &str) -> String {
    format!("arn:aws:logs:{region}:{}:log-group:{name}", account())
}

/// An IAM role's ARN — the value one of the Firehose members is documented to carry, and the
/// value that names no target of any kind.
fn role_arn(name: &str) -> String {
    format!("arn:aws:iam::{}:role/{name}", account())
}

/// A stored Firehose destination with those two members, each absent where the row says so.
fn firehose(delivery_stream_arn: Option<&str>, iam_role_arn: Option<&str>) -> KinesisFirehoseDest {
    KinesisFirehoseDest {
        delivery_stream_arn: delivery_stream_arn.map(ToString::to_string),
        iam_role_arn: iam_role_arn.map(ToString::to_string),
    }
}

/// A stored CloudWatch Logs destination with those two members.
fn logs(iam_role_arn: Option<&str>, log_group_arn: Option<&str>) -> CloudWatchLogsDest {
    CloudWatchLogsDest {
        iam_role_arn: iam_role_arn.map(ToString::to_string),
        log_group_arn: log_group_arn.map(ToString::to_string),
    }
}

/// One row of a two-member table: what the two members carry, and the resource the destination
/// therefore names — `None` where no member of it names one at all.
struct Row {
    case: &'static str,
    /// The member the model declares FIRST (`DeliveryStreamArn`; `IamRoleArn` for logs).
    first: Option<String>,
    /// The member the model declares SECOND (`IamRoleArn`; `LogGroupArn` for logs).
    second: Option<String>,
    /// The resolved `(ARN, resource name)`, or `None`.
    resolved: Option<(String, String)>,
}

impl Row {
    fn new(
        case: &'static str,
        first: Option<String>,
        second: Option<String>,
        resolved: Option<(&str, &str)>,
    ) -> Self {
        Self {
            case,
            first,
            second,
            resolved: resolved.map(|(arn, name)| (arn.to_string(), name.to_string())),
        }
    }
}

/// Every layout of a `KinesisFirehoseDestination`'s two members, and the delivery stream each
/// one names.
fn firehose_rows() -> Vec<Row> {
    let stream = stream_arn(REGION, "voice-events");
    let other_stream = stream_arn(OTHER_REGION, "voice-events-elsewhere");
    let role = role_arn("voice-events");
    vec![
        Row::new(
            "the stream under DeliveryStreamArn and a role under IamRoleArn",
            Some(stream.clone()),
            Some(role.clone()),
            Some((&stream, "voice-events")),
        ),
        Row::new(
            "the crossed layout this model's member documentation describes",
            Some(role.clone()),
            Some(stream.clone()),
            Some((&stream, "voice-events")),
        ),
        Row::new(
            "the stream under IamRoleArn alone",
            None,
            Some(stream.clone()),
            Some((&stream, "voice-events")),
        ),
        Row::new(
            "the stream under DeliveryStreamArn alone",
            Some(stream.clone()),
            None,
            Some((&stream, "voice-events")),
        ),
        Row::new(
            "a stream under each member: the one the model declares first",
            Some(stream.clone()),
            Some(other_stream.clone()),
            Some((&stream, "voice-events")),
        ),
        Row::new(
            "a stream under IamRoleArn and a value that is no ARN under DeliveryStreamArn",
            Some("voice-events".to_string()),
            Some(stream.clone()),
            Some((&stream, "voice-events")),
        ),
        // AWS writes a resource field in either form, `<type>/<id>` and `<type>:<id>`.
        Row::new(
            "a stream ARN whose resource field uses the colon separator",
            None,
            Some(format!(
                "arn:aws:firehose:{REGION}:{}:deliverystream:voice.events-2026",
                account()
            )),
            Some((
                &format!(
                    "arn:aws:firehose:{REGION}:{}:deliverystream:voice.events-2026",
                    account()
                ),
                "voice.events-2026",
            )),
        ),
        Row::new(
            "a role under each member",
            Some(role.clone()),
            Some(role_arn("voice-events-delivery")),
            None,
        ),
        Row::new(
            "an ARN of Amazon Data Firehose naming another resource type",
            Some(format!(
                "arn:aws:firehose:{REGION}:{}:streamconsumer/voice-events",
                account()
            )),
            None,
            None,
        ),
        Row::new(
            "a stream ARN carrying no stream name",
            Some(stream_arn(REGION, "")),
            None,
            None,
        ),
        Row::new("values that are no ARNs", Some("voice-events".to_string()), Some(String::new()), None),
        Row::new(
            "blank values",
            Some("   ".to_string()),
            Some(String::new()),
            None,
        ),
        Row::new("no member at all", None, None, None),
    ]
}

/// Every layout of a `CloudWatchLogsDestination`'s two members, and the log group each one names.
fn logs_rows() -> Vec<Row> {
    let group = log_group_arn(REGION, "/aws/voice-events");
    let other_group = log_group_arn(OTHER_REGION, "/aws/voice-events-elsewhere");
    let role = role_arn("voice-events");
    vec![
        Row::new(
            "the group under LogGroupArn and a role under IamRoleArn",
            Some(role.clone()),
            Some(group.clone()),
            Some((&group, "/aws/voice-events")),
        ),
        Row::new(
            "the crossed layout: the group under IamRoleArn and a role under LogGroupArn",
            Some(group.clone()),
            Some(role.clone()),
            Some((&group, "/aws/voice-events")),
        ),
        Row::new(
            "the group under IamRoleArn alone",
            Some(group.clone()),
            None,
            Some((&group, "/aws/voice-events")),
        ),
        Row::new(
            "a group under each member: the one the model declares first",
            Some(group.clone()),
            Some(other_group.clone()),
            Some((&group, "/aws/voice-events")),
        ),
        // The ARN form that names the group TOGETHER with everything under it, which is how
        // `DescribeLogGroups` reports it.
        Row::new(
            "the group with everything under it, under IamRoleArn",
            Some(format!("{group}:*")),
            Some(role.clone()),
            Some((&format!("{group}:*"), "/aws/voice-events")),
        ),
        Row::new(
            "a delivery stream under both members, so no log group at all",
            Some(stream_arn(REGION, "voice-events")),
            Some(stream_arn(REGION, "voice-events")),
            None,
        ),
        Row::new(
            "a role under each member",
            Some(role.clone()),
            Some(role_arn("voice-events-delivery")),
            None,
        ),
        Row::new(
            "a value that is no ARN and a blank one",
            Some("/aws/voice-events".to_string()),
            Some("  ".to_string()),
            None,
        ),
        Row::new("no member at all", None, None, None),
    ]
}

/// RULE: a Firehose destination's records go to whichever of its members carries a delivery
/// stream's ARN — the member name is no evidence of what its value is.
#[test]
fn a_firehose_destination_names_the_stream_whichever_member_carries_it() {
    for row in firehose_rows() {
        let destination = firehose(row.first.as_deref(), row.second.as_deref());
        let resolved = voice_events::delivery_stream_named(&destination)
            .map(|(arn, stream)| (arn.to_string(), stream.to_string()));
        assert_eq!(
            resolved, row.resolved,
            "case {:?}: expected the destination to name {:?}, got {resolved:?}",
            row.case, row.resolved
        );
    }
}

/// RULE: a CloudWatch Logs destination's records go to whichever of its members carries a log
/// group's ARN, in either of the two forms that ARN is written in.
#[test]
fn a_logs_destination_names_the_group_whichever_member_carries_it() {
    for row in logs_rows() {
        let destination = logs(row.first.as_deref(), row.second.as_deref());
        let resolved = voice_events::log_group_named(&destination)
            .map(|(arn, group)| (arn.to_string(), group.to_string()));
        assert_eq!(
            resolved, row.resolved,
            "case {:?}: expected the destination to name {:?}, got {resolved:?}",
            row.case, row.resolved
        );
    }
}

/// RULE for the single-member kind: an Amazon SNS destination names the topic its one
/// ARN-bearing member carries, and nothing where that member carries nothing.
#[test]
fn an_sns_destination_names_the_topic_its_one_member_carries() {
    let topic = format!("arn:aws:sns:{REGION}:{}:voice-events", account());
    for (case, member, expected) in [
        ("a topic ARN", Some(topic.clone()), Some(topic.clone())),
        (
            "a topic ARN in another Region",
            Some(format!("arn:aws:sns:{OTHER_REGION}:{}:voice-events", account())),
            Some(format!("arn:aws:sns:{OTHER_REGION}:{}:voice-events", account())),
        ),
        ("a blank value", Some("   ".to_string()), None),
        ("an empty value", Some(String::new()), None),
        ("no member at all", None, None),
    ] {
        let destination = SnsDest {
            topic_arn: member.clone(),
        };
        let resolved = voice_events::topic_named(&destination).map(ToString::to_string);
        assert_eq!(
            resolved, expected,
            "case {case:?}: expected the destination to name {expected:?}, got {resolved:?}"
        );
    }
}

/// RULE (the consequence the publication depends on): the Region a destination's client is
/// addressed in is the RESOLVED ARN's own Region, so the member a target was filed under changes
/// neither which resource is reached nor where it is reached.
#[test]
fn the_publication_is_addressed_where_the_resolved_arn_says() {
    let stream = stream_arn(OTHER_REGION, "voice-events");
    let role = role_arn("voice-events");
    for (case, destination) in [
        ("the un-crossed layout", firehose(Some(&stream), Some(&role))),
        ("the crossed layout", firehose(Some(&role), Some(&stream))),
    ] {
        let (arn, name) = voice_events::delivery_stream_named(&destination).unwrap_or_else(|| {
            panic!("case {case:?}: the destination names a delivery stream")
        });
        assert_eq!(
            name, "voice-events",
            "case {case:?}: expected the stream the destination names, got {name:?}"
        );
        let addressed = voice_events::endpoint_region(arn, voice_events::FIREHOSE_VENDOR, REGION);
        assert_eq!(
            addressed, OTHER_REGION,
            "case {case:?}: expected the resolved ARN's own Region, got {addressed:?}"
        );
    }

    let group = log_group_arn(OTHER_REGION, "/aws/voice-events");
    for (case, destination) in [
        ("the un-crossed layout", logs(Some(&role), Some(&group))),
        ("the crossed layout", logs(Some(&group), Some(&role))),
    ] {
        let (arn, name) = voice_events::log_group_named(&destination)
            .unwrap_or_else(|| panic!("case {case:?}: the destination names a log group"));
        assert_eq!(
            name, "/aws/voice-events",
            "case {case:?}: expected the group the destination names, got {name:?}"
        );
        let addressed = voice_events::endpoint_region(arn, voice_events::LOGS_VENDOR, REGION);
        assert_eq!(
            addressed, OTHER_REGION,
            "case {case:?}: expected the resolved ARN's own Region, got {addressed:?}"
        );
    }
}
