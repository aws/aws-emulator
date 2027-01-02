// SPDX-License-Identifier: CC0-1.0

//! What a registration that turns FAULT INJECTION on leaves behind, and what one Amazon ECS
//! will not register at all.
//!
//! The rules under test, read back through BOTH projections of the stored revision
//! (`RegisterTaskDefinition` and `DescribeTaskDefinition`), so a member rendered off the
//! request rather than off the record shows up as a difference between them:
//!
//! 1. `TaskDefinition$enableFaultInjection` "Enables fault injection and allows for fault
//!    injection requests to be accepted from the task's containers. The default value is
//!    `false`" — those requests reach a container over the network stack its task is attached
//!    to, so the feature is served only for the two modes that use the EC2 network stack (the
//!    `networkMode` doc: "The `host` and `awsvpc` network modes offer the highest networking
//!    performance for containers because they use the EC2 network stack instead of the
//!    virtualized network stack provided by the `bridge` mode"). A registration that turns it
//!    on under any other mode is refused with the modelled `ClientException`, and stores
//!    nothing.
//! 2. `TaskDefinition$requiresAttributes` ("The container instance attributes required by your
//!    task") carries the container-agent capability that SERVES those requests for a revision
//!    that enables them, while a revision that leaves the feature off carries none of the kind
//!    — both beside the API version the container-create call for a task's containers is made
//!    at, which every revision a container instance can run requires whatever it declares.
//! 3. `TaskDefinition$compatibilities` ("Amazon ECS validates the task definition parameters
//!    with those supported by the launch type") reports the capacity Amazon ECS provisions and
//!    operates for a cluster for a revision whose task runs on that same EC2 network stack, so
//!    an `awsvpc` or `host` revision reports `MANAGED_INSTANCES` and a `bridge`, `none` or
//!    default-mode revision does not. Turning fault injection on moves nothing about the
//!    launch types: the two rows of each mode report the same list.
//!
//! The rows span what the rules generalise over: every member of the `NetworkMode` enum
//! (`smithy_query(query="shape", shape="com.amazonaws.ecs#NetworkMode")` -> `bridge`, `host`,
//! `awsvpc`, `none`) plus the registration that declares no mode at all (the documented
//! default, "If no network mode is specified, the default is `bridge`"), each with fault
//! injection turned ON, turned OFF explicitly and left out of the request.
//!
//! Every case goes through the shared wire harness in [`crate::ecs_wire`], the same front door
//! a client uses, so nothing reaches into the state struct.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{list, ok, refusal, service};
use crate::task_lifecycle::container;

/// A public image every container here starts from, which needs no principal to pull.
const IMAGE: &str = "public.ecr.aws/docker/library/nginx:latest";

/// The container-agent capability that serves fault-injection requests, as the agent
/// publishes it.
const FAULT_INJECTION: &str = "ecs.capability.fault-injection";

/// The API floor a task attached to the EC2 network stack needs.
const DOCKER_1_18: &str = "com.amazonaws.ecs.capability.docker-remote-api.1.18";

/// The API version the container-create call for a task's containers is made at, which every
/// revision a container instance can run requires — as these registrations, pinning no launch
/// type, all are.
const DOCKER_1_21: &str = "com.amazonaws.ecs.capability.docker-remote-api.1.21";

/// The agent capability that attaches a task its OWN elastic network interface.
const TASK_ENI: &str = "ecs.capability.task-eni";

/// The launch type the capacity Amazon ECS provisions and operates for a cluster is reported
/// as.
const MANAGED_INSTANCES: &str = "MANAGED_INSTANCES";

/// The whole sentence a registration that enables fault injection under a mode Amazon ECS does
/// not serve it on is refused with: fixed text naming the two modes it IS served on.
const UNSUPPORTED_MODE: &str =
    "Only AWSVPC and HOST Network Modes are supported for enabling Fault Injection.";

