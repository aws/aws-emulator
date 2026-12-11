// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP coverage of the metrics configuration a replication
//! destination carries.
//!
//! The rule under test: a destination of a replication rule carries the metrics
//! configuration the write named FOR THAT DESTINATION, so a write persists it
//! per destination and a read of the configuration reports exactly what was
//! persisted — the status for a destination the write named one for, and no
//! `metrics` member at all for a destination it named none for, since a
//! destination with no metrics configuration publishes no replication metrics.
//! A write REPLACES the whole configuration, so a second write changes the
//! metrics of a destination it names and removes the metrics of one it names
//! none for.
//!
//! The table spans what the rule generalises over: the scope the configuration
//! is set at (a table bucket's, which covers the tables it holds, and a table's
//! own), the region the resources live in, how many destinations the one rule
//! carries (the model bounds a rule at 1..5 destinations and the rule list at
//! exactly one) and which metrics configuration each of those destinations
//! carries — every modeled status, and none at all — in a different arrangement
//! per row.

use serde_json::{json, Value};
use service_com_amazonaws_s3tables_s3tablebuckets as s3tables;

use s3tables::state::{
    ComAmazonawsS3tablesS3tablebucketsState as S3TablesState, ReplicationMetricsStatus,
};

use crate::harness::{Emulator, Reply};
use crate::table_maintenance_configuration::create_table;

/// The one client-input error this service's model declares.
const BAD_REQUEST: &str = "BadRequestException";

/// The fixed sentence this service states a `status` member outside the two
/// values a configuration's status takes with, spelled out here rather than read
/// from the crate, so this suite pins the wording itself.
const INVALID_STATUS: &str =
    "The specified status is invalid. Value must be either 'enabled' or 'disabled.'";

/// An IAM role ARN of the form the modeled `IAMRole` pattern accepts
/// (`^arn:.+:iam::[0-9]{12}:role/.+$`, length 20..2048).
const ROLE: &str = "arn:aws:iam::000000000000:role/s3tables-replication";

/// The namespace and the table name every row works with.
const NAMESPACE: &str = "ns";
const TABLE: &str = "t";

/// What a write names as one destination's metrics configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Metrics {
    /// The write carries no `metrics` member for the destination.
    None,
    /// The write names this status for the destination.
    Status(ReplicationMetricsStatus),
}

impl Metrics {
    /// The status a read must report for the destination, or `None` when the
    /// read must report no `metrics` member at all.
    fn reported(self) -> Option<String> {
        match self {
            Self::None => Option::None,
            Self::Status(status) => Some(status.as_wire().to_string()),
        }
    }

    /// The status the store must hold for the destination.
    fn stored(self) -> Option<ReplicationMetricsStatus> {
        match self {
            Self::None => Option::None,
            Self::Status(status) => Some(status),
        }
    }
}

/// Which replication configuration a row sets: the one on the table BUCKET,
/// which covers the tables it holds, or the TABLE's own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scope {
    Bucket,
    Table,
}

/// One row: a configuration set at `scope` whose one rule replicates to as many
/// destinations as `destinations` has entries, each carrying the metrics
/// configuration that entry names, then replaced by one naming
/// `replacement` for the same destinations.
#[derive(Debug)]
struct Case {
    label: &'static str,
    region: &'static str,
    /// The source table bucket's name, which also prefixes the destinations'.
    bucket: &'static str,
    scope: Scope,
    /// The metrics configuration of each destination the first write names.
    /// `ReplicationDestinations` is `@length(min: 1, max: 5)`, so a row carries
    /// between one and five.
    destinations: &'static [Metrics],
    /// The metrics configuration of each destination the REPLACING write names,
    /// different from `destinations` in every row, so a replacement that merged
    /// with what was there cannot pass.
    replacement: &'static [Metrics],
}

