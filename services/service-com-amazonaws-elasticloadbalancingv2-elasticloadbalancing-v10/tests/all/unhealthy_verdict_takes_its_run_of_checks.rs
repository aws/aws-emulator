// SPDX-License-Identifier: CC0-1.0

//! HOW LONG an `unhealthy` verdict takes, over the wire: a registration whose health checks all
//! fail is condemned by the RUN of checks its target group configured, never by the registration
//! itself.
//!
//! The rule asserted here: **a target registered with a target group a load balancer forwards to
//! starts out as one whose health the load balancer has not determined — `initial`, under one of
//! the two reason codes the model documents for that state — and reaches `unhealthy` only once
//! `UnhealthyThresholdCount` consecutive health checks of it have failed, each one
//! `HealthCheckIntervalSeconds` after the last, so the verdict is in no earlier than that many
//! check spacings into its checking and never on the strength of the registration alone.**
//!
//! `UnhealthyThresholdCount` is "the number of consecutive health check failures required before
//! considering a target unhealthy. The range is 2-10", `HealthCheckIntervalSeconds` "the
//! approximate amount of time, in seconds, between health checks of an individual target" (the
//! range is 5-300), and `TargetHealth$Reason` gives the two codes an undetermined registration
//! carries — "`Elb.RegistrationInProgress` - The target is in the process of being registered with
//! the load balancer" and "`Elb.InitialHealthChecking` - The load balancer is still sending the
//! target the minimum number of health checks required to determine its health status" — beside
//! the one an answer the group's codes reject earns, "`Target.ResponseCodeMismatch` - The health
//! checks did not return an expected HTTP code"
//! (`smithy_query(query="doc",shape="CreateTargetGroupInput",member="UnhealthyThresholdCount")`,
//! `smithy_query(query="doc",shape="TargetHealth",member="Reason")`).
//!
//! The rows differ along what the rule generalises over: how many consecutive failing checks the
//! threshold asks for (the fewest the member admits, and more than that) crossed with the cadence
//! they come at (the shortest the member admits, and a longer one) — so each row's verdict is owed
//! a different span of checking from its neighbours'.
//!
//! WHAT IS MEASURED is the schedule the handlers stored for the registration, read back out of the
//! one store they write, beside what a client reads over the wire: when the verdict is reported,
//! the next check of that registration stands one spacing past the last check of the run, so a run
//! of `UnhealthyThresholdCount` checks leaves it no less than that many spacings plus one past the
//! instant the target was registered. Nothing here asserts on elapsed time and nothing sleeps for a
//! span: every wait polls for its CONDITION, and the arithmetic of the run itself is tabled in this
//! crate's own `state::target_health` tests. That every configured schedule REACHES a verdict at
//! all is [`crate::target_health_verdict_span`]'s rule; this suite is about the run of checks it
//! takes to get there.
//!
//! Everything is driven over the wire through the two services' own APIs — EC2 is mounted beside
//! this one on the suite's own engine, so the VPC, the subnets, the security groups, their rule and
//! the instance are the records EC2's own readers answer with, and the instance's web server is the
//! one its own user data installed and started.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use base64::Engine as _;
use service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::state as elb;
use smithy_server_runtime::MultiServiceRouter;

use crate::listener_rules::create_listener;
use crate::provisioning_loop::{action, call, first_text, health_block, members, p};
use crate::target_security_group_health_check::{ec2_ok, emulator_with_ec2_engine, reported};

/// How long a leg waits for a clock-owed move — the instance's to `running`, a registration's to
/// the verdict its own checks reach — and how often it looks. Many times the longest run a row
/// below asks for, because the deadline is only here so a failure is a failure rather than a hang:
/// every wait looks for its CONDITION.
const DEADLINE: Duration = Duration::from_secs(60);
const POLL: Duration = Duration::from_millis(25);

/// An AMI id the launch names; nothing here asserts anything about the image.
const AMI: &str = "ami-0123456789abcdef0";

/// The network this suite runs in: one VPC, and two subnets of it in different zones, which is what
/// an Application Load Balancer is placed across.
const VPC_CIDR: &str = "10.60.0.0/16";
const SUBNETS: [(&str, &str); 2] = [
    ("10.60.1.0/24", "us-west-2a"),
    ("10.60.2.0/24", "us-west-2b"),
];

/// The address the one instance of this suite is launched at.
const ADDRESS: &str = "10.60.1.21";

/// The port every target group below receives traffic on, which is the port its registration names
/// and the port its checks connect to: the one the instance's own web server listens on.
const TRAFFIC_PORT: i32 = 80;

