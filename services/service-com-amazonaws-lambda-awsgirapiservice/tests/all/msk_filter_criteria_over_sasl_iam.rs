// SPDX-License-Identifier: CC0-1.0

//! Which records of an Amazon MSK cluster's topic a mapping's `FilterCriteria` hand to the
//! function, what the position its consumer group reports does with the ones they reject, and
//! what DELETING the criteria releases — end to end over the SASL/IAM path, which is the only
//! path a serverless cluster's clients have.
//!
//! RULE: `FilterCriteria` is "an object that defines the filter criteria that determine whether
//! Lambda should process an event" and `FilterCriteria$Filters` is "a list of filters", so of the
//! records one pass reads exactly those at least one pattern matches are handed to the function;
//! a record no pattern matches reaches no invocation, and the position the mapping commits into
//! its consumer group moves PAST it exactly as it moves past a record an invocation processed, so
//! the records behind a rejected one are delivered. Criteria the mapping CARRIES decide its
//! records, so criteria carrying a pattern nothing matches admit no record — while "to delete the
//! filter criteria, specify an empty FilterCriteria object"
//! (`UpdateEventSourceMapping$FilterCriteria`) leaves the mapping with no
//! criteria at all, after which every record produced is handed over whatever it carries.
//!
//! Every verdict is computed from what the HANDLER was handed — it forwards each record's own
//! decoded value to a sink queue — and from what the consumer group reports over the brokers' own
//! `OffsetFetch`, which is where every other client of the cluster sees how far the mapping has
//! got. Nothing between the update that clears the criteria and the records produced afterwards
//! reads the mapping: what resumes the delivery is the mapping's own poller and not a caller's
//! read.
//!
//! The rows of the table differ along what the rule generalises over: a value spelling a document
//! the pattern matches, one spelling a document it does not, one whose matching member sits
//! nested under another, one that is plain text and no document at all, and a record carrying a
//! key beside one that carries none — and, beside the table, the three criteria the mapping is
//! held to in turn: a pattern the records match, a pattern nothing matches, and no criteria at
//! all.
//!
//! Every row is produced to EVERY PARTITION of the topic, which is the other thing the rule
//! generalises over: "Topics is the name of the Kafka topic" and a topic's records are divided
//! over its partitions, each read from a position of its own, so the criteria decide each
//! partition's records on their own and the position the mapping commits moves past the rejected
//! records of EACH partition. A topic of one partition cannot tell a mapping that filters every
//! partition from one that filters the first and withholds the rest.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::event_source_mappings::{
    await_mapping_state, call, create_queue, create_running_function, forwarded_records_named,
    forwarded_so_far, get_mapping, LOOK_AGAIN, MAPPINGS_URI, RESULTS_QUEUE_URL, STATE_ENABLED,
};
use crate::msk_sasl_iam_event_source_mapping_delivery::{
    forwarding_handler, given_cluster, published_sasl_iam, Client, ClusterKind,
    CLUSTER_ARN_VARIABLE, FUNCTION_TIMEOUT, TRIM_HORIZON,
};

/// How long a wait for work the mapping has to do is given before the test is a failure. Well
/// above every settle span the chain crosses — the cluster's, the function's, the mapping's and
/// the poller's own cadence — so a wait ends badly only when the work was not done at all.
const DELIVERY_BUDGET: Duration = Duration::from_secs(90);

/// The consumer group the mapping below consumes the cluster as
/// (`AmazonManagedKafkaEventSourceConfig$ConsumerGroupId`), which is the group the position it
/// commits is read back from.
const CONSUMER_GROUP: &str = "filter-criteria-consumer-group";

/// How many partitions the topic the mapping names is created with: more than one, so that what
/// the criteria admit and what the position passes are asserted per partition rather than for a
/// log that has only one.
const PARTITIONS: i32 = 3;

/// The pattern the mapping's one filter carries: a clause on the member a Kafka record's own
/// `value` spells, which is the document Lambda's filtering reads that record by.
const PATTERN: &str = r#"{"value": {"department": ["finance"]}}"#;

/// A pattern no record this suite produces satisfies, so criteria carrying it are criteria the
/// mapping carries and nothing matches.
const MATCHES_NOTHING: &str = r#"{"value": {"department": ["no-such-department"]}}"#;

/// One record of the table: what the producer writes, and whether [`PATTERN`] admits it.
struct Row {
    /// The case, named in every assertion about this record.
    case: &'static str,
    /// The key the record carries, and none for a record written without one.
    key: Option<&'static str>,
    /// The bytes of the record's value, which is also the body the handler forwards for it.
    value: &'static str,
    /// Whether the mapping's criteria admit it.
    admitted: bool,
}

/// The records produced while the criteria are in force, in the order the log holds them.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a keyed document the pattern matches",
            key: Some("key-a"),
            value: r#"{"department":"finance","id":"a"}"#,
            admitted: true,
        },
        Row {
            case: "a document the pattern does not match",
            key: None,
            value: r#"{"department":"retail","id":"b"}"#,
            admitted: false,
        },
        Row {
            case: "a document whose matching member sits beside others",
            key: None,
            value: r#"{"id":"c","department":"finance","amount":12}"#,
            admitted: true,
        },
        Row {
            case: "a value that is no document at all",
            key: Some("key-d"),
            value: "not a document at all",
            admitted: false,
        },
        Row {
            case: "a keyless document the pattern matches",
            key: None,
            value: r#"{"department":"finance","id":"e"}"#,
            admitted: true,
        },
    ]
}

