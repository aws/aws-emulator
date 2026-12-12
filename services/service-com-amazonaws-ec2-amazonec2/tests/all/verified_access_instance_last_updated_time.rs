// SPDX-License-Identifier: CC0-1.0

//! When a Verified Access INSTANCE's `LastUpdatedTime` moves, end to end over the ec2Query
//! wire through the crate's shared [`super::ec2_query`] harness.
//!
//! The rule under test: A RESOURCE'S `LastUpdatedTime` IS THE INSTANT A CALL MODIFIED THAT
//! RESOURCE. "The last updated time" (`VerifiedAccessInstance$LastUpdatedTime`) is a fact of
//! the instance, so a call addressed TO the instance — its create, a modify of it, an attach
//! or a detach of a trust provider — stamps it, and a call addressed to ANOTHER resource does
//! not, even when the instance's own report changes because of it: the entry an instance
//! carries for an attached trust provider is a COPY of facts that trust provider owns, so
//! re-deriving it when the trust provider is modified or deleted keeps the instance's report
//! in step rather than recording a change to the instance.
//!
//! That is what lets a client use the instant to detect whether the instance changed: a
//! last-writer-wins comparison against a value read earlier is only sound if nothing moves it
//! without the instance having changed. Every value here is read back through the operation
//! that reports it — the describe, and the DELETE, which answers the record the store held —
//! so neither read may report an instant the other does not.
//!
//! The rows span what the rule generalises over: which call is addressed to the instance
//! (create, modify, attach, detach) against which is addressed to another resource (a modify
//! of the trust provider, its delete), and in both orders, so no single call is the
//! specification.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element};
use super::wire::{child_text, document, param, Param};

/// The Region every call of this suite is signed for; a Verified Access instance is regional.
const REGION: &str = "eu-west-3";