/// The path every group's health check requests — one the instance's document root holds nothing
/// at, so every check of every row is answered with a status outside the default matcher and fails.
const MISSING_PATH: &str = "/not-deployed";

/// The status a static web server answers a path its root holds nothing at with.
const NOT_FOUND_STATUS: u16 = 404;

/// The user data of that instance: it installs the web server package of the Amazon Linux family,
/// starts its unit and writes the one document it serves, so the guest answers on [`TRAFFIC_PORT`]
/// and answers [`MISSING_PATH`] with [`NOT_FOUND_STATUS`].
const SERVING_USER_DATA: &str = "#!/bin/bash\n\
     yum install -y httpd\n\
     systemctl start httpd\n\
     echo served > /var/www/html/index.html\n";

/// The `TargetHealthStateEnum` values this suite reads back.
const INITIAL: &str = "initial";
const UNHEALTHY: &str = "unhealthy";
const HEALTHY: &str = "healthy";

/// The `TargetHealthReasonEnum` values `TargetHealth$Reason` documents for `initial`: "if the target
/// state is `initial`, the reason code can be one of the following values:
/// `Elb.RegistrationInProgress` ... `Elb.InitialHealthChecking`".
const INITIAL_REASONS: [&str; 2] = ["Elb.RegistrationInProgress", "Elb.InitialHealthChecking"];

/// The reason an `unhealthy` registration whose checks were ANSWERED outside its group's codes is
/// reported under.
const RESPONSE_CODE_MISMATCH: &str = "Target.ResponseCodeMismatch";

/// The consecutive SUCCESSES every group asks for; no row's target ever passes a check, so this is
/// only here so both thresholds are written out rather than defaulted.
const HEALTHY_THRESHOLD: &str = "2";

/// The wait one check of these groups allows an answer, which has to leave room for the next check
/// of the shortest cadence a row asks for ("the range is 2-120 seconds").
const TIMEOUT_SECONDS: &str = "2";

/// One row: the cadence its target group's checks come at and the run of consecutive failures its
/// verdict takes.
struct Row {
    case: &'static str,
    /// What this row's target group is named after.
    slug: &'static str,
    /// The port its listener serves on, so its group is one the load balancer forwards to.
    listener_port: i32,
    /// `HealthCheckIntervalSeconds`, as the create asks for it.
    interval: &'static str,
    /// `UnhealthyThresholdCount`, as the create asks for it.
    unhealthy_threshold: &'static str,
}

/// The rows: the fewest consecutive failures the threshold admits at the shortest cadence the
/// cadence member admits, more failures than that at the same cadence, and the fewest failures at a
/// longer cadence — three different spans of checking for one and the same verdict.
const ROWS: [Row; 3] = [
    Row {
        case: "the fewest consecutive failures the threshold admits, at the shortest cadence",
        slug: "run-fewest",
        listener_port: 8081,
        interval: "5",
        unhealthy_threshold: "2",
    },
    Row {
        case: "more consecutive failures than the fewest, at the same cadence",
        slug: "run-more",
        listener_port: 8082,
        interval: "5",
        unhealthy_threshold: "4",
    },
    Row {
        case: "the fewest consecutive failures, at a cadence longer than the shortest",
        slug: "run-slower",
        listener_port: 8083,
        interval: "10",
        unhealthy_threshold: "2",
    },
];

/// The account's network, as the two services read it.
struct Network {
    vpc: String,
    subnets: Vec<String>,
    /// The group the load balancer is associated with — the source of every check.
    load_balancer_group: String,
    /// The group governing the instance, whose one inbound rule admits that source outright, so no
    /// row's verdict is decided by the firewall.
    target_group: String,
}

/// Create one security group of `vpc` and answer its `GroupId`.
async fn security_group(router: &MultiServiceRouter, vpc: &str, name: &str) -> String {
    let created = ec2_ok(
        router,
        "setup",
        "CreateSecurityGroup",
        &[
            p("VpcId", vpc),
            p("GroupName", name),
            p("GroupDescription", "a group of this suite"),
        ],
    )
    .await;
    reported("setup", &created, "groupId")
}

