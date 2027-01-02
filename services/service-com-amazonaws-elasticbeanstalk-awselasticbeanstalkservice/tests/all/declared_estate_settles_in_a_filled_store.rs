// SPDX-License-Identifier: CC0-1.0

//! The deploy loop a client runs through CloudFormation, driven into a store that is
//! ALREADY CARRYING other declared estates.
//!
//! RULE: a declared Elastic Beanstalk estate reaches a TERMINAL reading — the stack's
//! `StackStatus` settles, the version the stack built from the source bundle is the one
//! `DescribeApplicationVersions` lists, `DescribeEnvironments` reports exactly that one
//! environment carrying that `VersionLabel`, and
//! `DescribeEnvironmentHealth(AttributeNames=["All"])` settles on `Status` = `Ready` with a
//! `HealthStatus` out of the running part of the enhanced-health vocabulary — and that is a
//! property of the create that was accepted and of the clock that owes it, NOT of how many
//! estates the account is already running beside it.
//!
//! ## What this suite adds
//!
//! The loop itself is pinned over a table of estate shapes by
//! [`crate::declared_estate_deploy_settles`], over a table of client reading cadences by
//! [`crate::declared_estate_settles_on_a_client_poll_cadence`], and for a client that never
//! reads the stack by [`crate::unread_stack_progress`] — every one of them over a store
//! holding the estates of that suite alone. The dimension none of them varies is HOW MUCH
//! the account already holds when the deploy happens, which is the dimension
//! [`crate::lifecycle_settles_in_a_filled_store`] drives for a launch a client makes
//! DIRECTLY and nobody drives for a launch a client DECLARES.
//!
//! The two are different walks: a declared estate is created by CloudFormation reading the
//! template's references, calling the owning services in order and then holding the stack's
//! create open until this service reports the environment ready, and every one of those
//! steps meets whatever the account already holds. A walk that recounted a span per record,
//! resolved a reference against the wrong one of many same-shaped resources, or held a
//! stack open on a readiness question it could no longer place would answer all four suites
//! above exactly as they are answered now, and still leave a client that deploys into a busy
//! account waiting for `CREATE_COMPLETE` or for `Ready` for ever — which is the failure this
//! rule is about.
//!
//! The rows span that count: a store holding no other declared estate, one holding a handful
//! and one holding three times as many, every row deployed into the SAME long-lived emulator
//! so each row's store really is the one the rows before it left behind. The estate, the
//! archive, the terminal-status predicate and the settled readings are the ones
//! [`crate::declared_estate_deploy_settles`] and
//! [`crate::declared_estate_settles_on_a_client_poll_cadence`] own in this same test binary,
//! so no second statement of what a declared estate is can drift from them.
//!
//! Four services have to agree for the loop to terminate, and they are mounted on ONE engine
//! here ([`Emulator::with_every_service_and_orchestration`]), the assembled emulator's own
//! arrangement: CloudFormation makes the calls, Amazon S3 holds the source bundles, IAM holds
//! the identities and this service launches the environments and settles them.
//!
//! Every wait is a poll for the CONDITION under a generous deadline, never a fixed sleep, and
//! nothing asserts on elapsed time: how long each step takes is per-run, and that every read
//! reaches a terminal value is the requirement.

use crate::declared_estate_deploy_settles::{
    terminal, CLOUDFORMATION, CLOUDFORMATION_API_VERSION, CREATE_COMPLETE, RUNNING_HEALTH,
};
use crate::declared_estate_settles_on_a_client_poll_cadence::{
    estate_bundle, single_instance_template,
};
use crate::deployed_application::solution_stack_of;
use crate::harness::{Emulator, POLL_INTERVAL, STATUS_DEADLINE, TEST_REGION};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The release a launch that names NO version deploys (`CreateEnvironment$VersionLabel`:
/// "If not specified, Elastic Beanstalk attempts to deploy the sample application"), which
/// is never the label of a version a stack built from an uploaded bundle.
const SAMPLE_APPLICATION: &str = "Sample Application";

/// One row: how many OTHER declared estates the store is already carrying, every one of
/// them settled, when this row's own estate is declared.
struct Row {
    case: &'static str,
    /// The names this row's own records take, so every row shares one store.
    slug: &'static str,
    /// The number of other declared estates the store holds by the time this row's stack is
    /// created.
    already_deployed: usize,
}

/// The rows the rule is driven over, in the order they are deployed. The store only grows,
/// so each row's deploy meets the estates of every row before it as well as its own
/// fillers.
const ROWS: &[Row] = &[
    Row {
        case: "a store holding no other declared estate",
        slug: "none",
        already_deployed: 0,
    },
    Row {
        case: "a store already holding three declared estates",
        slug: "three",
        already_deployed: 3,
    },
    Row {
        case: "a store already holding nine declared estates",
        slug: "nine",
        already_deployed: 9,
    },
];

/// One estate a stack declared, as a client addresses it afterwards.
struct Declared {
    stack: String,
    application: String,
}

/// Upload this estate's source bundle and declare the estate CloudFormation is to build
/// from it, answering as soon as the create is ACCEPTED — the stack's own walk runs on from
/// there.
///
/// Only the application is named by the template, so the environment's name is the physical
/// id CloudFormation computes, which is the shape a client that pins no environment name
/// declares.
async fn declared(
    emulator: &Emulator,
    case: &str,
    slug: &str,
    bucket: &str,
    solution_stack: &str,
) -> Declared {
    let stack = format!("filled-estate-{slug}");
    let application = format!("filled-estate-{slug}-app");
    let key = format!("filled-estate-{slug}/bundle.zip");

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
        "case {case:?}: CreateStack must be accepted for {stack}, got {} with body {}",
        created.status, created.body
    );
    Declared { stack, application }
}

