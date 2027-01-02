// SPDX-License-Identifier: CC0-1.0

//! What Personalize's resource refusals SAY, over the wire.
//!
//! A modelled error carries the service's own wording for its class: the fixed text of
//! that class's sentence, and only the parts the service itself varies (here, the ARN a
//! lookup was asked about). A refusal is not a place to compose a local diagnostic, so
//! neither the request nor the store may add a value to a sentence the service keeps
//! constant.
//!
//! Each suite below is a table whose rows vary what the rule generalises over — how many
//! resources (and of which types) hold the one being deleted, the KIND of resource an ARN
//! addresses and the operation that resolves it, and the shape of the ARN that resolves to
//! nothing — so the recorded case is one row among several.

use crate::dataset_group_lifecycle::{
    assert_deleted, avro_schema, create_active_group, create_dataset, create_group_holding_records,
    create_schema, error_code, error_message, Emulator, ACCOUNT, REGION,
};

/// How a refusal of the REQUEST — a value outside the expression its member is modelled
/// with — is worded, which is this suite's concern one layer earlier: before a handler
/// resolves anything. A child module of this suite rather than a suite of its own because
/// this crate declares each suite by hand in `tests/all.rs`, a file a fix may not edit; the
/// `#[path]` is what points it into this suite's own directory, since this file is itself
/// reached through one.
#[path = "refusal_wording/pattern_constraint_wording.rs"]
mod pattern_constraint_wording;

/// The other half of that layer: how a refusal about a member the request carried NO value
/// for is worded. A child module of this suite for the same reason the one above is.
#[path = "refusal_wording/absent_required_member_wording.rs"]
mod absent_required_member_wording;

/// The third class that layer refuses: a value outside the SET an enumerated member's shape
/// admits. A child module of this suite for the same reason the two above are.
#[path = "refusal_wording/enum_value_set_wording.rs"]
mod enum_value_set_wording;

/// One layer LATER, for contrast: a value the wire boundary admits and the SERVICE then
/// resolves to none of the dataset types it documents, which is worded as the service's own
/// lookup failure rather than as a constraint clause. A child module of this suite for the
/// same reason the three above are.
#[path = "refusal_wording/off_list_dataset_type_wording.rs"]
mod off_list_dataset_type_wording;

/// What Amazon Personalize answers when a schema is still referenced by a dataset. The
/// whole sentence is the service's fixed text for the class: it names neither the schema
/// nor the datasets referencing it, however many there are.
///
/// The three expectations here are deliberately written out rather than read from
/// `crate::state`: a test that asserted the handler's own constant would pass whatever
/// that constant said. Keep them independent.
pub(crate) const SCHEMA_IN_USE_MESSAGE: &str =
    "The provided schema is being referenced by one or more datasets";

/// The same, for a dataset group that still holds datasets.
pub(crate) const DATASET_GROUP_IN_USE_MESSAGE: &str =
    "The provided dataset-group is being referenced by one or more datasets";

/// What a lookup that resolves to nothing answers, in the wording Amazon Personalize uses
/// for the KIND of resource that was looked up: a schema lookup names the ARN alone, while
/// a dataset-group or a dataset lookup names the kind first and the ARN last. The ARN the
/// caller asked about is each sentence's one variable part.
///
/// Written out here rather than read from `crate::state` for the reason above: a test that
/// asserted the handler's own helper would pass whatever that helper said.
fn schema_not_found_message(arn: &str) -> String {
    format!("Resource Arn {arn} does not exist.")
}

/// The same, for an ARN that addresses no dataset group.
fn dataset_group_not_found_message(arn: &str) -> String {
    format!("The given dataset group does not exist: {arn}")
}

/// The same, for an ARN that addresses no dataset.
fn dataset_not_found_message(arn: &str) -> String {
    format!("The given dataset does not exist: {arn}")
}

/// The same, for an ARN that addresses no solution.
///
/// Written out here rather than read from `crate::state` for the reason above.
fn solution_not_found_message(arn: &str) -> String {
    format!("The given solution does not exist: {arn}")
}

/// The same, for an ARN that addresses no VERSION of a solution: Amazon Personalize words
/// a version lookup with the Arn-generic sentence, naming neither the kind of resource nor
/// the solution the version's ARN is nested in.
fn solution_version_not_found_message(arn: &str) -> String {
    format!("Resource Arn {arn} does not exist.")
}

/// A row of the in-use table: the dataset types created against one schema in one group
/// before the deletes are attempted. Each type is one from the model's documented
/// `DatasetType` set (`DATASET_TYPE_VALUES` in `src/state.rs`), and the rows differ in how
/// many datasets hold the schema and the group — one, two, three — which is exactly what
/// the old per-request message interpolated and the rule says it may not.
struct InUseRow {
    schema: &'static str,
    referencing_types: &'static [&'static str],
}

const IN_USE_CATALOG: &[InUseRow] = &[
    InUseRow {
        schema: "wording-one-reference",
        referencing_types: &["Interactions"],
    },
    InUseRow {
        schema: "wording-two-references",
        referencing_types: &["Interactions", "Items"],
    },
    InUseRow {
        schema: "wording-three-references",
        referencing_types: &["Actions", "Items", "Users"],
    },
];

/// Assert `operation` on `arn` answers `status`, `code` and exactly `message`.
async fn assert_refused(
    emulator: &Emulator,
    operation: &str,
    member: &str,
    arn: &str,
    expected: (u16, &str, &str),
    case: &str,
) {
    let (expected_status, expected_code, expected_message) = expected;
    let (status, body) = emulator.call_with_arn(operation, member, arn).await;
    assert_eq!(
        status, expected_status,
        "case {case:?}: expected {operation} to answer HTTP {expected_status}, got {status} \
         {body:?}"
    );
    assert!(
        error_code(&body).contains(expected_code),
        "case {case:?}: expected {operation} to answer {expected_code}, got {body:?}"
    );
    let message = error_message(&body);
    assert_eq!(
        message, expected_message,
        "case {case:?}: expected {operation} to answer {expected_message:?}, got {message:?}"
    );
}

