// SPDX-License-Identifier: CC0-1.0

//! The campaigns of a Connect instance hold that instance's configuration record, end
//! to end over the wire.
//!
//! Every case drives real HTTP through the router the production entrypoint serves, so
//! each assertion exercises the restJson1 wire protocol, the modelled constraints and
//! the handlers together. The rule under test: an operation that takes an instance's
//! configuration record out of the store leaves it in place while campaigns of that
//! instance still depend on it and the request named nothing to become of them —
//! answering the modelled `InvalidStateException` (HTTP 409) with the service's
//! dependency sentence and writing nothing — so a campaign is never left naming a
//! configuration no reader can resolve.
//!
//! Both operations that remove that record are driven here, since the rule is one rule:
//! `DeleteInstanceOnboardingJob`, whose wire carries no parameter deciding what becomes
//! of those campaigns at all, and `DeleteConnectInstanceConfig` on a request carrying no
//! `campaignDeletionPolicy`. Each row differs in HOW MANY campaigns hold the record,
//! which is what the rule generalises over.
//!
//! * the refusal writes nothing: the record still reports its status, the instance's
//!   campaigns all still describe, and repeating the call is refused the same way;
//! * the campaigns of ANOTHER instance hold nothing here: a record no campaign of its
//!   own instance depends on is removed;
//! * once the instance's last campaign is deleted the identical call goes through;
//! * and the record kept by the refusal keeps the campaigns REACHABLE: an instance
//!   whose onboarding is redone on a key the service can use has a configuration again,
//!   so the cascading delete that takes those campaigns with it can still run.

use serde_json::Value;
use service_com_amazonaws_connectcampaignsv2_amazonconnectcampaignservicev2::state::{
    INSTANCE_HAS_CAMPAIGNS_MESSAGE, ONBOARDING_STATUS_FAILED, ONBOARDING_STATUS_SUCCEEDED,
};
use smithy_server_runtime::MultiServiceRouter;

use super::common::{call, create_campaign, error_code, error_message, router, Harness};
// The fixture of the suite that OWNS this operation: how a case reaches a FAILED job,
// the reads of the record and the delete itself — so the cases below add rows rather
// than a second copy of that fixture.
use super::onboarding_job_deletion::{
    await_status, delete as delete_onboarding, get_config, get_status, job_status,
    on_a_key_that_resolves_to_nothing, start_with, REGION,
};

/// `DeleteCampaign` for `id`.
async fn delete_campaign(router: &MultiServiceRouter, id: &str) -> (u16, Value) {
    call(
        router,
        REGION,
        "DELETE",
        &format!("/v2/campaigns/{id}"),
        &Value::Null,
    )
    .await
}

/// `DescribeCampaign` for `id`.
async fn describe_campaign(router: &MultiServiceRouter, id: &str) -> (u16, Value) {
    call(
        router,
        REGION,
        "GET",
        &format!("/v2/campaigns/{id}"),
        &Value::Null,
    )
    .await
}

/// `DeleteConnectInstanceConfig` for `instance`, with `policy` carried as the
/// operation's `campaignDeletionPolicy` query parameter when there is one.
async fn delete_config(
    router: &MultiServiceRouter,
    instance: &str,
    policy: Option<&str>,
) -> (u16, Value) {
    let query = match policy {
        Some(policy) => format!("?campaignDeletionPolicy={policy}"),
        None => String::new(),
    };
    call(
        router,
        REGION,
        "DELETE",
        &format!("/v2/connect-instance/{instance}/config{query}"),
        &Value::Null,
    )
    .await
}

/// Give `instance` `count` campaigns, and hand back the ids the store minted. The
/// fixture onboards the instance on the way, since only an onboarded instance is a
/// campaign target.
async fn campaigns_on(
    router: &Harness,
    instance: &str,
    count: usize,
    case: &str,
) -> Vec<String> {
    let mut ids = Vec::new();
    for index in 0..count {
        ids.push(
            create_campaign(
                router,
                REGION,
                instance,
                &format!("{instance}-{case}-{index}"),
                None,
            )
            .await,
        );
    }
    ids
}

