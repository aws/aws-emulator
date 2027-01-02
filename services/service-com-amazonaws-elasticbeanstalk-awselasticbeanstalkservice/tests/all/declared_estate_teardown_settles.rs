// SPDX-License-Identifier: CC0-1.0

//! The TEARDOWN a client runs once it is done with the estate it declared through
//! CloudFormation, driven end to end against this service with that service mounted beside it on
//! one engine.
//!
//! RULE: every status a client polls reaches a TERMINAL value — the delete half of the deploy
//! loop as much as the create half. A stack whose resources the owning services accept is
//! deleted to a terminal `StackStatus`, and what it took down is then readable as GONE through
//! THIS service's own API: the environment it launched reports the terminal `Terminated`
//! ("environment is not running") on the read that includes deleted records and is no longer in
//! the live set, and the application it created is no longer described at all. So a client whose
//! waiter has no signal other than the status its read reports always returns, at the end of the
//! loop as much as at its start.
//!
//! Why this is worth its own suite beside [`crate::declared_estate_deploy_settles`], which
//! drives the CREATE half over a wider estate table: nothing there deletes anything, so the
//! delete-side stabilisation — CloudFormation holding its operation open until this service no
//! longer holds the environment, and this service carrying a termination the clock owes to
//! `Terminated` — is not a row of that table. A deploy loop that comes up and cannot be taken
//! down leaves a client exactly where a deploy that never settles does: polling a status that
//! does not move.
//!
//! The rows span what the rule generalises over: whether the resources the stack deletes are
//! STILL THERE when the delete reaches them. A client that terminated the environment itself
//! first has the stack delete a resource that is already on its way out, which is the state a
//! teardown meets in an account where something else tore part of the estate down; a client that
//! leaves it to the stack has it delete a live one. Both estates are deployed into the SAME
//! long-lived emulator, so each meets the records the one before it left behind.
//!
//! The template, the archive, the terminal-status predicate and the status constants are the
//! ones [`crate::declared_estate_deploy_settles`] and
//! [`crate::declared_estate_settles_on_a_client_poll_cadence`] own in this same test binary, so
//! no two suites can disagree about what a declared estate is or about when an operation has
//! concluded.
//!
//! Every wait is a poll for the CONDITION under a generous deadline, never a fixed sleep, and
//! nothing asserts on elapsed time: how long each step takes is per-run, and that each read
//! reaches a terminal value is the requirement.

use crate::declared_estate_deploy_settles::{
    terminal, CLOUDFORMATION, CLOUDFORMATION_API_VERSION, CREATE_COMPLETE,
};
use crate::declared_estate_settles_on_a_client_poll_cadence::{
    estate_bundle, single_instance_template,
};
use crate::deployed_application::solution_stack_of;
use crate::harness::{Emulator, POLL_INTERVAL, STATUS_DEADLINE, TEST_REGION};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The `StackStatus` a delete that took everything down concludes in.
const DELETE_COMPLETE: &str = "DELETE_COMPLETE";

/// One estate's teardown: the names its records take, and whether the client terminates the
/// environment ITSELF before it deletes the stack.
struct Teardown {
    case: &'static str,
    slug: &'static str,
    terminates_it_first: bool,
}

/// The teardowns the rule is driven over, in the order they are deployed into the one store.
const TEARDOWNS: &[Teardown] = &[
    Teardown {
        case: "a client that leaves the whole estate to the stack's own delete",
        slug: "whole",
        terminates_it_first: false,
    },
    Teardown {
        case: "a client that terminated the environment itself before deleting the stack",
        slug: "part",
        terminates_it_first: true,
    },
];

