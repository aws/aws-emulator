// SPDX-License-Identifier: CC0-1.0

//! `DeleteInstanceOnboardingJob`, end to end over the wire.
//!
//! Every case drives real HTTP through the router the production entrypoint serves,
//! so each assertion exercises the restJson1 wire protocol, the modelled constraints
//! and the handlers together. The rule under test: a Connect instance's onboarding
//! job may be deleted ONLY while it is `FAILED`.
//!
//! * an instance with no onboarding record at all is HTTP 404
//!   `ResourceNotFoundException`;
//! * a job in any status other than `FAILED` — `IN_PROGRESS` while the clock has not
//!   finished it, `SUCCEEDED` after — is refused with HTTP 409
//!   `InvalidStateException`, whatever the instance id;
//! * a refused delete WRITES NOTHING: `GetInstanceOnboardingJobStatus` reports the
//!   same status afterwards, `GetConnectInstanceConfig` still answers, and repeating
//!   the delete is refused the same way;
//! * a delete that GOES THROUGH removes the configuration that record is, so
//!   everything held on it goes with it: the instance's integrations are gone, an
//!   instance onboarded again later starts out holding none, and the integrations of
//!   every other instance are left where they are.
//!
//! What the removal weighs BESIDE the status — the campaigns of the instance the record
//! belongs to, which depend on the configuration that record is — is pinned by
//! `onboarding_record_campaign_dependency.rs`, which drives this operation through the
//! helpers below so the two suites cannot drift on how a case reaches a failed job.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_connectcampaignsv2_amazonconnectcampaignservicev2::ops::types::INSTANCE_ONBOARDING_JOB_STATUS_CODE_VALUES;
use service_com_amazonaws_connectcampaignsv2_amazonconnectcampaignservicev2::state::{
    ONBOARDING_JOB_DURATION, ONBOARDING_JOB_NOT_FAILED_MESSAGE, ONBOARDING_STATUS_FAILED,
    ONBOARDING_STATUS_IN_PROGRESS, ONBOARDING_STATUS_SUCCEEDED,
};
use smithy_server_runtime::MultiServiceRouter;

use super::common::{call, error_code, router, Harness};
// The integration fixture of the suite that OWNS those operations: the configs spanning
// every kind `IntegrationConfig` declares, and the put and list calls themselves — so
// the cases below add rows rather than a second copy of that fixture.
use super::connect_instance_integrations::{
    integration_configs, list_integrations, put_integration, summaries,
};

/// The region every case here signs for; nothing in the onboarding record is
/// region-dependent, so one is enough.
///
/// Shared with the suite of the dependency the removal weighs
/// (`onboarding_record_campaign_dependency.rs`), which drives this operation through the
/// helpers below, so the two suites sign for the one region.
pub const REGION: &str = "us-east-1";

/// `StartInstanceOnboardingJob` for `instance_id`, with the service's own key — on an
/// instance registered in the account's Connect registry first, since onboarding
/// resolves the `connectInstanceId` against it.
async fn start(router: &Harness, instance_id: &str) -> (u16, Value) {
    start_with(router, instance_id, &json!({"enabled": false})).await
}

/// [`start`], on the `encryptionConfig` given — which is what decides the outcome the
/// job settles on, so it is how a case reaches a FAILED job.
pub async fn start_with(
    router: &Harness,
    instance_id: &str,
    encryption_config: &Value,
) -> (u16, Value) {
    router.register_connect_instance(REGION, instance_id);
    call(
        router,
        REGION,
        "PUT",
        &format!("/v2/connect-instance/{instance_id}/onboarding"),
        &json!({"encryptionConfig": encryption_config}),
    )
    .await
}

/// `GetInstanceOnboardingJobStatus` for `instance_id`.
pub async fn get_status(router: &MultiServiceRouter, instance_id: &str) -> (u16, Value) {
    call(
        router,
        REGION,
        "GET",
        &format!("/v2/connect-instance/{instance_id}/onboarding"),
        &Value::Null,
    )
    .await
}