/// Put `instance`'s onboarding job into the one status its own remover clears: the job
/// is re-started on a key that resolves to nothing, so it settles FAILED, leaving the
/// record — the instance's configuration — in the store.
async fn job_that_failed(router: &Harness, instance: &str, case: &str) {
    let (status, body) = start_with(router, instance, &on_a_key_that_resolves_to_nothing()).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 re-starting the job on a key that resolves to \
         nothing, got {status} {body}"
    );
    await_status(router, instance, ONBOARDING_STATUS_FAILED).await;
}

/// How many campaigns hold the record in each row — the count the rule generalises
/// over: the first campaign is what makes the record held at all, and more than one is
/// what shows the refusal is about the set rather than about a single record.
fn campaign_counts() -> Vec<(&'static str, usize)> {
    vec![
        ("one campaign", 1),
        ("two campaigns", 2),
        ("three campaigns", 3),
    ]
}

/// Which remover of the record a row drives, and how a row brings the record into the
/// state that remover acts on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Remover {
    /// `DeleteInstanceOnboardingJob`, on a job that has FAILED.
    OnboardingJob,
    /// `DeleteConnectInstanceConfig`, with no `campaignDeletionPolicy` named.
    InstanceConfig,
}

impl Remover {
    fn as_str(self) -> &'static str {
        match self {
            Self::OnboardingJob => "DeleteInstanceOnboardingJob",
            Self::InstanceConfig => "DeleteConnectInstanceConfig",
        }
    }

    /// Drive this remover against `instance`.
    async fn remove(self, router: &Harness, instance: &str) -> (u16, Value) {
        match self {
            Self::OnboardingJob => delete_onboarding(router, instance).await,
            Self::InstanceConfig => delete_config(router, instance, None).await,
        }
    }
}

#[tokio::test]
async fn neither_remover_takes_the_record_while_the_instances_campaigns_hold_it() {
    for (count_case, count) in campaign_counts() {
        for remover in [Remover::OnboardingJob, Remover::InstanceConfig] {
            let case = format!("{} with {count_case}", remover.as_str());
            let router = router();
            let instance = "instance-whose-record-is-held";

            let owned = campaigns_on(&router, instance, count, &case).await;
            if remover == Remover::OnboardingJob {
                job_that_failed(&router, instance, &case).await;
            }

            // Repeating the refused removal is refused the same way: a refusal is not a
            // state change, so the second answer matches the first.
            for attempt in 1..=2 {
                let (status, body) = remover.remove(&router, instance).await;
                assert_eq!(
                    status, 409,
                    "case {case:?} attempt {attempt}: expected HTTP 409 while the instance's \
                     campaigns hold its record, got {status} {body}"
                );
                assert!(
                    error_code(&body).ends_with("InvalidStateException"),
                    "case {case:?} attempt {attempt}: expected InvalidStateException, got {}",
                    error_code(&body)
                );
                assert_eq!(
                    error_message(&body),
                    INSTANCE_HAS_CAMPAIGNS_MESSAGE,
                    "case {case:?} attempt {attempt}: expected the service's dependency \
                     sentence — the one both removers state — got {body}"
                );
            }

            // The refusal wrote nothing: the record still reports the status it was at,
            // and every campaign of the instance is still there.
            let (status, body) = get_status(&router, instance).await;
            let expected_status = match remover {
                Remover::OnboardingJob => ONBOARDING_STATUS_FAILED,
                Remover::InstanceConfig => ONBOARDING_STATUS_SUCCEEDED,
            };
            assert_eq!(
                (status, job_status(&body)),
                (200, expected_status),
                "case {case:?}: a refused removal must leave the record at {expected_status}, \
                 got {status} {body}"
            );
            for id in &owned {
                let (status, body) = describe_campaign(&router, id).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected campaign {id} to survive the refusal, \
                     got {status} {body}"
                );
            }

            // Once the instance's last campaign is deleted, the identical call goes
            // through: it was the dependency that blocked it, not the request.
            for id in &owned {
                let (status, body) = delete_campaign(&router, id).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected campaign {id} to be deleted, got {status} {body}"
                );
            }
            let (status, body) = remover.remove(&router, instance).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200 once no campaign holds the record, \
                 got {status} {body}"
            );

            // And the record really went: both reads of it answer as they do for an
            // instance that was never onboarded.
            for (read, (status, body)) in [
                (
                    "GetInstanceOnboardingJobStatus",
                    get_status(&router, instance).await,
                ),
                ("GetConnectInstanceConfig", get_config(&router, instance).await),
            ] {
                assert_eq!(
                    status, 404,
                    "case {case:?}: expected HTTP 404 from {read} once the record is gone, \
                     got {status} {body}"
                );
            }
        }
    }
}

