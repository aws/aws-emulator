// SPDX-License-Identifier: CC0-1.0

//! The deploy loop in which the CLIENT builds the application version and a
//! CloudFormation stack declares only the identities and the environment that deploys it.
//!
//! RULE: the reads of a declared Elastic Beanstalk estate reach a TERMINAL value whatever
//! processing state the release the environment is pinned to was in when the stack launched
//! it — the version's own `ApplicationVersionStatus` settles on the terminal status its
//! source bundle earned (`Processed`, `Failed`, or the `Unprocessed` of a version nothing
//! was asked to validate), the stack reaches a terminal `StackStatus`, and
//! `DescribeEnvironmentHealth(AttributeNames=["All"])` settles on `Status` = `Ready` with a
//! `HealthStatus` out of the running part of the enhanced-health vocabulary, with
//! `DescribeEnvironments` reporting that release on the one environment the stack launched.
//! So the deploy loop terminates for the client that uploads its bundle and creates the
//! version ITSELF and leaves only the launch to a stack — the release is already there when
//! the environment is declared, and its pre-processing is still in flight at that moment.
//!
//! Why this is worth its own suite beside [`crate::declared_estate_deploy_settles`] and the
//! suites around it, which drive the same loop over estates whose `AppVersion` resource the
//! STACK creates: a version CloudFormation builds is never asked to pre-process its bundle,
//! so every one of those estates launches its environment on an `Unprocessed` release and
//! none of them can tell whether a launch that CONSUMES a `VersionLabel` still settles when
//! that label belongs to a version whose pre-processing is running, or has failed. The rows
//! here are exactly that state, which is what the version state machine and the
//! environment-launch path have to agree about.
//!
//! The estate's services — CloudFormation making the calls, Amazon S3 holding the bundle,
//! IAM holding the identities, and this service launching the environment — are all mounted
//! on ONE engine ([`Emulator::with_every_service_and_orchestration`]), the assembled
//! emulator's own arrangement. The archive entries, the CloudFormation front door, the
//! terminal-status predicate and the running-health vocabulary are the ones
//! [`crate::declared_estate_deploy_settles`] owns in this same test binary, and the version
//! poll is the shared one, so no two suites can disagree about what a declared estate is,
//! about when a create has concluded, or about how a version's status is read.
//!
//! Every wait is a poll for the CONDITION under a generous deadline, never a fixed sleep,
//! and nothing asserts on elapsed time: how long each step takes is per-run, and that each
//! read reaches a terminal value is the requirement.

use serde_json::json;

use crate::application_version_processing::zip_of;
use crate::declared_estate_deploy_settles::{
    terminal, BUNDLE_ENTRIES, CLOUDFORMATION, CLOUDFORMATION_API_VERSION, CREATE_COMPLETE,
    RUNNING_HEALTH,
};
use crate::deployed_application::solution_stack_of;
use crate::harness::{wait_for_version_status, Emulator, POLL_INTERVAL, STATUS_DEADLINE, TEST_REGION};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// A configuration file in the `.ebextensions` folder that is not a document: a flow
/// sequence that is never closed, which is what pre-processing FAILS a version on.
const BROKEN_CONFIG: &[u8] = b"option_settings: [\n";

/// A configuration file in that folder that IS a document, so a bundle carrying it passes
/// pre-processing.
const VALID_CONFIG: &[u8] = b"option_settings:\n  - namespace: aws:elasticbeanstalk:application:environment\n    option_name: GREETING\n    value: hello\n";

/// One release the client built for itself, and the state its pre-processing is in when the
/// stack launches an environment on it.
struct Row {
    case: &'static str,
    /// The names this row's own records take, so every row shares one store.
    slug: &'static str,
    /// Whether the create asked for the pre-processing of the bundle
    /// (`CreateApplicationVersion$Process`).
    asks_for_processing: bool,
    /// The bytes uploaded as the version's source bundle.
    bundle: Vec<u8>,
    /// The `ApplicationVersionStatus` the create itself answers with: `Processing` while
    /// there is pre-processing to wait for, and `Unprocessed` when there is none.
    initial_status: &'static str,
    /// The terminal `ApplicationVersionStatus` that bundle earns.
    terminal_status: &'static str,
}

