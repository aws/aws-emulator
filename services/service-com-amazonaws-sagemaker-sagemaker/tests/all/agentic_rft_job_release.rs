// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for SageMaker's `DeleteJob`, the release of a model-customization
//! job `CreateJob` persisted.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, and every
//! release is proven by reading the job back through `DescribeJob`, `ListJobs` and the
//! registration the job runtime data plane resolves a job ARN against. The harness
//! (`Emulator`, `error_code`, `message`, `str_field`) is the one
//! `inference_deployment_lifecycle` defines for this target.
//!
//! RULE: `DeleteJob` releases the job the `(JobCategory, JobName)` pair it names once that
//! job has reached a status nothing leaves on its own — the record every reader replays and
//! the registration the data plane resolves its ARN against both go, so the name is free for a
//! new create — while a job whose run is still going is refused the modelled `ResourceInUse`
//! and SURVIVES it ("If the job is currently running, you must stop it before deleting it by
//! calling StopJob", `DeleteJob`'s own doc), and a pair the account holds no job under is
//! refused the modelled `ResourceNotFound`.
//!
//! The tests assert that rule over a TABLE of inputs rather than one recorded call: the job's
//! category, the shape of its name on both published bounds of `JobName`, the Region the
//! caller signed for, whether the create carried `Tags`, and — for the released name — which
//! category the next job claims it under. Every wait is a poll for the CONDITION under a
//! deadline far longer than the span the state gives a stop, so no case is decided by how
//! fast this host ran.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_common::agentic_rft_jobs::JobDirectory;

use crate::inference_deployment_lifecycle::{error_code, message, str_field, Emulator, ACCOUNT};

/// A `RoleArn` satisfying the modelled pattern
/// `^arn:aws[a-z\-]*:iam::\d{12}:role/?[a-zA-Z_0-9+=,.@\-_/]+$`.
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/service-role/AmazonSageMaker-ExecutionRole";

/// A `JobConfigSchemaVersion` satisfying the modelled `^\d+\.\d+\.\d+$` and `len 5..16`.
const SCHEMA_VERSION: &str = "1.0.0";

/// The two reinforcement-fine-tuning members of the `JobCategory` enum this suite drives: the
/// categories whose rollouts the caller's own harness drives through the job runtime data
/// plane, so nothing here decides their outcome and they stay running until a stop.
///
/// Catalog source: `smithy_query(query="shape", shape="JobCategory")`.
const JOB_CATEGORIES: [&str; 2] = ["AgentRFT", "AgentRFTEvaluation"];

/// Far longer than the span the state gives a stop, so a loaded host still settles well
/// inside it: the deadline bounds a BROKEN emulator, never the condition a case waits for.
const STOPPED_DEADLINE: Duration = Duration::from_secs(120);

/// How often a poll looks again. Only the loop's condition decides when it stops.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The job TYPE a category is spelled by in the sentence the READER of a job the account does
/// not hold is reported with, written out here rather than derived, so the expectation does
/// not come from the code under test. (The stop and the delete of a job word the same fact by
/// the composite job KEY instead, which those cases state in full.)
fn job_type_of(category: &str) -> &'static str {
    match category {
        "AgentRFT" => "AGENT_RFT",
        "AgentRFTEvaluation" => "AGENT_RFT_EVALUATION",
        other => panic!("the suite drives no other category: {other}"),
    }
}

/// A `JobConfigDocument` conforming to the schema this service publishes for both categories
/// through `DescribeJobSchemaVersion`, naming the base model the customization starts from so
/// two conforming documents can be told apart.
fn config_document(model: &str) -> String {
    json!({
        "AgentConfig": { "MaxTurns": 8 },
        "InputDataConfig": { "S3Uri": "s3://prompts/train" },
        "ModelPackageConfig": { "BaseModel": model },
        "OutputDataConfig": { "S3Uri": "s3://artifacts/out" },
        "TrainingConfig": { "Epochs": 1 },
    })
    .to_string()
}