#[tokio::test]
async fn an_in_use_refusal_reads_the_same_however_many_resources_hold_it() {
    let emulator = Emulator::new();

    for row in IN_USE_CATALOG {
        let group_arn = create_active_group(
            &emulator,
            &format!("{}-dsg", row.schema),
            "in-use wording setup",
        )
        .await;
        let schema_arn = create_schema(
            &emulator,
            row.schema,
            &avro_schema("Interactions"),
            "in-use wording setup",
        )
        .await;

        let mut outstanding: Vec<String> = Vec::new();
        for dataset_type in row.referencing_types {
            outstanding.push(
                create_dataset(
                    &emulator,
                    &group_arn,
                    &schema_arn,
                    dataset_type,
                    "in-use wording setup",
                )
                .await,
            );
        }

        // Every count from the row's down to one: the sentence does not move with it, and
        // it never carries an ARN, a count or a dataset name.
        while let Some(dataset_arn) = outstanding.pop() {
            let case = format!(
                "schema {} held by {} dataset(s)",
                row.schema,
                outstanding.len() + 1
            );
            assert_refused(
                &emulator,
                "DeleteSchema",
                "schemaArn",
                &schema_arn,
                (400, "ResourceInUseException", SCHEMA_IN_USE_MESSAGE),
                &case,
            )
            .await;
            assert_refused(
                &emulator,
                "DeleteDatasetGroup",
                "datasetGroupArn",
                &group_arn,
                (400, "ResourceInUseException", DATASET_GROUP_IN_USE_MESSAGE),
                &case,
            )
            .await;

            assert_deleted(
                &emulator,
                "DeleteDataset",
                "datasetArn",
                &dataset_arn,
                &case,
            )
            .await;
        }

        // With nothing holding them, both deletes go through, so the wording above was the
        // refusal's and not this emulator's answer to every delete.
        let case = format!("schema {} held by nothing", row.schema);
        assert_deleted(&emulator, "DeleteSchema", "schemaArn", &schema_arn, &case).await;
        assert_deleted(
            &emulator,
            "DeleteDatasetGroup",
            "datasetGroupArn",
            &group_arn,
            &case,
        )
        .await;
    }
}

#[tokio::test]
async fn a_schema_lookup_that_resolves_to_nothing_names_the_arn_it_was_asked_about() {
    let emulator = Emulator::new();

    // The rows vary the shape of the ARN the caller asks about: a plain name, a name of
    // every permitted character class, a long one, and one scoped to another region and
    // account — the ARN is the sentence's only variable part, so each has to come back in
    // its own reply.
    let absent: &[(&str, String)] = &[
        (
            "a plain name",
            format!("arn:aws:personalize:{REGION}:{ACCOUNT}:schema/absent"),
        ),
        (
            "dashes, digits and underscores",
            format!("arn:aws:personalize:{REGION}:{ACCOUNT}:schema/Absent-9_schema"),
        ),
        (
            "a long name",
            format!(
                "arn:aws:personalize:{REGION}:{ACCOUNT}:schema/{}",
                "n".repeat(63)
            ),
        ),
        (
            "another region and account",
            "arn:aws:personalize:eu-west-1:210987654321:schema/elsewhere".to_string(),
        ),
    ];

    for (index, (case, arn)) in absent.iter().enumerate() {
        let expected = schema_not_found_message(arn);
        for operation in ["DescribeSchema", "DeleteSchema"] {
            assert_refused(
                &emulator,
                operation,
                "schemaArn",
                arn,
                (400, "ResourceNotFoundException", &expected),
                case,
            )
            .await;
        }

        // A create that has to resolve the schema answers the same class the same way.
        let group_arn =
            create_active_group(&emulator, &format!("absent-schema-{index}-dsg"), case).await;
        let (status, body) = emulator
            .call(
                "CreateDataset",
                serde_json::json!({
                    "name": "needs-a-schema",
                    "schemaArn": arn,
                    "datasetGroupArn": group_arn,
                    "datasetType": "Interactions",
                }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected CreateDataset against an absent schema to answer HTTP 400, \
             got {status} {body:?}"
        );
        assert_eq!(
            error_message(&body),
            expected,
            "case {case:?}: expected CreateDataset to answer {expected:?}, got {body:?}"
        );
        assert_deleted(
            &emulator,
            "DeleteDatasetGroup",
            "datasetGroupArn",
            &group_arn,
            case,
        )
        .await;
    }

    // A schema that EXISTS is described, so the wording above belongs to the lookup that
    // found nothing rather than to every schema read.
    let case = "a schema that exists";
    let schema_arn = create_schema(&emulator, "present", &avro_schema("Items"), case).await;
    let (status, body) = emulator
        .call_with_arn("DescribeSchema", "schemaArn", &schema_arn)
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeSchema to answer 200, got {status} {body:?}"
    );
    assert_deleted(&emulator, "DeleteSchema", "schemaArn", &schema_arn, case).await;
    assert_refused(
        &emulator,
        "DescribeSchema",
        "schemaArn",
        &schema_arn,
        (
            400,
            "ResourceNotFoundException",
            &schema_not_found_message(&schema_arn),
        ),
        case,
    )
    .await;
}

/// One row of the not-found table: a well-formed ARN that addresses nothing, every
/// operation that has to resolve it, and the sentence its kind of resource is refused with.
struct AbsentRow {
    case: &'static str,
    arn: String,
    /// `(operation, the input member naming the ARN)` for each operation that resolves it.
    lookups: &'static [(&'static str, &'static str)],
    /// The wording this kind of resource's not-found refusal carries.
    not_found: fn(&str) -> String,
}

/// The operations that resolve a `schemaArn`, and so can answer the not-found class for
/// one. Source: this crate's `OPERATIONS.md` (`DescribeSchema`, `DeleteSchema`;
/// `CreateDataset` resolves one too and is exercised separately below, because it names
/// two ARNs at once).
const SCHEMA_LOOKUPS: &[(&str, &str)] = &[
    ("DescribeSchema", "schemaArn"),
    ("DeleteSchema", "schemaArn"),
];

/// The same for a `datasetGroupArn`.
const DATASET_GROUP_LOOKUPS: &[(&str, &str)] = &[
    ("DescribeDatasetGroup", "datasetGroupArn"),
    ("DeleteDatasetGroup", "datasetGroupArn"),
];

/// The same for a `datasetArn`.
const DATASET_LOOKUPS: &[(&str, &str)] = &[
    ("DescribeDataset", "datasetArn"),
    ("DeleteDataset", "datasetArn"),
];