/// `GetConnectInstanceConfig` for `instance_id` — the read a refused delete must
/// leave working.
pub async fn get_config(router: &MultiServiceRouter, instance_id: &str) -> (u16, Value) {
    call(
        router,
        REGION,
        "GET",
        &format!("/v2/connect-instance/{instance_id}/config"),
        &Value::Null,
    )
    .await
}

/// `DeleteInstanceOnboardingJob` for `instance_id`.
pub async fn delete(router: &MultiServiceRouter, instance_id: &str) -> (u16, Value) {
    call(
        router,
        REGION,
        "DELETE",
        &format!("/v2/connect-instance/{instance_id}/onboarding"),
        &Value::Null,
    )
    .await
}

/// The `connectInstanceOnboardingJobStatus$status` a success body carries.
pub fn job_status(response: &Value) -> &str {
    response
        .pointer("/connectInstanceOnboardingJobStatus/status")
        .and_then(Value::as_str)
        .unwrap_or("<no status>")
}

/// How long past the job's own due instant a case keeps looking for the status it is
/// waiting on before it gives up. Generous: nothing here asserts how FAST a job
/// settles, only what it settles on.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How long a case waits between two polls of the job's status.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// Look again until `instance_id`'s job reports `expected`. Nothing in the emulator
/// sleeps for the transition — the record carries the instant its job is due at — and
/// reporting the status is a pure read, so a case waits on the CONDITION that instant
/// produces rather than on a span of the clock.
pub async fn await_status(router: &Harness, instance_id: &str, expected: &str) {
    let deadline = Instant::now() + ONBOARDING_JOB_DURATION + SETTLE_DEADLINE;
    loop {
        let (status, body) = get_status(router, instance_id).await;
        if status == 200 && job_status(&body) == expected {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {instance_id:?}: the job never reported {expected}, last read {status} {body}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// An `encryptionConfig` on a KMS key the account holds no record of, in the form the
/// model declares for one (`enabled`, with the only value `EncryptionType`'s catalog
/// holds): the job put on it cannot be finished, so it settles FAILED — the one status
/// this delete clears. The key store the job resolves the ARN in is AWS KMS's own and
/// is empty in these cases, so the key really resolves to nothing.
pub fn on_a_key_that_resolves_to_nothing() -> Value {
    json!({
        "enabled": true,
        "encryptionType": "KMS",
        "keyArn": "arn:aws:kms:us-east-1:000000000000:key/00000000-0000-0000-0000-000000000000",
    })
}

/// Onboard `instance_id` and leave it onboarded: the job starts on the service's own
/// key, which needs no key of the caller's, so it settles SUCCEEDED and the instance
/// becomes a target for integrations.
pub async fn onboarded(router: &Harness, instance_id: &str) {
    let (status, body) = start(router, instance_id).await;
    assert_eq!(
        status, 200,
        "case {instance_id:?}: expected HTTP 200 from StartInstanceOnboardingJob, \
         got {status} {body}"
    );
    await_status(router, instance_id, ONBOARDING_STATUS_SUCCEEDED).await;
}

/// Put every config in `configs` as an integration of `instance_id`, then read the set
/// back: the fixture step that gives the instance integrations to lose.
async fn hold_integrations(router: &Harness, instance_id: &str, configs: &[Value], case: &str) {
    for config in configs {
        let (status, body) = put_integration(router, instance_id, config).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from PutConnectInstanceIntegration {config}, \
             got {status} {body}"
        );
    }
    let (status, body) = list_integrations(router, instance_id, "").await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from ListConnectInstanceIntegrations, got {status} {body}"
    );
    assert_eq!(
        summaries(&body),
        configs.to_vec(),
        "case {case:?}: expected the instance to hold the integrations that were put, got {body}"
    );
}

/// The integrations `ListConnectInstanceIntegrations` reports for `instance_id`,
/// asserting the read succeeded — which it does for an onboarded instance holding none,
/// as the empty list.
async fn integrations_held(router: &Harness, instance_id: &str, case: &str) -> Vec<Value> {
    let (status, body) = list_integrations(router, instance_id, "").await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from ListConnectInstanceIntegrations for \
         {instance_id:?}, got {status} {body}"
    );
    summaries(&body)
}