/// Poll the stack until it reports a status a client's waiter STOPS on, and assert it is the
/// one a clean create concludes in.
async fn reached_create_complete(emulator: &Emulator, case: &str, stack: &str) {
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
        assert_eq!(
            answered.status, 200,
            "case {case:?}: DescribeStacks must answer 200 for {stack}, got {} with body {}",
            answered.status, answered.body
        );
        reported = answered.value("StackStatus").unwrap_or_default().to_string();
        described = answered.body;
        if terminal(&reported) {
            break;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    assert_eq!(
        reported, CREATE_COMPLETE,
        "case {case:?}: the stack {stack} must reach a terminal {CREATE_COMPLETE}, got \
         {reported:?} with {described}"
    );
}

/// What the stack NAMED the resource it declared under `logical`, read off its own report.
async fn physical_id(emulator: &Emulator, case: &str, stack: &str, logical: &str) -> String {
    let resources = emulator
        .query_service(
            CLOUDFORMATION,
            CLOUDFORMATION_API_VERSION,
            TEST_REGION,
            "DescribeStackResources",
            &[("StackName", stack)],
        )
        .await;
    assert_eq!(
        resources.status, 200,
        "case {case:?}: DescribeStackResources must answer 200 for {stack}, got {} with body {}",
        resources.status, resources.body
    );
    resources
        .elements_at("StackResources/member")
        .into_iter()
        .find(|resource| resource.value("LogicalResourceId") == Some(logical))
        .and_then(|resource| resource.value("PhysicalResourceId").map(str::to_string))
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the stack {stack} must name its {logical}, got {}",
                resources.body
            )
        })
}