/// Create the network through EC2's own API: the VPC with the internet gateway an internet-facing
/// load balancer needs, the two subnets, and the two security groups with the one rule that admits
/// the load balancer to the instance.
async fn seed_network(router: &MultiServiceRouter) -> Network {
    let created = ec2_ok(router, "setup", "CreateVpc", &[p("CidrBlock", VPC_CIDR)]).await;
    let vpc = reported("setup", &created, "vpcId");
    let gateway = ec2_ok(router, "setup", "CreateInternetGateway", &[]).await;
    let gateway = reported("setup", &gateway, "internetGatewayId");
    ec2_ok(
        router,
        "setup",
        "AttachInternetGateway",
        &[p("InternetGatewayId", &gateway), p("VpcId", &vpc)],
    )
    .await;
    let mut subnets: Vec<String> = Vec::new();
    for (cidr, zone) in SUBNETS {
        let created = ec2_ok(
            router,
            "setup",
            "CreateSubnet",
            &[
                p("VpcId", &vpc),
                p("CidrBlock", cidr),
                p("AvailabilityZone", zone),
            ],
        )
        .await;
        subnets.push(reported("setup", &created, "subnetId"));
    }
    let load_balancer_group = security_group(router, &vpc, "run-alb-group").await;
    let target_group = security_group(router, &vpc, "run-target-group").await;
    ec2_ok(
        router,
        "setup",
        "AuthorizeSecurityGroupIngress",
        &[
            p("GroupId", &target_group),
            // "-1" names every protocol, which a rule admitting a source outright carries.
            p("IpPermissions.1.IpProtocol", "-1"),
            p("IpPermissions.1.Groups.1.GroupId", &load_balancer_group),
        ],
    )
    .await;
    Network {
        vpc,
        subnets,
        load_balancer_group,
        target_group,
    }
}

/// Launch the instance every row registers, serving its own web server, and answer its id.
async fn run_instance(router: &MultiServiceRouter, network: &Network) -> String {
    let launched = ec2_ok(
        router,
        "setup",
        "RunInstances",
        &[
            p("ImageId", AMI),
            p("MinCount", "1"),
            p("MaxCount", "1"),
            p("SubnetId", &network.subnets[0]),
            p("SecurityGroupId.1", &network.target_group),
            p("PrivateIpAddress", ADDRESS),
            p(
                "UserData",
                &base64::engine::general_purpose::STANDARD.encode(SERVING_USER_DATA),
            ),
        ],
    )
    .await;
    reported("setup", &launched, "instanceId")
}

/// Look at the instance until EC2 reports it `running` — the move the launch owes, which is also
/// when its guest comes up and runs its user data.
async fn running(router: &MultiServiceRouter, instance: &str) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let described = ec2_ok(
            router,
            "setup",
            "DescribeInstances",
            &[p("InstanceId.1", instance)],
        )
        .await;
        let is_running = described.contains("<name>running</name>");
        if is_running || Instant::now() >= deadline {
            assert!(
                is_running,
                "setup: expected EC2 to report {instance} running, got {described}"
            );
            return;
        }
        ::tokio::time::sleep(POLL).await;
    }
}

/// Create the load balancer every row's listener belongs to.
async fn create_alb(router: &MultiServiceRouter, name: &str, network: &Network) -> String {
    let mut form = action("CreateLoadBalancer");
    form.push(p("Name", name));
    for (index, subnet) in network.subnets.iter().enumerate() {
        form.push(p(&format!("Subnets.member.{}", index + 1), subnet));
    }
    form.push(p("SecurityGroups.member.1", &network.load_balancer_group));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "setup {name}: expected 200 from CreateLoadBalancer, got {} body {}",
        reply.status, reply.body
    );
    reply
        .text("LoadBalancerArn")
        .unwrap_or_else(|| panic!("setup {name}: no LoadBalancerArn in {}", reply.body))
}

/// Create one row's `instance` target group — checked over HTTP on a path its target holds nothing
/// at, at the row's own cadence and threshold — and answer its ARN.
async fn target_group(router: &MultiServiceRouter, row: &Row, vpc: &str) -> String {
    let mut form = action("CreateTargetGroup");
    form.push(p("Name", row.slug));
    form.push(p("Protocol", "HTTP"));
    form.push(p("Port", &TRAFFIC_PORT.to_string()));
    form.push(p("TargetType", "instance"));
    form.push(p("VpcId", vpc));
    form.push(p("HealthCheckProtocol", "HTTP"));
    form.push(p("HealthCheckPath", MISSING_PATH));
    form.push(p("HealthCheckIntervalSeconds", row.interval));
    form.push(p("HealthCheckTimeoutSeconds", TIMEOUT_SECONDS));
    form.push(p("HealthyThresholdCount", HEALTHY_THRESHOLD));
    form.push(p("UnhealthyThresholdCount", row.unhealthy_threshold));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {:?}: expected 200 from CreateTargetGroup, got {} body {}",
        row.case, reply.status, reply.body
    );
    reply
        .text("TargetGroupArn")
        .unwrap_or_else(|| panic!("case {:?}: no TargetGroupArn in {}", row.case, reply.body))
}