#[tokio::test]
async fn only_the_campaigns_of_the_records_own_instance_hold_it() {
    let router = router();
    let subject = "instance-whose-record-goes";
    let bystander = "instance-that-owns-the-campaigns";

    // The campaigns all belong to the bystander; the subject owns none of its own.
    let held = campaigns_on(&router, bystander, 2, "another instance's campaigns").await;
    super::common::onboard_instance(&router, REGION, subject).await;
    job_that_failed(&router, subject, "another instance's campaigns").await;

    let (status, body) = delete_onboarding(&router, subject).await;
    assert_eq!(
        status, 200,
        "case \"another instance's campaigns\": a record no campaign of its own instance \
         depends on is removed, got {status} {body}"
    );
    let (status, body) = get_status(&router, subject).await;
    assert_eq!(
        status, 404,
        "case \"another instance's campaigns\": expected the subject's record to be gone, \
         got {status} {body}"
    );

    // The bystander kept its own record and its own campaigns, and its record is still
    // held by them.
    let (status, body) = get_config(&router, bystander).await;
    assert_eq!(
        status, 200,
        "case \"another instance's campaigns\": expected the bystander to keep its \
         configuration, got {status} {body}"
    );
    for id in &held {
        let (status, body) = describe_campaign(&router, id).await;
        assert_eq!(
            status, 200,
            "case \"another instance's campaigns\": expected campaign {id} to survive, \
             got {status} {body}"
        );
    }
    let (status, body) = delete_config(&router, bystander, None).await;
    assert_eq!(
        (status, error_message(&body)),
        (409, INSTANCE_HAS_CAMPAIGNS_MESSAGE),
        "case \"another instance's campaigns\": the bystander's own campaigns hold its \
         record, got {status} {body}"
    );
}

#[tokio::test]
async fn the_record_the_refusal_keeps_leaves_the_campaigns_reachable() {
    let router = router();
    let instance = "instance-onboarded-again";

    let owned = campaigns_on(&router, instance, 2, "redone onboarding").await;
    job_that_failed(&router, instance, "redone onboarding").await;

    let (status, body) = delete_onboarding(&router, instance).await;
    assert_eq!(
        (status, error_message(&body)),
        (409, INSTANCE_HAS_CAMPAIGNS_MESSAGE),
        "case \"redone onboarding\": expected the removal to be refused, got {status} {body}"
    );

    // The record stayed, so onboarding the instance again on a key the service can use
    // gives those campaigns a configuration to point at once more.
    let (status, body) = start_with(&router, instance, &serde_json::json!({"enabled": false})).await;
    assert_eq!(
        status, 200,
        "case \"redone onboarding\": expected HTTP 200 re-starting the job, got {status} {body}"
    );
    await_status(&router, instance, ONBOARDING_STATUS_SUCCEEDED).await;
    let (status, body) = get_config(&router, instance).await;
    assert_eq!(
        status, 200,
        "case \"redone onboarding\": expected the instance to have a configuration again, \
         got {status} {body}"
    );

    // And the cascading delete that takes those campaigns with their instance can still
    // run: they were never orphaned.
    let (status, body) = delete_config(&router, instance, Some("DELETE_ALL")).await;
    assert_eq!(
        status, 200,
        "case \"redone onboarding\": expected the cascading delete to go through, \
         got {status} {body}"
    );
    for id in &owned {
        let (status, body) = describe_campaign(&router, id).await;
        assert_eq!(
            status, 404,
            "case \"redone onboarding\": expected campaign {id} to go with its instance, \
             got {status} {body}"
        );
    }
}