/// The sets of integrations a row gives its instance before the record is removed: one
/// of each form the suite that owns those operations spans (every kind
/// `IntegrationConfig` declares — `customerProfiles`, `qConnect`, `lambda` — in each of
/// the ARN and object-type forms it takes), then the whole lot at once, so the rule is
/// asserted over the COUNT held as well as the kind.
fn integration_sets() -> Vec<(String, Vec<Value>)> {
    let mut sets: Vec<(String, Vec<Value>)> = integration_configs()
        .into_iter()
        .map(|(case, config)| (case.to_string(), vec![config]))
        .collect();
    let every = integration_configs()
        .into_iter()
        .map(|(_, config)| config)
        .collect();
    sets.push(("every kind and form at once".to_string(), every));
    sets
}

/// Instance ids spanning `InstanceId` (len 1..256, pattern `^[-_.a-zA-Z0-9]+$`, from
/// `smithy_query(query="operation", operation="DeleteInstanceOnboardingJob")`): the
/// shortest id, the uuid form a Connect instance id takes, every punctuation
/// character the pattern admits, and the longest id the length bound allows.
fn instance_ids() -> Vec<(&'static str, String)> {
    vec![
        ("one character (length minimum)", "a".to_string()),
        (
            "uuid form",
            "77777777-8888-9999-aaaa-bbbbbbbbbbbb".to_string(),
        ),
        ("every admitted punctuation", "A-z_0.9".to_string()),
        ("256 characters (length maximum)", "d".repeat(256)),
    ]
}

#[test]
fn the_only_deletable_status_is_the_modelled_failed_value() {
    // The wire contract, pinned against the model's own catalog
    // (`InstanceOnboardingJobStatusCode`: IN_PROGRESS, SUCCEEDED, FAILED), so the
    // status the delete edge keys on cannot drift off the model.
    assert_eq!(
        ONBOARDING_STATUS_FAILED, "FAILED",
        "case \"failed job\": expected the modelled wire value, got {ONBOARDING_STATUS_FAILED:?}"
    );
    assert!(
        INSTANCE_ONBOARDING_JOB_STATUS_CODE_VALUES.contains(&ONBOARDING_STATUS_FAILED),
        "case \"failed job\": expected a value from InstanceOnboardingJobStatusCode's catalog \
         {INSTANCE_ONBOARDING_JOB_STATUS_CODE_VALUES:?}"
    );
}

#[tokio::test]
async fn an_instance_with_no_onboarding_job_cannot_have_one_deleted() {
    let router = router();

    // One onboarded instance does not give any other a job to delete: each record
    // is keyed by its own instance id.
    let (status, body) = start(&router, "onboarded-instance").await;
    assert_eq!(
        status, 200,
        "case \"onboard one instance\": expected HTTP 200, got {status} {body}"
    );

    for case in [
        "never-onboarded",
        "onboarded-instance-with-a-suffix",
        "x",
        "A-z_0.9",
    ] {
        let (status, body) = delete(&router, case).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected HTTP 404 for an instance with no onboarding job, \
             got {status} {body}"
        );
        assert!(
            error_code(&body).ends_with("ResourceNotFoundException"),
            "case {case:?}: expected ResourceNotFoundException, got {}",
            error_code(&body)
        );
    }

    // The delete attempts left the one real record alone.
    let (status, body) = get_status(&router, "onboarded-instance").await;
    assert_eq!(
        status, 200,
        "case \"the onboarded instance afterwards\": expected HTTP 200, got {status} {body}"
    );
}

