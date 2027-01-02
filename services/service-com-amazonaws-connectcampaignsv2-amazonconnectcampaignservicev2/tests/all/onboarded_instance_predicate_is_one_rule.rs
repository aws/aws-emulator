// SPDX-License-Identifier: CC0-1.0

//! "Is this Connect instance onboarded to Campaigns here?" asked by the WRITERS of the
//! instance's configuration and by its READERS, end to end over the wire.
//!
//! Every case drives real HTTP through the router the production entrypoint serves —
//! with AWS KMS mounted beside this service on the one engine, as the assembled
//! emulator mounts it, so the row whose job settles FAILED is decided by the service
//! that owns the key — and each assertion therefore exercises the restJson1 wire
//! protocol, the modelled constraints and the handlers together.
//!
//! The rule under test: an instance is onboarded in a region exactly when that region
//! holds an onboarding record whose job has reached `SUCCEEDED`, and every operation
//! that resolves an onboarded instance answers that one question the same way, so no
//! record is configurable by one and invisible to the other. The writers
//! `PutInstanceCommunicationLimits`, `PutConnectInstanceIntegration`,
//! `DeleteConnectInstanceIntegration` and `DeleteConnectInstanceConfig` are held to it
//! as much as the readers `GetInstanceCommunicationLimits`,
//! `ListConnectInstanceIntegrations`, `GetConnectInstanceConfig` and `CreateCampaign`'s
//! gate ([`REFUSING_RESOLVERS`], the census this suite drives).
//!
//! Which resolvers belong in that census is read off the handlers themselves rather
//! than claimed here: [`every_resolver_of_the_predicate_is_assigned`] finds every path
//! in the crate that resolves the predicate and holds each one to being either driven
//! below or named in [`EXCLUDED_RESOLVERS`] with why it answers outside this suite's
//! status class — so a resolver added to the service cannot go unassigned.
//!
//! Each row below puts the record in one of the states the API reaches and drives every
//! resolver of the census over it: all of them are served, or all of them answer the
//! modelled `ResourceNotFoundException` (HTTP 404), according to what the record's own
//! job status reports. The served row is then read back, so each write really went
//! through the record the readers resolve.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_connectcampaignsv2_amazonconnectcampaignservicev2::ops::types::{
    CAMPAIGN_DELETION_POLICY_VALUES, COMMUNICATION_LIMIT_TIME_UNIT_VALUES,
};
use service_com_amazonaws_connectcampaignsv2_amazonconnectcampaignservicev2::state::{
    ONBOARDING_JOB_DURATION, ONBOARDING_STATUS_FAILED, ONBOARDING_STATUS_IN_PROGRESS,
    ONBOARDING_STATUS_SUCCEEDED,
};

use super::common::{call, error_code, onboard_instance, router_with_kms, Harness};

/// The region every case signs its Campaigns requests for.
const REGION: &str = "us-east-1";

/// Every operation that resolves the onboarded-instance predicate and REFUSES the
/// not-onboarded half of it with the modelled `ResourceNotFoundException` (HTTP 404),
/// in the order [`drive`] asks them — the census each row of this suite drives, and the
/// one [`every_resolver_of_the_predicate_is_assigned`] holds the crate's own resolvers
/// to. The drive is asserted to issue one request per entry, so the list, the prose
/// above it and what is really asked cannot drift apart.
const REFUSING_RESOLVERS: [&str; 8] = [
    "PutInstanceCommunicationLimits",
    "GetInstanceCommunicationLimits",
    "GetConnectInstanceConfig",
    "CreateCampaign",
    "PutConnectInstanceIntegration",
    "ListConnectInstanceIntegrations",
    "DeleteConnectInstanceIntegration",
    // Last, and driven apart from the rest: this one REMOVES the very record it
    // resolved (see [`delete_configuration`]).
    "DeleteConnectInstanceConfig",
];

