// SPDX-License-Identifier: CC0-1.0

//! A task-definition family's revision numbers follow the registrations Amazon ECS ACCEPTS.
//!
//! The rule under test, read off `TaskDefinition$revision` — "when you register a task definition
//! for the first time, the revision is 1. Each time that you register a new revision of a task
//! definition in the same family, the revision value always increases by one": a revision comes
//! into being only where a registration was accepted, so a registration Amazon ECS REFUSES leaves
//! the family exactly as it was. Nothing is stored for it, the next registration the family
//! accepts takes the number after the last ACCEPTED one, and `ListTaskDefinitions`' output member
//! `taskDefinitionArns` — "a list of task definition ARNs for the `ListTaskDefinitions` request",
//! listed "in ascending numerical order by revision" — therefore holds one ARN per accepted
//! registration and no other, so index N of that list is the Nth accepted revision of the family.
//!
//! The table spans the CLASS the rule generalises over: the kind of refusal the registration
//! earns, drawn from the layers a registration is weighed by — a member whose value is outside
//! its own value set, a reference the registration does not declare, a rule read over the whole
//! container list, a rule about the task's own members, and the launch-type support question that
//! is weighed LAST of all, immediately before a revision would be minted. Two rows carry the
//! other modelled refusal class beside the client one, so the rule is not keyed to one error
//! shape. Every row registers under the SAME family as the accepted registrations around it, so
//! what is asserted is the family's own numbering and not a fresh family each time.
//!
//! Both suites drive the emulator through the shared wire harness in [`crate::ecs_wire`], the
//! same front door a client uses, and read every revision back through `ListTaskDefinitions` and
//! `DescribeTaskDefinition`, so a number that was minted without a revision behind it cannot
//! pass.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{list, ok, refusal, service, ACCOUNT, SIGNED_REGION};

/// The image every container here starts from; irrelevant to the rule, so one value.
const IMAGE: &str = "public.ecr.aws/amazonlinux/amazonlinux:2023";

/// A container definition Amazon ECS accepts: a name, an image and a memory reservation of its
/// own.
fn container(name: &str) -> Value {
    json!({ "name": name, "image": IMAGE, "memory": 128 })
}

/// The ARN revision `revision` of `family` carries.
fn definition_arn(family: &str, revision: i64) -> String {
    format!("arn:aws:ecs:{SIGNED_REGION}:{ACCOUNT}:task-definition/{family}:{revision}")
}

/// A registration of `family` Amazon ECS accepts, told apart from the family's other revisions by
/// the container it describes.
fn accepted_request(family: &str, slot: i64) -> Value {
    json!({
        "family": family,
        "containerDefinitions": [container(&format!("app{slot}"))],
    })
}

