// SPDX-License-Identifier: CC0-1.0

//! WHEN an `ip` registration made BEFORE anything forwarded to its target group may be reported
//! `unhealthy`: the run of checks that verdict takes starts at the ATTACH, not at the
//! registration and not at the read.
//!
//! The rule asserted here: **a target group nothing forwards to is checked by nothing, so its
//! registrations read `unused`/`Target.NotInUse`; health checking on them BEGINS when a load
//! balancer first forwards to the group, the first check comes one `HealthCheckIntervalSeconds`
//! after that instant and every later one one such spacing after the last, and
//! `UnhealthyThresholdCount` consecutive failing checks are what the `unhealthy` verdict takes —
//! so the verdict is published no sooner than that many spacings into the checking that began at
//! the attach, and until then the registration reads the transient `initial` the model words as
//! the load balancer still sending the minimum number of checks it takes to determine the
//! target's health.**
//!
//! `HealthCheckIntervalSeconds` is "the approximate amount of time, in seconds, between health
//! checks of an individual target" (the range is 5-300) and `UnhealthyThresholdCount` "the number
//! of consecutive health check failures required before considering a target unhealthy" (the
//! range is 2-10); `TargetHealth$Reason` words the states a registration passes through —
//! "`Target.NotInUse` - The target group is not configured to receive traffic from the load
//! balancer", "`Elb.RegistrationInProgress` - The target is in the process of being registered
//! with the load balancer", "`Elb.InitialHealthChecking` - The load balancer is still sending the
//! target the minimum number of health checks required to determine its health status" — and the
//! two wordings of a check nothing answered, "`Target.Timeout` - The health check requests timed
//! out" and "`Target.FailedHealthChecks`"
//! (`smithy_query(query="doc",shape="CreateTargetGroupInput",member="UnhealthyThresholdCount")`,
//! `smithy_query(query="doc",shape="TargetHealth",member="Reason")`).
//!
//! Why it matters: a client tunes the cadence and the threshold precisely to decide how long a
//! slow-starting or flapping target keeps serving, and a group registered before it is wired up
//! is the ordinary shape of a deployment — the targets go in first and the listener is cut over
//! afterwards. A verdict published a fraction of one interval after that cut-over is a verdict no
//! load balancer could have reached, and anything measuring time-to-unhealthy or riding out
//! transient failures on a high threshold then observes a timing that cannot occur.
//!
//! The rows differ along what the rule generalises over: the cadence the group carries crossed
//! with the run its threshold makes — the shortest cadence the member admits at the fewest
//! consecutive failures it admits, that same cadence at one more failure, and a longer cadence at
//! the fewest — and along whether the registration names its own port or takes the target
//! group's. Each row states the spacing its own configuration asks for, held to the pace a run a
//! client polls for is made at ([`effective_spacing`]), so the floor below is the rule's
//! arithmetic rather than a restatement of the handler's.
//!
//! How it is asserted WITHOUT a clock assertion: the verdict is POLLED for until it arrives or a
//! generous deadline passes, and what is then asserted is the SCHEDULE the store holds for the
//! registration — every counted check moves the next one a spacing on, so the verdict's own last
//! check sits at `checks_due_at` less one spacing, and the rule says that instant is at least
//! `UnhealthyThresholdCount` spacings past the attach. The attach instant is bounded by a reading
//! of the clock taken before the call that makes it, so nothing here measures how fast this host
//! ran.
//!
//! What the suites beside this one hold:
//! [`crate::an_unhealthy_verdict_is_no_sooner_than_its_threshold_run`] asserts the same floor for
//! registrations made AFTER the attach,
//! [`crate::registration_health_check_schedule`] that checking which begins at the attach owes
//! its first check one spacing after it (for a registration whose checks pass), and
//! [`crate::ip_target_wiring_health`] what an `ip` registration reads as the wiring of its group
//! changes under it. This suite is about the FLOOR the attach puts under the negative verdict of
//! a registration that was already there.
//!
//! Both services are mounted on one engine, so the VPC and its subnets are EC2's own records and
//! the addresses registered are held by no network interface of the account: nothing answers a
//! check of them, which is what makes every check of these registrations a failing one.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::state as elb;
use smithy_server_runtime::MultiServiceRouter;