/// One row of the release table: what the rule generalises over.
struct Row {
    case: &'static str,
    /// The name the row's job is created under, and the name released back.
    name: &'static str,
    category: &'static str,
    /// The category the NEXT job claims the released name under: the same one, or the other,
    /// since the name is documented unique to the account rather than to a category.
    next_category: &'static str,
    region: &'static str,
    tagged: bool,
}

/// The rows: the category, the shape of the name (`JobName` is `len 1..63`, pattern
/// `^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,62}$`, so the rows sit on both published bounds and in
/// between), the Region signed for, whether the create carried `Tags`, and which category
/// claims the released name next.
fn rows() -> [Row; 3] {
    [
        Row {
            case: "the shortest name a job can have",
            // `JobName`'s minimum length of 1.
            name: "j",
            category: JOB_CATEGORIES[0],
            next_category: JOB_CATEGORIES[0],
            region: "us-east-1",
            tagged: false,
        },
        Row {
            case: "a hyphenated name released to the other category, another region",
            name: "agentic-rft-rollout-1",
            category: JOB_CATEGORIES[0],
            next_category: JOB_CATEGORIES[1],
            region: "eu-west-1",
            tagged: true,
        },
        Row {
            case: "the 63-character maximum, the evaluation category",
            // `JobName`'s maximum length of 63.
            name: "a234567890123456789012345678901234567890123456789012345678901b",
            category: JOB_CATEGORIES[1],
            next_category: JOB_CATEGORIES[0],
            region: "ap-southeast-2",
            tagged: true,
        },
    ]
}

/// A `CreateJob` body for `row`, naming `model` as the base model.
fn create_body(row: &Row, category: &str, model: &str) -> Value {
    let mut body = json!({
        "JobName": row.name,
        "JobCategory": category,
        "JobConfigSchemaVersion": SCHEMA_VERSION,
        "JobConfigDocument": config_document(model),
        "RoleArn": ROLE_ARN,
    });
    if row.tagged {
        body["Tags"] = json!([{ "Key": "team", "Value": "rl" }]);
    }
    body
}

/// Create the row's job, requiring a 200, and answer what the create reported.
async fn given_job(emulator: &Emulator, row: &Row) -> Value {
    let (status, created) = emulator
        .call_in(row.region, "CreateJob", &create_body(row, row.category, "demo-model"))
        .await;
    assert_eq!(
        status, 200,
        "case {:?}: expected CreateJob to answer 200, got {status} with {created}",
        row.case
    );
    created
}

/// `DeleteJob` for `category` / `name` in `region`, as the raw `(status, body)` pair, so a
/// case can assert on a refusal as well as on a release.
async fn delete(emulator: &Emulator, region: &str, category: &str, name: &str) -> (u16, Value) {
    emulator
        .call_in(
            region,
            "DeleteJob",
            &json!({ "JobName": name, "JobCategory": category }),
        )
        .await
}

/// `DescribeJob` for `category` / `name` in `region`, as the raw `(status, body)` pair.
async fn describe(emulator: &Emulator, region: &str, category: &str, name: &str) -> (u16, Value) {
    emulator
        .call_in(
            region,
            "DescribeJob",
            &json!({ "JobName": name, "JobCategory": category }),
        )
        .await
}

/// `DescribeJob` for the row's job, requiring a 200.
async fn described(emulator: &Emulator, row: &Row, category: &str) -> Value {
    let (status, body) = describe(emulator, row.region, category, row.name).await;
    assert_eq!(
        status, 200,
        "case {:?}: expected DescribeJob to answer 200, got {status} with {body}",
        row.case
    );
    body
}

/// The names `ListJobs` reports for `category` in the row's Region.
async fn listed_names(emulator: &Emulator, row: &Row, category: &str) -> Vec<String> {
    let (status, listed) = emulator
        .call_in(row.region, "ListJobs", &json!({ "JobCategory": category }))
        .await;
    assert_eq!(
        status, 200,
        "case {:?}: expected ListJobs to answer 200, got {status} with {listed}",
        row.case
    );
    listed
        .get("JobSummaries")
        .and_then(Value::as_array)
        .unwrap_or_else(|| {
            panic!(
                "case {:?}: JobSummaries is a required member, got {listed}",
                row.case
            )
        })
        .iter()
        .map(|summary| str_field(summary, "JobName"))
        .collect()
}