/// One row: the network mode the registration declares, whether Amazon ECS serves fault
/// injection on it, and what a revision registered in that mode reports.
struct Row {
    case: &'static str,
    /// The `networkMode` the registration declares, or `None` for the documented default.
    network_mode: Option<&'static str>,
    /// Whether a registration in this mode may turn fault injection ON.
    serves_fault_injection: bool,
    /// The capability names a revision in this mode requires BESIDE the fault-injection ones,
    /// in order —
    /// the ones a revision of this mode needs whether or not the feature is on:
    /// the attributes the network stack its containers are created on asks for, and nothing
    /// at all where that stack asks for none.
    required: &'static [&'static str],
    /// The launch types a revision in this mode reports, in order.
    compatibilities: &'static [&'static str],
}

const ROWS: &[Row] = &[
    Row {
        case: "the documented default network mode",
        network_mode: None,
        serves_fault_injection: false,
        required: &[],
        compatibilities: &["EXTERNAL", "EC2"],
    },
    Row {
        case: "bridge",
        network_mode: Some("bridge"),
        serves_fault_injection: false,
        required: &[],
        compatibilities: &["EXTERNAL", "EC2"],
    },
    Row {
        case: "none",
        network_mode: Some("none"),
        serves_fault_injection: false,
        required: &[],
        compatibilities: &["EXTERNAL", "EC2"],
    },
    Row {
        case: "host",
        network_mode: Some("host"),
        serves_fault_injection: true,
        required: &[DOCKER_1_18],
        compatibilities: &["EXTERNAL", "EC2", MANAGED_INSTANCES],
    },
    Row {
        case: "awsvpc",
        network_mode: Some("awsvpc"),
        serves_fault_injection: true,
        required: &[DOCKER_1_18, TASK_ENI],
        compatibilities: &["EC2", MANAGED_INSTANCES],
    },
];

/// What one registration asks for: the mode of its row, and the `enableFaultInjection` member
/// as this column states it.
fn request(row: &Row, family: &str, fault_injection: Option<bool>) -> Value {
    let mut request = json!({
        "family": family,
        "containerDefinitions": [container("app", IMAGE)],
    });
    if let Some(mode) = row.network_mode {
        request["networkMode"] = json!(mode);
    }
    if let Some(enabled) = fault_injection {
        request["enableFaultInjection"] = json!(enabled);
    }
    request
}

/// Register `request` under `family` and read the revision back, answering both projections of
/// the one stored revision.
async fn register_and_read(
    router: &MultiServiceRouter,
    family: &str,
    request: Value,
    case: &str,
) -> Vec<(&'static str, Value)> {
    let registered = ok(router, "RegisterTaskDefinition", request, case).await;
    let described = ok(
        router,
        "DescribeTaskDefinition",
        json!({ "taskDefinition": family }),
        case,
    )
    .await;
    vec![
        (
            "RegisterTaskDefinition",
            registered["taskDefinition"].clone(),
        ),
        ("DescribeTaskDefinition", described["taskDefinition"].clone()),
    ]
}

