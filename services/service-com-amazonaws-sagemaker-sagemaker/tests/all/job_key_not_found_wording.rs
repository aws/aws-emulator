// SPDX-License-Identifier: CC0-1.0

//! Wire tests for the message `DeleteJob` refuses a job key the account holds nothing under
//! with, over EVERY `JobCategory` the model declares.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`, `awsJson1_1`)
//! through the same `MultiServiceRouter` the production router uses. The harness (`Emulator`,
//! `error_code`, `message`, `str_field`) is the one `inference_deployment_lifecycle` defines
//! for this target.
//!
//! RULE: a `DeleteJob` naming a `(JobCategory, JobName)` pair the account holds no job under
//! is refused the modelled `ResourceNotFound` (HTTP 400) whose `Message` reports the refusal of
//! the job store this operation FRONTS, as the SDK layer that relayed the call renders it: the
//! store's own fixed text `RFT job not found for key: ` followed by the composite job key the
//! request named, written as the `JobArn` a create mints for exactly that pair —
//! `arn:aws:sagemaker:<region>:<account-id>:job/<JobCategory>/<JobName>` — and then the
//! envelope naming that relayed call, ` (Service: SageMakerDuplo, Status Code: 404, Request ID:
//! <that call's own id>) (SDK Attempt Count: 1)`. The Region comes from the credential scope the
//! caller signed, the account id from this emulator's identity, the category in the casing the
//! `JobCategory` enum declares — never an internal upper-snake spelling of it — and the request
//! id belongs to the relayed call, so it is a fresh identifier per call rather than any value a
//! request carried.
//!
//! The inner `404` is the one place the job store's own status surfaces: the endpoint in front
//! of it answers the modelled `400`, so a client (or an operator reading a log) that tells "the
//! job store says not found" from a validation refusal reads it out of this message.
//!
//! The suite asserts that rule over a TABLE rather than one recorded call: every member of
//! the enum, crossed with the Region signed for and the shape of the name on both published
//! bounds of `JobName`, plus the key a probe under a category that is NOT the one a stored
//! job was created under reports.

use serde_json::{json, Value};

use crate::inference_deployment_lifecycle::{error_code, message, str_field, Emulator, ACCOUNT};
/// The one reading of the 8-4-4-4-12 lowercase-hex shape a request id inside a relayed SDK
/// envelope carries, which the suite that reads the AI family's relayed refusals already
/// states — read from there rather than carried a second time.
use crate::not_found_message_fidelity::is_request_id;

/// Every member of the `JobCategory` enum, written out here rather than derived, so the
/// expectation does not come from the code under test.
///
/// Catalog source: `smithy_query(query="shape", shape="JobCategory")`.
const JOB_CATEGORIES: [&str; 7] = [
    "AgentRFT",
    "SyntheticDataGeneration",
    "DataQualityEvaluation",
    "AgentRFTEvaluation",
    "GenAIEvaluation",
    "GapAnalysis",
    "DataTransformation",
];

/// A `RoleArn` satisfying the modelled pattern
/// `^arn:aws[a-z\-]*:iam::\d{12}:role/?[a-zA-Z_0-9+=,.@\-_/]+$`.
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/service-role/AmazonSageMaker-ExecutionRole";

/// The `JobConfigSchemaVersion` this service publishes for the reinforcement-fine-tuning
/// categories (`DescribeJobSchemaVersion` answers it as their latest).
const SCHEMA_VERSION: &str = "1.0.0";

/// The fixed text the job store's own refusal opens with, ahead of the key it probed.
pub(crate) const KEY_NOT_FOUND_OPENS: &str = "RFT job not found for key: ";

/// The fixed text that opens the envelope the relayed call is reported inside: the service that
/// answered, the status it answered with, and the opening of that call's own request id.
pub(crate) const RELAYED_CALL_OPENS: &str =
    " (Service: SageMakerDuplo, Status Code: 404, Request ID: ";