/// The `CreationTime` a read reports, as epoch seconds.
fn creation_time(read: &Value, case: &str) -> f64 {
    read.get("CreationTime")
        .and_then(Value::as_f64)
        .unwrap_or_else(|| panic!("case {case:?}: CreationTime is a required member: {read}"))
}

/// Whether the job runtime data plane can still resolve `arn` — the registration beside this
/// service's own store, which is the only place that data plane reads a job out of.
fn resolves_in_the_data_plane(emulator: &Emulator, arn: &str) -> bool {
    let directory = emulator.engine.state::<JobDirectory>();
    let guard = directory.lock();
    guard.get_by_arn(arn).is_some()
}

/// Ask the row's job to stop and poll `DescribeJob` until it reports the terminal `Stopped`,
/// which the clock — not a read — owes it.
async fn given_stopped_job(emulator: &Emulator, row: &Row) {
    let (status, stopping) = emulator
        .call_in(
            row.region,
            "StopJob",
            &json!({ "JobName": row.name, "JobCategory": row.category }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {:?}: expected StopJob to answer 200, got {status} with {stopping}",
        row.case
    );
    let deadline = Instant::now() + STOPPED_DEADLINE;
    loop {
        let read = described(emulator, row, row.category).await;
        if str_field(&read, "JobStatus") == "Stopped" {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {:?}: the job {} must reach Stopped within {STOPPED_DEADLINE:?}; last saw \
             {read}",
            row.case,
            row.name
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// RULE: once a job has reached a status nothing leaves on its own, `DeleteJob` releases it —
/// the reader then answers the modelled `ResourceNotFound` for the pair, the listing no longer
/// reports it, and the data plane can no longer resolve the ARN the create minted — and a
/// repeat of the delete finds nothing left to release.
#[tokio::test]
async fn a_released_job_is_gone_from_the_reader_the_listing_and_the_data_plane() {
    for row in rows() {
        let case = row.case;
        let emulator = Emulator::new();
        let created = given_job(&emulator, &row).await;
        let arn = str_field(&created, "JobArn");
        assert_eq!(
            arn,
            format!(
                "arn:aws:sagemaker:{}:{ACCOUNT}:job/{}/{}",
                row.region, row.category, row.name
            ),
            "case {case:?}: the ARN the create minted, got {created}"
        );
        assert!(
            resolves_in_the_data_plane(&emulator, &arn),
            "case {case:?}: expected a created job to be resolvable at {arn}"
        );
        given_stopped_job(&emulator, &row).await;

        let (status, released) = delete(&emulator, row.region, row.category, row.name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DeleteJob to answer 200 for a terminal job, got {status} \
             with {released}"
        );

        let (status, refused) = describe(&emulator, row.region, row.category, row.name).await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "ResourceNotFound"),
            "case {case:?}: expected the reader to answer 400 ResourceNotFound for a released \
             job, got {status} with {refused}"
        );
        assert_eq!(
            message(&refused),
            format!(
                "Job '{}' not found for jobType {}",
                row.name,
                job_type_of(row.category)
            ),
            "case {case:?}: the not-found sentence, got {refused}"
        );

        let names = listed_names(&emulator, &row, row.category).await;
        assert!(
            !names.contains(&row.name.to_string()),
            "case {case:?}: expected the listing to drop a released job, got {names:?}"
        );
        assert!(
            !resolves_in_the_data_plane(&emulator, &arn),
            "case {case:?}: expected the data plane to resolve nothing at {arn} once the job \
             was released"
        );

        // Nothing is left under the pair, so the repeat has nothing to release.
        let (status, again) = delete(&emulator, row.region, row.category, row.name).await;
        assert_eq!(
            (status, error_code(&again).as_str()),
            (400, "ResourceNotFound"),
            "case {case:?}: expected a repeated delete to find no job, got {status} with {again}"
        );
    }
}

/// RULE: the name a released job held is free again — `JobName` is unique to the account and
/// Region, so a new create takes it under ANY category and stores a job of its own, while the
/// same create was refused `ResourceInUse` for as long as the released job held the name.
#[tokio::test]
async fn the_name_a_released_job_held_is_free_for_a_new_job() {
    for row in rows() {
        let case = row.case;
        let emulator = Emulator::new();
        given_job(&emulator, &row).await;
        let first_read = described(&emulator, &row, row.category).await;
        let first_created_at = creation_time(&first_read, case);

        // While the job holds the name, a create under it is refused, whatever category it
        // names: that is the state the release has to undo.
        let (status, refused) = emulator
            .call_in(
                row.region,
                "CreateJob",
                &create_body(&row, row.next_category, "other-model"),
            )
            .await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "ResourceInUse"),
            "case {case:?}: expected a create under a held name to be refused 400 ResourceInUse, \
             got {status} with {refused}"
        );
        assert_eq!(
            message(&refused),
            format!("Job '{}' already exists", row.name),
            "case {case:?}: the collision sentence, got {refused}"
        );

        given_stopped_job(&emulator, &row).await;
        let (status, released) = delete(&emulator, row.region, row.category, row.name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DeleteJob to answer 200, got {status} with {released}"
        );

        // The same create the held name refused is now accepted, and what it stored is a NEW
        // job: its own category, its own configuration and its own creation instant.
        let (status, recreated) = emulator
            .call_in(
                row.region,
                "CreateJob",
                &create_body(&row, row.next_category, "other-model"),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the released name to be free for a new create, got {status} \
             with {recreated}"
        );
        assert_eq!(
            str_field(&recreated, "JobArn"),
            format!(
                "arn:aws:sagemaker:{}:{ACCOUNT}:job/{}/{}",
                row.region, row.next_category, row.name
            ),
            "case {case:?}: the new job's ARN carries the category it was created under, got \
             {recreated}"
        );

        let read = described(&emulator, &row, row.next_category).await;
        assert_eq!(
            (
                str_field(&read, "JobName"),
                str_field(&read, "JobCategory"),
                str_field(&read, "JobConfigDocument"),
                str_field(&read, "JobStatus"),
            ),
            (
                row.name.to_string(),
                row.next_category.to_string(),
                config_document("other-model"),
                "InProgress".to_string(),
            ),
            "case {case:?}: expected the reader to replay the NEW job, got {read}"
        );
        assert!(
            read.get("EndTime").is_none(),
            "case {case:?}: a job that has just been accepted has not ended, got {read}"
        );
        let second_created_at = creation_time(&read, case);
        assert!(
            second_created_at > first_created_at,
            "case {case:?}: expected the new job to be created after the released one \
             ({first_created_at}), got {second_created_at} in {read}"
        );
        assert!(
            resolves_in_the_data_plane(&emulator, &str_field(&recreated, "JobArn")),
            "case {case:?}: expected the new job to be resolvable by the data plane, got \
             {recreated}"
        );
    }
}