fn cases() -> Vec<Case> {
    use ReplicationMetricsStatus::{Disabled, Enabled};

    vec![
        Case {
            label: "the bucket's configuration, one destination with metrics on",
            region: "us-east-1",
            bucket: "destination-metrics-east",
            scope: Scope::Bucket,
            destinations: &[Metrics::Status(Enabled)],
            replacement: &[Metrics::None],
        },
        Case {
            label: "the bucket's configuration, one destination with no metrics named",
            region: "eu-west-1",
            bucket: "destination-metrics-west",
            scope: Scope::Bucket,
            destinations: &[Metrics::None],
            replacement: &[Metrics::Status(Disabled)],
        },
        Case {
            label: "the bucket's configuration, five destinations, the modeled maximum",
            region: "ap-south-1",
            bucket: "destination-metrics-five",
            scope: Scope::Bucket,
            destinations: &[
                Metrics::Status(Enabled),
                Metrics::Status(Disabled),
                Metrics::None,
                Metrics::Status(Disabled),
                Metrics::Status(Enabled),
            ],
            replacement: &[
                Metrics::None,
                Metrics::Status(Enabled),
                Metrics::Status(Enabled),
                Metrics::None,
                Metrics::Status(Disabled),
            ],
        },
        Case {
            label: "the table's own configuration, one destination with metrics off",
            region: "us-west-2",
            bucket: "destination-metrics-table-one",
            scope: Scope::Table,
            destinations: &[Metrics::Status(Disabled)],
            replacement: &[Metrics::Status(Enabled)],
        },
        Case {
            label: "the table's own configuration, three destinations, mixed",
            region: "ca-central-1",
            bucket: "destination-metrics-table-three",
            scope: Scope::Table,
            destinations: &[
                Metrics::None,
                Metrics::Status(Enabled),
                Metrics::Status(Disabled),
            ],
            replacement: &[
                Metrics::Status(Disabled),
                Metrics::None,
                Metrics::Status(Enabled),
            ],
        },
    ]
}

/// One destination of a rule, as the request carries it: the destination table
/// bucket and, when the row names one, its metrics configuration.
fn destination(arn: &str, metrics: Metrics) -> Value {
    match metrics {
        Metrics::None => json!({ "destinationTableBucketARN": arn }),
        Metrics::Status(status) => json!({
            "destinationTableBucketARN": arn,
            "metrics": { "status": status.as_wire() },
        }),
    }
}

/// A configuration whose ONE rule — both rule lists are `@length(1, 1)` —
/// replicates to `destinations`, pairing each ARN with the metrics
/// configuration beside it.
fn configuration(destinations: &[(String, Metrics)]) -> Value {
    json!({
        "role": ROLE,
        "rules": [{
            "destinations": destinations
                .iter()
                .map(|(arn, metrics)| destination(arn, *metrics))
                .collect::<Vec<Value>>(),
        }],
    })
}

/// Create `count` destination table buckets named after `bucket` and answer
/// their ARNs in order.
async fn destination_buckets(
    emulator: &Emulator,
    region: &str,
    bucket: &str,
    count: usize,
) -> Vec<String> {
    let mut arns = Vec::with_capacity(count);
    for index in 0..count {
        let name = format!("{bucket}-dst-{index}");
        let created = emulator
            .create_table_bucket(region, &json!({ "name": name }))
            .await;
        assert_eq!(
            created.status, 200,
            "creating the destination {name:?} must succeed, got {status} {body}",
            status = created.status,
            body = created.body
        );
        arns.push(created.text("arn"));
    }
    arns
}

/// The `(destination ARN, metrics status)` pair of every destination a read
/// reported, in the order the reported rule carries them.
fn reported_destinations(reply: &Reply, case: &str) -> Vec<(String, Option<String>)> {
    assert_eq!(
        reply.status, 200,
        "case {case:?}: the read must succeed, got {status} {body}",
        status = reply.status,
        body = reply.body
    );
    let configuration = reply.body.get("configuration").cloned().unwrap_or_else(|| {
        panic!(
            "case {case:?}: the read has no configuration: {body}",
            body = reply.body
        )
    });
    let rules = configuration
        .get("rules")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the configuration has no rules: {configuration}"));
    assert_eq!(
        rules.len(),
        1,
        "case {case:?}: the model bounds the rule list at exactly one, got {rules:?}"
    );
    rules[0]
        .get("destinations")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the rule has no destinations: {rules:?}"))
        .iter()
        .map(|reported| {
            let arn = reported
                .get("destinationTableBucketARN")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("case {case:?}: a destination has no ARN: {reported}"))
                .to_string();
            let metrics = reported.get("metrics").map(|metrics| {
                metrics
                    .get("status")
                    .and_then(Value::as_str)
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: a metrics configuration has no status: {reported}")
                    })
                    .to_string()
            });
            (arn, metrics)
        })
        .collect()
}