/// The `name` of every attribute a projection's `requiresAttributes` carries, in order.
fn required_attributes(definition: &Value, case: &str) -> Vec<String> {
    list(definition, "requiresAttributes", case)
        .iter()
        .map(|attribute| {
            attribute["name"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: expected a named attribute, {attribute}"))
                .to_string()
        })
        .collect()
}

/// The launch types a projection reports, in order.
fn compatibilities(definition: &Value, case: &str) -> Vec<String> {
    list(definition, "compatibilities", case)
        .iter()
        .map(|value| {
            value
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: expected a launch type, got {value}"))
                .to_string()
        })
        .collect()
}

/// RULE 2 and RULE 3: a revision that enables fault injection requires the capability that
/// serves it, one that leaves the feature off requires none of the kind, and the launch types
/// either reports are the same — the ones its own network mode supports.
#[tokio::test]
async fn the_fault_injection_capability_follows_the_member_the_registration_set() {
    let router = service();

    for (index, row) in ROWS.iter().enumerate() {
        if !row.serves_fault_injection {
            continue;
        }
        // The three columns: the feature turned ON, turned OFF explicitly, and left out of the
        // request ("The default value is `false`").
        let columns: [(&str, &str, Option<bool>, bool); 3] = [
            ("set", "on", Some(true), true),
            (
                "set to the documented default",
                "off",
                Some(false),
                false,
            ),
            ("left out of the request", "absent", None, false),
        ];
        for (column, suffix, member, expect_capability) in columns {
            let case = &format!("{} with enableFaultInjection {column}", row.case);
            let family = format!("faultinj{index}{suffix}");
            // The version the revision's containers are created at comes first, whatever
            // else the revision declares.
            let mut expected: Vec<&str> = vec![DOCKER_1_21];
            if expect_capability {
                // The capability the agent publishes for serving that endpoint comes next.
                expected.push(FAULT_INJECTION);
            }
            // One attribute per capability, at the position the first feature that needed it
            // put it: the mode a task's containers are created with asks
            // only for its own network stack's capabilities beside the feature's own.
            for name in row.required {
                if !expected.contains(name) {
                    expected.push(name);
                }
            }

            for (source, definition) in
                register_and_read(&router, &family, request(row, &family, member), case).await
            {
                let actual = required_attributes(&definition, case);
                assert_eq!(
                    actual, expected,
                    "case {case:?}: {source} expected requiresAttributes {expected:?}, got \
                     {actual:?} in {definition}"
                );
                let reported = compatibilities(&definition, case);
                assert_eq!(
                    reported, row.compatibilities,
                    "case {case:?}: {source} expected compatibilities {:?}, got {reported:?} in \
                     {definition}",
                    row.compatibilities
                );
                // The feature reads back exactly as the registration set it: `false` is a
                // value a request stated, and a request that stated none surfaces none.
                assert_eq!(
                    definition["enableFaultInjection"].as_bool(),
                    member,
                    "case {case:?}: {source} expected enableFaultInjection {member:?}, got \
                     {definition}"
                );
            }
        }
    }
}

/// RULE 1: a registration that turns fault injection on under a mode Amazon ECS does not serve
/// it on is refused with the modelled `ClientException` and stores nothing, while the same mode
/// registers fine with the feature off — so the refusal is about the member and not the mode.
#[tokio::test]
async fn a_mode_that_does_not_serve_fault_injection_refuses_to_enable_it() {
    let router = service();

    for (index, row) in ROWS.iter().enumerate() {
        if row.serves_fault_injection {
            continue;
        }
        let case = &format!("{} with fault injection enabled", row.case);
        let family = format!("faultinjrefused{index}");
        let (code, message) = refusal(
            &router,
            "RegisterTaskDefinition",
            request(row, &family, Some(true)),
            case,
        )
        .await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            ("ClientException", UNSUPPORTED_MODE),
            "case {case:?}: expected the modelled refusal naming the modes the feature is \
             served on, got {code:?} with {message:?}"
        );

        // The refused registration stored nothing: the family's counter never moved, so the
        // first registration Amazon ECS accepts under it is revision 1 — and it reports the
        // launch types and capabilities of its own mode, fault injection aside.
        let case = &format!("{} with fault injection off", row.case);
        for (source, definition) in
            register_and_read(&router, &family, request(row, &family, Some(false)), case).await
        {
            assert_eq!(
                definition["revision"].as_i64(),
                Some(1),
                "case {case:?}: {source} expected the refused registration to consume no \
                 revision, got {definition}"
            );
            let actual = required_attributes(&definition, case);
            let mut expected: Vec<&str> = vec![DOCKER_1_21];
            expected.extend_from_slice(row.required);
            assert_eq!(
                actual, expected,
                "case {case:?}: {source} expected requiresAttributes {expected:?}, got \
                 {actual:?} in {definition}"
            );
            let reported = compatibilities(&definition, case);
            assert_eq!(
                reported, row.compatibilities,
                "case {case:?}: {source} expected compatibilities {:?}, got {reported:?} in \
                 {definition}",
                row.compatibilities
            );
        }
    }
}