/// The releases the rule is driven over, in the order they are deployed into the one store.
///
/// The rows span what the rule generalises over: whether the version's bundle is
/// pre-processed at all, and — where it is — whether that pre-processing passes or fails.
fn rows() -> Vec<Row> {
    let mut with_a_broken_config = BUNDLE_ENTRIES.to_vec();
    with_a_broken_config.push((".ebextensions/02-broken.config", BROKEN_CONFIG));
    let mut with_a_valid_config = BUNDLE_ENTRIES.to_vec();
    with_a_valid_config.push((".ebextensions/01-options.config", VALID_CONFIG));
    vec![
        Row {
            case: "a release whose pre-processing the client asked for and whose bundle passes it",
            slug: "processed",
            asks_for_processing: true,
            bundle: zip_of(&with_a_valid_config),
            initial_status: eb::state::VERSION_STATUS_PROCESSING,
            terminal_status: eb::state::VERSION_STATUS_PROCESSED,
        },
        Row {
            case: "a release the client asked no pre-processing for",
            slug: "unprocessed",
            asks_for_processing: false,
            bundle: zip_of(BUNDLE_ENTRIES),
            initial_status: eb::state::VERSION_STATUS_UNPROCESSED,
            terminal_status: eb::state::VERSION_STATUS_UNPROCESSED,
        },
        Row {
            case: "a release whose pre-processing fails on a configuration file that is not a \
                   document",
            slug: "failed",
            asks_for_processing: true,
            bundle: zip_of(&with_a_broken_config),
            initial_status: eb::state::VERSION_STATUS_PROCESSING,
            terminal_status: eb::state::VERSION_STATUS_FAILED,
        },
    ]
}

/// The template one row's stack is declared by: the service role, the instance role and its
/// profile, and the single-instance enhanced-health environment that deploys the release the
/// client already created — named by the `ApplicationName` and `VersionLabel` the client used,
/// since those records are the client's own rather than resources of this stack.
fn environment_template(
    application: &str,
    version_label: &str,
    solution_stack: &str,
    environment: &str,
) -> String {
    let service_trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": "elasticbeanstalk.amazonaws.com" },
            "Action": "sts:AssumeRole"
        }]
    });
    let instance_trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": "ec2.amazonaws.com" },
            "Action": "sts:AssumeRole"
        }]
    });
    json!({
        "Resources": {
            "ServiceRole": {
                "Type": "AWS::IAM::Role",
                "Properties": { "AssumeRolePolicyDocument": service_trust }
            },
            "InstanceRole": {
                "Type": "AWS::IAM::Role",
                "Properties": { "AssumeRolePolicyDocument": instance_trust }
            },
            "InstanceProfile": {
                "Type": "AWS::IAM::InstanceProfile",
                "Properties": { "Roles": [{ "Ref": "InstanceRole" }] }
            },
            "Environment": {
                "Type": "AWS::ElasticBeanstalk::Environment",
                "Properties": {
                    "EnvironmentName": environment,
                    "ApplicationName": application,
                    "VersionLabel": version_label,
                    "SolutionStackName": solution_stack,
                    "OptionSettings": [
                        {
                            "Namespace": "aws:elasticbeanstalk:environment",
                            "OptionName": "EnvironmentType",
                            "Value": "SingleInstance"
                        },
                        {
                            "Namespace": "aws:elasticbeanstalk:healthreporting:system",
                            "OptionName": "SystemType",
                            "Value": "enhanced"
                        },
                        {
                            "Namespace": "aws:elasticbeanstalk:environment",
                            "OptionName": "ServiceRole",
                            "Value": { "Ref": "ServiceRole" }
                        },
                        {
                            "Namespace": "aws:autoscaling:launchconfiguration",
                            "OptionName": "IamInstanceProfile",
                            "Value": { "Ref": "InstanceProfile" }
                        }
                    ]
                }
            }
        }
    })
    .to_string()
}

/// RULE: the loop terminates for every release above, into one long-lived store.
#[tokio::test]
async fn a_declared_environment_settles_on_a_release_the_client_built() {
    let emulator = Emulator::with_every_service_and_orchestration();

    // The bucket the client uploads its bundles into is the account's own storage location,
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
    // The platform the environments run, taken from what this service PUBLISHES rather than
    // from a name written here.
    let solution_stack = solution_stack_of("Node.js");

    for row in rows() {
        deployed(&emulator, &row, &bucket, &solution_stack).await;
    }
}