#[tokio::test]
async fn a_lookup_that_resolves_to_nothing_names_the_kind_of_resource_it_looked_for() {
    let emulator = Emulator::new();

    // The rows vary what the rule generalises over: the KIND of resource the ARN addresses
    // (schema, dataset group, dataset), the operation that resolves it (a read and a
    // delete for each), and the shape of the ARN itself (a plain name, every permitted
    // character class, a long name, a dataset's two-segment resource part, another region
    // and account). Each kind's rows expect that kind's sentence, with their own ARN.
    let rows: Vec<AbsentRow> = vec![
        AbsentRow {
            case: "a schema under a plain name",
            arn: format!("arn:aws:personalize:{REGION}:{ACCOUNT}:schema/absent-kind"),
            lookups: SCHEMA_LOOKUPS,
            not_found: schema_not_found_message,
        },
        AbsentRow {
            case: "a dataset group under a plain name",
            arn: format!("arn:aws:personalize:{REGION}:{ACCOUNT}:dataset-group/absent-kind"),
            lookups: DATASET_GROUP_LOOKUPS,
            not_found: dataset_group_not_found_message,
        },
        AbsentRow {
            case: "a dataset group with dashes, digits and underscores",
            arn: format!("arn:aws:personalize:{REGION}:{ACCOUNT}:dataset-group/Absent-9_dsg"),
            lookups: DATASET_GROUP_LOOKUPS,
            not_found: dataset_group_not_found_message,
        },
        AbsentRow {
            case: "a dataset group under a long name",
            arn: format!(
                "arn:aws:personalize:{REGION}:{ACCOUNT}:dataset-group/{}",
                "g".repeat(63)
            ),
            lookups: DATASET_GROUP_LOOKUPS,
            not_found: dataset_group_not_found_message,
        },
        AbsentRow {
            case: "a dataset group in another region and account",
            arn: "arn:aws:personalize:eu-west-1:210987654321:dataset-group/elsewhere".to_string(),
            lookups: DATASET_GROUP_LOOKUPS,
            not_found: dataset_group_not_found_message,
        },
        AbsentRow {
            case: "a dataset addressed by group and type",
            arn: format!(
                "arn:aws:personalize:{REGION}:{ACCOUNT}:dataset/absent-kind/INTERACTIONS"
            ),
            lookups: DATASET_LOOKUPS,
            not_found: dataset_not_found_message,
        },
        AbsentRow {
            case: "a dataset of another type in a group that exists",
            arn: format!("arn:aws:personalize:{REGION}:{ACCOUNT}:dataset/present-kind/ACTIONS"),
            lookups: DATASET_LOOKUPS,
            not_found: dataset_not_found_message,
        },
        AbsentRow {
            case: "a dataset in another region and account",
            arn: "arn:aws:personalize:eu-west-1:210987654321:dataset/elsewhere/USERS".to_string(),
            lookups: DATASET_LOOKUPS,
            not_found: dataset_not_found_message,
        },
    ];

    // A group and a schema that DO exist, so a row addressing a dataset inside a live
    // group is refused for the dataset and not for its container.
    let setup = "not-found wording setup";
    let present_group = create_active_group(&emulator, "present-kind", setup).await;
    let present_schema =
        create_schema(&emulator, "present-kind", &avro_schema("Interactions"), setup).await;

    for row in &rows {
        let expected = (row.not_found)(&row.arn);
        for (operation, member) in row.lookups {
            assert_refused(
                &emulator,
                operation,
                member,
                &row.arn,
                (400, "ResourceNotFoundException", &expected),
                row.case,
            )
            .await;
        }
    }

    // `CreateDataset` resolves two ARNs, and words whichever of them resolves to nothing
    // the same way a read of that resource would — so the two lookups are told apart.
    for (case, group_arn, schema_arn, expected) in [
        (
            "CreateDataset naming a group that does not exist",
            format!("arn:aws:personalize:{REGION}:{ACCOUNT}:dataset-group/absent-kind"),
            present_schema.clone(),
            dataset_group_not_found_message(&format!(
                "arn:aws:personalize:{REGION}:{ACCOUNT}:dataset-group/absent-kind"
            )),
        ),
        (
            "CreateDataset naming a schema that does not exist",
            present_group.clone(),
            format!("arn:aws:personalize:{REGION}:{ACCOUNT}:schema/absent-kind"),
            schema_not_found_message(&format!(
                "arn:aws:personalize:{REGION}:{ACCOUNT}:schema/absent-kind"
            )),
        ),
        (
            // Both ARNs unresolvable: the group is resolved first, so its own kind's
            // sentence is the one answered.
            "CreateDataset naming neither a group nor a schema that exists",
            format!("arn:aws:personalize:{REGION}:{ACCOUNT}:dataset-group/absent-kind"),
            format!("arn:aws:personalize:{REGION}:{ACCOUNT}:schema/absent-kind"),
            dataset_group_not_found_message(&format!(
                "arn:aws:personalize:{REGION}:{ACCOUNT}:dataset-group/absent-kind"
            )),
        ),
    ] {
        let (status, body) = emulator
            .call(
                "CreateDataset",
                serde_json::json!({
                    "name": "needs-both",
                    "schemaArn": schema_arn,
                    "datasetGroupArn": group_arn,
                    "datasetType": "Items",
                }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected CreateDataset to answer HTTP 400, got {status} {body:?}"
        );
        assert!(
            error_code(&body).contains("ResourceNotFoundException"),
            "case {case:?}: expected ResourceNotFoundException, got {body:?}"
        );
        let message = error_message(&body);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }

    // A dataset and a group that EXIST are read, and once deleted their own ARNs answer
    // their kind's not-found sentence — so the wording belongs to the lookup that found
    // nothing rather than to every call.
    let case = "a group and a dataset that exist, then do not";
    let dataset_arn = create_dataset(
        &emulator,
        &present_group,
        &present_schema,
        "Interactions",
        case,
    )
    .await;
    for (operation, member, arn) in [
        ("DescribeDataset", "datasetArn", &dataset_arn),
        ("DescribeDatasetGroup", "datasetGroupArn", &present_group),
    ] {
        let (status, body) = emulator.call_with_arn(operation, member, arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected {operation} to answer 200, got {status} {body:?}"
        );
    }

    assert_deleted(&emulator, "DeleteDataset", "datasetArn", &dataset_arn, case).await;
    assert_deleted(
        &emulator,
        "DeleteDatasetGroup",
        "datasetGroupArn",
        &present_group,
        case,
    )
    .await;
    for (lookups, arn, not_found) in [
        (
            DATASET_LOOKUPS,
            &dataset_arn,
            dataset_not_found_message as fn(&str) -> String,
        ),
        (
            DATASET_GROUP_LOOKUPS,
            &present_group,
            dataset_group_not_found_message as fn(&str) -> String,
        ),
    ] {
        let expected = not_found(arn);
        for (operation, member) in lookups {
            assert_refused(
                &emulator,
                operation,
                member,
                arn,
                (400, "ResourceNotFoundException", &expected),
                case,
            )
            .await;
        }
    }
}

/// The same, for an ARN that addresses no dataset IMPORT job: Amazon Personalize words an
/// import-job lookup with the kind named first and the ARN last, as it does for a dataset
/// group and a dataset.
///
/// Written out here rather than read from `crate::state` for the reason above.
fn dataset_import_job_not_found_message(arn: &str) -> String {
    format!("The given dataset import job does not exist: {arn}")
}

/// The same, for an ARN that addresses no dataset EXPORT job: the neighbouring job kind
/// reads the Arn-generic sentence, which names no kind at all.
///
/// Written out here rather than read from `crate::state` for the reason above.
fn dataset_export_job_not_found_message(arn: &str) -> String {
    format!("Resource Arn {arn} does not exist.")
}

/// The operations that resolve a dataset-import-job ARN, and so can answer the not-found
/// class for one. Source: this crate's `OPERATIONS.md` — `DescribeDatasetImportJob` reads
/// one by its own member, and `ListTagsForResource` resolves any ARN this service mints,
/// an import job's included.
const DATASET_IMPORT_JOB_LOOKUPS: &[(&str, &str)] = &[
    ("DescribeDatasetImportJob", "datasetImportJobArn"),
    ("ListTagsForResource", "resourceArn"),
];

/// The same for a dataset-EXPORT-job ARN, the neighbouring kind in the same ARN space,
/// which reads the Arn-generic sentence.
const DATASET_EXPORT_JOB_LOOKUPS: &[(&str, &str)] = &[
    ("DescribeDatasetExportJob", "datasetExportJobArn"),
    ("ListTagsForResource", "resourceArn"),
];

#[tokio::test]
async fn a_dataset_import_job_lookup_that_resolves_to_nothing_names_the_import_job() {
    let emulator = Emulator::new();

    // The rows vary the shape of an ARN that addresses no import job — a plain name, every
    // permitted character class, a long name, a name with the id suffix a job ARN carries,
    // and another region and account — and each is asked of both operations that resolve
    // one. None of that reaches the sentence: the ARN is its only variable part.
    let absent_import_jobs: &[(&str, String)] = &[
        (
            "an import job under a plain name",
            format!("arn:aws:personalize:{REGION}:{ACCOUNT}:dataset-import-job/absent-job"),
        ),
        (
            "an import job with dashes, digits and underscores",
            format!("arn:aws:personalize:{REGION}:{ACCOUNT}:dataset-import-job/Absent-9_job"),
        ),
        (
            "an import job under a long name",
            format!(
                "arn:aws:personalize:{REGION}:{ACCOUNT}:dataset-import-job/{}",
                "j".repeat(63)
            ),
        ),
        (
            "an import job whose name carries an id suffix",
            format!(
                "arn:aws:personalize:{REGION}:{ACCOUNT}:dataset-import-job/probe-imp-job-1c0955f6"
            ),
        ),
        (
            "an import job in another region and account",
            "arn:aws:personalize:eu-west-1:210987654321:dataset-import-job/elsewhere".to_string(),
        ),
    ];

    for (case, arn) in absent_import_jobs {
        let expected = dataset_import_job_not_found_message(arn);
        for (operation, member) in DATASET_IMPORT_JOB_LOOKUPS {
            assert_refused(
                &emulator,
                operation,
                member,
                arn,
                (400, "ResourceNotFoundException", &expected),
                case,
            )
            .await;
        }
    }

    // The contrast: the neighbouring job kind in the same ARN space reads the Arn-generic
    // sentence, so the wording above belongs to the KIND the ARN names rather than having
    // become this service's one shared template again.
    let absent_export_jobs: &[(&str, String)] = &[
        (
            "an export job under a plain name",
            format!("arn:aws:personalize:{REGION}:{ACCOUNT}:dataset-export-job/absent-job"),
        ),
        (
            "an export job in another region and account",
            "arn:aws:personalize:eu-west-1:210987654321:dataset-export-job/elsewhere".to_string(),
        ),
    ];
    for (case, arn) in absent_export_jobs {
        let expected = dataset_export_job_not_found_message(arn);
        for (operation, member) in DATASET_EXPORT_JOB_LOOKUPS {
            assert_refused(
                &emulator,
                operation,
                member,
                arn,
                (400, "ResourceNotFoundException", &expected),
                case,
            )
            .await;
        }
    }

    // And a resource that DOES exist is still read through the shared ARN resolver, so the
    // sentence above belongs to a lookup that found nothing rather than to every call.
    let case = "a schema that exists, read by ARN";
    let schema_arn = create_schema(
        &emulator,
        "import-job-wording-control",
        &avro_schema("Items"),
        case,
    )
    .await;
    let (status, body) = emulator
        .call_with_arn("ListTagsForResource", "resourceArn", &schema_arn)
        .await;
    assert_eq!(
        (status, body["tags"].as_array().map(Vec::len)),
        (200, Some(0)),
        "case {case:?}: expected the resource's tags, got {status} {body:?}"
    );
}

/// What a lookup that resolves to no EVENT TRACKER answers when the call was READING or
/// merely referencing the tracker: Amazon Personalize words those Arn-generically, naming no
/// kind at all.
///
/// Written out here rather than read from `crate::state` for the reason above.
fn event_tracker_read_not_found_message(arn: &str) -> String {
    format!("Resource Arn {arn} does not exist.")
}

/// The same, for the call that DELETES one: Amazon Personalize words a delete of an event
/// tracker that addresses nothing with the kind named first and the ARN last, where every
/// read of the very same ARN reads the Arn-generic sentence above.
///
/// Written out here rather than read from `crate::state` for the reason above.
fn event_tracker_delete_not_found_message(arn: &str) -> String {
    format!("The given event tracker does not exist: {arn}")
}

/// Every operation that resolves an event tracker by ARN, with the sentence it words a
/// lookup that resolves to nothing with. Source: this crate's `OPERATIONS.md` —
/// `DescribeEventTracker` and `DeleteEventTracker` name one in `eventTrackerArn`, and
/// `ListTagsForResource` resolves any ARN this service mints, a tracker's included.
#[allow(clippy::type_complexity)]
const EVENT_TRACKER_LOOKUPS: &[(&str, &str, fn(&str) -> String)] = &[
    (
        "DescribeEventTracker",
        "eventTrackerArn",
        event_tracker_read_not_found_message,
    ),
    (
        "ListTagsForResource",
        "resourceArn",
        event_tracker_read_not_found_message,
    ),
    (
        "DeleteEventTracker",
        "eventTrackerArn",
        event_tracker_delete_not_found_message,
    ),
];

/// RULE: the not-found sentence is selected by the LOOKUP that failed — the kind of resource
/// the ARN addresses together with what the call was doing with it — so an event tracker's
/// delete names the kind while every read or reference of the very same ARN reads the
/// Arn-generic sentence, each with the ARN the request carried as its one variable part.
#[tokio::test]
async fn an_event_tracker_lookup_is_worded_by_the_call_that_resolved_it() {
    let emulator = Emulator::new();

    // The rows vary what the rule generalises over: the shape of an ARN that addresses no
    // tracker — the hexadecimal id a create mints, every permitted character class, a long
    // id, another region and account — and an ARN whose resource field names another kind of
    // this service's resources entirely. None of that reaches either sentence: the ARN is
    // its only variable part, and which sentence is read depends on the call alone.
    let absent_trackers: &[(&str, String)] = &[
        (
            "a tracker id of the form a create mints",
            format!(
                "arn:aws:personalize:{REGION}:{ACCOUNT}:event-tracker/\
                 3aff40c68f8e4ab08aee61b2c951e271"
            ),
        ),
        (
            "a tracker with dashes, digits and underscores",
            format!("arn:aws:personalize:{REGION}:{ACCOUNT}:event-tracker/Absent-9_trk"),
        ),
        (
            "a tracker under a long id",
            format!(
                "arn:aws:personalize:{REGION}:{ACCOUNT}:event-tracker/{}",
                "t".repeat(63)
            ),
        ),
        (
            "a tracker in another region and account",
            "arn:aws:personalize:eu-west-1:210987654321:event-tracker/elsewhere".to_string(),
        ),
        (
            "a dataset group ARN, which addresses no tracker",
            format!("arn:aws:personalize:{REGION}:{ACCOUNT}:dataset-group/absent-tracker-group"),
        ),
    ];

    for (case, arn) in absent_trackers {
        for (operation, member, expected) in EVENT_TRACKER_LOOKUPS {
            // The dataset-group ARN addresses a kind of its own, so its READS are refused as
            // the group they name; only the tracker delete is asked of it here.
            let group_arn = arn.contains(":dataset-group/");
            if group_arn && *operation != "DeleteEventTracker" {
                continue;
            }
            let expected = expected(arn);
            assert_refused(
                &emulator,
                operation,
                member,
                arn,
                (400, "ResourceNotFoundException", &expected),
                case,
            )
            .await;
        }
    }

    // A tracker that EXISTS, then does not: the two sentences belong to a lookup that found
    // nothing rather than to every call, and the delete that MAKES it resolve to nothing is
    // served first.
    let case = "a tracker that exists, then does not";
    let group = create_active_group(&emulator, "tracker-wording", case).await;
    let schema = create_schema(
        &emulator,
        "tracker-wording-interactions",
        &avro_schema("Interactions"),
        case,
    )
    .await;
    create_dataset(&emulator, &group, &schema, "Interactions", case).await;
    let (status, body) = emulator
        .call(
            "CreateEventTracker",
            serde_json::json!({"name": "tracker-wording", "datasetGroupArn": group}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateEventTracker to answer 200, got {status} {body:?}"
    );
    let tracker = body["eventTrackerArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected an eventTrackerArn, got {body:?}"))
        .to_string();

    // While it exists every lookup resolves it, so neither sentence is answered.
    for (operation, member, _) in EVENT_TRACKER_LOOKUPS
        .iter()
        .filter(|(operation, ..)| *operation != "DeleteEventTracker")
    {
        let (status, body) = emulator.call_with_arn(operation, member, &tracker).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected {operation} to answer 200 for a tracker that exists, got \
             {status} {body:?}"
        );
    }

    assert_deleted(
        &emulator,
        "DeleteEventTracker",
        "eventTrackerArn",
        &tracker,
        case,
    )
    .await;
    for (operation, member, expected) in EVENT_TRACKER_LOOKUPS {
        let expected = expected(&tracker);
        assert_refused(
            &emulator,
            operation,
            member,
            &tracker,
            (400, "ResourceNotFoundException", &expected),
            case,
        )
        .await;
    }
}