/// The registrations of `family` Amazon ECS REFUSES, as (the case, the modelled error code it is
/// refused with, the request).
///
/// One row per layer a registration is weighed by, so the table spans the class rather than
/// repeating one refusal: whatever refuses a registration, the family is left as it was.
fn refused_rows(family: &str) -> Vec<(&'static str, &'static str, Value)> {
    vec![
        (
            // `EFSAuthorizationConfig$iam` carries one of the two values its own enum declares.
            "a member value outside that member's own value set",
            "ClientException",
            json!({
                "family": family,
                "containerDefinitions": [container("app")],
                "volumes": [{
                    "name": "shared",
                    "efsVolumeConfiguration": {
                        "fileSystemId": "fs-0123456789abcdef0",
                        "authorizationConfig": { "iam": "REQUIRED" },
                    },
                }],
            }),
        ),
        (
            // `ContainerDefinition$volumesFrom` names another container of THIS registration.
            "a volumesFrom entry naming a container the registration does not declare",
            "ClientException",
            json!({
                "family": family,
                "containerDefinitions": [{
                    "name": "app",
                    "image": IMAGE,
                    "memory": 128,
                    "volumesFrom": [{ "sourceContainer": "sidecar" }],
                }],
            }),
        ),
        (
            // A mount point's `sourceVolume` names a volume of this registration's own list.
            "a mount point naming a volume the registration does not declare",
            "ClientException",
            json!({
                "family": family,
                "containerDefinitions": [{
                    "name": "app",
                    "image": IMAGE,
                    "memory": 128,
                    "mountPoints": [{ "sourceVolume": "scratch", "containerPath": "/scratch" }],
                }],
            }),
        ),
        (
            // "The containers in a task that request GPUs must all use the same option" — a rule
            // about the whole container list rather than about one container.
            "containers that request GPUs both ways at once",
            "ClientException",
            json!({
                "family": family,
                "containerDefinitions": [
                    {
                        "name": "exclusive",
                        "image": IMAGE,
                        "memory": 128,
                        "resourceRequirements": [{ "type": "GPU", "value": "1" }],
                    },
                    {
                        "name": "shared",
                        "image": IMAGE,
                        "memory": 128,
                        "resourceRequirements": [{
                            "type": "GPU",
                            "sharingStrategy": { "nvidiaMps": { "memory": 1024 } },
                        }],
                    },
                ],
            }),
        ),
        (
            // "Registers a new task definition from the supplied family and containerDefinitions".
            "a registration describing no container at all",
            "ClientException",
            json!({ "family": family, "containerDefinitions": [] }),
        ),
        (
            // A container reserves memory of its own unless its task reserves some.
            "a container reserving no memory and a task reserving none either",
            "ClientException",
            json!({
                "family": family,
                "containerDefinitions": [{ "name": "app", "image": IMAGE }],
            }),
        ),
        (
            // `RegisterTaskDefinition$memory` is "expressed as an integer using MiB … or as a
            // string using GB" — the other modelled refusal class, on a task-level member.
            "a task-level memory naming no amount of memory",
            "InvalidParameterException",
            json!({
                "family": family,
                "memory": "as much as it needs",
                "containerDefinitions": [container("app")],
            }),
        ),
        (
            // `tags` may not write into the namespace Amazon Web Services keeps for its own.
            "a tag in the reserved namespace",
            "InvalidParameterException",
            json!({
                "family": family,
                "containerDefinitions": [container("app")],
                "tags": [{ "key": "aws:owner", "value": "platform" }],
            }),
        ),
        (
            // The LAST thing weighed, immediately before a revision would be minted: "Trusted
            // execution is supported only for Amazon ECS Managed Instances", which a task on the
            // virtualized network stack the default mode gives it is not placed on, so this
            // registration's parameters are supported by no launch type at all.
            "a registration whose parameters no launch type supports",
            "ClientException",
            json!({
                "family": family,
                "containerDefinitions": [container("app")],
                "trustedExecutionConfiguration": { "isolationMode": "SHARED" },
            }),
        ),
    ]
}

/// The ARNs `ListTaskDefinitions` reports for `family`, in the order it reports them.
async fn listed(router: &MultiServiceRouter, family: &str, case: &str) -> Vec<String> {
    let body = ok(
        router,
        "ListTaskDefinitions",
        json!({ "familyPrefix": family }),
        case,
    )
    .await;
    list(&body, "taskDefinitionArns", case)
        .into_iter()
        .map(|arn| {
            arn.as_str()
                .unwrap_or_else(|| panic!("case {case:?}: expected a string ARN, got {arn}"))
                .to_string()
        })
        .collect()
}

/// The families `ListTaskDefinitionFamilies` reports for the prefix `family`.
async fn listed_families(router: &MultiServiceRouter, family: &str, case: &str) -> Vec<String> {
    let body = ok(
        router,
        "ListTaskDefinitionFamilies",
        json!({ "familyPrefix": family }),
        case,
    )
    .await;
    list(&body, "families", case)
        .into_iter()
        .map(|name| {
            name.as_str()
                .unwrap_or_else(|| panic!("case {case:?}: expected a string family, got {name}"))
                .to_string()
        })
        .collect()
}

/// Register one revision of `family` that Amazon ECS accepts and answer the ARN it reported,
/// asserting that the revision it minted is `slot` and that its ARN names that revision.
async fn register_accepted(
    router: &MultiServiceRouter,
    family: &str,
    slot: i64,
    case: &str,
) -> String {
    let body = ok(
        router,
        "RegisterTaskDefinition",
        accepted_request(family, slot),
        case,
    )
    .await;
    let definition = &body["taskDefinition"];
    assert_eq!(
        definition["revision"].as_i64(),
        Some(slot),
        "case {case:?}: expected the accepted registration to mint revision {slot}, got \
         {definition}"
    );
    assert_eq!(
        definition["taskDefinitionArn"],
        json!(definition_arn(family, slot)),
        "case {case:?}: expected the ARN to name revision {slot}, got {definition}"
    );
    definition_arn(family, slot)
}

