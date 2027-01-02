// SPDX-License-Identifier: CC0-1.0

//! WHICH layer refuses a `storageClass` the modelled enumerated type does not
//! declare, and what it says.
//!
//! RULE: a value outside the value set the model declares for an operation
//! input's enumerated member is refused by the request validator in FRONT of
//! this service, with HTTP 400 under that validator's own code
//! (`ValidationException`, which names no shape of this model) and its one
//! envelope — `<N> validation error[s] detected: Value at '<member path>' failed
//! to satisfy constraint: Member must satisfy enum value set: [<the values the
//! type admits>]` — whose variable parts are the dotted path of the member the
//! request carried the value in and the value set read off the MODEL. The
//! offending value is echoed nowhere, and the service's own modelled
//! client-input error (`BadRequestException`) is not the code, because the
//! refusal is of the request's shape rather than of anything the service
//! decided.
//!
//! The member under test is `StorageClassConfiguration.storageClass`, which the
//! model targets at `StorageClass` (`smithy_query(query="shape",
//! shape="StorageClassConfiguration,StorageClass")`). The rows span what the
//! rule generalises over rather than one recorded request: every operation of
//! this service that carries the structure — the two creates, the put that sets
//! a table bucket's default, and the start of a migration, which nests it one
//! structure deeper and so states a longer member path — crossed with the
//! spellings a value outside the set arrives in (a name no storage class
//! carries, an admitted value in the wrong case, another service's storage tier,
//! and nothing at all).
//!
//! The accepted rows keep the refusals honest: every value the type DOES admit
//! is put and read back through `GetTableBucketStorageClass`, and a bucket's
//! default is unchanged by the refusals above it — so what is refused is the
//! values outside the set and not the member.

use serde_json::{json, Value};
use service_com_amazonaws_s3tables_s3tablebuckets as s3tables;

use s3tables::state::StorageClass;

use crate::harness::{
    expected_bucket_arn, served, start_migration_request, Emulator, Reply,
};

/// The region every case works in.
const REGION: &str = "us-east-1";

/// The namespace the table-create and migration-start rows address.
const NAMESPACE: &str = "ledger";

/// The code the request validator in front of the service answers under.
const PARAMETER_VALIDATION: &str = "ValidationException";

/// The one client-input error this model declares, and so the code a refusal of
/// a parameter's SHAPE must NOT arrive under.
const SERVICE_REFUSAL: &str = "BadRequestException";

/// The spellings of a value outside `StorageClass` a caller can send: a name no
/// storage class carries, another one, an admitted value in the wrong case,
/// another service's storage tier, and nothing at all.
const OUTSIDE_THE_SET: [&str; 5] = [
    "ULTRA_FAST_TIER",
    "NOT_A_REAL_STORAGE_CLASS",
    "standard",
    "GLACIER",
    "",
];

/// The value set the clause states: the values the MODEL declares for the type,
/// as this crate declares them, sorted — read off the model rather than written
/// out, so a model revision that extends or reorders the type needs no literal
/// changed here.
fn admitted_set() -> String {
    let mut values: Vec<&str> = StorageClass::ALL
        .iter()
        .map(|class| class.as_wire())
        .collect();
    values.sort_unstable();
    values.join(", ")
}

/// The whole sentence a refusal of `member_path` must carry.
fn expected_message(member_path: &str) -> String {
    format!(
        "1 validation error detected: Value at '{member_path}' failed to satisfy constraint: \
         Member must satisfy enum value set: [{}]",
        admitted_set()
    )
}

/// Where a request carries a `storageClassConfiguration`, and the member path a
/// clause about its `storageClass` therefore states.
#[derive(Debug, Clone, Copy)]
enum Site {
    /// `CreateTableBucket`: the configuration travels in a create's body.
    BucketCreate,
    /// `PutTableBucketStorageClass`: the same structure, on a bucket that
    /// exists.
    StorageClassPut,
    /// `CreateTable`: the same structure in another operation's body.
    TableCreate,
    /// `StartTableMigration`: the same structure one structure deeper, inside
    /// the table the migration is to create.
    MigrationStart,
}