/// One row of the range table: the call that carries a number outside its member's
/// modelled `@range`, and the requirement the refusal states for it.
struct RangeRow {
    case: &'static str,
    operation: &'static str,
    /// The member the out-of-range number was carried in, as the clause spells it.
    member: &'static str,
    /// The number the request carried, as JSON.
    value: i64,
    /// The bound half of the clause, read off the model
    /// (`smithy_query(query="shape", shape="MaxResults,CreateCampaignRequest")`:
    /// `MaxResults` is `@range(min: 1, max: 100)` and `TransactionsPerSecond`
    /// `@range(min: 1)`).
    requirement: &'static str,
    /// What the request carries besides the out-of-range member, so the number under test
    /// is the only thing left to refuse.
    rest: fn() -> serde_json::Value,
}

/// A request carrying nothing but the member under test.
fn nothing_else() -> serde_json::Value {
    serde_json::json!({})
}

/// What `CreateCampaign` needs beside `minProvisionedTPS`: both members its shape marks
/// `@required`, each inside its own constraints, so the only violation is the number.
fn campaign_members() -> serde_json::Value {
    serde_json::json!({
        "name": "range-wording-campaign",
        "solutionVersionArn":
            format!("arn:aws:personalize:{REGION}:{ACCOUNT}:solution/a-solution/00000001"),
    })
}