use crate::provisioning_loop::{action, call, first_text, health_block, members, p};
use crate::target_security_group_health_check::{ec2_ok, emulator_with_ec2_engine, reported};

/// How long the verdict is waited for, and how often it is looked for. Many times the longest run
/// of checks a row below takes, because the deadline is only here so a failure is a failure
/// rather than a hang: every wait looks for its CONDITION.
const DEADLINE: Duration = Duration::from_secs(90);
const POLL: Duration = Duration::from_millis(50);

/// The network every group of this suite names: one VPC and two subnets of it in different zones,
/// which is what an Application Load Balancer is placed across. The zones belong to the Region
/// every request of this crate's suites is signed for.
const VPC_CIDR: &str = "10.81.0.0/16";
const SUBNETS: [(&str, &str); 2] = [
    ("10.81.1.0/24", "us-west-2a"),
    ("10.81.2.0/24", "us-west-2b"),
];

/// The port every group receives traffic on, which is also the port its checks connect to.
const TRAFFIC_PORT: &str = "80";

/// The path every group's health check requests, and the codes its `Matcher` accepts.
const HEALTH_CHECK_PATH: &str = "/";
const MATCHER_CODE: &str = "200";

/// The wait one check of these groups allows an answer — shorter than the shortest cadence a row
/// asks for ("the range is 2-120 seconds").
const TIMEOUT_SECONDS: &str = "2";

/// The consecutive SUCCESSES every group asks for; no registration below ever passes a check, so
/// this is only here so both thresholds are written out rather than defaulted.
const HEALTHY_THRESHOLD: &str = "2";

/// The `TargetHealthStateEnum` values this suite reads.
const UNUSED: &str = "unused";
const INITIAL: &str = "initial";
const UNHEALTHY: &str = "unhealthy";

/// The `TargetHealth$Reason` a REGISTERED target of a group nothing forwards to is reported
/// under.
const NOT_IN_USE: &str = "Target.NotInUse";

/// The two `TargetHealthReasonEnum` values the model gives `initial`.
const INITIAL_REASONS: [&str; 2] = ["Elb.RegistrationInProgress", "Elb.InitialHealthChecking"];

/// The `TargetHealthReasonEnum` values a check NOTHING answered is reported under. Which of the
/// two a load balancer words it with is not fixed across groups, so the verdict is held to the
/// pair.
const UNANSWERED_REASONS: [&str; 2] = ["Target.Timeout", "Target.FailedHealthChecks"];

/// The `LoadBalancerState$Code` a load balancer reaches from `provisioning`, which a client waits
/// for before cutting a listener over to its target groups.
const ACTIVE: &str = "active";

/// One row: the schedule its target group is created with, the address it registers, and the
/// floor that schedule puts under the verdict.
struct Row {
    case: &'static str,
    /// What this row's target group is named after.
    slug: &'static str,
    /// The port the one listener forwarding to this row's group accepts on.
    listener_port: &'static str,
    /// The address this row registers: inside a subnet of the group's VPC and held by no network
    /// interface of the account, so nothing answers a check of it.
    address: &'static str,
    /// Whether the registration NAMES its port, or takes the target group's own.
    names_port: bool,
    /// `HealthCheckIntervalSeconds` as the create spells it.
    interval: &'static str,
    /// `UnhealthyThresholdCount`: how many consecutive failing checks the verdict's run takes.
    unhealthy_threshold: u32,
    /// The spacing this row's own configuration asks its checks to come at — stated by the row,
    /// so the floor is the rule's arithmetic and not the handler's restated, and kept at exactly
    /// that value by [`effective_spacing`].
    spacing: Duration,
}

/// The spacing one row's checks really come at: the cadence it asked for, at the value its create
/// carries, held to the widest spacing that still keeps the whole run of checks the verdict is
/// counted from inside the span this emulator settles a clock-owed move in
/// (`elb::spacing_ceiling`, read from the crate rather than re-derived) — so a row states
/// its CONFIGURATION and the floor is that configuration's own arithmetic, at the pace the run is
/// really made at.
fn effective_spacing(row: &Row) -> Duration {
    let healthy = HEALTHY_THRESHOLD
        .parse::<i32>()
        .expect("the suite states a healthy threshold");
    let unhealthy = i32::try_from(row.unhealthy_threshold).expect("a threshold fits an i32");
    row.spacing.min(elb::spacing_ceiling(healthy, unhealthy))
}

