// SPDX-License-Identifier: CC0-1.0

//! The ORDER in which `CreateEnvironment` answers the preconditions of a launch,
//! driven end to end over this service's awsQuery surface.
//!
//! RULE under test: the PLATFORM VERSION the request names — by
//! `SolutionStackName`, against the catalog this service publishes, or by
//! `PlatformArn`, against the versions this account and this service hold — is
//! resolved BEFORE the application the environment would be created in, because
//! the request names it on its own. So a launch naming a platform version that
//! does not exist is refused on that member whether or not the account holds the
//! application, and a caller is told which value to correct; the application is
//! what decides the refusal only once the platform resolves.
//! `CreateConfigurationTemplate` and `UpdateEnvironment` resolve the same two
//! members in the same place, so the order is the service's and not this
//! operation's.
//!
//! The rows span what the rule generalises over: WHICH member names the platform
//! (a solution stack name, a platform ARN), HOW the value misses what the service
//! holds (a name nothing publishes, a published name upper-cased, a published
//! platform branch's own name, an ARN naming no platform version), and whether
//! the account holds the application the request names.
//!
//! The second test pins the other half: the application lookup is not dropped —
//! an application this account does not hold is still refused for the
//! application once the platform resolves — and an application created EARLIER in
//! the session is visible to the launch, which is what separates a precondition
//! ORDER from a lookup that cannot see what was created.
//!
//! The sentences are written out HERE rather than imported from the service, so a
//! change to the service's builders that changes the wire wording fails this
//! suite instead of moving with it.

use crate::harness::{wait_for_status, Answer, Emulator, SOLUTION_STACK};
use crate::lifecycle::{account, TEST_REGION};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The application the account DOES hold.
const APPLICATION: &str = "precondition-order-app";
/// An application name the account holds nothing under.
const ABSENT_APPLICATION: &str = "precondition-order-ghost-app";

/// How this service refuses a `SolutionStackName` naming no published solution
/// stack: the name the request carried, in the service's fixed sentence.
fn no_solution_stack(solution_stack_name: &str) -> String {
    format!("No Solution Stack named '{solution_stack_name}' found.")
}

/// How this service refuses a `PlatformArn` naming no platform version.
fn no_platform(platform_arn: &str) -> String {
    format!("No Platform named '{platform_arn}' found.")
}

/// How this service refuses an `ApplicationName` the account holds no
/// application under.
fn no_application(application_name: &str) -> String {
    format!("No Application named '{application_name}' found.")
}

/// Create the application the rows name, as the account.
async fn given_application(emulator: &Emulator, case: &str) {
    let created = emulator
        .call("CreateApplication", &[("ApplicationName", APPLICATION)])
        .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: expected 200 from CreateApplication, got {} and body {}",
        created.status, created.body
    );
}

/// Launch an environment named `environment_name` under `application_name`, with
/// `platform` naming the platform version.
async fn launch(
    emulator: &Emulator,
    application_name: &str,
    environment_name: &str,
    platform: (&str, &str),
) -> Answer {
    emulator
        .call(
            "CreateEnvironment",
            &[
                ("ApplicationName", application_name),
                ("EnvironmentName", environment_name),
                platform,
            ],
        )
        .await
}

/// A platform identifier that names no platform version: which member carries
/// it, the value, and how it misses what the service holds.
struct UnusablePlatform {
    case: String,
    member: &'static str,
    value: String,
}

/// The platform identifiers under test, each a different way of naming no
/// platform version. Every value but the wholly fictional one is DERIVED from
/// the catalog this service publishes, so no row can quietly become a published
/// one.
fn unusable_platforms() -> Vec<UnusablePlatform> {
    let published = eb::state::SOLUTION_STACKS
        .first()
        .expect("the service publishes at least one solution stack");
    let name = published.name();
    vec![
        UnusablePlatform {
            case: "a solution stack name nothing publishes".to_string(),
            member: "SolutionStackName",
            value: "64bit Fictional Linux v0.0.1 running Nothing".to_string(),
        },
        UnusablePlatform {
            case: "a published solution stack name upper-cased".to_string(),
            member: "SolutionStackName",
            value: name.to_uppercase(),
        },
        UnusablePlatform {
            // `ListPlatformBranches` reports a branch as `<runtime> running on
            // <os>`; that is not the name a solution stack is published under.
            case: "the platform branch's name rather than the stack's".to_string(),
            member: "SolutionStackName",
            value: published.branch_name.to_string(),
        },
        UnusablePlatform {
            case: "a published branch at a version the catalogue does not offer".to_string(),
            member: "SolutionStackName",
            value: eb::state::solution_stack_name_of(published.branch_name, "0.0.0"),
        },
        UnusablePlatform {
            case: "a platform ARN naming no platform version".to_string(),
            member: "PlatformArn",
            value: eb::state::platform_arn_of(TEST_REGION, published.branch_name, "0.0.0"),
        },
        UnusablePlatform {
            case: "a platform ARN of a branch nothing publishes".to_string(),
            member: "PlatformArn",
            value: format!(
                "arn:aws:elasticbeanstalk:{TEST_REGION}:{}:platform/Fictional Nothing/1.0.0",
                account()
            ),
        },
    ]
}