/// `DescribeTaskDefinition` for one reference, as (the HTTP status, the body).
async fn describe(router: &MultiServiceRouter, reference: &str) -> (u16, Value) {
    crate::ecs_wire::answered(
        router,
        "DescribeTaskDefinition",
        json!({ "taskDefinition": reference }),
    )
    .await
}

/// RULE: a registration Amazon ECS refuses mints no revision of its family — the listing keeps
/// holding exactly the accepted revisions, in ascending revision order, and the next accepted
/// registration takes the number after the last ACCEPTED one.
#[tokio::test]
async fn a_refused_registration_mints_no_revision_of_its_family() {
    let router = service();
    let family = "mintonaccept";
    let mut accepted: Vec<String> = Vec::new();

    for (index, (case, code, request)) in refused_rows(family).into_iter().enumerate() {
        // Accepted registrations are interleaved with the refused ones, so each refusal is
        // weighed against a family that really holds revisions as well as against one that does
        // not.
        if index % 2 == 0 {
            let slot = accepted.len() as i64 + 1;
            let accepting = "an accepted registration between the refused ones";
            accepted.push(register_accepted(&router, family, slot, accepting).await);
        }

        let (answered, message) = refusal(&router, "RegisterTaskDefinition", request, case).await;
        assert_eq!(
            answered, code,
            "case {case:?}: expected the registration to be refused as {code}, got {answered:?} \
             with {message:?}"
        );

        // Nothing was minted: the listing is still one ARN per accepted registration, in
        // ascending revision order.
        assert_eq!(
            listed(&router, family, case).await,
            accepted,
            "case {case:?}: expected the listing to hold exactly the accepted revisions"
        );

        // And the number the refused registration would have taken names no revision at all.
        let phantom = format!("{family}:{}", accepted.len() + 1);
        let (status, body) = describe(&router, &phantom).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected {phantom} to name no revision, got {status} with {body}"
        );
    }

    // The family's next accepted registration takes the number after the last ACCEPTED one,
    // however many registrations were refused in between.
    let next = accepted.len() as i64 + 1;
    let closing = "the registration accepted after every refusal";
    accepted.push(register_accepted(&router, family, next, closing).await);
    assert_eq!(
        listed(&router, family, closing).await,
        accepted,
        "case {closing:?}: expected the listing to hold one ARN per accepted registration"
    );

    // And the family read by its name alone resolves to that last accepted revision — "if a
    // revision is not specified, the latest ACTIVE revision is used".
    let (status, body) = describe(&router, family).await;
    assert_eq!(
        status, 200,
        "case {closing:?}: expected the family to resolve, got {status} with {body}"
    );
    assert_eq!(
        body["taskDefinition"]["taskDefinitionArn"],
        json!(definition_arn(family, next)),
        "case {closing:?}: expected the family to resolve to its last accepted revision, got \
         {body}"
    );
}

/// RULE, at the family's beginning: a family every one of whose registrations was refused holds
/// no revision at all, and its FIRST accepted registration is revision 1.
#[tokio::test]
async fn a_family_whose_registrations_were_all_refused_holds_no_revision() {
    let router = service();
    let family = "norevisionyet";

    for (case, code, request) in refused_rows(family) {
        let (answered, message) = refusal(&router, "RegisterTaskDefinition", request, case).await;
        assert_eq!(
            answered, code,
            "case {case:?}: expected the registration to be refused as {code}, got {answered:?} \
             with {message:?}"
        );
        let arns = listed(&router, family, case).await;
        assert!(
            arns.is_empty(),
            "case {case:?}: expected the family to hold no revision, got {arns:?}"
        );
        let families = listed_families(&router, family, case).await;
        assert!(
            families.is_empty(),
            "case {case:?}: expected the account to hold no such family, got {families:?}"
        );
    }

    // "When you register a task definition for the first time, the revision is 1."
    let first = "the family's first accepted registration";
    let arn = register_accepted(&router, family, 1, first).await;
    assert_eq!(
        listed(&router, family, first).await,
        vec![arn.clone()],
        "case {first:?}: expected the listing to hold that one revision"
    );
    assert_eq!(
        listed_families(&router, family, first).await,
        vec![family.to_string()],
        "case {first:?}: expected the account to hold the family now"
    );

    let (status, body) = describe(&router, &arn).await;
    assert_eq!(
        status, 200,
        "case {first:?}: expected {arn} to resolve, got {status} with {body}"
    );
    assert_eq!(
        body["taskDefinition"]["revision"].as_i64(),
        Some(1),
        "case {first:?}: expected the stored revision to be 1, got {body}"
    );
}
