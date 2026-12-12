// SPDX-License-Identifier: CC0-1.0

//! The pair an environment publishes to be reached at, held across the calls that
//! CHANGE that environment.
//!
//! RULE under test: the two values an operation publishes for a client to reach an
//! environment are the NAME it holds and the ADDRESS of what answers behind it, and
//! a call that changes the environment moves neither except through the resources
//! it replaces.
//! `EnvironmentDescription$CNAME` ("the URL to the CNAME for this environment",
//! target `DNSCname`, from `smithy_query(query="operation",
//! operation="DescribeEnvironments")`) is the DNS NAME the environment's CNAME
//! prefix holds — the environment's published identity, which only a call that
//! moves the name itself may move — while `EndpointURL` ("for load-balanced,
//! autoscaling environments, the URL to the LoadBalancer. For single-instance
//! environments, the IP address of the instance") names what ANSWERS behind it: the
//! load balancer in front of the environment or the instance running the
//! application, which a call that "deletes and recreates all of the Amazon Web
//! Services resources" replaces and every other call leaves where it is — the same
//! move the inventory the environment's own read reports makes.
//!
//! Why it is worth asserting over a LIFETIME rather than at a launch: a client
//! writes the published name into a health probe or a smoke test once and keeps
//! it, and re-reads it after every change it makes. A name that is re-minted by
//! an unrelated update invalidates everything pointing at it, and one that stops
//! being answered points a client at nothing.
//!
//! The rows span what the rule generalises over: WHICH call changes the environment
//! (a description update, a configuration-option update, an application-server
//! restart and a rebuild) and whether that call replaces the resources behind the
//! address, crossed with what the environment is MADE of — behind a load balancer,
//! or a single instance with no load balancer in front of it.
//!
//! What this suite does NOT repeat: the published pair's form at a LAUNCH, and the
//! dial of a published address, which are `published_host_identities.rs`'s and
//! `published_environment_name.rs`'s subjects — and the two readings this suite
//! needs of them, the load balancer an environment holds and the FORM each member
//! publishes, are that suite's `load_balancer_of` and `assert_endpoint_form` rather
//! than a second copy here. The HTTP harness (the router, the form encoder and the
//! XML element reader) is the one `lifecycle.rs` owns in this same test binary.

use crate::environment_info::SINGLE_INSTANCE;
use crate::harness::{wait_for_status, Answer, Emulator, SOLUTION_STACK};
use crate::lifecycle::{assert_published_cname, TEST_REGION};
use crate::published_host_identities::{assert_endpoint_form, load_balancer_of};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The application every environment below is launched under.
const APPLICATION: &str = "published-pair-app";

/// `aws:autoscaling:asg` / `MinSize` — "the minimum number of instances you want
/// in your Auto Scaling group" — as the option an update changes.
const MIN_SIZE_2: &[(&str, &str)] = &[
    ("OptionSettings.member.1.Namespace", "aws:autoscaling:asg"),
    ("OptionSettings.member.1.OptionName", "MinSize"),
    ("OptionSettings.member.1.Value", "2"),
];

/// One environment the mutations below are applied to.
struct EnvironmentRow {
    case: &'static str,
    environment_name: &'static str,
    /// The `CNAMEPrefix` the launch supplies, which is the first label of the name
    /// the environment then publishes.
    cname_prefix: &'static str,
    /// Extra launch parameters — what the environment is MADE of.
    extra: &'static [(&'static str, &'static str)],
}

/// One call that changes a running environment.
struct Mutation {
    case: &'static str,
    action: &'static str,
    /// The parameters beside `EnvironmentName`.
    params: &'static [(&'static str, &'static str)],
    /// Whether this call REPLACES the resources the environment is made of, which
    /// is what may move the address behind the published name:
    /// `RebuildEnvironment` "deletes and recreates all of the Amazon Web Services
    /// resources (for example: the Auto Scaling group, load balancer, etc.) for a
    /// specified environment", while `UpdateEnvironment` "updates the configuration
    /// settings in the running environment" and `RestartAppServer` "causes the
    /// environment to restart the application container server".
    replaces_resources: bool,
    /// Whether this call's OWN answer reports an `EnvironmentDescription`, and so
    /// has to publish the pair itself: `UpdateEnvironment` answers with one,
    /// `RestartAppServer` and `RebuildEnvironment` answer with an empty result.
    reports_the_environment: bool,
}

/// The environments, one per form the `EndpointURL` takes.
fn environment_rows() -> Vec<EnvironmentRow> {
    vec![
        EnvironmentRow {
            case: "behind a load balancer",
            environment_name: "pair-balanced",
            cname_prefix: "pair-balanced-site",
            extra: &[],
        },
        EnvironmentRow {
            case: "a single instance",
            environment_name: "pair-single",
            cname_prefix: "pair-single-site",
            extra: SINGLE_INSTANCE,
        },
    ]
}