/// One call that must be served, as its body.
async fn ok(router: &MultiServiceRouter, case: &str, action: &str, params: &[Param]) -> String {
    let (status, body) = call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// One element of a served body, or a panic naming the case.
fn member(case: &str, body: &str, name: &str) -> String {
    element(body, name).unwrap_or_else(|| panic!("case {case:?}: no <{name}> in {body}"))
}

/// The `lastUpdatedTime` of the ONE `<verifiedAccessInstance>` a body carries — read off that
/// element rather than off the first instant in the body, because a call that answers the
/// trust provider beside the instance carries that resource's own instant too.
fn instance_instant(case: &str, body: &str) -> String {
    let parsed = document(case, body);
    let instance = parsed
        .descendants()
        .find(|node| node.is_element() && node.tag_name().name() == "verifiedAccessInstance")
        .unwrap_or_else(|| panic!("case {case:?}: no <verifiedAccessInstance> in {body}"));
    child_text(instance, "lastUpdatedTime")
        .unwrap_or_else(|| panic!("case {case:?}: the instance must report a lastUpdatedTime: {body}"))
}

/// The `lastUpdatedTime` `DescribeVerifiedAccessInstances` reports for one instance — the value
/// every row is read against, taken from the operation that READS the instance rather than from
/// the call that wrote it.
async fn reported_instant(router: &MultiServiceRouter, case: &str, instance_id: &str) -> String {
    let body = ok(
        router,
        case,
        "DescribeVerifiedAccessInstances",
        &[param("VerifiedAccessInstanceId.1", instance_id)],
    )
    .await;
    member(case, &body, "lastUpdatedTime")
}

/// Create one trust provider of the kind every row attaches, and answer its id.
async fn trust_provider(router: &MultiServiceRouter, case: &str, description: &str) -> String {
    let body = ok(
        router,
        case,
        "CreateVerifiedAccessTrustProvider",
        &[
            param("TrustProviderType", "user"),
            param("UserTrustProviderType", "iam-identity-center"),
            param("PolicyReferenceName", "reflastupdated"),
            param("Description", description),
        ],
    )
    .await;
    member(case, &body, "verifiedAccessTrustProviderId")
}

/// RULE: a call addressed to the trust provider leaves the instance's `LastUpdatedTime` where
/// the instance's own last modification left it — and the DELETE of the instance answers that
/// same instant, not a fresh one.
#[tokio::test]
async fn only_a_call_that_modifies_the_instance_moves_its_last_updated_time() {
    let (router, _engine) = super::ec2_query::emulator();
    let case = "the instance under test";
    let created = ok(
        &router,
        case,
        "CreateVerifiedAccessInstance",
        &[param("Description", "an instance whose instants are read")],
    )
    .await;
    let instance_id = member(case, &created, "verifiedAccessInstanceId");
    let at_create = instance_instant(case, &created);
    assert_eq!(
        reported_instant(&router, case, &instance_id).await,
        at_create,
        "case {case:?}: the create's answer and a read of the instance report one instant"
    );

    let provider = trust_provider(&router, case, "the provider the rows act on").await;

    // A call addressed TO the instance: the attach changes the set the instance reports, so
    // the instant moves and the attach's own answer carries the moved value.
    let attached = ok(
        &router,
        "the attach",
        "AttachVerifiedAccessTrustProvider",
        &[
            param("VerifiedAccessInstanceId", &instance_id),
            param("VerifiedAccessTrustProviderId", &provider),
        ],
    )
    .await;
    let at_attach = reported_instant(&router, "after the attach", &instance_id).await;
    assert_ne!(
        at_attach, at_create,
        "the attach modifies the instance, so its instant moves: {attached}"
    );

    // (case, the call addressed to ANOTHER resource, its parameters)
    let elsewhere: Vec<(&str, &str, Vec<Param>)> = vec![
        (
            "a modify of the attached trust provider",
            "ModifyVerifiedAccessTrustProvider",
            vec![
                param("VerifiedAccessTrustProviderId", &provider),
                param("Description", "described again"),
            ],
        ),
        (
            "a second modify of it, carrying another description",
            "ModifyVerifiedAccessTrustProvider",
            vec![
                param("VerifiedAccessTrustProviderId", &provider),
                param("Description", "described once more"),
            ],
        ),
        (
            "the delete of the attached trust provider",
            "DeleteVerifiedAccessTrustProvider",
            vec![param("VerifiedAccessTrustProviderId", &provider)],
        ),
    ];
    for (case, action, params) in elsewhere {
        ok(&router, case, action, &params).await;
        let now_reported = reported_instant(&router, case, &instance_id).await;
        assert_eq!(
            now_reported, at_attach,
            "case {case:?}: a call addressed to another resource must leave the instance's \
             instant at {at_attach}, got {now_reported}"
        );
    }

    // And the DELETE of the instance answers the record the store held, so it carries that
    // same instant rather than this call's clock.
    let deleted = ok(
        &router,
        "the delete of the instance",
        "DeleteVerifiedAccessInstance",
        &[param("VerifiedAccessInstanceId", &instance_id)],
    )
    .await;
    assert_eq!(
        instance_instant("the delete of the instance", &deleted),
        at_attach,
        "the delete answers the stored instant, got {deleted}"
    );
}

/// RULE, the other half: each call addressed TO the instance moves the instant, and a DETACH
/// leaves the value the delete then reports — so the rule is not "the instant never moves".
#[tokio::test]
async fn each_call_addressed_to_the_instance_moves_its_last_updated_time() {
    let (router, _engine) = super::ec2_query::emulator();
    let case = "the instance under test";
    let created = ok(
        &router,
        case,
        "CreateVerifiedAccessInstance",
        &[param("Description", "an instance every row modifies")],
    )
    .await;
    let instance_id = member(case, &created, "verifiedAccessInstanceId");
    let provider = trust_provider(&router, case, "the provider the rows attach").await;

    // (case, the call addressed to the instance, its parameters)
    let addressed: Vec<(&str, &str, Vec<Param>)> = vec![
        (
            "a modify of the instance",
            "ModifyVerifiedAccessInstance",
            vec![
                param("VerifiedAccessInstanceId", &instance_id),
                param("Description", "modified"),
            ],
        ),
        (
            "an attach of a trust provider",
            "AttachVerifiedAccessTrustProvider",
            vec![
                param("VerifiedAccessInstanceId", &instance_id),
                param("VerifiedAccessTrustProviderId", &provider),
            ],
        ),
        (
            "a detach of that trust provider",
            "DetachVerifiedAccessTrustProvider",
            vec![
                param("VerifiedAccessInstanceId", &instance_id),
                param("VerifiedAccessTrustProviderId", &provider),
            ],
        ),
    ];
    let mut previous = reported_instant(&router, case, &instance_id).await;
    for (case, action, params) in addressed {
        let answered = ok(&router, case, action, &params).await;
        let now_reported = reported_instant(&router, case, &instance_id).await;
        assert_ne!(
            now_reported, previous,
            "case {case:?}: a call that modifies the instance moves its instant, got \
             {answered}"
        );
        assert_eq!(
            instance_instant(case, &answered),
            now_reported,
            "case {case:?}: the call answers the instant a later read reports, got {answered}"
        );
        previous = now_reported;
    }

    let deleted = ok(
        &router,
        "the delete of the instance",
        "DeleteVerifiedAccessInstance",
        &[param("VerifiedAccessInstanceId", &instance_id)],
    )
    .await;
    assert_eq!(
        instance_instant("the delete of the instance", &deleted),
        previous,
        "the delete answers the instant the last modification left, got {deleted}"
    );
}