/// The record produced while the criteria hold a list with NO filter in it: one the pattern
/// above would have admitted, so its being withheld is the criteria admitting nothing and
/// nothing else.
const DISCARDED: &str = r#"{"department":"finance","id":"discarded"}"#;

/// The record produced after the criteria are DELETED: one the pattern in force before would have
/// rejected, so its delivery is the deletion taking effect and nothing else.
const RELEASED: &str = r#"{"department":"retail","id":"released"}"#;

/// One record's value as it is produced to `partition`, told apart from the same record on every
/// other partition so that what the sink holds names the partition it came from.
///
/// A document carries the partition as a member of its own — which the pattern decides nothing by,
/// since the clause it carries is about another member — and a value that is no document at all
/// carries it as text, because there is no document to put a member in.
fn on_partition(value: &str, partition: i32) -> String {
    match value.strip_prefix('{') {
        Some(rest) => format!("{{\"partition\":{partition},{rest}"),
        None => format!("{value} on partition {partition}"),
    }
}

/// Lambda, Amazon MSK, Amazon SQS and CloudWatch Logs over ONE shared engine, the shape
/// `core/router/src/lib.rs` mounts them in — brought up through the sibling MSK delivery suite's
/// own bring-up rather than a second copy of it.
fn emulator() -> MultiServiceRouter {
    crate::msk_event_source_mapping_delivery::emulator_on(&std::sync::Arc::new(
        engine::InMemoryEngine::new(),
    ))
}