/// The mutations, in the order one environment takes them.
fn mutations() -> Vec<Mutation> {
    vec![
        Mutation {
            case: "a description update",
            action: "UpdateEnvironment",
            params: &[("Description", "the environment, described again")],
            replaces_resources: false,
            reports_the_environment: true,
        },
        Mutation {
            case: "a configuration-option update",
            action: "UpdateEnvironment",
            params: MIN_SIZE_2,
            replaces_resources: false,
            reports_the_environment: true,
        },
        Mutation {
            case: "an application-server restart",
            action: "RestartAppServer",
            params: &[],
            replaces_resources: false,
            reports_the_environment: false,
        },
        Mutation {
            case: "a rebuild",
            action: "RebuildEnvironment",
            params: &[],
            replaces_resources: true,
            reports_the_environment: false,
        },
    ]
}

/// Call `action` in [`TEST_REGION`], failing the named case unless it answered 200.
async fn ok(emulator: &Emulator, case: &str, action: &str, params: &[(&str, &str)]) -> Answer {
    let answer = emulator.call(action, params).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected 200 from {action}, got {} and body {}",
        answer.status, answer.body
    );
    answer
}

/// The pair `DescribeEnvironments` publishes for `environment_name`, as
/// `(CNAME, EndpointURL)`.
async fn published_pair(
    emulator: &Emulator,
    case: &str,
    environment_name: &str,
) -> (String, String) {
    let described = ok(
        emulator,
        case,
        "DescribeEnvironments",
        &[("EnvironmentNames.member.1", environment_name)],
    )
    .await;
    (
        described
            .expect("Environments/member/CNAME", case)
            .to_string(),
        described
            .expect("Environments/member/EndpointURL", case)
            .to_string(),
    )
}

/// The ids of the Amazon EC2 instances the environment `environment_name` holds, as
/// the owning read (`DescribeEnvironmentResources`) reports them — the resources an
/// environment with no load balancer in front of it publishes the address of. The
/// load balancer of the same inventory is read by
/// [`load_balancer_of`].
async fn reported_instances(
    emulator: &Emulator,
    case: &str,
    environment_name: &str,
) -> Vec<String> {
    ok(
        emulator,
        case,
        "DescribeEnvironmentResources",
        &[("EnvironmentName", environment_name)],
    )
    .await
    .values_at("EnvironmentResources/Instances/member/Id")
    .into_iter()
    .map(str::to_string)
    .collect()
}

/// Hold the published `endpoint` to the form it is published in — the host of the
/// load balancer `load_balancer` in front of the environment, or the address of the
/// instance running its application, the shared reading of that form
/// ([`assert_endpoint_form`]) — and to being answered by an inventory the owning
/// read actually reports: an environment with instances behind it, rather than an
/// address with nothing behind it.
fn assert_endpoint_is_behind_the_inventory(
    case: &str,
    endpoint: &str,
    load_balancer: Option<&str>,
    instances: &[String],
) {
    assert_endpoint_form(case, endpoint, TEST_REGION, load_balancer);
    assert!(
        !instances.is_empty(),
        "case {case:?}: the published EndpointURL is answered by the instances the inventory \
         reports, and this environment reports none"
    );
}