/// RULE: a job that has not reached a status nothing leaves on its own is in use by its own
/// run, so the delete is refused the modelled `ResourceInUse` — naming the job, the status it
/// is in and the stop that has to come first — and the job SURVIVES it: it is still read back,
/// still holds its name and is still resolvable by the data plane.
#[tokio::test]
async fn a_job_that_is_still_running_cannot_be_deleted() {
    for row in rows() {
        let case = row.case;
        let emulator = Emulator::new();
        let created = given_job(&emulator, &row).await;
        let arn = str_field(&created, "JobArn");
        let running = described(&emulator, &row, row.category).await;
        assert_eq!(
            str_field(&running, "JobStatus"),
            "InProgress",
            "case {case:?}: expected the accepted job to be running, got {running}"
        );

        let (status, refused) = delete(&emulator, row.region, row.category, row.name).await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "ResourceInUse"),
            "case {case:?}: expected 400 ResourceInUse for a running job, got {status} with \
             {refused}"
        );
        assert_eq!(
            message(&refused),
            format!(
                "Job '{}' is InProgress and cannot be deleted. Stop it by calling StopJob \
                 before deleting it.",
                row.name
            ),
            "case {case:?}: the in-use sentence, got {refused}"
        );

        // The refused delete took nothing: the job is replayed exactly as it was, still holds
        // its name against a new create, and the data plane still resolves its ARN.
        let after = described(&emulator, &row, row.category).await;
        assert_eq!(
            after, running,
            "case {case:?}: expected the refused delete to leave the stored job untouched, got \
             {after}"
        );
        let (status, collision) = emulator
            .call_in(
                row.region,
                "CreateJob",
                &create_body(&row, row.category, "other-model"),
            )
            .await;
        assert_eq!(
            (status, error_code(&collision).as_str()),
            (400, "ResourceInUse"),
            "case {case:?}: expected the surviving job to still hold its name, got {status} \
             with {collision}"
        );
        assert!(
            resolves_in_the_data_plane(&emulator, &arn),
            "case {case:?}: expected the surviving job to still resolve at {arn}"
        );

        // Stopping it first is what the refusal asked for, and the delete then succeeds.
        given_stopped_job(&emulator, &row).await;
        let (status, released) = delete(&emulator, row.region, row.category, row.name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the delete to succeed once the job was stopped, got \
             {status} with {released}"
        );
    }
}

