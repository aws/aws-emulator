// SPDX-License-Identifier: CC0-1.0

//! WHICH modelled error a refused request earns, end to end over the wire.
//!
//! RULE: a refusal picks its error class by the FAULT, and the checks are ordered so the class
//! a given request earns is the one the service answers for that fault:
//!
//! * an identifier whose member fixes the resource KIND it addresses is judged against the ARN
//!   grammar of that kind BEFORE anything is looked up under it, so a value that is no ARN of
//!   that kind is the invalid-argument refusal naming the FORMAT — never the not-found refusal,
//!   which only a well-formed identifier naming nothing earns;
//! * a create is refused for a RESOURCE it names and cannot find before the required-member
//!   rule of its destination configuration is applied;
//! * an input member that does not apply to the resource it was sent for is the validation
//!   refusal, worded at that member and at nothing else;
//! * the tag namespace AWS keeps for itself is closed to every CHANGE of a tag set, removals
//!   included;
//! * a dry run reports on the request and on the resource the operation addresses, and goes no
//!   further, so it is answered as a dry run rather than as a miss of something it never read.
//!
//! The recorded cases these were derived from are one row each. The other rows differ along
//! what the rule generalises over: which operation is called, which part of the ARN grammar
//! the identifier breaks, which kind of resource it addresses, which destination member is at
//! fault, which reserved key is named, and which shard a dry run asks for.
//!
//! The wire harness, the ARN builders and the channel and policy helpers are
//! [`crate::stream_tags`]', [`crate::channel_lifecycle`]' and [`crate::resource_policies`]',
//! reused rather than copied.

use serde_json::{json, Value};
use service_com_amazonaws_kinesis_kinesis_20131202::state::{
    channel_arn, could_not_find_shard_message, dry_run_succeeded_message, shard_id,
    stream_not_found_message, CONSUMER_ACTIVE, DEFAULT_DATA_FRESHNESS_SECONDS,
    RESERVED_TAG_KEYS_MESSAGE,
};

use crate::channel_lifecycle::{
    dead_letter_queue, description, member, on_demand_stream, poll_until_channel_active, role_arn,
    schema_arn, storage_configuration, stream_configuration, table_bucket_arn,
};
use crate::resource_policies::policy_for;
use crate::stream_tags::{
    error_code, error_message, held_channel_arn, poll_until, poll_until_active, reported_tags,
    stream_arn, Emulator, REGION,
};

/// The sentence AWS states for a `StreamARN` that is no stream ARN: ENTIRELY fixed text naming
/// the resource kind the member addresses, with nothing of the request in it.
const STREAM_ARN_FORMAT_INVALID: &str = "The format of the stream ARN is invalid.";

/// The same sentence for a `ResourceARN`, whose member addresses "the Kinesis resource" rather
/// than one kind of it.
const RESOURCE_ARN_FORMAT_INVALID: &str = "The format of the resource ARN is invalid.";

/// The modelled error class a parameter that "exceeds its restrictions, is not supported, or
/// can't be used" is refused with.
const INVALID_ARGUMENT: &str = "InvalidArgumentException";

/// The modelled error class an absent resource is refused with.
const NOT_FOUND: &str = "ResourceNotFoundException";

/// The modelled error class an input the service validates before it applies anything is
/// refused with.
const VALIDATION: &str = "ValidationException";

/// The `@length` maximum of the ARN members themselves
/// (`smithy_query(query="shape",shape="StreamARN,ResourceARN")` -> len 1..2048): a value this
/// long still satisfies the member's own constraints, which is what the recorded length-bounds
/// probes send.
const MAX_ARN_LENGTH: usize = 2048;

/// The `@length` maximum of a stream NAME
/// (`smithy_query(query="shape",shape="StreamName")` -> len 1..128), which is as long as the
/// name inside a stream ARN's `stream/<name>` segment may be.
const MAX_STREAM_NAME_LENGTH: usize = 128;

/// The sentence a create states for a streaming table configuration that names no partitioning
/// specification, written out here rather than borrowed from the crate so a drift away from the
/// wording fails.
const PARTITION_SPEC_REQUIRED: &str = "PartitionSpec is required.";

/// The body an operation of a table below is called with for a given identifier.
type BodyOf = Box<dyn Fn(&str) -> Value>;