/// RULE: across every call that changes a running environment, the published CNAME
/// stays the one name its prefix holds — the environment's identity — and the
/// published `EndpointURL` goes on naming what answers behind it: the load balancer
/// and the instances a configuration change leaves in place, and the new ones a
/// call that RECREATES the environment's resources provisions, which is the same
/// move the inventory the environment's own read reports makes.
#[tokio::test]
async fn the_published_pair_follows_the_environment_and_not_the_emulator() {
    let emulator = Emulator::new();
    ok(
        &emulator,
        "setup",
        "CreateApplication",
        &[("ApplicationName", APPLICATION)],
    )
    .await;

    for row in environment_rows() {
        let mut params: Vec<(&str, &str)> = vec![
            ("ApplicationName", APPLICATION),
            ("EnvironmentName", row.environment_name),
            ("CNAMEPrefix", row.cname_prefix),
            ("SolutionStackName", SOLUTION_STACK.as_str()),
        ];
        params.extend_from_slice(row.extra);
        let launched = ok(&emulator, row.case, "CreateEnvironment", &params).await;
        let _environment_id = launched.expect("EnvironmentId", row.case).to_string();
        // "Ready: Environment is available to have an action performed on it" —
        // the CONDITION each call below waits on, never a fixed wait.
        wait_for_status(
            &emulator,
            row.case,
            row.environment_name,
            eb::state::STATUS_READY,
        )
        .await;

        let (launch_cname, endpoint) =
            published_pair(&emulator, row.case, row.environment_name).await;
        assert_published_cname(row.case, &launch_cname, TEST_REGION, row.cname_prefix);
        let load_balancer =
            load_balancer_of(&emulator, row.case, TEST_REGION, row.environment_name).await;
        let mut instances = reported_instances(&emulator, row.case, row.environment_name).await;
        assert_eq!(
            load_balancer.is_none(),
            row.extra == SINGLE_INSTANCE,
            "case {:?}: only an environment with no load balancer in front of it has none, got \
             {load_balancer:?}",
            row.case
        );
        assert_endpoint_is_behind_the_inventory(
            row.case,
            &endpoint,
            load_balancer.as_deref(),
            &instances,
        );

        let mut endpoint = endpoint;
        for mutation in mutations() {
            let case = format!("{}, {}", row.case, mutation.case);
            let mut params: Vec<(&str, &str)> = vec![("EnvironmentName", row.environment_name)];
            params.extend_from_slice(mutation.params);
            let answered = ok(&emulator, &case, mutation.action, &params).await;
            // A call that reports an `EnvironmentDescription` of its own reports the
            // pair the environment HOLDS, rather than a second composition of it.
            if mutation.reports_the_environment {
                assert_eq!(
                    answered.value("CNAME"),
                    Some(launch_cname.as_str()),
                    "case {case:?}: {} must report the name the environment publishes, got body \
                     {}",
                    mutation.action,
                    answered.body
                );
                assert_eq!(
                    answered.value("EndpointURL"),
                    Some(endpoint.as_str()),
                    "case {case:?}: {} must report the address behind that name, got body {}",
                    mutation.action,
                    answered.body
                );
            }
            wait_for_status(
                &emulator,
                &case,
                row.environment_name,
                eb::state::STATUS_READY,
            )
            .await;

            let (cname, moved) = published_pair(&emulator, &case, row.environment_name).await;
            // The name is the environment's own, so no call that leaves the
            // environment where it is may re-mint it.
            assert_eq!(
                cname, launch_cname,
                "case {case:?}: the published CNAME is the environment's own name and this call \
                 does not move it"
            );
            assert_published_cname(&case, &cname, TEST_REGION, row.cname_prefix);
            // And the address behind it goes on naming what answers: the load
            // balancer or the instance the inventory reports. A call that leaves
            // those resources in place leaves the value where it was; one that
            // "deletes and recreates all of the Amazon Web Services resources"
            // publishes the new ones, exactly as the inventory does.
            match mutation.replaces_resources {
                false => assert_eq!(
                    moved, endpoint,
                    "case {case:?}: the published EndpointURL names what answers behind the name, \
                     which this call does not replace"
                ),
                true => assert_ne!(
                    moved, endpoint,
                    "case {case:?}: {} recreates the resources answering for this environment, so \
                     the published EndpointURL names the new ones",
                    mutation.action
                ),
            }

            // What the call may move is the INVENTORY answering at that address,
            // which the environment's own read reports …
            let load_balancer =
                load_balancer_of(&emulator, &case, TEST_REGION, row.environment_name).await;
            let reported = reported_instances(&emulator, &case, row.environment_name).await;
            assert_eq!(
                load_balancer.is_none(),
                row.extra == SINGLE_INSTANCE,
                "case {case:?}: what the environment is made of does not change kind, got \
                 {load_balancer:?}"
            );
            assert_endpoint_is_behind_the_inventory(
                &case,
                &moved,
                load_balancer.as_deref(),
                &reported,
            );
            // … and what a call that REPLACES those resources moves is which
            // instances answer there: a rebuild "deletes and recreates all of the
            // Amazon Web Services resources … for a specified environment", so
            // none of the instances answering before it is left, while a call that
            // leaves them in place keeps every one of them (a configuration update
            // may add to them).
            match mutation.replaces_resources {
                true => assert!(
                    instances.iter().all(|before| !reported.contains(before)),
                    "case {case:?}: {} recreates the resources, so the instances answering at the \
                     published address are new ones, got {reported:?} after {instances:?}",
                    mutation.action
                ),
                false => assert!(
                    instances.iter().all(|before| reported.contains(before)),
                    "case {case:?}: {} leaves the resources in place, so the instances answering \
                     at the published address are still there, got {reported:?} after \
                     {instances:?}",
                    mutation.action
                ),
            }
            instances = reported;
            endpoint = moved;
        }
    }
}