/// The fixed text the relayed envelope closes with: one attempt, because a refusal of the
/// caller's own input is not retried.
pub(crate) const RELAYED_CALL_CLOSES: &str = ") (SDK Attempt Count: 1)";

/// The Region and the name shape a case probes under each category: `JobName` is `len 1..63`
/// with pattern `^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,62}$`, so the rows sit on both published
/// bounds and in between, and the Region differs because the key carries it.
const PROBES: [(&str, &str, &str); 4] = [
    // `JobName`'s minimum length of 1.
    ("the shortest name a job can have", "us-west-2", "j"),
    ("a hyphenated name", "us-east-1", "sim-probe-agent-job-07b4"),
    ("a mixed-case name", "eu-central-1", "Probe1Job"),
    (
        "the 63-character maximum",
        "ap-southeast-2",
        // `JobName`'s maximum length of 63.
        "a234567890123456789012345678901234567890123456789012345678901b",
    ),
];

/// `DeleteJob` for `category` / `name` in `region`, as the raw `(status, body)` pair.
async fn delete(emulator: &Emulator, region: &str, category: &str, name: &str) -> (u16, Value) {
    emulator
        .call_in(
            region,
            "DeleteJob",
            &json!({ "JobName": name, "JobCategory": category }),
        )
        .await
}

/// The request id the relayed envelope of `refused` carries, asserting the whole message around
/// it: the store's sentence over `key` as an ARN in `region`, then the envelope naming the
/// relayed call.
pub(crate) fn relayed_key_refusal_request_id(
    case: &str,
    refused: &Value,
    region: &str,
    key: &str,
) -> String {
    let stated = message(refused);
    let expected_opening = format!(
        "{KEY_NOT_FOUND_OPENS}arn:aws:sagemaker:{region}:{ACCOUNT}:job/{key}{RELAYED_CALL_OPENS}"
    );
    let rest = stated.strip_prefix(&expected_opening).unwrap_or_else(|| {
        panic!("case {case:?}: expected the message to open {expected_opening:?}, got {stated:?}")
    });
    let request_id = rest.strip_suffix(RELAYED_CALL_CLOSES).unwrap_or_else(|| {
        panic!(
            "case {case:?}: expected the message to close {RELAYED_CALL_CLOSES:?}, got {stated:?}"
        )
    });
    assert!(
        is_request_id(request_id),
        "case {case:?}: expected the relayed call's own request id, got {request_id:?} in \
         {stated:?}"
    );
    request_id.to_string()
}

/// Assert that `refused` is the modelled `ResourceNotFound` reporting the job store's refusal of
/// the composite job key the request named, inside the envelope of the relayed call.
pub(crate) fn assert_relayed_key_refusal(
    case: &str,
    status: u16,
    refused: &Value,
    region: &str,
    key: &str,
) {
    assert_eq!(
        (status, error_code(refused).as_str()),
        (400, "ResourceNotFound"),
        "case {case:?}: expected 400 ResourceNotFound for a key nothing answers to, got \
         {status} with {refused}"
    );
    relayed_key_refusal_request_id(case, refused, region, key);
    // The enum's own casing carries no underscore, and neither does `JobName`'s pattern, so
    // an underscore in the KEY half of the message is an internal spelling of the category
    // (`AGENT_RFT` for `AgentRFT`) leaking into a value the caller parses.
    let stated = message(refused);
    let key_half = stated
        .split_once(RELAYED_CALL_OPENS)
        .map_or(stated.as_str(), |(key_half, _envelope)| key_half);
    assert!(
        !key_half.contains('_'),
        "case {case:?}: the key must name the category as the enum spells it, got {stated}"
    );
}