/// The `(destination ARN, metrics status)` pair of every destination the STORE
/// holds for the configuration at `scope` on `arn`.
fn stored_destinations(
    emulator: &Emulator,
    scope: Scope,
    arn: &str,
) -> Vec<(String, Option<ReplicationMetricsStatus>)> {
    let store = emulator.engine.state::<S3TablesState>();
    let store = store.lock();
    let configuration = match scope {
        Scope::Bucket => store
            .table_buckets
            .get(arn)
            .and_then(|bucket| bucket.replication.clone()),
        Scope::Table => store
            .table_by_arn(arn)
            .and_then(|table| table.replication.clone()),
    };
    configuration
        .map(|configuration| {
            configuration
                .rules
                .iter()
                .flat_map(|rule| rule.destinations.iter())
                .map(|destination| (destination.table_bucket_arn.clone(), destination.metrics))
                .collect()
        })
        .unwrap_or_default()
}

/// Set the configuration at `scope` on `arn` and assert the write was accepted.
async fn write(
    emulator: &Emulator,
    region: &str,
    scope: Scope,
    arn: &str,
    configuration: &Value,
    case: &str,
) {
    let reply = match scope {
        Scope::Bucket => {
            emulator
                .put_table_bucket_replication(
                    region,
                    &[("tableBucketARN", arn.to_string())],
                    configuration,
                )
                .await
        }
        Scope::Table => {
            emulator
                .put_table_replication(region, &[("tableArn", arn.to_string())], configuration)
                .await
        }
    };
    assert_eq!(
        reply.status, 200,
        "case {case:?}: the put must succeed, got {status} {body}",
        status = reply.status,
        body = reply.body
    );
}

/// Read the configuration at `scope` on `arn`.
async fn read(emulator: &Emulator, region: &str, scope: Scope, arn: &str) -> Reply {
    match scope {
        Scope::Bucket => emulator.get_table_bucket_replication(region, arn).await,
        Scope::Table => emulator.get_table_replication(region, arn).await,
    }
}

#[tokio::test]
async fn a_read_reports_the_metrics_configuration_the_write_named_per_destination() {
    let emulator = Emulator::new();

    for case in cases() {
        assert_eq!(
            case.destinations.len(),
            case.replacement.len(),
            "case {label:?}: both writes name the same destinations",
            label = case.label
        );
        let (bucket_arn, table_arn) =
            create_table(&emulator, case.region, case.bucket, NAMESPACE, TABLE).await;
        let configured = match case.scope {
            Scope::Bucket => bucket_arn,
            Scope::Table => table_arn,
        };
        let arns =
            destination_buckets(&emulator, case.region, case.bucket, case.destinations.len()).await;

        for (label, asked) in [
            ("the first write", case.destinations),
            ("the replacement", case.replacement),
        ] {
            let case_label = format!("{label} of {row}", row = case.label);
            let destinations: Vec<(String, Metrics)> =
                arns.iter().cloned().zip(asked.iter().copied()).collect();
            write(
                &emulator,
                case.region,
                case.scope,
                &configured,
                &configuration(&destinations),
                &case_label,
            )
            .await;

            // The read reports the record: each destination's ARN with the
            // metrics configuration the write named for it, and no `metrics`
            // member for a destination the write named none for.
            let expected: Vec<(String, Option<String>)> = destinations
                .iter()
                .map(|(arn, metrics)| (arn.clone(), metrics.reported()))
                .collect();
            let reply = read(&emulator, case.region, case.scope, &configured).await;
            let reported = reported_destinations(&reply, &case_label);
            assert_eq!(
                reported, expected,
                "case {case_label:?}: expected the destinations {expected:?}, got {reported:?}"
            );

            // A read reports, it does not write: a second read answers the same.
            let again = read(&emulator, case.region, case.scope, &configured).await;
            let reported_again = reported_destinations(&again, &case_label);
            assert_eq!(
                reported_again, expected,
                "case {case_label:?}: two reads must report the same destinations, got \
                 {reported_again:?}"
            );

            // And what the read reports is what the store holds, per
            // destination, as the typed status rather than the request's text.
            let stored_expected: Vec<(String, Option<ReplicationMetricsStatus>)> = destinations
                .iter()
                .map(|(arn, metrics)| (arn.clone(), metrics.stored()))
                .collect();
            let stored = stored_destinations(&emulator, case.scope, &configured);
            assert_eq!(
                stored, stored_expected,
                "case {case_label:?}: expected the store to hold {stored_expected:?}, got \
                 {stored:?}"
            );
        }
    }
}