#[tokio::test]
async fn a_number_outside_its_modelled_range_is_refused_without_quoting_the_number() {
    let emulator = Emulator::new();

    // The rows vary what the rule generalises over: which END of the range was broken
    // (below the minimum, above the maximum), how far outside it the number is (one step,
    // far outside, negative), the member and the operation carrying it, and a member whose
    // shape declares a minimum only. Every row reads the same sentence shape, with its own
    // member and its own bound.
    let rows: &[RangeRow] = &[
        RangeRow {
            case: "a page size one below the minimum",
            operation: "ListDataDeletionJobs",
            member: "maxResults",
            value: 0,
            requirement: "greater than or equal to 1",
            rest: nothing_else,
        },
        RangeRow {
            case: "a page size one below the minimum, on another listing",
            operation: "ListSchemas",
            member: "maxResults",
            value: 0,
            requirement: "greater than or equal to 1",
            rest: nothing_else,
        },
        RangeRow {
            case: "a negative page size",
            operation: "ListDatasetGroups",
            member: "maxResults",
            value: -7,
            requirement: "greater than or equal to 1",
            rest: nothing_else,
        },
        RangeRow {
            case: "a page size one above the maximum",
            operation: "ListSolutions",
            member: "maxResults",
            value: 101,
            requirement: "less than or equal to 100",
            rest: nothing_else,
        },
        RangeRow {
            case: "a page size far above the maximum",
            operation: "ListEventTrackers",
            member: "maxResults",
            value: 100_000,
            requirement: "less than or equal to 100",
            rest: nothing_else,
        },
        RangeRow {
            case: "a provisioned throughput below the minimum",
            operation: "CreateCampaign",
            member: "minProvisionedTPS",
            value: 0,
            requirement: "greater than or equal to 1",
            rest: campaign_members,
        },
    ];

    for row in rows {
        let mut body = (row.rest)();
        body[row.member] = serde_json::json!(row.value);
        let case = row.case;
        let (status, answered) = emulator.call(row.operation, body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected {} to answer HTTP 400, got {status} {answered:?}",
            row.operation
        );
        assert!(
            error_code(&answered).contains("ValidationException"),
            "case {case:?}: expected a ValidationException, got {answered:?}"
        );
        let expected = format!(
            "1 validation error detected: Value at '{}' failed to satisfy constraint: Member \
             must have value {}",
            row.member, row.requirement
        );
        let message = error_message(&answered);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        let quoted = format!("'{}'", row.value);
        assert!(
            !message.contains(&quoted),
            "case {case:?}: the clause quotes no rejected number, got {message:?}"
        );
    }

    // A string refused for the LENGTH its member declares still echoes what the caller
    // sent, so the value is withheld for the numeric-bound class and not for every refusal.
    let case = "a name one character past its member's maximum";
    let too_long = "n".repeat(64);
    let (status, answered) = emulator
        .call(
            "CreateDatasetGroup",
            serde_json::json!({"name": too_long.clone()}),
        )
        .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} {answered:?}"
    );
    let message = error_message(&answered);
    assert!(
        message.starts_with(&format!(
            "1 validation error detected: Value '{too_long}' at 'name' failed to satisfy \
             constraint: "
        )),
        "case {case:?}: expected the clause to echo the submitted value, got {message:?}"
    );

    // And a page size INSIDE the range is served, so the refusals above are about the bound
    // rather than about the member.
    let case = "a page size inside the range";
    let (status, answered) = emulator
        .call("ListSchemas", serde_json::json!({"maxResults": 100}))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} {answered:?}"
    );
}