/// The resolvers of the same predicate this suite deliberately does NOT drive, each
/// with why it is outside the status class the census is about, and the suite that
/// pins what it answers instead — so the division between a driven resolver and an
/// undriven one is stated, not left to a reader of [`REFUSING_RESOLVERS`] to infer.
const EXCLUDED_RESOLVERS: [(&str, &str); 2] = [
    (
        "ListCampaigns",
        "resolves the predicate to weigh the instance FILTER it was given, which an \
         instance the region holds no onboarded record for answers with HTTP 400 \
         ValidationException rather than this class's 404 (pinned by \
         tests/all/campaign_listing_instance_filter.rs)",
    ),
    (
        "StartInstanceOnboardingJob",
        "asks the predicate only to decide whether campaigns still hold the record it \
         would re-start, never to refuse the call for the answer — an instance that is \
         not onboarded is exactly what it onboards (pinned by \
         tests/all/instance_onboarding.rs and \
         tests/all/onboarding_record_campaign_dependency.rs)",
    ),
];

/// The other region, for the row whose instance is onboarded somewhere this request's
/// endpoint does not serve.
const OTHER_REGION: &str = "us-west-2";

/// How long a case waits between two polls of a job's status.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// How long past a job's own due instant a case keeps looking for the settled status
/// before it gives up. Generous: nothing here asserts how fast the job settles.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// The text a status read reports for an instance the region holds no record for at
/// all — not a value of the model's `InstanceOnboardingJobStatusCode` catalog, so it
/// can never be read as one.
const NO_RECORD: &str = "<no onboarding record>";

/// The onboarding record a case leaves behind before it drives the resolvers.
#[derive(Clone, Copy, Debug)]
enum Record {
    /// None at all: the account holds the instance, Campaigns was never asked to
    /// onboard it.
    Missing,
    /// A job that has not settled yet — the span the clock owes it is never zero, so a
    /// call straight after the start really does reach this state.
    InProgress,
    /// A job that settled on an `InstanceOnboardingJobFailureCode`.
    Failed,
    /// A job that settled `SUCCEEDED`.
    Succeeded,
    /// A job that settled `SUCCEEDED` in ANOTHER region: an onboarding record is that
    /// region's resource.
    SucceededElsewhere,
}

/// Every state the record can be in when the resolvers ask about it, so one table
/// spans both answers the predicate gives.
fn records() -> Vec<(&'static str, Record)> {
    vec![
        ("no onboarding record at all", Record::Missing),
        ("a job still in progress", Record::InProgress),
        ("a job that settled failed", Record::Failed),
        ("a job that succeeded", Record::Succeeded),
        (
            "a job that succeeded in another region",
            Record::SucceededElsewhere,
        ),
    ]
}

/// `StartInstanceOnboardingJob` for `instance` with `encryption_config` — on an
/// instance registered in the account's Connect registry first, since onboarding
/// resolves the `connectInstanceId` against it.
async fn start_onboarding(
    harness: &Harness,
    region: &str,
    instance: &str,
    encryption_config: &Value,
) -> (u16, Value) {
    harness.register_connect_instance(region, instance);
    call(
        harness,
        region,
        "PUT",
        &format!("/v2/connect-instance/{instance}/onboarding"),
        &json!({"encryptionConfig": encryption_config}),
    )
    .await
}

/// An `encryptionConfig` naming a KMS key ARN the account holds no key for, so the job
/// started on it settles FAILED rather than SUCCEEDED.
fn missing_key_config() -> Value {
    json!({
        "enabled": true,
        "encryptionType": "KMS",
        "keyArn": format!("arn:aws:kms:{REGION}:000000000000:key/11111111-2222-3333-4444-555555555555"),
    })
}

/// The `InstanceOnboardingJobStatusCode` `GetInstanceOnboardingJobStatus` reports for
/// `instance` in `region`, or [`NO_RECORD`] when the region holds none.
async fn job_status(harness: &Harness, region: &str, instance: &str) -> String {
    let (status, body) = call(
        harness,
        region,
        "GET",
        &format!("/v2/connect-instance/{instance}/onboarding"),
        &Value::Null,
    )
    .await;
    if status == 404 {
        return NO_RECORD.to_string();
    }
    assert_eq!(
        status, 200,
        "instance {instance:?}: GetInstanceOnboardingJobStatus expected 200 or 404, got \
         {status} {body}"
    );
    body.pointer("/connectInstanceOnboardingJobStatus/status")
        .and_then(Value::as_str)
        .unwrap_or("<no status>")
        .to_string()
}

