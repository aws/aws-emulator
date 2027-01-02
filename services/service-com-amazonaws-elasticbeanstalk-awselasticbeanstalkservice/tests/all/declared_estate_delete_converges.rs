// SPDX-License-Identifier: CC0-1.0

//! The teardown a client runs when it takes the Elastic Beanstalk APPLICATION down ITSELF —
//! with its environments force-terminated — and then deletes the stack that declared it.
//!
//! RULE: a stack's deletion of a resource whose owning service is ALREADY removing it
//! converges on that resource's absence. A refusal saying the resource cannot be acted on
//! because its removal is under way is evidence the state the deletion asks for is being
//! reached, so the stack waits it out and concludes the delete, rather than reporting the
//! deletion failed over it. A client's delete waiter stops on `DELETE_COMPLETE` or on the
//! stack being gone, so a stack that concludes with a failed reading over a resource that is
//! in fact disappearing leaves that waiter with nothing to wait for — exactly where a deploy
//! that never settles leaves it.
//!
//! Why this is worth its own suite beside [`crate::declared_estate_teardown_settles`], whose
//! rows are a client that leaves the whole estate to the stack and one that terminates the
//! ENVIRONMENT first: the client here removes the APPLICATION, which takes the environment
//! *and* the versions the stack declared out of band with it, so the stack's delete meets
//! three of its own resources already removed rather than one. That is the teardown the
//! deploy loop's own clients run (`DeleteApplication(TerminateEnvByForce=true)` before
//! `DeleteStack`), and the rows span the one dimension the rule generalises over: HOW FAR
//! that removal has got when the stack's delete reaches the environment — under way, or
//! already finished.
//!
//! The estate, its archive, the terminal-status predicate, the status constants and the
//! settle-poll are the ones [`crate::declared_estate_deploy_settles`],
//! [`crate::declared_estate_settles_on_a_client_poll_cadence`] and
//! [`crate::declared_estate_teardown_settles`] own in this same test binary, so no two suites
//! can disagree about what a declared estate is or about when an operation has concluded.
//!
//! Every wait is a poll for the CONDITION under a generous deadline, never a fixed sleep, and
//! nothing asserts on elapsed time.

use crate::declared_estate_deploy_settles::{
    terminal, CLOUDFORMATION, CLOUDFORMATION_API_VERSION, CREATE_COMPLETE,
};
use crate::declared_estate_settles_on_a_client_poll_cadence::{
    estate_bundle, single_instance_template,
};
use crate::declared_estate_teardown_settles::stack_status_settling;
use crate::deployed_application::solution_stack_of;
use crate::harness::{Emulator, POLL_INTERVAL, STATUS_DEADLINE, TEST_REGION};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The `StackStatus` a delete that took everything down concludes in, and the suffix of every
/// reading that says a delete concluded some other way.
const DELETE_COMPLETE: &str = "DELETE_COMPLETE";
/// See [`DELETE_COMPLETE`].
const FAILED: &str = "_FAILED";

/// How far the client's own removal has got when the stack's delete reaches the environment.
#[derive(Debug, Clone, Copy)]
enum Removal {
    /// Under way: the stack is deleted immediately after the force-terminating delete, so the
    /// environment is still `Terminating` when the stack reaches it.
    UnderWay,
    /// Finished: the client waited until this service no longer held the environment.
    Completed,
}

/// One estate's teardown: the names its records take, and how far the client's own removal had
/// got when it deleted the stack.
struct Teardown {
    case: &'static str,
    slug: &'static str,
    removal: Removal,
}

/// The teardowns the rule is driven over, in the order they are deployed into the one store.
const TEARDOWNS: &[Teardown] = &[
    Teardown {
        case: "a client that deleted the application, force-terminating its environment, \
               immediately before the stack",
        slug: "under-way",
        removal: Removal::UnderWay,
    },
    Teardown {
        case: "a client whose force-terminated environment this service no longer held when it \
               deleted the stack",
        slug: "completed",
        removal: Removal::Completed,
    },
];