/// The operations that resolve a `solutionArn`, and so can answer the not-found class for
/// one. Source: this crate's `OPERATIONS.md` (`DescribeSolution` reads one,
/// `CreateSolutionVersion` references one and `ListSolutionVersions` narrows its listing to
/// one; each names that ARN alone).
const SOLUTION_LOOKUPS: &[(&str, &str)] = &[
    ("DescribeSolution", "solutionArn"),
    ("CreateSolutionVersion", "solutionArn"),
    ("ListSolutionVersions", "solutionArn"),
];

/// The same for a `solutionVersionArn`. `CreateCampaign` references one too and is
/// exercised separately below, because it names a `name` as well.
const SOLUTION_VERSION_LOOKUPS: &[(&str, &str)] =
    &[("DescribeSolutionVersion", "solutionVersionArn")];

/// A recipe the catalog holds, so the solution of the positive control below is created
/// for a recipe that exists. Source: the recipe ARNs the control plane resolves
/// `recipeArn` against (`state::pipeline::RECIPES`), which carry the ARNs the Amazon
/// Personalize "Choosing a recipe" documentation publishes.
const RECIPE: &str = "arn:aws:personalize:::recipe/aws-user-personalization";

#[tokio::test]
async fn a_solution_lookup_that_resolves_to_nothing_names_the_solution() {
    let emulator = Emulator::new();

    // A solution that DOES exist, so a row addressing an unminted VERSION of it is refused
    // for the version's ARN and not for its container, and so the positive control at the
    // end has something to read.
    let setup = "solution not-found wording setup";
    let group = create_group_holding_records(&emulator, "present-solution-dsg", setup).await;
    let (status, body) = emulator
        .call(
            "CreateSolution",
            serde_json::json!({
                "name": "present-solution",
                "datasetGroupArn": group,
                "recipeArn": RECIPE,
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {setup:?}: expected CreateSolution to answer 200, got {status} {body:?}"
    );
    let present_solution = body["solutionArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {setup:?}: expected a solutionArn, got {body:?}"))
        .to_string();

    // The rows vary what the rule generalises over: whether the ARN addresses a solution
    // or one of its versions, the operation that resolves it (a read and a create that
    // references it, for each), and the shape of the ARN itself — a plain name, every
    // permitted character class, a long name, a version id under a solution that exists,
    // and another region and account.
    let absent_solutions: &[(&str, String)] = &[
        (
            "a solution under a plain name",
            format!("arn:aws:personalize:{REGION}:{ACCOUNT}:solution/absent-solution"),
        ),
        (
            "a solution with dashes, digits and underscores",
            format!("arn:aws:personalize:{REGION}:{ACCOUNT}:solution/Absent-9_sol"),
        ),
        (
            "a solution under a long name",
            format!(
                "arn:aws:personalize:{REGION}:{ACCOUNT}:solution/{}",
                "s".repeat(63)
            ),
        ),
        (
            "a solution in another region and account",
            "arn:aws:personalize:eu-west-1:210987654321:solution/elsewhere".to_string(),
        ),
    ];
    let absent_versions: &[(&str, String)] = &[
        (
            "a version of a solution that does not exist",
            format!("arn:aws:personalize:{REGION}:{ACCOUNT}:solution/absent-solution/00000001"),
        ),
        (
            "a version id a solution that exists never minted",
            format!("{present_solution}/0000002a"),
        ),
        (
            "a version in another region and account",
            "arn:aws:personalize:eu-west-1:210987654321:solution/elsewhere/00000001".to_string(),
        ),
    ];

    for (lookups, rows, not_found) in [
        (
            SOLUTION_LOOKUPS,
            absent_solutions,
            solution_not_found_message as fn(&str) -> String,
        ),
        (
            SOLUTION_VERSION_LOOKUPS,
            absent_versions,
            solution_version_not_found_message as fn(&str) -> String,
        ),
    ] {
        for (case, arn) in rows {
            let expected = not_found(arn);
            for (operation, member) in lookups {
                assert_refused(
                    &emulator,
                    operation,
                    member,
                    arn,
                    (400, "ResourceNotFoundException", &expected),
                    case,
                )
                .await;
            }
        }
    }

    // `CreateCampaign` resolves a `solutionVersionArn` as well, but it resolves it through
    // the SOLUTION the version's ARN names: a reference whose solution was never created is
    // refused as that missing solution, and only a version id a solution that EXISTS never
    // minted reads the version's own Arn-generic sentence — whatever else the request
    // carries.
    for (index, (case, arn)) in absent_versions.iter().enumerate() {
        let expected = if arn.starts_with(&format!("{present_solution}/")) {
            solution_version_not_found_message(arn)
        } else {
            solution_not_found_message(arn)
        };
        let (status, body) = emulator
            .call(
                "CreateCampaign",
                serde_json::json!({
                    "name": format!("needs-a-version-{index}"),
                    "solutionVersionArn": arn,
                }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected CreateCampaign against an absent version to answer HTTP \
             400, got {status} {body:?}"
        );
        assert!(
            error_code(&body).contains("ResourceNotFoundException"),
            "case {case:?}: expected ResourceNotFoundException, got {body:?}"
        );
        let message = error_message(&body);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }

    // The solution that EXISTS is read, and so is the version created from it, so the
    // wording above belongs to the lookup that found nothing rather than to every
    // solution reference. The version's ARN is its solution's with the id appended, which
    // is the shape the absent rows above ask about.
    let case = "a solution and a version that exist";
    let (status, body) = emulator
        .call_with_arn("DescribeSolution", "solutionArn", &present_solution)
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeSolution to answer 200, got {status} {body:?}"
    );
    let (status, body) = emulator
        .call_with_arn("CreateSolutionVersion", "solutionArn", &present_solution)
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateSolutionVersion to answer 200, got {status} {body:?}"
    );
    let version = body["solutionVersionArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a solutionVersionArn, got {body:?}"))
        .to_string();
    assert_eq!(
        version,
        format!("{present_solution}/00000001"),
        "case {case:?}: expected the version's ARN to extend its solution's, got {version:?}"
    );
    let (status, body) = emulator
        .call_with_arn("DescribeSolutionVersion", "solutionVersionArn", &version)
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeSolutionVersion to answer 200, got {status} {body:?}"
    );

    // A campaign naming that version is refused for what the version IS — it trained on a
    // dataset group holding no interactions — and not for the version being absent.
    let (status, body) = emulator
        .call(
            "CreateCampaign",
            serde_json::json!({"name": "deploys-a-version", "solutionVersionArn": version}),
        )
        .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected CreateCampaign on an untrained version to answer 400, got \
         {status} {body:?}"
    );
    let message = error_message(&body);
    assert_ne!(
        message,
        solution_version_not_found_message(&version),
        "case {case:?}: a version that exists must not be refused as one that does not, got \
         {body:?}"
    );
}