impl Site {
    /// How a case names this site.
    fn label(self) -> &'static str {
        match self {
            Self::BucketCreate => "a table bucket create",
            Self::StorageClassPut => "a table bucket storage-class put",
            Self::TableCreate => "a table create",
            Self::MigrationStart => "a migration start",
        }
    }

    /// The dotted path of the member the request carried the value in.
    fn member_path(self) -> &'static str {
        match self {
            Self::BucketCreate | Self::StorageClassPut | Self::TableCreate => {
                "storageClassConfiguration.storageClass"
            }
            Self::MigrationStart => "destinationTable.storageClassConfiguration.storageClass",
        }
    }

    /// The name a refused bucket create would have given its bucket, so a later
    /// listing shows the refusal left nothing behind.
    const REFUSED_BUCKET: &'static str = "storage-class-refused";

    /// The same for the table a refused table create or migration start named.
    const REFUSED_TABLE: &'static str = "storage_class_refused";

    /// Send `value` as this site's storage class.
    async fn send(self, emulator: &Emulator, bucket_arn: &str, value: &str) -> Reply {
        let configuration = json!({ "storageClass": value });
        match self {
            Self::BucketCreate => {
                emulator
                    .create_table_bucket(
                        REGION,
                        &json!({
                            "name": Self::REFUSED_BUCKET,
                            "storageClassConfiguration": configuration,
                        }),
                    )
                    .await
            }
            Self::StorageClassPut => {
                emulator
                    .put_table_bucket_storage_class(REGION, bucket_arn, &configuration)
                    .await
            }
            Self::TableCreate => {
                emulator
                    .create_table(
                        REGION,
                        bucket_arn,
                        NAMESPACE,
                        &json!({
                            "name": Self::REFUSED_TABLE,
                            "format": "ICEBERG",
                            "storageClassConfiguration": configuration,
                        }),
                    )
                    .await
            }
            Self::MigrationStart => {
                let mut request =
                    start_migration_request(bucket_arn, NAMESPACE, Self::REFUSED_TABLE);
                request["destinationTable"]["storageClassConfiguration"] = configuration;
                emulator.start_table_migration(REGION, &request).await
            }
        }
    }
}

/// Assert `reply` is the request validator's refusal of `member_path`, stating
/// the type's whole value set and nothing of what the request carried.
fn assert_validation_refusal(reply: &Reply, case: &str, sent: &str, member_path: &str) {
    assert_eq!(
        reply.status, 400,
        "case {case:?}: expected status 400, got {status} {body}",
        status = reply.status,
        body = reply.body
    );
    assert_eq!(
        reply.error_code.as_deref(),
        Some(PARAMETER_VALIDATION),
        "case {case:?}: expected the validator's code {PARAMETER_VALIDATION} rather than the \
         service's own {SERVICE_REFUSAL}, got {actual:?}",
        actual = reply.error_code
    );
    let message = reply.message();
    assert_eq!(
        message,
        expected_message(member_path),
        "case {case:?}: expected the member path and the model's value set, got {message:?}"
    );
    // The clause quotes nothing of the request. A value that is itself a piece
    // of an admitted value would be found inside the stated set either way, so
    // the whole-sentence assertion above is what covers those.
    let a_piece_of_the_set = StorageClass::ALL
        .iter()
        .any(|class| !sent.is_empty() && class.as_wire().contains(sent));
    if !sent.is_empty() && !a_piece_of_the_set {
        assert!(
            !message.contains(sent),
            "case {case:?}: the refusal must quote no value, got {message:?}"
        );
    }
}

/// The storage class `GetTableBucketStorageClass` reports for `arn`.
async fn reported_class(emulator: &Emulator, arn: &str, case: &str) -> String {
    let read = emulator.get_table_bucket_storage_class(REGION, arn).await;
    assert_eq!(
        read.status, 200,
        "case {case:?}: GetTableBucketStorageClass must be served, got {status} {body}",
        status = read.status,
        body = read.body
    );
    read.body
        .get("storageClassConfiguration")
        .and_then(|configuration| configuration.get("storageClass"))
        .and_then(Value::as_str)
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the read must carry storageClassConfiguration.storageClass, got \
                 {body}",
                body = read.body
            )
        })
        .to_string()
}

/// A table bucket holding [`NAMESPACE`], created naming the class that is NOT
/// the default a bucket falls back to, so a later read tells the class the
/// create named from one a refused call might have written.
async fn fixture(emulator: &Emulator, name: &str, created_with: &str) -> String {
    let arn = served(
        emulator
            .create_table_bucket(
                REGION,
                &json!({
                    "name": name,
                    "storageClassConfiguration": { "storageClass": created_with },
                }),
            )
            .await,
        "CreateTableBucket",
        name,
    )
    .text("arn");
    served(
        emulator
            .create_namespace(REGION, &arn, &json!({ "namespace": [NAMESPACE] }))
            .await,
        "CreateNamespace",
        name,
    );
    arn
}