/// One row of such a table: the operation and the body it is called with.
type OperationRow = (&'static str, BodyOf);

/// The code and the message `operation` refuses `body` with, asserting the refusal is the
/// modelled client one.
async fn refusal(emulator: &Emulator, case: &str, operation: &str, body: &Value) -> (String, String) {
    let (status, response) = emulator.call(operation, body).await;
    assert_eq!(
        status, 400,
        "case {case}: expected the modelled client refusal, got {status} with body {response}"
    );
    (error_code(&response), error_message(&response))
}

/// Assert `operation` refuses `body` with exactly `code` and `says`.
async fn assert_refused(
    emulator: &Emulator,
    case: &str,
    operation: &str,
    body: &Value,
    code: &str,
    says: &str,
) {
    let (actual_code, actual_message) = refusal(emulator, case, operation, body).await;
    assert_eq!(
        actual_code, code,
        "case {case:?}: expected {code}, got {actual_code} with {actual_message:?}"
    );
    assert_eq!(
        actual_message, says,
        "case {case:?}: expected the refusal to state {says:?}, got {actual_message:?}"
    );
}

/// An `ACTIVE` provisioned stream of `shards` shards, polled until it reports the state its
/// create owes it. Answers its ARN.
async fn active_stream(emulator: &Emulator, name: &str, shards: i64) -> String {
    emulator
        .ok(
            name,
            "CreateStream",
            &json!({ "StreamName": name, "ShardCount": shards }),
        )
        .await;
    poll_until_active(emulator, name, name).await;
    stream_arn(REGION, name)
}

/// A stream ARN of this account and region whose resource segment carries `name` — well formed
/// exactly when `name` is a name a stream may carry.
fn arn_naming(name: &str) -> String {
    stream_arn(REGION, name)
}

/// A stream ARN padded out to the ARN member's OWN `@length` maximum, which is what a
/// length-bounds probe sends: it satisfies the member and still names no stream, because the
/// name in its resource segment is far longer than a stream name may be.
fn arn_at_the_member_maximum() -> String {
    let empty = arn_naming("");
    arn_naming(&"p".repeat(MAX_ARN_LENGTH - empty.len()))
}

/// Identifiers that satisfy a stream ARN member's own `@length` and `@pattern` — the model's
/// own walk refuses anything that does not, ahead of every handler — and still address no
/// stream of this service. The rows differ along which part of the grammar they break.
fn malformed_resource_arns(held: &str) -> Vec<(&'static str, String)> {
    vec![
        (
            "a name one past the modelled maximum",
            arn_naming(&"q".repeat(MAX_STREAM_NAME_LENGTH + 1)),
        ),
        ("a name padded to the member's own maximum", arn_at_the_member_maximum()),
        ("an extra path segment", format!("{}/extra", arn_naming(held))),
        (
            "a region token that names no region",
            arn_naming(held).replacen(&format!(":{REGION}:"), ":US-WEST-2:", 1),
        ),
        (
            "a second account segment ahead of the resource",
            arn_naming(held).replacen(
                &format!(":{REGION}:"),
                &format!(":{REGION}:{}:extra:", engine::EMULATOR_ACCOUNT_ID),
                1,
            ),
        ),
    ]
}

/// The identifiers [`malformed_resource_arns`] lists, and the ARN of a CONSUMER of the stream
/// — which is a resource of this service, so it is no stream ARN at all.
fn malformed_stream_arns(held: &str) -> Vec<(&'static str, String)> {
    let mut rows = malformed_resource_arns(held);
    rows.push((
        "a consumer of the stream rather than the stream",
        format!("{}/consumer/reader:1700000000", arn_naming(held)),
    ));
    rows
}

/// A `StreamARN` that is no stream ARN is refused by its FORMAT, with the invalid-argument
/// class and the one fixed sentence, whichever operation it arrived in — while a WELL-FORMED
/// ARN naming no stream is the not-found class, and one naming a held stream is served.
#[tokio::test]
async fn a_stream_arn_that_is_no_stream_arn_is_refused_by_its_format() {
    let emulator = Emulator::new();
    let held = "class-arn-format-held";
    let held_arn = active_stream(&emulator, held, 1).await;
    let absent = arn_naming("class-arn-format-absent");

    // Every operation of this service that addresses a stream resolves it through one lookup,
    // so one row per shape of request is enough to span them: a write, two reads, a tag
    // removal and a delete.
    let operations: Vec<OperationRow> = vec![
        (
            "DecreaseStreamRetentionPeriod",
            Box::new(|arn| json!({ "StreamARN": arn, "RetentionPeriodHours": 24 })),
        ),
        ("DescribeStreamSummary", Box::new(|arn| json!({ "StreamARN": arn }))),
        ("ListShards", Box::new(|arn| json!({ "StreamARN": arn }))),
        (
            "RemoveTagsFromStream",
            Box::new(|arn| json!({ "StreamARN": arn, "TagKeys": ["Environment"] })),
        ),
        ("DeleteStream", Box::new(|arn| json!({ "StreamARN": arn }))),
    ];

    for (operation, body_of) in &operations {
        for (case, arn) in malformed_stream_arns(held) {
            let case = format!("{operation}: {case}");
            assert_refused(
                &emulator,
                &case,
                operation,
                &body_of(&arn),
                INVALID_ARGUMENT,
                STREAM_ARN_FORMAT_INVALID,
            )
            .await;
        }

        // The control: the same operation, an ARN that IS a stream ARN and names no stream.
        let case = format!("{operation}: a well-formed ARN naming no stream");
        assert_refused(
            &emulator,
            &case,
            operation,
            &body_of(&absent),
            NOT_FOUND,
            &stream_not_found_message(&absent),
        )
        .await;
    }

    // And the gate lets the served request through: the stream this account holds is reached
    // by its own ARN.
    emulator
        .ok(
            "a held stream's own ARN",
            "DecreaseStreamRetentionPeriod",
            &json!({ "StreamARN": held_arn, "RetentionPeriodHours": 24 }),
        )
        .await;
}

/// The same rule on a `ResourceARN`: every resource-policy operation refuses an identifier that
/// is no ARN of a resource this service holds by its FORMAT, ahead of the lookup.
#[tokio::test]
async fn a_resource_arn_that_names_no_kinesis_resource_is_refused_by_its_format() {
    let emulator = Emulator::new();
    let held = "class-policy-arn-held";
    let held_arn = active_stream(&emulator, held, 1).await;
    let absent = arn_naming("class-policy-arn-absent");
    let document = policy_for(&held_arn, "ClassPolicy", "kinesis:PutRecord");

    let operations: Vec<OperationRow> = vec![
        (
            "PutResourcePolicy",
            Box::new(move |arn| {
                json!({ "ResourceARN": arn, "Policy": policy_for(arn, "ClassPolicy", "kinesis:PutRecord") })
            }),
        ),
        ("GetResourcePolicy", Box::new(|arn| json!({ "ResourceARN": arn }))),
        ("DeleteResourcePolicy", Box::new(|arn| json!({ "ResourceARN": arn }))),
    ];

    for (operation, body_of) in &operations {
        for (case, arn) in malformed_resource_arns(held) {
            let case = format!("{operation}: {case}");
            assert_refused(
                &emulator,
                &case,
                operation,
                &body_of(&arn),
                INVALID_ARGUMENT,
                RESOURCE_ARN_FORMAT_INVALID,
            )
            .await;
        }

        // The control: a well-formed ARN of a resource this account and region do not hold is
        // the absence refusal instead.
        let case = format!("{operation}: a well-formed ARN naming no resource");
        assert_refused(
            &emulator,
            &case,
            operation,
            &body_of(&absent),
            NOT_FOUND,
            &stream_not_found_message(&absent),
        )
        .await;
    }

    // And the served path is untouched: the held stream takes a policy and reports it back.
    emulator
        .ok(
            "a held resource's own ARN",
            "PutResourcePolicy",
            &json!({ "ResourceARN": held_arn, "Policy": document }),
        )
        .await;
    let read = emulator
        .ok(
            "a held resource's own ARN",
            "GetResourcePolicy",
            &json!({ "ResourceARN": held_arn }),
        )
        .await;
    assert_eq!(
        read["Policy"].as_str(),
        Some(document.as_str()),
        "case \"a held resource's own ARN\": expected the stored document back, got {read}"
    );
}

/// The streaming table destination of a create, with or without its partitioning
/// specification. The namespace and table names are inside the charset their members are
/// modelled with (`smithy_query(query="shape",shape="S3TablesNamespace,S3TablesTableName")` ->
/// `^[0-9a-z_]+$`).
fn tables_destination(partitioned: bool) -> Value {
    let mut configuration = json!({
        "TableBucketARN": table_bucket_arn("class-tables"),
        "Namespace": "events",
        "TableName": "records",
        "CompressionType": "ZSTD",
    });
    if partitioned {
        configuration["PartitionSpec"] = json!({
            "PartitionFields": [{ "Transform": "TIME_HOUR", "SourceName": "written_at" }],
        });
    }
    json!({
        "DeadLetterQueueS3Configuration": dead_letter_queue("class-dlq", "tables/"),
        "S3TablesConfigurationList": [configuration],
    })
}

/// A `CreateChannel` body for a streaming table channel reading `source`.
fn tables_create(name: &str, source: &str, partitioned: bool) -> Value {
    json!({
        "ChannelName": name,
        "ServiceExecutionRoleARN": role_arn("channel-delivery"),
        "StreamConfigurationList": [stream_configuration(
            source,
            "GSR_JSON",
            Some(schema_arn("records", "iceberg")),
        )],
        "S3TablesDestinationConfiguration": tables_destination(partitioned),
    })
}

/// A create that names a source stream this account and region do not hold is refused for THAT
/// missing resource, whatever its destination configuration leaves out — and the destination's
/// own required-member rule is what a create over a HELD stream earns.
#[tokio::test]
async fn a_create_is_refused_for_a_missing_source_stream_before_its_destination_members() {
    let emulator = Emulator::new();
    let source = on_demand_stream(&emulator, "class-create-source").await;
    let absent = arn_naming("class-create-absent");

    // The rows differ along both halves the recorded cases pair: whether the source stream is
    // held, and whether the destination names its partitioning specification.
    let rows: [(&str, &str, bool, &str, String); 3] = [
        (
            "a missing stream and no partitioning specification",
            &absent,
            false,
            NOT_FOUND,
            stream_not_found_message(&absent),
        ),
        (
            "a missing stream with a partitioning specification",
            &absent,
            true,
            NOT_FOUND,
            stream_not_found_message(&absent),
        ),
        (
            "a held stream and no partitioning specification",
            &source,
            false,
            VALIDATION,
            PARTITION_SPEC_REQUIRED.to_string(),
        ),
    ];

    for (index, (case, stream, partitioned, code, says)) in rows.iter().enumerate() {
        let name = format!("class-create-{index}");
        let body = tables_create(&name, stream, *partitioned);
        assert_refused(&emulator, case, "CreateChannel", &body, code, says).await;

        // A refused create stores no channel, so the region holds none under that name.
        let (status, response) = emulator
            .call(
                "DescribeChannel",
                &json!({ "ChannelARN": channel_arn(REGION, &name) }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the refused create to have stored no channel, got {status} \
             with body {response}"
        );
        assert_eq!(
            error_code(&response),
            NOT_FOUND,
            "case {case:?}: expected no channel under that name, got {response}"
        );
    }

    // The control: a held stream with a partitioning specification is served.
    let served = "class-create-served";
    emulator
        .ok("a held stream, partitioned", "CreateChannel", &tables_create(served, &source, true))
        .await;
}

/// An update naming the destination member the channel does not deliver to is the VALIDATION
/// refusal, worded at that member — and nothing of the channel changes.
#[tokio::test]
async fn a_destination_member_that_does_not_apply_is_a_validation_refusal() {
    let emulator = Emulator::new();
    let source = on_demand_stream(&emulator, "class-update-source").await;

    // One stream carries one channel per destination TYPE, so both kinds read the same stream.
    let tables = "class-update-tables";
    let bucket = "class-update-bucket";
    emulator
        .ok(tables, "CreateChannel", &tables_create(tables, &source, true))
        .await;
    emulator
        .ok(
            bucket,
            "CreateChannel",
            &json!({
                "ChannelName": bucket,
                "ServiceExecutionRoleARN": role_arn("channel-delivery"),
                "StreamConfigurationList": [stream_configuration(&source, "JSON", None)],
                "S3DestinationConfiguration": {
                    "StorageConfiguration": storage_configuration("class-update-bucket"),
                },
            }),
        )
        .await;
    let tables_arn = held_channel_arn(&emulator, REGION, tables);
    let bucket_arn = held_channel_arn(&emulator, REGION, bucket);
    poll_until_channel_active(&emulator, tables, &tables_arn).await;
    poll_until_channel_active(&emulator, bucket, &bucket_arn).await;

    // One row per destination member, each sent to the channel it does NOT apply to: the
    // sentence names the member and nothing else — no channel ARN, no destination type.
    let rows = [
        (
            "a bucket update on a streaming table channel",
            &tables_arn,
            json!({ "S3DestinationConfiguration": { "DataFreshnessInSeconds": 400 } }),
            "S3DestinationConfiguration is not applicable for this channel's destination type.",
        ),
        (
            "a streaming table update on a bucket channel",
            &bucket_arn,
            json!({ "S3TablesDestinationConfiguration": { "DataFreshnessInSeconds": 400 } }),
            "S3TablesDestinationConfiguration is not applicable for this channel's destination \
             type.",
        ),
    ];
    for (case, arn, update, says) in rows {
        let mut body = update;
        body["ChannelARN"] = json!(arn);
        assert_refused(&emulator, case, "UpdateChannel", &body, VALIDATION, says).await;
    }

    // The refused updates applied nothing: each channel still carries the destination its
    // create gave it, on the window that create resolved — never the one the refused update
    // asked for — and neither carries the member that did not apply.
    for (case, arn, held_member, other_member) in [
        (
            "the streaming table channel",
            &tables_arn,
            "S3TablesDestinationConfiguration",
            "S3DestinationConfiguration",
        ),
        (
            "the bucket channel",
            &bucket_arn,
            "S3DestinationConfiguration",
            "S3TablesDestinationConfiguration",
        ),
    ] {
        let read = emulator
            .ok(case, "DescribeChannel", &json!({ "ChannelARN": arn }))
            .await;
        let reported = description(case, &read);
        assert_eq!(
            member(case, &reported, "ChannelStatus"),
            "ACTIVE",
            "case {case}: expected the refused update to have changed nothing, got {reported}"
        );
        assert!(
            reported.get(other_member).is_none(),
            "case {case}: expected no {other_member} on this channel, got {reported}"
        );
        assert_eq!(
            reported[held_member]["DataFreshnessInSeconds"].as_i64(),
            Some(i64::from(DEFAULT_DATA_FRESHNESS_SECONDS)),
            "case {case}: expected the window the create resolved, got {reported}"
        );
    }
}

/// A tag key in the namespace AWS keeps for itself cannot be REMOVED either: the removal is
/// refused with the invalid-argument class and the one fixed sentence, and the stored tag set
/// is left exactly as it was.
#[tokio::test]
async fn a_reserved_tag_key_cannot_be_removed() {
    let emulator = Emulator::new();
    let stream = "class-reserved-keys";
    let arn = active_stream(&emulator, stream, 1).await;
    emulator
        .ok(
            "setup",
            "AddTagsToStream",
            &json!({ "StreamName": stream, "Tags": { "Environment": "prod", "Owner": "team" } }),
        )
        .await;

    // The rows differ along which reserved key is named, where it sits among the keys, and
    // which of the two removals of a tag set the request reached.
    let rows: [(&str, &str, Value); 6] = [
        (
            "the bare reserved prefix",
            "RemoveTagsFromStream",
            json!({ "StreamName": stream, "TagKeys": ["aws:"] }),
        ),
        (
            "a reserved key",
            "RemoveTagsFromStream",
            json!({ "StreamName": stream, "TagKeys": ["aws:cloudformation:stack-name"] }),
        ),
        (
            "a reserved key beside an ordinary one",
            "RemoveTagsFromStream",
            json!({ "StreamName": stream, "TagKeys": ["Environment", "aws:owner"] }),
        ),
        (
            "a reserved key addressed by the stream's ARN",
            "RemoveTagsFromStream",
            json!({ "StreamARN": arn, "TagKeys": ["aws:owner"] }),
        ),
        (
            "a reserved key through the tagging API",
            "UntagResource",
            json!({ "ResourceARN": arn, "TagKeys": ["aws:owner"] }),
        ),
        (
            "a reserved key beside an ordinary one through the tagging API",
            "UntagResource",
            json!({ "ResourceARN": arn, "TagKeys": ["Owner", "aws:cloudformation:stack-id"] }),
        ),
    ];
    for (case, operation, body) in rows {
        assert_refused(
            &emulator,
            case,
            operation,
            &body,
            INVALID_ARGUMENT,
            RESERVED_TAG_KEYS_MESSAGE,
        )
        .await;
        let read = emulator
            .ok(case, "ListTagsForStream", &json!({ "StreamName": stream }))
            .await;
        assert_eq!(
            reported_tags(case, &read),
            vec![
                ("Environment".to_string(), "prod".to_string()),
                ("Owner".to_string(), "team".to_string()),
            ],
            "case {case:?}: expected the refused removal to have changed nothing, got {read}"
        );
    }

    // The control: an ordinary key IS removed, so the refusal above is about the namespace and
    // not about removals.
    emulator
        .ok(
            "an ordinary key",
            "RemoveTagsFromStream",
            &json!({ "StreamName": stream, "TagKeys": ["Owner"] }),
        )
        .await;
    let read = emulator
        .ok("an ordinary key", "ListTagsForStream", &json!({ "StreamName": stream }))
        .await;
    assert_eq!(
        reported_tags("an ordinary key", &read),
        vec![("Environment".to_string(), "prod".to_string())],
        "case \"an ordinary key\": expected the ordinary key to be gone, got {read}"
    );
}

/// A consumer registered with `stream`, polled until it reports the state its registration owes
/// it — "a consumer can't read data while in the CREATING or DELETING states". Answers its ARN.
async fn active_consumer(emulator: &Emulator, stream: &str, name: &str) -> String {
    let registered = emulator
        .ok(
            name,
            "RegisterStreamConsumer",
            &json!({ "StreamARN": stream_arn(REGION, stream), "ConsumerName": name }),
        )
        .await;
    let arn = registered["Consumer"]["ConsumerARN"]
        .as_str()
        .unwrap_or_else(|| panic!("case {name}: a registration answers a ConsumerARN"))
        .to_string();
    let reading = arn.clone();
    poll_until(name, &format!("the consumer {name} reports {CONSUMER_ACTIVE}"), || {
        let reading = reading.clone();
        async move {
            let (status, response) = emulator
                .call("DescribeStreamConsumer", &json!({ "ConsumerARN": reading }))
                .await;
            status == 200
                && response["ConsumerDescription"]["ConsumerStatus"].as_str()
                    == Some(CONSUMER_ACTIVE)
        }
    })
    .await;
    arn
}

/// A dry run is answered as a DRY RUN whatever shard it names: the flag reports on the request
/// and on the consumer the operation addresses, so the call stops there rather than carrying on
/// into the shard the push would have read.
#[tokio::test]
async fn a_dry_run_subscription_is_answered_as_a_dry_run_whatever_shard_it_names() {
    let emulator = Emulator::new();
    let stream = "class-dry-run";
    active_stream(&emulator, stream, 1).await;
    let consumer_arn = active_consumer(&emulator, stream, "class-dry-runner").await;

    // The rows differ along which shard the request names: the one the stream holds, the short
    // form the recorded probe sends, an id of the service's own form that nothing laid down,
    // and one of another form altogether.
    let shards = [
        ("the shard the stream holds", shard_id(0)),
        ("the shortest id the member admits", "0".to_string()),
        ("an id of this service's form that nothing holds", shard_id(99)),
        ("an id of another form", "shard-1".to_string()),
    ];
    for (case, shard) in &shards {
        let body = json!({
            "ConsumerARN": consumer_arn,
            "ShardId": shard,
            "StartingPosition": { "Type": "TRIM_HORIZON" },
            "DryRun": true,
        });
        assert_refused(
            &emulator,
            case,
            "SubscribeToShard",
            &body,
            "DryRunOperationException",
            &dry_run_succeeded_message("SubscribeToShard"),
        )
        .await;
    }

    // The control: the SAME request without the flag goes on into the push and is refused for
    // the shard it cannot find, so the dry run is what stopped it above.
    let body = json!({
        "ConsumerARN": consumer_arn,
        "ShardId": shard_id(99),
        "StartingPosition": { "Type": "TRIM_HORIZON" },
        "DryRun": false,
    });
    assert_refused(
        &emulator,
        "no dry run, a shard nothing holds",
        "SubscribeToShard",
        &body,
        NOT_FOUND,
        &could_not_find_shard_message(&shard_id(99), stream),
    )
    .await;
}