/// The refusal `platform` earns, in the member's own wording.
fn expected_refusal(platform: &UnusablePlatform) -> String {
    match platform.member {
        "SolutionStackName" => no_solution_stack(&platform.value),
        _ => no_platform(&platform.value),
    }
}

#[tokio::test]
async fn an_unusable_platform_is_reported_before_the_application() {
    let emulator = Emulator::new();
    given_application(&emulator, "setup").await;

    for (index, platform) in unusable_platforms().iter().enumerate() {
        // The same unusable platform under an application the account HOLDS and
        // under one it does not: the refusal is the platform's either way.
        for (held, application_name) in [(true, APPLICATION), (false, ABSENT_APPLICATION)] {
            let case = format!(
                "{} with an application the account {}",
                platform.case,
                if held { "holds" } else { "does not hold" }
            );
            let environment_name = format!("order-env-{index}-{}", u8::from(held));
            let refused = launch(
                &emulator,
                application_name,
                &environment_name,
                (platform.member, platform.value.as_str()),
            )
            .await;
            assert_eq!(
                refused.status, 400,
                "case {case:?}: expected HTTP 400, got {} and body {}",
                refused.status, refused.body
            );
            assert_eq!(
                refused.error_code(),
                "InvalidParameterValue",
                "case {case:?}: unexpected error code, got body {}",
                refused.body
            );
            let expected = expected_refusal(platform);
            assert_eq!(
                refused.error_message(),
                expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                refused.error_message()
            );
            // The refusal is about the platform alone: it never reports the
            // application as absent.
            assert!(
                !refused.error_message().contains(application_name),
                "case {case:?}: the refusal must name the platform alone, got {:?}",
                refused.error_message()
            );
        }
    }

    // Nothing the refusals named was launched.
    let described = emulator
        .call("DescribeEnvironments", &[("ApplicationName", APPLICATION)])
        .await;
    assert_eq!(
        described.status, 200,
        "case \"nothing launched\": expected 200 from DescribeEnvironments, got {} and body {}",
        described.status, described.body
    );
    assert_eq!(
        described.values_at("Environments/member/EnvironmentName"),
        Vec::<&str>::new(),
        "case \"nothing launched\": a refused launch must record no environment, got body {}",
        described.body
    );
}

#[tokio::test]
async fn an_application_created_earlier_is_what_the_launch_resolves() {
    let case = "an application created earlier in the session";
    let emulator = Emulator::new();
    given_application(&emulator, case).await;

    // The application is visible to a read of its own, so the launch below
    // resolves a record the session really holds.
    let applications = emulator
        .call(
            "DescribeApplications",
            &[("ApplicationNames.member.1", APPLICATION)],
        )
        .await;
    assert_eq!(
        applications.value("Applications/member/ApplicationName"),
        Some(APPLICATION),
        "case {case:?}: the application created earlier must be visible, got body {}",
        applications.body
    );

    // Once the platform resolves, the application is what decides the answer: a
    // name the account holds nothing under is refused for the APPLICATION.
    let refused = launch(
        &emulator,
        ABSENT_APPLICATION,
        "order-env-absent-app",
        ("SolutionStackName", SOLUTION_STACK.as_str()),
    )
    .await;
    assert_eq!(
        refused.status, 400,
        "case {case:?}: expected HTTP 400, got {} and body {}",
        refused.status, refused.body
    );
    let expected = no_application(ABSENT_APPLICATION);
    assert_eq!(
        refused.error_message(),
        expected,
        "case {case:?}: expected {expected:?}, got {:?}",
        refused.error_message()
    );

    // And the launch on the application the session created is served, even
    // after the refusals above: the lookup sees what was created earlier.
    let environment_name = "order-env-created";
    let launched = launch(
        &emulator,
        APPLICATION,
        environment_name,
        ("SolutionStackName", SOLUTION_STACK.as_str()),
    )
    .await;
    assert_eq!(
        launched.status, 200,
        "case {case:?}: expected the launch to be served, got {} and body {}",
        launched.status, launched.body
    );
    assert_eq!(
        launched.value("ApplicationName"),
        Some(APPLICATION),
        "case {case:?}: the launch must report the application it was created in, got body {}",
        launched.body
    );
    wait_for_status(&emulator, case, environment_name, eb::state::STATUS_READY).await;
    let described = emulator
        .call(
            "DescribeEnvironments",
            &[("EnvironmentNames.member.1", environment_name)],
        )
        .await;
    assert_eq!(
        described.value("Environments/member/ApplicationName"),
        Some(APPLICATION),
        "case {case:?}: the environment must be read back under that application, got body {}",
        described.body
    );
}