#[tokio::test]
async fn a_job_that_has_not_failed_is_refused_and_left_untouched() {
    for (case, instance_id) in instance_ids() {
        let router = router();
        let (status, body) = start(&router, &instance_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from StartInstanceOnboardingJob, got {status} {body}"
        );

        // Two points of the job's life, both of them statuses other than FAILED: the
        // transient one the clock has not finished yet, and the settled one after it.
        for (phase, expected_status) in [
            ("in progress", ONBOARDING_STATUS_IN_PROGRESS),
            ("succeeded", ONBOARDING_STATUS_SUCCEEDED),
        ] {
            if phase == "succeeded" {
                // On the CONDITION, not on a span of the clock: the record carries the
                // instant its job is due at, so the case looks again until the status
                // it waits for is the one reported.
                await_status(&router, &instance_id, expected_status).await;
            }
            let (status, body) = get_status(&router, &instance_id).await;
            assert_eq!(
                (status, job_status(&body)),
                (200, expected_status),
                "case {case:?} ({phase}): expected the job to be at {expected_status}, \
                 got {status} {body}"
            );

            // Repeating the refused delete is refused the same way: a refusal is not
            // a state change, so the second answer matches the first.
            for attempt in 1..=2 {
                let (status, body) = delete(&router, &instance_id).await;
                assert_eq!(
                    status, 409,
                    "case {case:?} ({phase}) attempt {attempt}: expected HTTP 409 deleting a job \
                     that has not failed, got {status} {body}"
                );
                assert!(
                    error_code(&body).ends_with("InvalidStateException"),
                    "case {case:?} ({phase}) attempt {attempt}: expected InvalidStateException, \
                     got {}",
                    error_code(&body)
                );
                assert_eq!(
                    body.get("message").and_then(Value::as_str),
                    Some(ONBOARDING_JOB_NOT_FAILED_MESSAGE),
                    "case {case:?} ({phase}) attempt {attempt}: expected the service's fixed \
                     refusal text — the same one whatever the instance id — got {body}"
                );
            }

            // The refused delete wrote nothing: the job is still at the same status
            // and the instance's config still reads.
            let (status, body) = get_status(&router, &instance_id).await;
            assert_eq!(
                (status, job_status(&body)),
                (200, expected_status),
                "case {case:?} ({phase}): a refused delete must leave the job at \
                 {expected_status}, got {status} {body}"
            );
        }

        // The unaffected read on the same instance still succeeds, and reports the
        // instance the job onboarded.
        let (status, body) = get_config(&router, &instance_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetConnectInstanceConfig to still answer, got {status} {body}"
        );
        assert_eq!(
            body.pointer("/connectInstanceConfig/connectInstanceId")
                .and_then(Value::as_str),
            Some(instance_id.as_str()),
            "case {case:?}: expected the config of the instance that was onboarded, got {body}"
        );
    }
}

/// The integrations of a Connect instance hang off its configuration, and the
/// onboarding record IS that configuration, so a delete that removes the record takes
/// them with it: the instance holds none afterwards, and one onboarded again later
/// starts out holding none rather than inheriting what was put against the
/// configuration that is gone.
///
/// Every row of [`integration_sets`] is one set the instance held when its record was
/// removed — each kind `IntegrationConfig` declares, in each form the owning suite
/// spans, and then the whole lot at once, so the rule is asserted over what was held as
/// well as over how much of it.
#[tokio::test]
async fn deleting_a_failed_job_takes_the_instances_integrations_with_it() {
    for (case, configs) in integration_sets() {
        let router = router();
        let instance_id = "integrations-of-a-cleared-job";

        // A job settles FAILED on the key its config names, and only an instance whose
        // job has SUCCEEDED takes integrations — so the integrations are put first, on
        // the onboarding that finished, and the job is then re-started on a key that
        // resolves to nothing, which is the state this delete clears.
        onboarded(&router, instance_id).await;
        hold_integrations(&router, instance_id, &configs, &case).await;

        let (status, body) =
            start_with(&router, instance_id, &on_a_key_that_resolves_to_nothing()).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 re-starting the job on a key that resolves to \
             nothing, got {status} {body}"
        );
        await_status(&router, instance_id, ONBOARDING_STATUS_FAILED).await;

        let (status, body) = delete(&router, instance_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 deleting the failed job, got {status} {body}"
        );

        // The record is gone, so the instance is no longer onboarded at all: both reads
        // of its configuration answer as they do for an instance that never was.
        for (read, (status, body)) in [
            ("GetInstanceOnboardingJobStatus", get_status(&router, instance_id).await),
            ("GetConnectInstanceConfig", get_config(&router, instance_id).await),
            (
                "ListConnectInstanceIntegrations",
                list_integrations(&router, instance_id, "").await,
            ),
        ] {
            assert_eq!(
                status, 404,
                "case {case:?}: expected HTTP 404 from {read} once the record is gone, \
                 got {status} {body}"
            );
            assert!(
                error_code(&body).ends_with("ResourceNotFoundException"),
                "case {case:?}: expected ResourceNotFoundException from {read}, got {}",
                error_code(&body)
            );
        }

        // Onboarded afresh, the instance starts out holding none: the integrations put
        // against the configuration that was deleted did not outlive it.
        onboarded(&router, instance_id).await;
        let held = integrations_held(&router, instance_id, &case).await;
        assert_eq!(
            held,
            Vec::<Value>::new(),
            "case {case:?}: an instance onboarded again after its record was deleted must \
             start out holding no integration, got {held:?}"
        );

        // And the integration store is usable again: the first put after the fresh
        // onboarding is the instance's one record, not a second beside a survivor.
        let put_again = configs[0].clone();
        let (status, body) = put_integration(&router, instance_id, &put_again).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 putting an integration on the re-onboarded \
             instance, got {status} {body}"
        );
        let held = integrations_held(&router, instance_id, &case).await;
        assert_eq!(
            held,
            vec![put_again],
            "case {case:?}: expected the re-onboarded instance to hold exactly the one \
             integration just put, got {held:?}"
        );
    }
}