/// The rows: the two configurations the rule crosses — the cadence a group carries and the run
/// its threshold makes — kept to runs the clock owes inside one test's wait.
const ROWS: [Row; 3] = [
    Row {
        case: "the shortest cadence the member admits at the fewest consecutive failures",
        slug: "ipfloor-short",
        listener_port: "9001",
        address: "10.81.1.41",
        names_port: true,
        interval: "5",
        unhealthy_threshold: 2,
        spacing: Duration::from_secs(5),
    },
    Row {
        case: "the shortest cadence at one more consecutive failure than the fewest",
        slug: "ipfloor-three",
        listener_port: "9002",
        address: "10.81.1.42",
        names_port: false,
        interval: "5",
        unhealthy_threshold: 3,
        spacing: Duration::from_secs(5),
    },
    Row {
        case: "a cadence longer than the shortest, at the fewest consecutive failures",
        slug: "ipfloor-ten",
        listener_port: "9003",
        address: "10.81.2.41",
        names_port: true,
        interval: "10",
        unhealthy_threshold: 2,
        spacing: Duration::from_secs(10),
    },
];

/// One registration as `DescribeTargetHealth` reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Reported {
    id: String,
    state: String,
    reason: String,
    description: String,
}

/// Create the VPC and the two subnets every group of this suite names, through EC2's own API, and
/// answer their ids.
async fn seed_network(router: &MultiServiceRouter) -> (String, Vec<String>) {
    let created = ec2_ok(router, "setup", "CreateVpc", &[p("CidrBlock", VPC_CIDR)]).await;
    let vpc = reported("setup", &created, "vpcId");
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
    (vpc, subnets)
}

/// Create the one INTERNAL Application Load Balancer of this suite, across both subnets, and
/// answer its ARN.
async fn load_balancer(router: &MultiServiceRouter, subnets: &[String]) -> String {
    let mut form = action("CreateLoadBalancer");
    form.push(p("Name", "ipfloor-alb"));
    form.push(p("Scheme", "internal"));
    for (index, subnet) in subnets.iter().enumerate() {
        form.push(p(&format!("Subnets.member.{}", index + 1), subnet));
    }
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case setup: expected 200 from CreateLoadBalancer, got {} body {}",
        reply.status, reply.body
    );
    reply
        .text("LoadBalancerArn")
        .unwrap_or_else(|| panic!("case setup: no LoadBalancerArn in {}", reply.body))
}

/// Look at the load balancer until it reports `State.Code` `active` — the move its create owes it,
/// which a client waits for before cutting a listener over.
async fn active(router: &MultiServiceRouter, arn: &str) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let mut form = action("DescribeLoadBalancers");
        form.push(p("LoadBalancerArns.member.1", arn));
        let reply = call(router, &form).await;
        assert_eq!(
            reply.status, 200,
            "case setup: expected 200 from DescribeLoadBalancers, got {} body {}",
            reply.status, reply.body
        );
        // The code of the load balancer's own `State` block, not the first element of that name in
        // the answer.
        let state = first_text(&reply.body, "State").unwrap_or_default();
        let code = first_text(&state, "Code").unwrap_or_default();
        if code == ACTIVE {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case setup: expected the load balancer to report {ACTIVE}, got {code:?} in {}",
            reply.body
        );
        ::tokio::time::sleep(POLL).await;
    }
}