/// Poll the enhanced-health report until the environment settles on the reading the deploy
/// loop ends with, and assert it got there.
async fn settled_on_a_running_health(emulator: &Emulator, case: &str, environment: &str) {
    let started = std::time::Instant::now();
    let mut health = String::new();
    let mut settled = false;
    while started.elapsed() < STATUS_DEADLINE {
        let answered = emulator
            .call(
                "DescribeEnvironmentHealth",
                &[
                    ("EnvironmentName", environment),
                    ("AttributeNames.member.1", "All"),
                ],
            )
            .await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: DescribeEnvironmentHealth must answer 200 for {environment}, got {} \
             with body {}",
            answered.status, answered.body
        );
        let status_of = answered.value("Status").unwrap_or_default().to_string();
        let health_of = answered.value("HealthStatus").unwrap_or_default().to_string();
        health = answered.body;
        if status_of == eb::state::STATUS_READY && RUNNING_HEALTH.contains(&health_of.as_str()) {
            settled = true;
            break;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    assert!(
        settled,
        "case {case:?}: {environment} must report {:?} with a health status in \
         {RUNNING_HEALTH:?}, got body {health}",
        eb::state::STATUS_READY
    );
}

/// The statuses the environments of `application` report, read off the LIVE set.
async fn environment_statuses(
    emulator: &Emulator,
    case: &str,
    application: &str,
) -> (Vec<String>, String) {
    let described = emulator
        .call(
            "DescribeEnvironments",
            &[
                ("ApplicationName", application),
                ("IncludeDeleted", "false"),
            ],
        )
        .await;
    assert_eq!(
        described.status, 200,
        "case {case:?}: DescribeEnvironments must answer 200 for {application}, got {} with \
         body {}",
        described.status, described.body
    );
    (
        described
            .values_at("Environments/member/Status")
            .into_iter()
            .map(str::to_string)
            .collect(),
        described.body,
    )
}

/// RULE: the loop reaches a terminal reading for every row above, into one long-lived store.
#[tokio::test]
async fn a_declared_estate_settles_whatever_the_store_already_holds() {
    let emulator = Emulator::with_every_service_and_orchestration();

    // The bucket a client uploads its bundles into is the account's own storage location,
    // which is what `CreateStorageLocation` reports and stands up.
    let location = emulator.call("CreateStorageLocation", &[]).await;
    assert_eq!(
        location.status, 200,
        "fixture: CreateStorageLocation answered {} with body {}",
        location.status, location.body
    );
    let bucket = location
        .expect("S3Bucket", "the storage location")
        .to_string();
    // The platform every estate runs, taken from what this service PUBLISHES rather than
    // from a name written here: a Node.js stack, the family the uploaded bundle carries an
    // entry point for.
    let solution_stack = solution_stack_of("Node.js");

    // The estates the store is already carrying, topped up to what each row asks for before
    // that row's own deploy.
    let mut filling: Vec<Declared> = Vec::new();

    for row in ROWS {
        let case = row.case;

        // Top the store up. Every create is ACCEPTED first and waited for afterwards, so
        // the spans the clock owes these estates run beside each other rather than one
        // after the next.
        let from = filling.len();
        while filling.len() < row.already_deployed {
            let at = filling.len();
            let slug = format!("filling-{at:02}");
            filling.push(declared(&emulator, case, &slug, &bucket, &solution_stack).await);
        }
        for estate in &filling[from..] {
            reached_create_complete(&emulator, case, &estate.stack).await;
            let environment = physical_id(&emulator, case, &estate.stack, "Environment").await;
            settled_on_a_running_health(&emulator, case, &environment).await;
        }

        // The deploy under test, into that store.
        let estate = declared(&emulator, case, row.slug, &bucket, &solution_stack).await;
        reached_create_complete(&emulator, case, &estate.stack).await;

        let version_label = physical_id(&emulator, case, &estate.stack, "AppVersion").await;
        let environment = physical_id(&emulator, case, &estate.stack, "Environment").await;
        // A name CloudFormation computed itself still has to be a name a client can ADDRESS
        // the environment by: `DescribeEnvironmentHealth$EnvironmentName`'s target fixes
        // `@length min 4 max 40` (smithy_query(query="shape", shape="EnvironmentName")),
        // and the health read below addresses the environment by exactly this name.
        let length = environment.chars().count();
        assert!(
            (4..=40).contains(&length),
            "case {case:?}: expected the computed environment name to be 4..40 characters, got \
             {environment:?} of {length}"
        );

        // Exactly the one version the stack built from the uploaded bundle — never the
        // sample release a launch that names no version deploys.
        let versions = emulator
            .call(
                "DescribeApplicationVersions",
                &[("ApplicationName", estate.application.as_str())],
            )
            .await;
        assert_eq!(
            versions.status, 200,
            "case {case:?}: DescribeApplicationVersions answered {} with body {}",
            versions.status, versions.body
        );
        assert_eq!(
            versions.values_at("ApplicationVersions/member/VersionLabel"),
            vec![version_label.as_str()],
            "case {case:?}: the application must hold exactly the version the stack created, \
             got body {}",
            versions.body
        );
        assert_ne!(
            version_label, SAMPLE_APPLICATION,
            "case {case:?}: the version the stack created must not be the sample release, got \
             body {}",
            versions.body
        );

        // ...and exactly that one environment of that application deploys it, read off the
        // LIVE set rather than off the stack.
        let described = emulator
            .call(
                "DescribeEnvironments",
                &[
                    ("ApplicationName", estate.application.as_str()),
                    ("IncludeDeleted", "false"),
                ],
            )
            .await;
        assert_eq!(
            described.status, 200,
            "case {case:?}: DescribeEnvironments answered {} with body {}",
            described.status, described.body
        );
        assert_eq!(
            described.values_at("Environments/member/EnvironmentName"),
            vec![environment.as_str()],
            "case {case:?}: the application must run exactly the environment the stack created, \
             got body {}",
            described.body
        );
        assert_eq!(
            described.values_at("Environments/member/VersionLabel"),
            vec![version_label.as_str()],
            "case {case:?}: the environment must report the version it deploys, got body {}",
            described.body
        );

        // The reading the deploy loop ends on.
        settled_on_a_running_health(&emulator, case, &environment).await;

        // ...and the release it reports is still the one the stack built once it has
        // settled: the reading a client ends the loop on is about the resource it started
        // the loop on.
        let closing = emulator
            .call(
                "DescribeEnvironments",
                &[
                    ("ApplicationName", estate.application.as_str()),
                    ("IncludeDeleted", "false"),
                ],
            )
            .await;
        assert_eq!(
            closing.status, 200,
            "case {case:?}: the closing DescribeEnvironments answered {} with body {}",
            closing.status, closing.body
        );
        assert_eq!(
            closing.values_at("Environments/member/VersionLabel"),
            vec![version_label.as_str()],
            "case {case:?}: the settled environment must still report the version it deploys, \
             got body {}",
            closing.body
        );

        // Nor did this deploy disturb anything the store was already carrying: every estate
        // the rows before it left behind still runs its one environment.
        for held in &filling {
            let (statuses, body) = environment_statuses(&emulator, case, &held.application).await;
            assert_eq!(
                statuses,
                vec![eb::state::STATUS_READY.to_string()],
                "case {case:?}: {} must still run exactly one environment reporting {:?}, got \
                 body {body}",
                held.application,
                eb::state::STATUS_READY
            );
        }

        // This row's own estate joins the store the next row deploys into.
        filling.push(estate);
    }
}