/// The removal is of the NAMED instance's configuration: another instance's
/// integrations are its own, and the sibling remover of the same record
/// (`DeleteConnectInstanceConfig`) answers the same way — the two cannot disagree about
/// what goes with the record.
#[tokio::test]
async fn the_removal_takes_only_the_named_instances_integrations() {
    // Each row: how the record of the instance under test is removed, and the config
    // that removal is driven with.
    for remover in ["DeleteInstanceOnboardingJob", "DeleteConnectInstanceConfig"] {
        let router = router();
        let subject = "instance-whose-record-goes";
        let bystander = "instance-that-keeps-its-own";
        let subject_config = json!({"lambda": {
            "functionArn": "arn:aws:lambda:us-east-1:000000000000:function:subject-handler",
        }});
        let bystander_config = json!({"qConnect": {
            "knowledgeBaseArn":
                "arn:aws:wisdom:us-east-1:000000000000:knowledge-base/11111111-2222-3333-4444-555555555555",
        }});

        onboarded(&router, subject).await;
        onboarded(&router, bystander).await;
        hold_integrations(&router, subject, std::slice::from_ref(&subject_config), remover).await;
        hold_integrations(
            &router,
            bystander,
            std::slice::from_ref(&bystander_config),
            remover,
        )
        .await;

        if remover == "DeleteInstanceOnboardingJob" {
            let (status, body) =
                start_with(&router, subject, &on_a_key_that_resolves_to_nothing()).await;
            assert_eq!(
                status, 200,
                "case {remover:?}: expected HTTP 200 re-starting the job on a key that resolves \
                 to nothing, got {status} {body}"
            );
            await_status(&router, subject, ONBOARDING_STATUS_FAILED).await;
            let (status, body) = delete(&router, subject).await;
            assert_eq!(
                status, 200,
                "case {remover:?}: expected HTTP 200 deleting the failed job, got {status} {body}"
            );
        } else {
            let (status, body) = call(
                &router,
                REGION,
                "DELETE",
                &format!("/v2/connect-instance/{subject}/config"),
                &Value::Null,
            )
            .await;
            assert_eq!(
                status, 200,
                "case {remover:?}: expected HTTP 200 deleting the instance config, \
                 got {status} {body}"
            );
        }

        // The bystander kept its own integration: it was never part of the
        // configuration that was removed.
        let held = integrations_held(&router, bystander, remover).await;
        assert_eq!(
            held,
            vec![bystander_config],
            "case {remover:?}: another instance's integrations are its own, got {held:?}"
        );

        // And the instance whose record went holds none once onboarded afresh.
        onboarded(&router, subject).await;
        let held = integrations_held(&router, subject, remover).await;
        assert_eq!(
            held,
            Vec::<Value>::new(),
            "case {remover:?}: expected the re-onboarded instance to hold no integration, \
             got {held:?}"
        );
    }
}