/// Create one row's `ip` target group in `vpc` and answer its ARN.
async fn target_group(router: &MultiServiceRouter, row: &Row, vpc: &str) -> String {
    let mut form = action("CreateTargetGroup");
    form.push(p("Name", row.slug));
    form.push(p("Protocol", "HTTP"));
    form.push(p("Port", TRAFFIC_PORT));
    form.push(p("TargetType", "ip"));
    form.push(p("VpcId", vpc));
    form.push(p("HealthCheckProtocol", "HTTP"));
    form.push(p("HealthCheckPort", TRAFFIC_PORT));
    form.push(p("HealthCheckPath", HEALTH_CHECK_PATH));
    form.push(p("HealthCheckIntervalSeconds", row.interval));
    form.push(p("HealthCheckTimeoutSeconds", TIMEOUT_SECONDS));
    form.push(p("HealthyThresholdCount", HEALTHY_THRESHOLD));
    form.push(p(
        "UnhealthyThresholdCount",
        &row.unhealthy_threshold.to_string(),
    ));
    form.push(p("Matcher.HttpCode", MATCHER_CODE));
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

/// Register this row's address with the target group `arn`.
async fn register(router: &MultiServiceRouter, row: &Row, arn: &str) {
    let mut form = action("RegisterTargets");
    form.push(p("TargetGroupArn", arn));
    form.push(p("Targets.member.1.Id", row.address));
    if row.names_port {
        form.push(p("Targets.member.1.Port", TRAFFIC_PORT));
    }
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {:?}: expected 200 from RegisterTargets, got {} body {}",
        row.case, reply.status, reply.body
    );
}

/// Create the listener whose default action forwards to `group` — the call that makes the group
/// one a load balancer forwards to, and so starts the health checking of what it already holds.
async fn listener(router: &MultiServiceRouter, row: &Row, balancer: &str, group: &str) {
    let mut form = action("CreateListener");
    form.push(p("LoadBalancerArn", balancer));
    form.push(p("Protocol", "HTTP"));
    form.push(p("Port", row.listener_port));
    form.push(p("DefaultActions.member.1.Type", "forward"));
    form.push(p("DefaultActions.member.1.TargetGroupArn", group));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {:?}: expected 200 from CreateListener, got {} body {}",
        row.case, reply.status, reply.body
    );
}

/// Every registration the target group `arn` holds, as a client reads it.
async fn health(router: &MultiServiceRouter, case: &str, arn: &str) -> Vec<Reported> {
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
            // The health's own element, because the administrative override beside it carries
            // members of the same names ([`health_block`]).
            let block = health_block(description);
            Reported {
                id: first_text(description, "Id").unwrap_or_default(),
                state: first_text(&block, "State").unwrap_or_default(),
                reason: first_text(&block, "Reason").unwrap_or_default(),
                description: first_text(&block, "Description").unwrap_or_default(),
            }
        })
        .collect()
}

/// The one registration the target group `arn` holds, which every leg below reads.
async fn the_registration(router: &MultiServiceRouter, row: &Row, arn: &str) -> Reported {
    let found = health(router, row.case, arn).await;
    assert_eq!(
        found.len(),
        1,
        "case {:?}: expected the one registration, got {found:?}",
        row.case
    );
    let report = found[0].clone();
    assert_eq!(
        report.id, row.address,
        "case {:?}: expected the registration of {}, got {report:?}",
        row.case, row.address
    );
    report
}

/// `(the instant the next counted check of the one registration of `arn` is due, the spacing this
/// group's checks come at)`, read out of the one store the handlers write.
fn scheduled(
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    arn: &str,
) -> (SystemTime, Duration) {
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
    (target.checks_due_at, elb::health_check_interval(group))
}