/// RULE: for every `JobCategory` the model declares, a `DeleteJob` naming a pair the account
/// holds no job under is refused `ResourceNotFound` reporting the job store's own sentence over
/// that pair's job key as an ARN — the Region signed for, this account, the category in its
/// modelled casing and the name exactly as sent — inside the envelope of the relayed call.
#[tokio::test]
async fn the_delete_key_refusal_names_the_probed_pair_as_an_arn_for_every_category() {
    let emulator = Emulator::new();
    for category in JOB_CATEGORIES {
        for (shape, region, name) in PROBES {
            let case = format!("{category}/{region}/{shape}");
            let (status, refused) = delete(&emulator, region, category, name).await;
            assert_relayed_key_refusal(
                &case,
                status,
                &refused,
                region,
                &format!("{category}/{name}"),
            );
        }
    }
}

/// RULE: the request id in the envelope belongs to the relayed CALL, so it is that call's own:
/// two probes of the same key report the same sentence with a different request id, and nothing
/// of the request decides it.
#[tokio::test]
async fn the_relayed_envelope_carries_its_own_call_s_request_id() {
    let emulator = Emulator::new();
    let region = "us-west-2";
    let category = JOB_CATEGORIES[0];
    let name = "sim-probe-agent-job-07b4";
    let key = format!("{category}/{name}");

    let mut seen: Vec<String> = Vec::new();
    for attempt in 0..3 {
        let case = format!("probe {attempt} of the same key");
        let (status, refused) = delete(&emulator, region, category, name).await;
        assert_relayed_key_refusal(&case, status, &refused, region, &key);
        seen.push(relayed_key_refusal_request_id(
            &case, &refused, region, &key,
        ));
    }
    let mut distinct = seen.clone();
    distinct.sort();
    distinct.dedup();
    assert_eq!(
        distinct.len(),
        seen.len(),
        "case \"repeated probes\": expected one request id per relayed call, got {seen:?}"
    );
}

/// RULE: the category is half of a job's identity, so a name a job IS held under names no job
/// under any other category — and the refusal reports the key that was PROBED, not the key the
/// stored job holds, which is what tells a caller it named the wrong category. The stored job
/// survives every such probe.
#[tokio::test]
async fn a_probe_under_the_wrong_category_reports_the_key_it_probed() {
    let region = "us-west-2";
    let held_category = JOB_CATEGORIES[0];
    let name = "sim-probe-agent-job-07b4";
    let emulator = Emulator::new();

    let (status, created) = emulator
        .call_in(
            region,
            "CreateJob",
            &json!({
                "JobName": name,
                "JobCategory": held_category,
                "JobConfigSchemaVersion": SCHEMA_VERSION,
                "JobConfigDocument": json!({
                    "AgentConfig": { "MaxTurns": 8 },
                    "InputDataConfig": { "S3Uri": "s3://prompts/train" },
                    "ModelPackageConfig": { "BaseModel": "demo-model" },
                    "OutputDataConfig": { "S3Uri": "s3://artifacts/out" },
                    "TrainingConfig": { "Epochs": 1 },
                })
                .to_string(),
                "RoleArn": ROLE_ARN,
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {held_category:?}: expected CreateJob to answer 200, got {status} with {created}"
    );
    let arn = str_field(&created, "JobArn");

    for probed in JOB_CATEGORIES.into_iter().filter(|c| *c != held_category) {
        let case = format!("{name} probed under {probed}");
        let (status, refused) = delete(&emulator, region, probed, name).await;
        assert_relayed_key_refusal(&case, status, &refused, region, &format!("{probed}/{name}"));
        // The key the sentence names is the one that was probed, so it is NOT the ARN the
        // create minted for the pair the job is actually held under.
        assert!(
            !message(&refused).contains(&arn),
            "case {case:?}: expected the probed key, not the stored job's {arn}, got {refused}"
        );
    }

    // None of those probes released the job that IS held.
    let (status, read) = emulator
        .call_in(
            region,
            "DescribeJob",
            &json!({ "JobName": name, "JobCategory": held_category }),
        )
        .await;
    assert_eq!(
        (status, str_field(&read, "JobArn")),
        (200, arn.clone()),
        "case {held_category:?}: expected the stored job to survive every probe, got {status} \
         with {read}"
    );
}