/// RULE: a `(JobCategory, JobName)` pair the account holds no job under names nothing to
/// release, so the delete is refused with the modelled `ResourceNotFound` — the sentence every
/// job operation words that fact with, naming the name as the caller sent it and the job type
/// its category is spelled by — and releases nothing else.
#[tokio::test]
async fn a_pair_that_names_no_job_cannot_be_deleted() {
    let emulator = Emulator::new();
    let held = Row {
        case: "the one stored job",
        name: "release-present",
        category: JOB_CATEGORIES[0],
        next_category: JOB_CATEGORIES[0],
        region: "us-east-1",
        tagged: false,
    };
    let created = given_job(&emulator, &held).await;

    // Rows differ along WHY the pair resolves to nothing: the name was never created, it is a
    // prefix or a suffix of one that was, it differs in case, it is held under the OTHER
    // category (the category is part of a job's identity), or it was never created in another
    // Region.
    let misses: [(&str, &str, &str, &str); 6] = [
        ("never created", "us-east-1", JOB_CATEGORIES[0], "release-absent"),
        ("a prefix of a stored name", "us-east-1", JOB_CATEGORIES[0], "release"),
        (
            "a suffix added to a stored name",
            "us-east-1",
            JOB_CATEGORIES[0],
            "release-present2",
        ),
        (
            "a different case of a stored name",
            "us-east-1",
            JOB_CATEGORIES[0],
            "RELEASE-PRESENT",
        ),
        (
            "the stored name under the other category",
            "us-east-1",
            JOB_CATEGORIES[1],
            "release-present",
        ),
        (
            "never created, in another region",
            "eu-central-1",
            JOB_CATEGORIES[0],
            "release-elsewhere",
        ),
    ];
    for (case, region, category, name) in misses {
        let (status, refused) = delete(&emulator, region, category, name).await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "ResourceNotFound"),
            "case {case:?}: expected the modelled ResourceNotFound, got {status} with {refused}"
        );
        // The message the job store's refusal is relayed in, asserted whole by the suite that
        // owns that rule (`crate::job_key_not_found_wording`).
        crate::job_key_not_found_wording::relayed_key_refusal_request_id(
            case,
            &refused,
            region,
            &format!("{category}/{name}"),
        );
    }

    // None of those refusals touched the job that IS held: it is still read back, still
    // listed and still resolvable by the data plane.
    let still_there = described(&emulator, &held, held.category).await;
    assert_eq!(
        str_field(&still_there, "JobStatus"),
        "InProgress",
        "case {:?}: expected the stored job to be left running, got {still_there}",
        held.case
    );
    assert!(
        listed_names(&emulator, &held, held.category)
            .await
            .contains(&held.name.to_string()),
        "case {:?}: expected the listing to still report the stored job",
        held.case
    );
    assert!(
        resolves_in_the_data_plane(&emulator, &str_field(&created, "JobArn")),
        "case {:?}: expected the stored job to still resolve in the data plane",
        held.case
    );
}