/// RULE: the teardown reaches a terminal reading, and what it took down reads back as gone.
#[tokio::test]
async fn a_declared_estate_is_torn_down_to_a_terminal_reading() {
    let emulator = Emulator::with_every_service_and_orchestration();

    // The bucket a client uploads its bundle into is the account's own storage location, which
    // is what `CreateStorageLocation` reports and stands up.
    let location = emulator.call("CreateStorageLocation", &[]).await;
    assert_eq!(
        location.status, 200,
        "fixture: CreateStorageLocation answered {} with body {}",
        location.status, location.body
    );
    let bucket = location
        .expect("S3Bucket", "the storage location")
        .to_string();
    // The platform the environments run, taken from what this service PUBLISHES rather than from
    // a name written here.
    let solution_stack = solution_stack_of("Node.js");

    for teardown in TEARDOWNS {
        torn_down(&emulator, teardown, &bucket, &solution_stack).await;
    }
}

/// Deploy one estate, tear it down the way this row's client does, and read the rule back off it.
async fn torn_down(emulator: &Emulator, teardown: &Teardown, bucket: &str, solution_stack: &str) {
    let case = teardown.case;
    let stack = format!("teardown-estate-{}", teardown.slug);
    let application = format!("teardown-estate-{}-app", teardown.slug);
    let key = format!("teardown-estate-{}/bundle.zip", teardown.slug);

    let stored = emulator
        .s3("PUT", &format!("/{bucket}/{key}"), &estate_bundle())
        .await;
    assert_eq!(
        stored, 200,
        "case {case:?}: expected 200 from PutObject at {key}, got {stored}"
    );

    let body = single_instance_template(bucket, &key, solution_stack, &application);
    let created = emulator
        .query_service(
            CLOUDFORMATION,
            CLOUDFORMATION_API_VERSION,
            TEST_REGION,
            "CreateStack",
            &[
                ("StackName", stack.as_str()),
                ("TemplateBody", body.as_str()),
                ("Capabilities.member.1", "CAPABILITY_IAM"),
            ],
        )
        .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: CreateStack must be accepted, got {} with body {}",
        created.status, created.body
    );
    let reported = stack_status_settling(emulator, case, &stack, terminal).await;
    assert_eq!(
        reported.0, CREATE_COMPLETE,
        "case {case:?}: the stack must reach a terminal {CREATE_COMPLETE} before it is torn \
         down, got {:?} with body {}",
        reported.0, reported.1
    );

    // The environment the stack launched, read off its own report: the name a client addresses
    // it by, whether the template stated one or CloudFormation computed it.
    let resources = emulator
        .query_service(
            CLOUDFORMATION,
            CLOUDFORMATION_API_VERSION,
            TEST_REGION,
            "DescribeStackResources",
            &[("StackName", stack.as_str())],
        )
        .await;
    let environment = resources
        .elements_at("StackResources/member")
        .into_iter()
        .find(|resource| resource.value("LogicalResourceId") == Some("Environment"))
        .and_then(|resource| resource.value("PhysicalResourceId").map(str::to_string))
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the stack must name its environment, got {}",
                resources.body
            )
        });

    // The row's own client: one that takes the environment down itself first, and one that
    // leaves every resource to the stack.
    if teardown.terminates_it_first {
        let terminated = emulator
            .call(
                "TerminateEnvironment",
                &[("EnvironmentName", environment.as_str())],
            )
            .await;
        assert_eq!(
            terminated.status, 200,
            "case {case:?}: TerminateEnvironment must be accepted, got {} with body {}",
            terminated.status, terminated.body
        );
    }

    // The teardown itself reaches a TERMINAL status — the reading a client's delete waiter is
    // waiting for.
    let deleted = emulator
        .query_service(
            CLOUDFORMATION,
            CLOUDFORMATION_API_VERSION,
            TEST_REGION,
            "DeleteStack",
            &[("StackName", stack.as_str())],
        )
        .await;
    assert_eq!(
        deleted.status, 200,
        "case {case:?}: DeleteStack must be accepted, got {} with body {}",
        deleted.status, deleted.body
    );
    let concluded = stack_status_settling(emulator, case, &stack, |status| {
        // A deleted stack is no longer resolvable by name, which the poll below reports as the
        // empty reading: either that or the status a concluded delete rests in is terminal.
        status.is_empty() || status == DELETE_COMPLETE || status.ends_with("_FAILED")
    })
    .await;
    assert!(
        concluded.0.is_empty() || concluded.0 == DELETE_COMPLETE,
        "case {case:?}: the deleted stack must reach a terminal reading, got {:?} with body {}",
        concluded.0,
        concluded.1
    );

    // ...and what it took down reads back as GONE through this service's own API: the
    // environment reports the terminal status of one that "is not running" on the read that
    // includes deleted records, and is out of the live set.
    let including_deleted = emulator
        .call(
            "DescribeEnvironments",
            &[
                ("EnvironmentNames.member.1", environment.as_str()),
                ("IncludeDeleted", "true"),
            ],
        )
        .await;
    assert_eq!(
        including_deleted.status, 200,
        "case {case:?}: DescribeEnvironments answered {} with body {}",
        including_deleted.status, including_deleted.body
    );
    assert_eq!(
        including_deleted.values_at("Environments/member/Status"),
        vec![eb::state::STATUS_TERMINATED],
        "case {case:?}: the environment the stack took down must report the terminal status of \
         one that is not running, got body {}",
        including_deleted.body
    );
    let live = emulator
        .call(
            "DescribeEnvironments",
            &[
                ("EnvironmentNames.member.1", environment.as_str()),
                ("IncludeDeleted", "false"),
            ],
        )
        .await;
    assert!(
        live.values_at("Environments/member/EnvironmentName").is_empty(),
        "case {case:?}: the environment the stack took down must be out of the live set, got \
         body {}",
        live.body
    );

    // ...and so is the application it created: it is no longer among the applications the
    // account holds. The listing is unfiltered, so what is asserted is the RECORD being gone
    // rather than what a read filtered by a name nothing holds answers.
    let applications = emulator.call("DescribeApplications", &[]).await;
    assert_eq!(
        applications.status, 200,
        "case {case:?}: DescribeApplications answered {} with body {}",
        applications.status, applications.body
    );
    assert!(
        !applications
            .values_at("Applications/member/ApplicationName")
            .contains(&application.as_str()),
        "case {case:?}: the application the stack created must be gone, got body {}",
        applications.body
    );
}