/// What Amazon Personalize answers a `nextToken` it never issued with: one fixed sentence
/// for the class, naming neither the rejected token nor the member it arrived in.
///
/// Written out here rather than read from `crate::state` for the reason above: a test that
/// asserted the handler's own constant would pass whatever that constant said.
pub(crate) const INVALID_NEXT_TOKEN_MESSAGE: &str = "Provide a valid token.";

/// Every `List*` this crate serves, so the wording is asserted where the rule holds rather
/// than only on the listing a recording happened to exercise. A token is read before
/// anything is listed, so each row refuses on an account holding nothing of its kind.
const PAGINATED_LISTINGS: &[&str] = &[
    "ListSchemas",
    "ListDatasetGroups",
    "ListDatasets",
    "ListEventTrackers",
    "ListRecipes",
    "ListSolutionVersions",
];

#[tokio::test]
async fn a_next_token_this_service_did_not_issue_is_refused_in_one_fixed_sentence() {
    let emulator = Emulator::new();

    // The rows span the forms a token this service did not issue takes: text that is not
    // hex at all, hex that decodes to no tagged key, an ARN pasted in raw, the empty
    // string, and a token longer than any this service mints.
    let tokens: &[(&str, &str)] = &[
        ("an arbitrary string", "bogus"),
        ("hex that decodes to no tagged key", "6e6f742d612d746f6b656e"),
        (
            "an ARN pasted in raw",
            "arn:aws:personalize:us-east-1:000000000000:schema/wording-token",
        ),
        ("the empty string", ""),
        ("hex of a differently tagged key", "7a7a7a1f6b6579"),
    ];

    for operation in PAGINATED_LISTINGS {
        for (token_case, token) in tokens {
            let case = format!("{token_case} on {operation}");
            let (status, body) = emulator
                .call(operation, serde_json::json!({"nextToken": token}))
                .await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status} {body:?}"
            );
            assert!(
                error_code(&body).contains("InvalidNextTokenException"),
                "case {case:?}: expected InvalidNextTokenException, got {body:?}"
            );
            assert_eq!(
                error_message(&body),
                INVALID_NEXT_TOKEN_MESSAGE,
                "case {case:?}: expected the service's fixed wording, got {body:?}"
            );
        }
    }

    // A token a REAL page of one listing handed back, offered to a sibling listing: the
    // same sentence, so the wording does not depend on where the token came from — and
    // nothing of the token is repeated back to the caller.
    let mut schemas = Vec::new();
    for name in ["wording-token-a", "wording-token-b"] {
        schemas.push(create_schema(&emulator, name, &avro_schema("Items"), name).await);
    }
    let (status, body) = emulator
        .call("ListSchemas", serde_json::json!({"maxResults": 1}))
        .await;
    assert_eq!(
        status, 200,
        "case \"a real page\": expected HTTP 200, got {status} {body:?}"
    );
    let own_token = body["nextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("case \"a real page\": expected a nextToken, got {body:?}"))
        .to_string();
    let case = "another listing's token";
    let (status, body) = emulator
        .call(
            "ListDatasetGroups",
            serde_json::json!({"nextToken": own_token}),
        )
        .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} {body:?}"
    );
    assert_eq!(
        error_message(&body),
        INVALID_NEXT_TOKEN_MESSAGE,
        "case {case:?}: expected the service's fixed wording, got {body:?}"
    );
    assert!(
        !error_message(&body).contains(own_token.as_str()),
        "case {case:?}: the sentence names no token, got {body:?}"
    );

    // And the token still resumes the listing that issued it, so the refusal above is
    // about the token's origin and not about every token.
    let (status, body) = emulator
        .call("ListSchemas", serde_json::json!({"nextToken": own_token}))
        .await;
    assert_eq!(
        (status, body["schemas"].as_array().map(Vec::len)),
        (200, Some(schemas.len() - 1)),
        "case \"its own token\": expected the listing to resume, got {status} {body:?}"
    );
}