/// RULE: exactly the records the mapping's `FilterCriteria` admit are handed to the function, the
/// position it commits into its consumer group moves past the ones they reject, and criteria
/// deleted with an empty criteria object release every record produced afterwards.
#[tokio::test]
async fn the_criteria_decide_each_record_and_deleting_them_releases_the_rest() {
    let case = "filter criteria over an MSK topic reached on the SASL/IAM path";
    let slug = "msk-iam-filtered";
    let router = emulator();
    let cluster = given_cluster(&router, case, ClusterKind::Serverless, &format!("{slug}-cl")).await;
    let address = published_sasl_iam(&router, case, &cluster).await;
    let mut client = Client::connect(case, &address).await;
    let topic = format!("{slug}-topic");
    client.create_topic(case, &topic, PARTITIONS).await;
    client
        .await_topic(
            case,
            &topic,
            usize::try_from(PARTITIONS).expect("the partition count fits in a usize"),
        )
        .await;
    let (sink, _arn) = create_queue(&router, case, &format!("{slug}-sink"), &json!({})).await;
    let function = format!("{slug}-fn");
    create_running_function(
        &router,
        case,
        &function,
        &forwarding_handler(),
        FUNCTION_TIMEOUT,
        &json!({
            RESULTS_QUEUE_URL: sink.clone(),
            CLUSTER_ARN_VARIABLE: cluster.clone(),
        }),
    )
    .await;
    let created = call(
        &router,
        "POST",
        MAPPINGS_URI,
        &json!({
            "FunctionName": function,
            "EventSourceArn": cluster,
            "Topics": [topic],
            "StartingPosition": TRIM_HORIZON,
            "BatchSize": 10,
            "Enabled": true,
            "AmazonManagedKafkaEventSourceConfig": { "ConsumerGroupId": CONSUMER_GROUP },
            "FilterCriteria": { "Filters": [{ "Pattern": PATTERN }] },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        202,
        "case {case:?}: CreateEventSourceMapping answered {} {}",
        created.status,
        created.text()
    );
    let uuid = created.string("UUID").unwrap_or_else(|| {
        panic!("case {case:?}: the mapping carries no UUID: {}", created.text())
    });
    await_mapping_state(&router, case, &uuid, STATE_ENABLED).await;

    // The ONE client action: the records are produced where a Kafka client produces them — every
    // row to every partition, so each partition's log holds the same mix of records the criteria
    // admit and reject.
    let table = rows();
    for partition in 0..PARTITIONS {
        let values: Vec<String> = table
            .iter()
            .map(|row| on_partition(row.value, partition))
            .collect();
        let batch: Vec<(Option<&str>, Option<&str>)> = table
            .iter()
            .zip(values.iter())
            .map(|(row, value)| (row.key, Some(value.as_str())))
            .collect();
        client.produce(case, &topic, partition, &batch).await;
    }

    let admitted: Vec<String> = (0..PARTITIONS)
        .flat_map(|partition| {
            table
                .iter()
                .filter(|row| row.admitted)
                .map(move |row| on_partition(row.value, partition))
        })
        .collect();
    // Every record the sink has been handed, gathered as the reads below hand them over: a
    // receive hides what it answered, so each reading is MERGED rather than taken as the whole.
    let mut held: BTreeMap<String, Value> = BTreeMap::new();
    held.extend(forwarded_records_named(&router, &sink, &admitted, DELIVERY_BUDGET).await);
    for partition in 0..PARTITIONS {
        for row in table.iter().filter(|row| row.admitted) {
            let value = on_partition(row.value, partition);
            assert!(
                held.contains_key(&value),
                "case {case:?} / {} on partition {partition}: the record {value:?} the pattern \
                 matches must be delivered, got {:?}; the mapping reports {}",
                row.case,
                held.keys().collect::<Vec<&String>>(),
                get_mapping(&router, &uuid).await.text()
            );
        }
    }

    // The position the mapping committed into its group has passed EVERY record of EVERY
    // partition, the rejected ones included: a committed offset is the one a consumer reads from
    // next, so a batch of this many records leaves each partition of the group at that count.
    let past_them = i64::try_from(table.len()).unwrap_or_default();
    for partition in 0..PARTITIONS {
        await_committed_offset(&mut client, case, &topic, partition, past_them).await;
    }

    // The criteria are replaced by a filter NO record satisfies, which is criteria the mapping
    // carries and nothing matches: what is produced under them reaches no invocation, and the
    // position still moves past it.
    let emptied = call(
        &router,
        "PUT",
        &format!("{MAPPINGS_URI}/{uuid}"),
        &json!({ "FilterCriteria": { "Filters": [{ "Pattern": MATCHES_NOTHING }] } }),
    )
    .await;
    assert_eq!(
        emptied.status,
        202,
        "case {case:?}: UpdateEventSourceMapping stating a filter nothing matches answered {} {}",
        emptied.status,
        emptied.text()
    );
    // The update is asynchronous, so the record produced for it is produced once the mapping
    // reports the criteria in force.
    await_mapping_state(&router, case, &uuid, STATE_ENABLED).await;
    for partition in 0..PARTITIONS {
        let discarded = on_partition(DISCARDED, partition);
        client
            .produce(
                case,
                &topic,
                partition,
                &[(Some("key-f"), Some(discarded.as_str()))],
            )
            .await;
    }
    // The position passing it is what says the pass HANDLED it, with no invocation made.
    let past_discarded = past_them + 1;
    for partition in 0..PARTITIONS {
        await_committed_offset(&mut client, case, &topic, partition, past_discarded).await;
    }

    // The criteria are DELETED, and NOTHING reads the mapping afterwards: what resumes the
    // delivery is its own poller.
    let cleared = call(
        &router,
        "PUT",
        &format!("{MAPPINGS_URI}/{uuid}"),
        &json!({ "FilterCriteria": {} }),
    )
    .await;
    assert_eq!(
        cleared.status,
        202,
        "case {case:?}: UpdateEventSourceMapping answered {} {}",
        cleared.status,
        cleared.text()
    );
    for partition in 0..PARTITIONS {
        let released = on_partition(RELEASED, partition);
        client
            .produce(case, &topic, partition, &[(None, Some(released.as_str()))])
            .await;
    }
    let released: Vec<String> = (0..PARTITIONS)
        .map(|partition| on_partition(RELEASED, partition))
        .collect();
    held.extend(forwarded_records_named(&router, &sink, &released, DELIVERY_BUDGET).await);
    for value in &released {
        assert!(
            held.contains_key(value),
            "case {case:?}: the record {value:?} produced after the criteria were deleted must be \
             delivered, got {:?}; the mapping reports {}",
            held.keys().collect::<Vec<&String>>(),
            get_mapping(&router, &uuid).await.text()
        );
    }

    // And the records the criteria rejected while they were in force reached no invocation at
    // all, which the whole run has now had the patience to show: the ones no pattern matched,
    // and the one produced while the criteria held no filter to match it with.
    held.extend(forwarded_so_far(&router, &sink).await);
    let rejected = (0..PARTITIONS).flat_map(|partition| {
        table
            .iter()
            .filter(|row| !row.admitted)
            .map(move |row| (row.case, on_partition(row.value, partition)))
            .chain(std::iter::once((
                "a record produced while the criteria matched nothing",
                on_partition(DISCARDED, partition),
            )))
    });
    for (row, value) in rejected {
        assert!(
            !held.contains_key(&value),
            "case {case:?} / {row}: the record {value:?} satisfied no filter and must reach no \
             invocation, got {:?}",
            held.keys().collect::<Vec<&String>>()
        );
    }
}

/// Wait until the consumer group the mapping consumes the cluster as reports `wanted` as its
/// committed position for one partition of the topic, read over the brokers' own `OffsetFetch`.
async fn await_committed_offset(
    client: &mut Client,
    case: &str,
    topic: &str,
    partition: i32,
    wanted: i64,
) {
    let deadline = Instant::now() + DELIVERY_BUDGET;
    loop {
        let committed = client
            .committed_offset(case, CONSUMER_GROUP, topic, partition)
            .await;
        if committed == Some(wanted) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the group {CONSUMER_GROUP:?} must report a committed offset of \
             {wanted} for {topic}-{partition} once every record of the batch was handled, got \
             {committed:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}