/// RULE: every row's stack delete concludes, and leaves the estate gone.
#[tokio::test]
async fn a_declared_estate_delete_converges_on_the_estate_being_gone() {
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
    // The platform the environments run, taken from what this service PUBLISHES rather than
    // from a name written here.
    let solution_stack = solution_stack_of("Node.js");

    for teardown in TEARDOWNS {
        converged(&emulator, teardown, &bucket, &solution_stack).await;
    }
}

/// Deploy one estate, remove the application the way this row's client does, delete the stack
/// and read the rule back off it.
async fn converged(emulator: &Emulator, teardown: &Teardown, bucket: &str, solution_stack: &str) {
    let case = teardown.case;
    let stack = format!("converging-estate-{}", teardown.slug);
    let application = format!("converging-estate-{}-app", teardown.slug);
    let key = format!("converging-estate-{}/bundle.zip", teardown.slug);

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
    // it by, which CloudFormation computed for an estate that pins none.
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

    // The client's OWN removal: the application, with the environment it runs force-terminated
    // along with it.
    let deleted = emulator
        .call(
            "DeleteApplication",
            &[
                ("ApplicationName", application.as_str()),
                ("TerminateEnvByForce", "true"),
            ],
        )
        .await;
    assert_eq!(
        deleted.status, 200,
        "case {case:?}: DeleteApplication(TerminateEnvByForce) must be accepted, got {} with \
         body {}",
        deleted.status, deleted.body
    );
    match teardown.removal {
        // The state this row is about: the environment's removal is under way when the stack's
        // delete reaches it.
        Removal::UnderWay => {
            let status = live_environment_status(emulator, &environment).await;
            assert_eq!(
                status.as_deref(),
                Some(eb::state::STATUS_TERMINATING),
                "case {case:?}: the environment's removal must be under way when the stack is \
                 deleted, got {status:?}"
            );
        }
        // ...or has finished.
        Removal::Completed => {
            wait_until_no_live_environment(emulator, case, &environment).await;
        }
    }

    // The teardown itself reaches a TERMINAL reading — the one a client's delete waiter stops
    // on, which a delete reported as failed is not.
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
        // A deleted stack is no longer resolvable by name, which the poll reports as the empty
        // reading: either that or the status a concluded delete rests in is terminal.
        status.is_empty() || status == DELETE_COMPLETE || status.ends_with(FAILED)
    })
    .await;
    assert!(
        concluded.0.is_empty() || concluded.0 == DELETE_COMPLETE,
        "case {case:?}: the stack's delete must converge on the estate being gone, got {:?} \
         with body {}",
        concluded.0,
        concluded.1
    );

    // ...and the estate it declared is gone from this service: the environment is out of the
    // live set, and the application is no longer among the ones the account holds. That
    // listing is unfiltered, so what is asserted is the RECORD being gone rather than what a
    // read filtered by a name nothing holds answers.
    let live = live_environment_status(emulator, &environment).await;
    assert_eq!(
        live, None,
        "case {case:?}: the environment the stack took down must be out of the live set, got \
         {live:?}"
    );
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

/// The status this service reports for `environment` among the LIVE environments, or `None`
/// where it holds none under that name.
async fn live_environment_status(emulator: &Emulator, environment: &str) -> Option<String> {
    let described = emulator
        .call(
            "DescribeEnvironments",
            &[
                ("EnvironmentNames.member.1", environment),
                ("IncludeDeleted", "false"),
            ],
        )
        .await;
    assert_eq!(
        described.status, 200,
        "DescribeEnvironments({environment:?}) answered {} with body {}",
        described.status, described.body
    );
    described
        .values_at("Environments/member/Status")
        .first()
        .map(|status| (*status).to_string())
}

/// Look again until this service holds no live environment named `environment` — the CONDITION
/// a client that force-terminated one waits on — or until [`STATUS_DEADLINE`] has passed.
async fn wait_until_no_live_environment(emulator: &Emulator, case: &str, environment: &str) {
    let started = std::time::Instant::now();
    loop {
        let status = live_environment_status(emulator, environment).await;
        if status.is_none() {
            return;
        }
        assert!(
            started.elapsed() < STATUS_DEADLINE,
            "case {case:?}: environment {environment:?} was still live, reporting {status:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}