/// RULE: health checking of a registration made before anything forwarded to its target group
/// begins at the ATTACH, so the `unhealthy` verdict — `UnhealthyThresholdCount` consecutive
/// failing checks, each one `HealthCheckIntervalSeconds` after the last — is published no sooner
/// than that many spacings past that instant, and the registration reads the transient `initial`
/// until then.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_ip_verdict_waits_out_the_run_of_checks_the_attach_starts() {
    let (router, engine) = emulator_with_ec2_engine();
    let (vpc, subnets) = seed_network(&router).await;
    let balancer = load_balancer(&router, &subnets).await;
    active(&router, &balancer).await;

    // Every row stood up, registered and attached before anything is waited for, so their checks
    // run on the one clock rather than one row waiting out the next row's setup.
    let mut groups: Vec<(&Row, String, SystemTime)> = Vec::new();
    for row in &ROWS {
        let group = target_group(&router, row, &vpc).await;

        // Registered while NOTHING forwards to the group: nothing is checking its targets, which
        // is the state the model words as the group not being configured to receive traffic.
        register(&router, row, &group).await;
        let unattached = the_registration(&router, row, &group).await;
        assert_eq!(
            (unattached.state.as_str(), unattached.reason.as_str()),
            (UNUSED, NOT_IN_USE),
            "case {:?}: expected {UNUSED}/{NOT_IN_USE} while nothing forwards to the group, got \
             {unattached:?}",
            row.case
        );

        // THE ATTACH, bounded below by a reading of the clock taken before the call that makes it:
        // health checking on the registration begins here, so every span the rule counts is
        // counted from this instant.
        let attached_at = SystemTime::now();
        listener(&router, row, &balancer, &group).await;

        // The schedule the attach stored: the checks come at the cadence this row asked for, and
        // the first of them is owed one such spacing past the attach rather than at it — so no
        // check can have been made when the call returns, let alone the run the threshold takes.
        let (due_at, spacing) = scheduled(&engine, row.case, &group);
        let expected = effective_spacing(row);
        assert_eq!(
            spacing, expected,
            "case {:?}: expected the checks {expected:?} apart, got {spacing:?}",
            row.case
        );
        assert!(
            due_at >= attached_at + spacing,
            "case {:?}: expected the first check at least one spacing of {spacing:?} past the \
             attach, got {due_at:?} against an attach at or after {attached_at:?}",
            row.case
        );

        // And what a client reads once the attach has returned is a registration whose health the
        // load balancer has not determined — never a verdict no check could have reached.
        let attached = the_registration(&router, row, &group).await;
        assert_eq!(
            attached.state, INITIAL,
            "case {:?}: expected {INITIAL} straight after the attach, got {attached:?}",
            row.case
        );
        assert!(
            INITIAL_REASONS.contains(&attached.reason.as_str()),
            "case {:?}: expected one of {INITIAL_REASONS:?} while the health is being determined, \
             got {attached:?}",
            row.case
        );

        groups.push((row, group, attached_at));
    }

    for (row, group, attached_at) in &groups {
        let case = row.case;
        let floor = effective_spacing(row) * row.unhealthy_threshold;

        // THE CONDITION: the verdict the run of failing checks decides. Polled for — the deadline
        // is only here so a schedule that never reaches it fails rather than hangs.
        let deadline = Instant::now() + DEADLINE;
        let (report, due_at, spacing) = loop {
            let report = the_registration(&router, row, group).await;
            // The schedule is read AFTER the health, so what it says about the checks counted is
            // never less than what had been counted when that health was reported.
            let (due_at, spacing) = scheduled(&engine, case, group);
            if report.state == UNHEALTHY {
                break (report, due_at, spacing);
            }
            // Short of the verdict the load balancer has not determined this registration's
            // health: nothing answers its checks, so it is never found healthy on the way there.
            assert_eq!(
                report.state, INITIAL,
                "case {case:?}: expected {INITIAL} until the run of {} checks is in, got \
                 {report:?}",
                row.unhealthy_threshold
            );
            assert!(
                INITIAL_REASONS.contains(&report.reason.as_str()),
                "case {case:?}: expected one of {INITIAL_REASONS:?} while the health is being \
                 determined, got {report:?}"
            );
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected the registration to reach {UNHEALTHY} on the verdict its \
                 run of {} checks makes, got {report:?}",
                row.unhealthy_threshold
            );
            ::tokio::time::sleep(POLL).await;
        };

        // THE FLOOR: every counted check moves the next one a spacing on, so the verdict's own
        // last check sits one spacing before the instant now due — and that check is at least
        // `UnhealthyThresholdCount` spacings past the attach that started the checking.
        let last_check = due_at
            .checked_sub(spacing)
            .expect("the clock represents the instant of the last counted check");
        let reached = last_check.duration_since(*attached_at).unwrap_or_default();
        assert!(
            reached >= floor,
            "case {case:?}: expected the {} consecutive failing checks the verdict takes to put it \
             no sooner than {floor:?} past the attach, got its last check {reached:?} past it",
            row.unhealthy_threshold
        );

        // And the verdict is reported as the condition its checks found: a check nothing answered,
        // under one of the two reasons the model words that with, described.
        assert!(
            UNANSWERED_REASONS.contains(&report.reason.as_str()),
            "case {case:?}: expected one of {UNANSWERED_REASONS:?} for a check nothing answered, \
             got {report:?}"
        );
        assert!(
            !report.description.is_empty(),
            "case {case:?}: a state reported with a reason carries its description, got {report:?}"
        );
    }
}