/// Register `instance` on the traffic port with the target group `arn` names.
async fn register(router: &MultiServiceRouter, case: &str, arn: &str, instance: &str) {
    let mut form = action("RegisterTargets");
    form.push(p("TargetGroupArn", arn));
    form.push(p("Targets.member.1.Id", instance));
    form.push(p("Targets.member.1.Port", &TRAFFIC_PORT.to_string()));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from RegisterTargets, got {} body {}",
        reply.status, reply.body
    );
}

/// `(State, Reason, Description)` for every registration the target group `arn` reports.
async fn health(
    router: &MultiServiceRouter,
    case: &str,
    arn: &str,
) -> Vec<(String, String, String)> {
    let mut form = action("DescribeTargetHealth");
    form.push(p("TargetGroupArn", arn));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from DescribeTargetHealth, got {} body {}",
        reply.status, reply.body
    );
    members(&reply.body, "TargetHealthDescriptions")
        .iter()
        .map(|description| {
            // The health's own element, because the override beside it carries members of the same
            // names ([`health_block`]).
            let health = health_block(description);
            (
                first_text(&health, "State").unwrap_or_default(),
                first_text(&health, "Reason").unwrap_or_default(),
                first_text(&health, "Description").unwrap_or_default(),
            )
        })
        .collect()
}

/// Look at the target group until its one registration is reported `wanted`, and answer what it is
/// reported as beside every state reported on the way there — so a leg can assert what was never
/// reported.
///
/// Polls the CONDITION: a check of a registration is owed at an instant the store holds, so what a
/// leg waits for is the verdict those checks reach and never a span of time.
async fn reaching(
    router: &MultiServiceRouter,
    case: &str,
    arn: &str,
    wanted: &str,
) -> (Vec<(String, String, String)>, Vec<String>) {
    let deadline = Instant::now() + DEADLINE;
    let mut seen: Vec<String> = Vec::new();
    loop {
        let found = health(router, case, arn).await;
        for (state, _, _) in &found {
            if seen.last().map(String::as_str) != Some(state.as_str()) {
                seen.push(state.clone());
            }
        }
        let settled = !found.is_empty() && found.iter().all(|(state, _, _)| state == wanted);
        if settled || Instant::now() >= deadline {
            assert!(
                settled,
                "case {case:?}: expected the registration to reach {wanted}, got {found:?} \
                 (states seen: {seen:?})"
            );
            return (found, seen);
        }
        ::tokio::time::sleep(POLL).await;
    }
}

/// The schedule the store holds for the one registration of `arn`: the instant it was registered,
/// the instant its next counted check is due, the instant the rule owes its first check at, and the
/// spacing this group's checks come at.
///
/// Read out of the ONE store the handlers write, and against the crate's own reading of the group's
/// cadence, so what a leg asserts is the schedule the handler stored rather than arithmetic
/// restated here.
struct Scheduled {
    registered_at: SystemTime,
    checks_due_at: SystemTime,
    owed_at: SystemTime,
    spacing: Duration,
}

fn scheduled(engine: &Arc<engine::InMemoryEngine>, case: &str, arn: &str) -> Scheduled {
    let state = elb::service_state(&**engine).expect("the shared engine holds the ELBv2 store");
    let store = state.lock();
    let group = store
        .target_groups
        .get(arn)
        .unwrap_or_else(|| panic!("case {case:?}: the store holds the target group"));
    let target = group
        .targets
        .values()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: the group holds the registration"));
    Scheduled {
        registered_at: target.registered_at,
        checks_due_at: target.checks_due_at,
        owed_at: elb::first_check_due_at(group, target.registered_at),
        spacing: elb::health_check_interval(group),
    }
}