/// Build one row's release, declare the environment that deploys it, and read the whole rule
/// back off the estate.
async fn deployed(emulator: &Emulator, row: &Row, bucket: &str, solution_stack: &str) {
    let case = row.case;
    let application = format!("own-release-{}-app", row.slug);
    let version_label = format!("own-release-{}-v1", row.slug);
    let environment_name = format!("own-release-{}-env", row.slug);
    let stack = format!("own-release-{}", row.slug);
    let key = format!("own-release-{}/bundle.zip", row.slug);

    // The application and the version are the CLIENT's own records: the stack declares
    // neither, and the environment it declares names both.
    let created_application = emulator
        .call(
            "CreateApplication",
            &[("ApplicationName", application.as_str())],
        )
        .await;
    assert_eq!(
        created_application.status, 200,
        "case {case:?}: CreateApplication answered {} with body {}",
        created_application.status, created_application.body
    );
    let stored = emulator
        .s3("PUT", &format!("/{bucket}/{key}"), &row.bundle)
        .await;
    assert_eq!(
        stored, 200,
        "case {case:?}: expected 200 from PutObject at {key}, got {stored}"
    );
    let mut parameters = vec![
        ("ApplicationName", application.as_str()),
        ("VersionLabel", version_label.as_str()),
        ("SourceBundle.S3Bucket", bucket),
        ("SourceBundle.S3Key", key.as_str()),
    ];
    if row.asks_for_processing {
        parameters.push(("Process", "true"));
    }
    let created_version = emulator.call("CreateApplicationVersion", &parameters).await;
    assert_eq!(
        created_version.status, 200,
        "case {case:?}: CreateApplicationVersion answered {} with body {}",
        created_version.status, created_version.body
    );
    // What the create itself answers: the release is in the status its own pre-processing
    // leaves it in, which is the state the stack below launches an environment on.
    let initial = eb::state::version_status_on_the_wire(row.initial_status);
    assert_eq!(
        created_version.value("ApplicationVersion/Status"),
        Some(initial.as_str()),
        "case {case:?}: expected the create to report {initial}, got body {}",
        created_version.body
    );

    let body = environment_template(
        &application,
        &version_label,
        solution_stack,
        &environment_name,
    );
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

    // The stack reaches a TERMINAL status — the reading a client's waiter is waiting for.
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
                &[("StackName", stack.as_str())],
            )
            .await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: DescribeStacks must answer 200, got {} with body {}",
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
        "case {case:?}: the stack must reach a terminal {CREATE_COMPLETE}, got {reported:?} \
         with {described}"
    );

    // The release itself reaches the terminal status its bundle earned, read through this
    // service's own reader.
    let settled = wait_for_version_status(
        emulator,
        case,
        &application,
        &version_label,
        row.terminal_status,
    )
    .await;
    assert_eq!(
        settled.values_at("ApplicationVersions/member/VersionLabel"),
        vec![version_label.as_str()],
        "case {case:?}: the read must report exactly the release asked about, got body {}",
        settled.body
    );

    // And the environment the stack declared deploys it: exactly one environment of that
    // application, reporting that release, read off the LIVE set.
    let environments = emulator
        .call(
            "DescribeEnvironments",
            &[
                ("ApplicationName", application.as_str()),
                ("IncludeDeleted", "false"),
            ],
        )
        .await;
    assert_eq!(
        environments.status, 200,
        "case {case:?}: DescribeEnvironments answered {} with body {}",
        environments.status, environments.body
    );
    assert_eq!(
        environments.values_at("Environments/member/EnvironmentName"),
        vec![environment_name.as_str()],
        "case {case:?}: the application must run exactly the environment the stack declared, \
         got body {}",
        environments.body
    );
    assert_eq!(
        environments.values_at("Environments/member/VersionLabel"),
        vec![version_label.as_str()],
        "case {case:?}: the environment must report the release it deploys, got body {}",
        environments.body
    );

    // The reading the deploy loop ends on.
    let started = std::time::Instant::now();
    let mut health = String::new();
    let mut settled_health = false;
    while started.elapsed() < STATUS_DEADLINE {
        let answered = emulator
            .call(
                "DescribeEnvironmentHealth",
                &[
                    ("EnvironmentName", environment_name.as_str()),
                    ("AttributeNames.member.1", "All"),
                ],
            )
            .await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: DescribeEnvironmentHealth must answer 200, got {} with body {}",
            answered.status, answered.body
        );
        let status_of = answered.value("Status").unwrap_or_default().to_string();
        let health_of = answered.value("HealthStatus").unwrap_or_default().to_string();
        health = answered.body;
        if status_of == eb::state::STATUS_READY && RUNNING_HEALTH.contains(&health_of.as_str()) {
            settled_health = true;
            break;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    assert!(
        settled_health,
        "case {case:?}: the environment must report {:?} with a health status in \
         {RUNNING_HEALTH:?}, got body {health}",
        eb::state::STATUS_READY
    );
}