/// Look again until `instance`'s job has left `IN_PROGRESS`, and answer the status it
/// settled on. Nothing in the emulator sleeps for the transition — the record carries
/// the instant it is due at — so a case waits on the CONDITION under a deadline
/// generous enough for a loaded host.
async fn settled_status(harness: &Harness, region: &str, instance: &str) -> String {
    let deadline = Instant::now() + ONBOARDING_JOB_DURATION + SETTLE_DEADLINE;
    loop {
        let reported = job_status(harness, region, instance).await;
        if reported != ONBOARDING_STATUS_IN_PROGRESS {
            return reported;
        }
        assert!(
            Instant::now() < deadline,
            "instance {instance:?}: the job never left {ONBOARDING_STATUS_IN_PROGRESS}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Put `instance` in `record`'s state, in the region each state belongs to.
async fn set_up(harness: &Harness, instance: &str, record: Record, case: &str) {
    match record {
        Record::Missing => harness.register_connect_instance(REGION, instance),
        Record::InProgress => {
            let (status, body) =
                start_onboarding(harness, REGION, instance, &json!({"enabled": false})).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected onboarding to start, got {status} {body}"
            );
        }
        Record::Failed => {
            let (status, body) =
                start_onboarding(harness, REGION, instance, &missing_key_config()).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected onboarding to start, got {status} {body}"
            );
            let settled = settled_status(harness, REGION, instance).await;
            assert_eq!(
                settled, ONBOARDING_STATUS_FAILED,
                "case {case:?}: expected a job on a key the account does not hold to settle \
                 {ONBOARDING_STATUS_FAILED}, got {settled:?}"
            );
        }
        Record::Succeeded => onboard_instance(harness, REGION, instance).await,
        Record::SucceededElsewhere => onboard_instance(harness, OTHER_REGION, instance).await,
    }
}

/// What one operation answered: its status and parsed body.
struct Answer {
    operation: &'static str,
    status: u16,
    body: Value,
}

/// The instance-wide limits a served row writes — one `CommunicationLimit` inside both
/// published bounds of `frequency`'s `@range` 1..30, on the only `unit` the model's
/// catalog declares (source: `COMMUNICATION_LIMIT_TIME_UNIT_VALUES`).
fn limits_config() -> Value {
    json!({"allChannelSubtypes": {"communicationLimitsList": [{
        "maxCountPerRecipient": 5,
        "frequency": 7,
        "unit": COMMUNICATION_LIMIT_TIME_UNIT_VALUES[0],
    }]}})
}

/// The Lambda function the integration a row puts is for. One spelling behind both the
/// config and the identifier below, so the delete names the record the put stored.
const INTEGRATION_FUNCTION_ARN: &str =
    "arn:aws:lambda:us-east-1:000000000000:function:onboarded-predicate";

/// The `IntegrationConfig` a served row puts and then deletes: the `lambda` member,
/// whose summary carries exactly the ARN it was put with, so what the list projects can
/// be compared against what the write was given (source:
/// `smithy_query(query="shape", shape="IntegrationConfig")`).
fn integration_config() -> Value {
    json!({"lambda": {"functionArn": INTEGRATION_FUNCTION_ARN}})
}

/// The `IntegrationIdentifier` naming the integration [`integration_config`]
/// configures: the same union member, carrying only the ARN of the integrated resource
/// (`LambdaIntegrationIdentifier$functionArn`).
fn integration_identifier() -> Value {
    json!({"lambda": {"functionArn": INTEGRATION_FUNCTION_ARN}})
}

/// The `campaignDeletionPolicy` the configuration removal is asked with: the cascading
/// one, so that the campaign the drive created is not what decides the answer — a
/// removal naming no policy at all is refused for THAT reason (HTTP 409
/// `InvalidStateException`) instead of answering the predicate. A member of the model's
/// own catalog, asserted against it by the drive (source:
/// `CAMPAIGN_DELETION_POLICY_VALUES`).
const CASCADING_DELETION_POLICY: &str = "DELETE_ALL";

/// Drive every resolver of the census but the configuration removal over `instance` in
/// [`REGION`], in [`REFUSING_RESOLVERS`] order, and answer what each one said.
///
/// Each of these leaves the onboarding record the predicate is asked about exactly as
/// it found it, so one run asks that one question of one record.
/// `DeleteConnectInstanceConfig` takes the record away with it, so it is driven last
/// and on its own, by [`delete_configuration`].
async fn drive(harness: &Harness, instance: &str) -> Vec<Answer> {
    let mut answers = Vec::new();

    let (status, body) = call(
        harness,
        REGION,
        "PUT",
        &format!("/v2/connect-instance/{instance}/communication-limits"),
        &json!({"communicationLimitsConfig": limits_config()}),
    )
    .await;
    answers.push(Answer {
        operation: "PutInstanceCommunicationLimits",
        status,
        body,
    });

    let (status, body) = call(
        harness,
        REGION,
        "GET",
        &format!("/v2/connect-instance/{instance}/communication-limits"),
        &Value::Null,
    )
    .await;
    answers.push(Answer {
        operation: "GetInstanceCommunicationLimits",
        status,
        body,
    });

    let (status, body) = call(
        harness,
        REGION,
        "GET",
        &format!("/v2/connect-instance/{instance}/config"),
        &Value::Null,
    )
    .await;
    answers.push(Answer {
        operation: "GetConnectInstanceConfig",
        status,
        body,
    });

    let (status, body) = call(
        harness,
        REGION,
        "PUT",
        "/v2/campaigns",
        &json!({
            "name": format!("onboarded-predicate-{instance}"),
            "connectInstanceId": instance,
            // `outboundMode` and `defaultOutboundConfig` are both required by the model.
            "channelSubtypeConfig": {"telephony": {
                "outboundMode": {"agentless": {}},
                "defaultOutboundConfig": {"connectContactFlowId": "flow-0001"}
            }},
        }),
    )
    .await;
    answers.push(Answer {
        operation: "CreateCampaign",
        status,
        body,
    });

    let (status, body) = call(
        harness,
        REGION,
        "PUT",
        &format!("/v2/connect-instance/{instance}/integrations"),
        &json!({"integrationConfig": integration_config()}),
    )
    .await;
    answers.push(Answer {
        operation: "PutConnectInstanceIntegration",
        status,
        body,
    });

    let (status, body) = call(
        harness,
        REGION,
        "GET",
        &format!("/v2/connect-instance/{instance}/integrations"),
        &Value::Null,
    )
    .await;
    answers.push(Answer {
        operation: "ListConnectInstanceIntegrations",
        status,
        body,
    });

    // After the put and the list, so the record the put stored is the one this delete
    // names: an identity the instance holds no integration under is a 404 about THAT
    // identity, which would answer about the integration rather than about the instance
    // the predicate is asked of.
    let (status, body) = call(
        harness,
        REGION,
        "POST",
        &format!("/v2/connect-instance/{instance}/integrations/delete"),
        &json!({"integrationIdentifier": integration_identifier()}),
    )
    .await;
    answers.push(Answer {
        operation: "DeleteConnectInstanceIntegration",
        status,
        body,
    });

    answers
}

/// `DeleteConnectInstanceConfig` for `instance` in [`REGION`] — the resolver that
/// REMOVES the record it resolved, which is why it is driven after everything the rest
/// of the drive reads back rather than inside [`drive`].
async fn delete_configuration(harness: &Harness, instance: &str) -> Answer {
    let (status, body) = call(
        harness,
        REGION,
        "DELETE",
        &format!(
            "/v2/connect-instance/{instance}/config\
             ?campaignDeletionPolicy={CASCADING_DELETION_POLICY}"
        ),
        &Value::Null,
    )
    .await;
    Answer {
        operation: "DeleteConnectInstanceConfig",
        status,
        body,
    }
}

/// Hold one `answer` to the one predicate: a record the region reports as onboarded is
/// SERVED, and a record in any other state is refused with the modelled
/// `ResourceNotFoundException` (HTTP 404) — whichever of the census's operations was
/// asked.
fn assert_answers_the_predicate(case: &str, reported: &str, onboarded: bool, answer: &Answer) {
    if onboarded {
        assert_eq!(
            answer.status, 200,
            "case {case:?}: {} expected HTTP 200 for a record reporting {reported:?}, got {} {}",
            answer.operation, answer.status, answer.body
        );
    } else {
        assert_eq!(
            answer.status, 404,
            "case {case:?}: {} expected HTTP 404 for a record reporting {reported:?}, got {} {}",
            answer.operation, answer.status, answer.body
        );
        assert!(
            error_code(&answer.body).ends_with("ResourceNotFoundException"),
            "case {case:?}: {} expected ResourceNotFoundException, got {}",
            answer.operation,
            error_code(&answer.body)
        );
    }
}

/// The writers of an onboarded instance's configuration and every reader of it resolve
/// the instance by the SAME predicate: each state of the record is either served by
/// every operation of the census ([`REFUSING_RESOLVERS`]) or refused by every one of
/// them, as the record's own job status decides.
#[tokio::test]
async fn the_writer_and_the_readers_resolve_an_onboarded_instance_alike() {
    // The policy the removal is asked with is one the model's own catalog declares, so
    // a hand-written value here cannot be a policy this API does not have.
    assert!(
        CAMPAIGN_DELETION_POLICY_VALUES.contains(&CASCADING_DELETION_POLICY),
        "case \"the drive\": expected {CASCADING_DELETION_POLICY:?} in the model's \
         CampaignDeletionPolicy catalog, got {CAMPAIGN_DELETION_POLICY_VALUES:?}"
    );

    // What the drive actually OBSERVED, so neither answer of the predicate can be
    // missing from the run: a record every operation served, and one every operation
    // refused.
    let mut served: Vec<String> = Vec::new();
    let mut refused: Vec<String> = Vec::new();

    for (case, record) in records() {
        // One router per row, so one row's record cannot decide the next, and KMS beside
        // it for the row whose job is put on a key.
        let harness = router_with_kms();
        let instance = format!("predicate-{}", case.replace(' ', "-"));
        set_up(&harness, &instance, record, case).await;

        // The status the record reports in the request's region, read before and after
        // the drive: a job that settled while the drive was in flight was asked about in
        // two different states, and such a row decides nothing either way.
        let before = job_status(&harness, REGION, &instance).await;
        let mut answers = drive(&harness, &instance).await;
        let after = job_status(&harness, REGION, &instance).await;
        if before != after {
            continue;
        }

        let onboarded = before == ONBOARDING_STATUS_SUCCEEDED;
        for answer in &answers {
            assert_answers_the_predicate(case, &before, onboarded, answer);
        }

        // Read back BEFORE the configuration removal below, which takes with it the very
        // record these reads resolve.
        if onboarded {
            // The write went through the record the readers resolve: the reader projects
            // exactly what the writer was given.
            let projected = answers
                .iter()
                .find(|answer| answer.operation == "GetInstanceCommunicationLimits")
                .map(|answer| {
                    answer
                        .body
                        .get("communicationLimitsConfig")
                        .cloned()
                        .unwrap_or(Value::Null)
                })
                .unwrap_or(Value::Null);
            let expected = limits_config();
            assert_eq!(
                projected, expected,
                "case {case:?}: expected the read to project the config the write was given \
                 ({expected}), got {projected}"
            );

            // And so did the integration the other writer put: the list of the instance's
            // integrations carries exactly the one record that put stored, which is what
            // the delete beside it then found to remove.
            let listed = answers
                .iter()
                .find(|answer| answer.operation == "ListConnectInstanceIntegrations")
                .map(|answer| {
                    answer
                        .body
                        .get("integrationSummaryList")
                        .cloned()
                        .unwrap_or(Value::Null)
                })
                .unwrap_or(Value::Null);
            let expected = json!([integration_config()]);
            assert_eq!(
                listed, expected,
                "case {case:?}: expected the list to project the integration the put was given \
                 ({expected}), got {listed}"
            );
        } else {
            // And a refused write left nothing behind: the instance is still unknown to
            // the reader.
            let (status, body) = call(
                &harness,
                REGION,
                "GET",
                &format!("/v2/connect-instance/{instance}/communication-limits"),
                &Value::Null,
            )
            .await;
            assert_eq!(
                status, 404,
                "case {case:?}: a refused write stores nothing, so the read is still a 404, got \
                 {status} {body}"
            );
            refused.push(case.to_string());
        }

        // The last resolver of the census, asked once everything above has been read
        // back: it answers the predicate the same way and then removes the record it
        // resolved.
        let removal = delete_configuration(&harness, &instance).await;
        assert_answers_the_predicate(case, &before, onboarded, &removal);
        answers.push(removal);

        // Every resolver the census claims was really asked, in the order it claims: a
        // drive that had quietly stopped issuing one of them would otherwise satisfy
        // every assertion above without ever asking it.
        let asked: Vec<&str> = answers.iter().map(|answer| answer.operation).collect();
        assert_eq!(
            asked,
            REFUSING_RESOLVERS.to_vec(),
            "case {case:?}: expected the drive to ask every resolver of the census, got {asked:?}"
        );

        if onboarded {
            // The removal went through the record the readers resolve too: none of them
            // resolves a configuration for the instance any more.
            let (status, body) = call(
                &harness,
                REGION,
                "GET",
                &format!("/v2/connect-instance/{instance}/config"),
                &Value::Null,
            )
            .await;
            assert_eq!(
                status, 404,
                "case {case:?}: expected the reader to resolve no configuration once the removal \
                 took the record, got {status} {body}"
            );
            served.push(case.to_string());
        }
    }

    // Both answers of the predicate were really reached: a table that had drifted to one
    // of them would otherwise satisfy every assertion above by never reaching the other.
    assert!(
        !served.is_empty(),
        "case \"the drive\": expected an onboarded record every operation serves, got none"
    );
    assert!(
        refused.len() >= 3,
        "case \"the drive\": expected every record that is not onboarded to be refused by every \
         operation of the census, got {refused:?}"
    );
}

/// How this crate spells a resolution of the predicate: the store's shared read
/// resolver, the boolean over it and the mutable one a configuring caller goes through
/// (`src/state.rs`). Each spelling carries the opening parenthesis of the call, so a
/// method merely NAMED in prose is not read as a resolution of it.
const PREDICATE_RESOLVERS: [&str; 3] = [
    "is_onboarded(",
    "onboarded_instance(",
    "onboarded_instance_mut(",
];

/// Every method of the store a resolution of the predicate happens inside, and what
/// each one is: the three that STATE the predicate (its own definitions, which resolve
/// nothing for an operation of their own), and the three a handler resolves it through,
/// each with the operation that calls it. The census below reads these method names off
/// the source and fails on one this table does not name, so a resolver added to the
/// store cannot be the one nobody assigned.
const STORE_RESOLVERS: [(&str, Option<&str>); 6] = [
    ("onboarded_instance", None),
    ("is_onboarded", None),
    ("onboarded_instance_mut", None),
    (
        "put_instance_communication_limits",
        Some("PutInstanceCommunicationLimits"),
    ),
    (
        "start_instance_onboarding",
        Some("StartInstanceOnboardingJob"),
    ),
    ("delete_instance_config", Some("DeleteConnectInstanceConfig")),
];

/// The crate's own source tree, as the suite was compiled from it. Read at RUN time
/// rather than embedded, because this census is over files the suite does not name: a
/// handler added tomorrow is exactly the one it has to see.
fn source_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

/// Every `.rs` file under `dir`, its subdirectories included.
fn rust_sources(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let entries = std::fs::read_dir(dir)
        .unwrap_or_else(|error| panic!("case {:?}: reading it: {error}", dir.display()));
    for entry in entries {
        let path = entry
            .unwrap_or_else(|error| panic!("case {:?}: reading an entry: {error}", dir.display()))
            .path();
        if path.is_dir() {
            files.extend(rust_sources(&path));
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            files.push(path);
        }
    }
    files
}

/// The lines of `source` that are code, each with its index: a line comment names the
/// resolvers as often as a call does, and a mention is not a resolution.
fn code_lines(source: &str) -> impl Iterator<Item = (usize, &str)> {
    source
        .lines()
        .enumerate()
        .filter(|(_, line)| !line.trim_start().starts_with("//"))
}

/// The operation a handler file is the home of, from the `@op` line its header opens
/// with — `None` for a file that is no operation's home.
fn op_name(source: &str) -> Option<&str> {
    source
        .lines()
        .find_map(|line| line.strip_prefix("//! @op "))
        .map(str::trim)
}

/// The name a `fn` declaration line declares, or `None` for any other line.
fn function_name(line: &str) -> Option<&str> {
    let trimmed = line.trim_start();
    let rest = [
        "pub fn ",
        "pub(crate) fn ",
        "pub(super) fn ",
        "pub async fn ",
        "async fn ",
        "fn ",
    ]
    .iter()
    .find_map(|prefix| trimmed.strip_prefix(prefix))?;
    rest.split(['(', '<', ' ']).next()
}

/// The function the line at `index` sits in: the nearest `fn` declaration above it.
fn enclosing_fn<'a>(lines: &[&'a str], index: usize) -> Option<&'a str> {
    lines[..=index]
        .iter()
        .rev()
        .find_map(|line| function_name(line))
}