/// RULE: a just-registered target is one whose health the load balancer has not determined, and it
/// reaches `unhealthy` only once `UnhealthyThresholdCount` consecutive checks spaced
/// `HealthCheckIntervalSeconds` apart have failed — so the verdict takes that many spacings of
/// checking, whatever the registration itself looks like.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_unhealthy_verdict_takes_the_run_of_consecutive_failing_checks_its_group_asks_for() {
    let (router, engine) = emulator_with_ec2_engine();
    let network = seed_network(&router).await;
    let load_balancer = create_alb(&router, "run-alb", &network).await;
    // One instance, registered with every row's target group: the rule is about the run of checks
    // each GROUP configures, so one serving target is checked on three schedules at once.
    let instance = run_instance(&router, &network).await;
    running(&router, &instance).await;

    // One target group per row, each already forwarded to by a listener of the load balancer — so
    // health checking on a registration of it begins when the target is registered. Every row is
    // registered before anything is polled, so their cadences run together.
    let mut groups: Vec<String> = Vec::new();
    for row in &ROWS {
        let group = target_group(&router, row, &network.vpc).await;
        create_listener(&router, &load_balancer, &group, row.listener_port).await;
        register(&router, row.case, &group, &instance).await;

        // THE SCHEDULE the registration was made on: the first check of it is owed one spacing of
        // this group's checks past the instant it was registered, so no verdict can be in before
        // then — let alone the run of them this row's threshold takes.
        let found = scheduled(&engine, row.case, &group);
        let into = found
            .checks_due_at
            .duration_since(found.registered_at)
            .unwrap_or_default();
        assert_eq!(
            found.checks_due_at, found.owed_at,
            "case {:?}: expected the first check at the instant the rule owes it, got it {into:?} \
             into the checking with a spacing of {:?}",
            row.case, found.spacing
        );
        assert_eq!(
            into,
            elb::SETTLE_AFTER + found.spacing,
            "case {:?}: expected the first check one spacing of {:?} past the registration span, \
             got it {into:?} in",
            row.case,
            found.spacing
        );

        // And what a client reads straight after the registration is a target whose health the load
        // balancer has not determined — never a verdict no check could have reached.
        let reported = health(&router, row.case, &group).await;
        assert_eq!(
            reported.len(),
            1,
            "case {:?}: expected one description for the one registration, got {reported:?}",
            row.case
        );
        for (state, reason, _) in &reported {
            assert_eq!(
                state, INITIAL,
                "case {:?}: expected a just-registered target reported {INITIAL}, got {reported:?}",
                row.case
            );
            assert!(
                INITIAL_REASONS.contains(&reason.as_str()),
                "case {:?}: expected one of {INITIAL_REASONS:?} for an undetermined target, got \
                 {reason:?}",
                row.case
            );
        }
        groups.push(group);
    }

    for (row, group) in ROWS.iter().zip(&groups) {
        let checks: u32 = row
            .unhealthy_threshold
            .parse()
            .expect("the row's threshold is a number");
        let (found, seen) = reaching(&router, row.case, group, UNHEALTHY).await;

        // THE VERDICT is the one its checks reached: the target answered the checked path with a
        // status the group's codes reject, which is the model's own reason for that condition,
        // described by the status those checks really got back.
        for (state, reason, description) in &found {
            assert_eq!(
                (state.as_str(), reason.as_str()),
                (UNHEALTHY, RESPONSE_CODE_MISMATCH),
                "case {:?}: expected {UNHEALTHY}/{RESPONSE_CODE_MISMATCH}, got {state}/{reason}",
                row.case
            );
            assert!(
                description.contains(&NOT_FOUND_STATUS.to_string()),
                "case {:?}: expected the description to carry the status the checks were answered \
                 with ({NOT_FOUND_STATUS}), got {description:?}",
                row.case
            );
        }

        // On the way there the registration was only ever one whose health was undetermined: a
        // target whose every check fails is never reported healthy, and no other state stands
        // between the registration and the verdict its checks reach.
        assert!(
            seen.iter()
                .all(|state| state == INITIAL || state == UNHEALTHY),
            "case {:?}: expected only {INITIAL} before the verdict, got the states {seen:?}",
            row.case
        );
        assert!(
            !seen.iter().any(|state| state == HEALTHY),
            "case {:?}: a target whose every check fails is never reported {HEALTHY}, got the \
             states {seen:?}",
            row.case
        );

        // THE RUN the verdict took, as the store's own schedule holds it: the next check of the
        // registration stands one spacing past the last check of the run, so a verdict reached by
        // `checks` consecutive failures leaves it at least that many spacings plus one past the
        // instant the target was registered. A verdict synthesised at the registration, or reached
        // by fewer checks than the threshold asks for, leaves it nearer than that.
        let settled = scheduled(&engine, row.case, group);
        let checked_for = settled
            .checks_due_at
            .duration_since(settled.registered_at)
            .unwrap_or_default();
        let run = settled.spacing * (checks + 1);
        assert!(
            checked_for >= run,
            "case {:?}: expected the verdict to take {checks} consecutive checks spaced {:?} \
             apart, leaving the next check at least {run:?} past the registration, got it \
             {checked_for:?} past it",
            row.case,
            settled.spacing
        );
    }
}