/// Look again at `stack` until `settled` accepts the status it reports — or until
/// [`STATUS_DEADLINE`] has passed — and answer that status beside the body that reported it.
///
/// The CONDITION is what is waited for, never a span. A stack a delete has taken down resolves to
/// nothing at all, which is reported here as the EMPTY status rather than as a refusal, so one
/// poll serves both halves of the loop.
///
/// `pub(crate)` so [`crate::declared_estate_delete_converges`], which tears an estate down after
/// the client removed part of it ITSELF, waits on the same reading: a second copy of this poll
/// would be a second answer to "has the operation concluded".
pub(crate) async fn stack_status_settling(
    emulator: &Emulator,
    case: &str,
    stack: &str,
    settled: impl Fn(&str) -> bool,
) -> (String, String) {
    let started = std::time::Instant::now();
    let mut reported = String::new();
    let mut described = String::new();
    while started.elapsed() < STATUS_DEADLINE {
        let answered = emulator
            .query_service(
                CLOUDFORMATION,
                CLOUDFORMATION_API_VERSION,
                TEST_REGION,
                "DescribeStacks",
                &[("StackName", stack)],
            )
            .await;
        reported = answered.value("StackStatus").unwrap_or_default().to_string();
        described = format!("HTTP {} with {}", answered.status, answered.body);
        if settled(&reported) {
            break;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    assert!(
        settled(&reported),
        "case {case:?}: the stack {stack:?} reached no terminal reading, last read {described}"
    );
    (reported, described)
}