#[tokio::test]
async fn a_storage_class_outside_the_modelled_set_is_the_validators_refusal_at_every_site() {
    let emulator = Emulator::new();
    let created_with = StorageClass::IntelligentTiering.as_wire();
    let arn = fixture(&emulator, "storage-class-enum", created_with).await;

    for site in [
        Site::BucketCreate,
        Site::StorageClassPut,
        Site::TableCreate,
        Site::MigrationStart,
    ] {
        for value in OUTSIDE_THE_SET {
            let case = format!("the storage class {value:?} at {site}", site = site.label());
            let refused = site.send(&emulator, &arn, value).await;
            assert_validation_refusal(&refused, &case, value, site.member_path());
        }
    }

    // Every refusal above was stated in front of the service, so nothing it
    // addressed moved: the bucket still reports the class its create named, and
    // neither the bucket nor the table a refused call named exists.
    let after = reported_class(&emulator, &arn, "after the refusals").await;
    assert_eq!(
        after, created_with,
        "case \"after the refusals\": the bucket must still report the class its create named, \
         got {after:?}"
    );
    let listed = emulator.list_table_buckets(REGION, &[]).await;
    assert!(
        !listed
            .list("tableBuckets")
            .iter()
            .filter_map(|row| row.get("name").and_then(Value::as_str))
            .any(|name| name == Site::REFUSED_BUCKET),
        "case \"after the refusals\": a refused create must have created nothing, got {body}",
        body = listed.body
    );
    let tables = emulator
        .list_tables(REGION, &arn, &[("namespace", NAMESPACE.to_string())])
        .await;
    assert!(
        tables
            .list("tables")
            .iter()
            .filter_map(|row| row.get("name").and_then(Value::as_str))
            .all(|name| name != Site::REFUSED_TABLE),
        "case \"after the refusals\": a refused table create must have created nothing, got {body}",
        body = tables.body
    );
}

#[tokio::test]
async fn the_refusal_does_not_depend_on_the_bucket_the_call_addresses() {
    let emulator = Emulator::new();
    let created_with = StorageClass::IntelligentTiering.as_wire();
    let resident = fixture(&emulator, "storage-class-addressed", created_with).await;
    let absent = expected_bucket_arn(REGION, "storage-class-nothing-here");

    // The member is judged in front of the lookup, so a bucket that exists and
    // an ARN nothing was created under answer a bad class identically.
    for (label, bucket) in [("a resident bucket", &resident), ("no bucket", &absent)] {
        for value in OUTSIDE_THE_SET {
            let case = format!("{label} and the storage class {value:?}");
            let refused = Site::StorageClassPut.send(&emulator, bucket, value).await;
            assert_validation_refusal(
                &refused,
                &case,
                value,
                Site::StorageClassPut.member_path(),
            );
        }
    }

    // And a well-formed put on that same absent ARN reaches the lookup the
    // refusals above never got to.
    let absent_put = Site::StorageClassPut
        .send(&emulator, &absent, StorageClass::Standard.as_wire())
        .await;
    assert_eq!(
        absent_put.status, 404,
        "case \"a well-formed put on no bucket\": expected the lookup's 404, got {status} {body}",
        status = absent_put.status,
        body = absent_put.body
    );
    assert_eq!(
        absent_put.error_code.as_deref(),
        Some("NotFoundException"),
        "case \"a well-formed put on no bucket\": expected the modelled not-found, got {actual:?}",
        actual = absent_put.error_code
    );
}

#[tokio::test]
async fn every_class_the_modelled_set_admits_is_put_and_read_back() {
    let emulator = Emulator::new();
    let arn = fixture(
        &emulator,
        "storage-class-admitted",
        StorageClass::Standard.as_wire(),
    )
    .await;

    // The whole set the model declares, each put after a refusal of a value
    // outside it, so what the rows above refuse is the values and not the
    // member.
    for class in StorageClass::ALL {
        let wire = class.as_wire();
        let case = format!("the storage class {wire:?}");
        let refused = Site::StorageClassPut
            .send(&emulator, &arn, "NOT_A_REAL_STORAGE_CLASS")
            .await;
        assert_validation_refusal(
            &refused,
            &case,
            "NOT_A_REAL_STORAGE_CLASS",
            Site::StorageClassPut.member_path(),
        );
        served(
            Site::StorageClassPut.send(&emulator, &arn, wire).await,
            "PutTableBucketStorageClass",
            &case,
        );
        let reported = reported_class(&emulator, &arn, &case).await;
        assert_eq!(
            reported, wire,
            "case {case:?}: the read must report the class the put named, got {reported:?}"
        );
    }
}