/// No resolver of the predicate goes unassigned: every path in this crate that resolves
/// it belongs to an operation that is either DRIVEN by the census above
/// ([`REFUSING_RESOLVERS`]) or named in [`EXCLUDED_RESOLVERS`] with why it answers
/// outside that status class.
///
/// The set is read off the handlers and the store themselves — the one statement of
/// which operations those are is the source, not this suite's prose — so an operation
/// that comes to resolve the predicate, or a store method that comes to resolve it for
/// one, fails here instead of quietly sitting in no census at all.
#[test]
fn every_resolver_of_the_predicate_is_assigned() {
    // An operation cannot be both driven and excluded: the two lists together are the
    // assignment, so an entry in both would leave it unstated which it is.
    for (excluded, _) in EXCLUDED_RESOLVERS {
        assert!(
            !REFUSING_RESOLVERS.contains(&excluded),
            "case {excluded:?}: expected an operation to be either driven by the census or \
             excluded from it, got both"
        );
    }

    let mut resolving_operations: BTreeSet<String> = BTreeSet::new();
    let mut store_resolvers: BTreeSet<String> = BTreeSet::new();
    let mut handlers: Vec<(String, String)> = Vec::new();

    for path in rust_sources(&source_root()) {
        let shown = path.display().to_string();
        let source = std::fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("case {shown:?}: reading it: {error}"));
        let lines: Vec<&str> = source.lines().collect();
        let operation = op_name(&source).map(str::to_string);
        if let Some(operation) = &operation {
            handlers.push((operation.clone(), source.clone()));
        }
        for (index, line) in code_lines(&source) {
            if !PREDICATE_RESOLVERS
                .iter()
                .any(|spelling| line.contains(spelling))
            {
                continue;
            }
            match &operation {
                // A handler that resolves the predicate answers for its own operation.
                Some(operation) => {
                    resolving_operations.insert(operation.clone());
                }
                // Anywhere else, the resolution belongs to the store method it sits in,
                // and that method is what a handler reaches it through.
                None => {
                    let enclosing = enclosing_fn(&lines, index).unwrap_or_else(|| {
                        let line_number = index + 1;
                        panic!(
                            "case {shown:?}: line {line_number} resolves the predicate outside \
                             any function"
                        )
                    });
                    assert!(
                        STORE_RESOLVERS.iter().any(|(name, _)| *name == enclosing),
                        "case {shown:?}: {enclosing:?} resolves the onboarded-instance predicate \
                         and is named by no row of the store-resolver table, so no operation is \
                         assigned to it"
                    );
                    store_resolvers.insert(enclosing.to_string());
                }
            }
        }
    }

    let declared: BTreeSet<String> = STORE_RESOLVERS
        .iter()
        .map(|(name, _)| (*name).to_string())
        .collect();
    assert_eq!(
        store_resolvers, declared,
        "case \"the store\": expected the methods that resolve the predicate to be exactly the \
         rows of the store-resolver table, got {store_resolvers:?}"
    );

    // And each store method the table assigns to an operation really is reached from
    // that operation's handler, so the assignment is grounded in the crate rather than
    // only stated here.
    for (method, operation) in STORE_RESOLVERS {
        let Some(operation) = operation else {
            continue;
        };
        let (_, source) = handlers
            .iter()
            .find(|(name, _)| name == operation)
            .unwrap_or_else(|| panic!("case {method:?}: this crate has no {operation} handler"));
        let call_site = format!("{method}(");
        assert!(
            code_lines(source).any(|(_, line)| line.contains(&call_site)),
            "case {method:?}: expected {operation}'s handler to reach the predicate through it, \
             found no call to it"
        );
        resolving_operations.insert(operation.to_string());
    }

    let assigned: BTreeSet<String> = REFUSING_RESOLVERS
        .iter()
        .chain(EXCLUDED_RESOLVERS.iter().map(|(operation, _)| operation))
        .map(|operation| (*operation).to_string())
        .collect();
    assert_eq!(
        resolving_operations, assigned,
        "case \"the census\": expected every operation that resolves the onboarded-instance \
         predicate to be either driven by this suite ({REFUSING_RESOLVERS:?}) or excluded from it \
         with a reason ({EXCLUDED_RESOLVERS:?}), got {resolving_operations:?}"
    );
}