/// What Amazon Personalize answers a well-formed `recipeArn` that names none of the
/// recipes it publishes: a recipe is a SERVICE-published catalog entry rather than an
/// account resource, so the value is refused as UNSUPPORTED (and the caller pointed at the
/// published catalog) instead of as a resource that is missing.
///
/// `{arn}` is the sentence's one variable part — the `recipeArn` the request carried,
/// copied verbatim; everything else, the documentation URL included, is the class's fixed
/// text. Written out here rather than read from `crate::state` for the reason above: a
/// test that asserted the handler's own helper would pass whatever that helper said.
fn unsupported_recipe_message(arn: &str) -> String {
    format!(
        "This recipe with ARN {arn} is unsupported. Please use the supported recipes listed at \
         https://docs.aws.amazon.com/personalize/latest/dg/working-with-predefined-recipes.html"
    )
}

/// The operations that resolve a `recipeArn` against the published catalog, and so can
/// answer the unsupported class for one. Source: this crate's `OPERATIONS.md`
/// (`DescribeRecipe` reads one; `CreateSolution` references one, and is exercised
/// separately below because it names a `name` and a `datasetGroupArn` as well).
const RECIPE_LOOKUPS: &[(&str, &str)] = &[("DescribeRecipe", "recipeArn")];

#[tokio::test]
async fn a_recipe_arn_naming_no_published_recipe_is_refused_as_unsupported() {
    let emulator = Emulator::new();

    // The rows span the forms a well-formed Personalize ARN that names no published recipe
    // takes (the modelled `Arn` pattern is checked before a handler runs, so each row
    // reaches the catalog lookup): a withdrawn recipe, a version of a published recipe that
    // does not exist, a domain use case under another name, a name with every permitted
    // character class, a long name, an account-scoped recipe ARN and another partition's.
    let rows: &[(&str, String)] = &[
        (
            "a recipe the catalog does not publish",
            "arn:aws:personalize:::recipe/aws-hrnn".to_string(),
        ),
        (
            "a version of a published recipe that does not exist",
            "arn:aws:personalize:::recipe/aws-user-personalization-v9".to_string(),
        ),
        (
            "a domain use case under another name",
            "arn:aws:personalize:::recipe/aws-ecomm-most-viewed".to_string(),
        ),
        (
            "a name with dashes, digits and underscores",
            "arn:aws:personalize:::recipe/Unsupported-9_recipe".to_string(),
        ),
        (
            "a long recipe name",
            format!("arn:aws:personalize:::recipe/{}", "r".repeat(63)),
        ),
        (
            "an account-scoped recipe ARN",
            format!("arn:aws:personalize:{REGION}:{ACCOUNT}:recipe/aws-sims"),
        ),
        (
            "another partition's recipe ARN",
            "arn:aws-cn:personalize:::recipe/aws-sims".to_string(),
        ),
    ];

    for (case, arn) in rows {
        let expected = unsupported_recipe_message(arn);
        for (operation, member) in RECIPE_LOOKUPS {
            assert_refused(
                &emulator,
                operation,
                member,
                arn,
                (400, "InvalidInputException", &expected),
                case,
            )
            .await;
        }
    }

    // `CreateSolution` resolves a `recipeArn` too, and words one the catalog does not
    // publish exactly as a describe of it does — so the sentence belongs to the VALUE and
    // not to the operation. The dataset group it names exists, so the recipe is the only
    // thing left to refuse.
    let case = "CreateSolution naming a recipe the catalog does not publish";
    let group = create_active_group(&emulator, "unsupported-recipe-wording", case).await;
    let unsupported = "arn:aws:personalize:::recipe/aws-hrnn";
    let (status, body) = emulator
        .call(
            "CreateSolution",
            serde_json::json!({
                "name": "solution-of-an-unsupported-recipe",
                "datasetGroupArn": group,
                "recipeArn": unsupported,
            }),
        )
        .await;
    let expected = unsupported_recipe_message(unsupported);
    assert_eq!(
        (
            status,
            error_code(&body).contains("InvalidInputException"),
            error_message(&body)
        ),
        (400, true, expected.as_str()),
        "case {case:?}: expected the unsupported-recipe sentence, got {status} {body:?}"
    );

    // The control: an ARN the catalog DOES publish still resolves, so the refusal above is
    // about the value naming no published recipe and not about recipe ARNs at large.
    let (status, body) = emulator
        .call_with_arn("DescribeRecipe", "recipeArn", RECIPE)
        .await;
    assert_eq!(
        (status, body["recipe"]["recipeArn"].as_str()),
        (200, Some(RECIPE)),
        "case \"a published recipe\": expected the catalog entry, got {status} {body:?}"
    );
}