#[tokio::test]
async fn every_modeled_metrics_status_is_acted_on() {
    let emulator = Emulator::new();

    // The whole value set of the member, read off this service's own enum —
    // every value `com.amazonaws.s3tables#ReplicationMetricsStatus` declares —
    // so a value the model gains is covered here without a row being added.
    for status in ReplicationMetricsStatus::ALL.iter().copied() {
        let case = format!("the status {wire:?}", wire = status.as_wire());
        let bucket = format!("destination-metrics-{wire}", wire = status.as_wire());
        let created = emulator
            .create_table_bucket("us-east-1", &json!({ "name": bucket }))
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the create must succeed, got {status} {body}",
            status = created.status,
            body = created.body
        );
        let source = created.text("arn");
        let arns = destination_buckets(&emulator, "us-east-1", &bucket, 1).await;
        let destinations = vec![(arns[0].clone(), Metrics::Status(status))];
        write(
            &emulator,
            "us-east-1",
            Scope::Bucket,
            &source,
            &configuration(&destinations),
            &case,
        )
        .await;

        let reply = read(&emulator, "us-east-1", Scope::Bucket, &source).await;
        let reported = reported_destinations(&reply, &case);
        assert_eq!(
            reported,
            vec![(arns[0].clone(), Some(status.as_wire().to_string()))],
            "case {case:?}: expected the status {wire:?} to be reported back, got {reported:?}",
            wire = status.as_wire()
        );
    }
}

#[tokio::test]
async fn a_metrics_status_outside_the_modeled_set_is_refused_and_persists_nothing() {
    let emulator = Emulator::new();

    let created = emulator
        .create_table_bucket("us-east-1", &json!({ "name": "destination-metrics-refused" }))
        .await;
    let source = created.text("arn");
    let arns = destination_buckets(&emulator, "us-east-1", "destination-metrics-refused", 1).await;

    // Spellings that name no value of the member's enum: a status of another
    // case, one of another member's enum, and an empty one.
    for spelling in ["Enabled", "paused", "completed", ""] {
        let case = format!("the status {spelling:?}");
        let request = json!({
            "role": ROLE,
            "rules": [{
                "destinations": [{
                    "destinationTableBucketARN": arns[0],
                    "metrics": { "status": spelling },
                }],
            }],
        });
        let refused = emulator
            .put_table_bucket_replication(
                "us-east-1",
                &[("tableBucketARN", source.clone())],
                &request,
            )
            .await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected 400, got {status} {body}",
            status = refused.status,
            body = refused.body
        );
        assert_eq!(
            refused.error_code.as_deref(),
            Some(BAD_REQUEST),
            "case {case:?}: expected {BAD_REQUEST}, got {actual:?}",
            actual = refused.error_code
        );
        assert_eq!(
            refused.message(),
            INVALID_STATUS,
            "case {case:?}: expected the fixed sentence {INVALID_STATUS:?}, got {actual:?}",
            actual = refused.message()
        );
        let stored = stored_destinations(&emulator, Scope::Bucket, &source);
        assert!(
            stored.is_empty(),
            "case {case:?}: the refused put must persist nothing, got {stored:?}"
        );
    }

    // The member is OPTIONAL: a destination naming no metrics configuration at
    // all is accepted, which is what the refusals above are measured against.
    let destinations = vec![(arns[0].clone(), Metrics::None)];
    write(
        &emulator,
        "us-east-1",
        Scope::Bucket,
        &source,
        &configuration(&destinations),
        "no metrics named",
    )
    .await;
    let reported = reported_destinations(
        &read(&emulator, "us-east-1", Scope::Bucket, &source).await,
        "no metrics named",
    );
    assert_eq!(
        reported,
        vec![(arns[0].clone(), None)],
        "case \"no metrics named\": expected the destination to be reported with no metrics, got \
         {reported:?}"
    );
}
