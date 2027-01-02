// SPDX-License-Identifier: CC0-1.0

//! That a registration whose health checks FAIL reaches the `unhealthy` verdict those checks
//! decide, and that the same registration is brought back to `healthy` once the thing behind it
//! answers acceptably again — both inside one poll loop, whatever cadence its target group was
//! created with — read over the wire exactly as a client reads it.
//!
//! The RULE asserted here: **both verdicts a registration's health checks decide are moves only
//! the CLOCK makes, and each is owed inside the one span this emulator settles such a move in: a
//! run of `UnhealthyThresholdCount` consecutive failing checks ("the number of consecutive health
//! check failures required before considering a target unhealthy") takes the registration from the
//! transient `initial` to `unhealthy`, reported with the reason and the description the family
//! performing the checks words that finding with, and a run of `HealthyThresholdCount` consecutive
//! passing ones ("the number of consecutive health check successes required before considering an
//! unhealthy target healthy") takes it back to `healthy` — which `TargetHealth$Reason` and
//! `TargetHealth$Description` report with NO reason and NO description ("if the target state is
//! `healthy`, a reason code is not provided"). The cadence the create asked for shapes that run —
//! the checks come one spacing apart and the verdict takes as many of them as the threshold counts
//! — and the whole run is paced into that span where the configured cadence would carry it
//! further.**
//!
//! Why it matters: `DescribeTargetHealth` is the only signal a client has for whether a load
//! balancer will route to a target, and every chain built on it is a poll loop. A registration
//! whose checks fail but whose state never leaves `initial` leaves a deployment gate, an
//! ECS/ASG rollback or an unhealthy-host remediation waiting for a verdict that never arrives;
//! one that never returns to `healthy` after the cause is removed leaves every repair-and-verify
//! workflow — a rolled-back deployment, a restarted task, a reopened port — looking at a
//! permanently condemned target and an empty healthy set.
//!
//! How it is driven with no other service mounted: the registration names a LOAD BALANCER of this
//! very store ("if the target type is `alb`, specify the ARN of the Application Load Balancer
//! target", `TargetDescription$Id`), which answers a connection on the ports its own LISTENERS
//! hold and on no other. A group whose health check is pointed at a port that load balancer has no
//! listener on is therefore one every check of fails, and creating a listener on exactly that port
//! is what makes the checks pass again — so both directions are driven through this service's own
//! API, with nothing mocked and no sleep outside a poll loop.
//!
//! The rows differ along what the rule generalises over: the cadence the create asks for (both
//! published bounds of `HealthCheckIntervalSeconds`, "the range is 5-300 seconds", and a create
//! that asks for none at all) crossed with the runs its thresholds count (the fewest either admits,
//! the documented default pair, and a longer healthy run than unhealthy one).

use std::sync::Arc;
use std::time::{Duration, Instant};

use service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::state as elb;
use smithy_server_runtime::MultiServiceRouter;

use crate::provisioning_loop::{action, call, emulator, first_text, health_block, members, p};

/// How long a verdict is waited for, and how often it is looked for. Generous on purpose — many
/// times the longest run any row below takes — because the deadline is only here so a verdict
/// nothing will reach is a reported failure rather than a hang: every wait looks for its CONDITION.
const DEADLINE: Duration = Duration::from_secs(90);
const POLL: Duration = Duration::from_millis(50);

/// The `TargetHealthStateEnum` values this suite reads: the transient state a registration is
/// reported in while the run deciding it is being made, and the two verdicts that run can decide
/// (`smithy_query(query="shape",shape="TargetHealthStateEnum")`).
const INITIAL: &str = "initial";
const HEALTHY: &str = "healthy";
const UNHEALTHY: &str = "unhealthy";

/// The `(Reason, Description)` a Network Load Balancer publishes for a check it could not get an
/// answer over: "`Target.FailedHealthChecks` - The load balancer received an error while
/// establishing a connection to the target or the target response was malformed"
/// (`smithy_query(query="doc",shape="TargetHealth",member="Reason")`). Its own target-health
/// reference carries this one wording for every check that did not succeed.
const FAILED_CHECKS: (&str, &str) = ("Target.FailedHealthChecks", "Health checks failed");

/// The network every target group below is created in.
const VPC: &str = "vpc-0bothways00000001";

/// The port the backing load balancer answers on from the start, which is the port the target
/// groups take traffic on.
const TRAFFIC_PORT: &str = "80";

/// The port every group's health check is pointed at: one the backing load balancer holds no
/// listener on until a row repairs it, so every check of the registration fails until then.
const CHECKED_PORT: &str = "81";

/// The status the backing load balancer's listeners answer with, and the one the groups' own
/// `Matcher` accepts — so a check that REACHES the target passes.
const ANSWERS: &str = "200";

/// One row: the schedule its target group is created with.
struct Row {
    case: &'static str,
    /// What this row's resources are named after.
    slug: &'static str,
    /// `HealthCheckIntervalSeconds` as the create spells it, and `None` for a create that asks for
    /// no cadence at all.
    interval: Option<&'static str>,
    /// `HealthCheckTimeoutSeconds`, which the service refuses at or above the cadence ("health
    /// check interval must be greater than the timeout"), so a row carries the one its own cadence
    /// admits.
    timeout: &'static str,
    /// The `(HealthyThresholdCount, UnhealthyThresholdCount)` each verdict's run is counted to.
    thresholds: (&'static str, &'static str),
}

const ROWS: [Row; 4] = [
    Row {
        case: "the shortest cadence the member admits at the fewest checks either threshold asks \
               for",
        slug: "short",
        interval: Some("5"),
        timeout: "2",
        thresholds: ("2", "2"),
    },
    Row {
        case: "the longest cadence the member admits at the documented default thresholds",
        slug: "long",
        interval: Some("300"),
        timeout: "120",
        thresholds: ("5", "2"),
    },
    Row {
        case: "a ten-second cadence at a longer healthy run than unhealthy one",
        slug: "ten",
        interval: Some("10"),
        timeout: "6",
        thresholds: ("10", "3"),
    },
    Row {
        case: "no cadence asked for at all",
        slug: "unasked",
        interval: None,
        timeout: "5",
        thresholds: ("2", "2"),
    },
];

impl Row {
    /// How many checks the LONGEST run either of this row's thresholds counts takes.
    fn checks(&self) -> u32 {
        let count = |text: &str| text.parse::<u32>().expect("the row states a threshold");
        count(self.thresholds.0).max(count(self.thresholds.1)).max(1)
    }
}

/// Create one load balancer of `lb_type` and answer its ARN.
async fn load_balancer(router: &MultiServiceRouter, case: &str, name: &str, lb_type: &str) -> String {
    let mut form = action("CreateLoadBalancer");
    form.push(p("Name", name));
    form.push(p("Type", lb_type));
    form.push(p("Scheme", "internal"));
    form.push(p("Subnets.member.1", "subnet-11111111"));
    form.push(p("Subnets.member.2", "subnet-22222222"));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from CreateLoadBalancer, got {} body {}",
        reply.status, reply.body
    );
    reply
        .text("LoadBalancerArn")
        .unwrap_or_else(|| panic!("case {case:?}: no LoadBalancerArn in {}", reply.body))
}

/// Create an HTTP listener on `balancer` answering `port` with a fixed response — which is what
/// makes that load balancer answer a connection to that port at all.
async fn answering_listener(router: &MultiServiceRouter, case: &str, balancer: &str, port: &str) {
    let mut form = action("CreateListener");
    form.push(p("LoadBalancerArn", balancer));
    form.push(p("Protocol", "HTTP"));
    form.push(p("Port", port));
    form.push(p("DefaultActions.member.1.Type", "fixed-response"));
    form.push(p(
        "DefaultActions.member.1.FixedResponseConfig.StatusCode",
        ANSWERS,
    ));
    form.push(p(
        "DefaultActions.member.1.FixedResponseConfig.ContentType",
        "text/plain",
    ));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from CreateListener on port {port}, got {} body {}",
        reply.status, reply.body
    );
}

/// Create the `alb`-type target group one row describes and answer its ARN.
async fn target_group(router: &MultiServiceRouter, row: &Row) -> String {
    let mut form = action("CreateTargetGroup");
    form.push(p("Name", &format!("bothways-{}-tg", row.slug)));
    form.push(p("Protocol", "TCP"));
    form.push(p("Port", TRAFFIC_PORT));
    form.push(p("TargetType", "alb"));
    form.push(p("VpcId", VPC));
    form.push(p("HealthCheckProtocol", "HTTP"));
    // Pointed at a port the backing load balancer holds no listener on yet, which is what makes
    // every check of the registration a failing one until the row repairs it.
    form.push(p("HealthCheckPort", CHECKED_PORT));
    form.push(p("HealthCheckPath", "/"));
    form.push(p("Matcher.HttpCode", ANSWERS));
    if let Some(interval) = row.interval {
        form.push(p("HealthCheckIntervalSeconds", interval));
    }
    form.push(p("HealthCheckTimeoutSeconds", row.timeout));
    form.push(p("HealthyThresholdCount", row.thresholds.0));
    form.push(p("UnhealthyThresholdCount", row.thresholds.1));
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

/// Register the load balancer `target` names as the one target of `group`.
async fn register(router: &MultiServiceRouter, case: &str, group: &str, target: &str) {
    let mut form = action("RegisterTargets");
    form.push(p("TargetGroupArn", group));
    form.push(p("Targets.member.1.Id", target));
    form.push(p("Targets.member.1.Port", TRAFFIC_PORT));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from RegisterTargets, got {} body {}",
        reply.status, reply.body
    );
}

/// The `(State, Reason, Description)` of every registration the target group `group` holds, as a
/// client reads it.
async fn health(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
) -> Vec<(String, String, String)> {
    let mut form = action("DescribeTargetHealth");
    form.push(p("TargetGroupArn", group));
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
            (
                first_text(&block, "State").unwrap_or_default(),
                first_text(&block, "Reason").unwrap_or_default(),
                first_text(&block, "Description").unwrap_or_default(),
            )
        })
        .collect()
}

/// Look at `group` until its one registration reads `want`, and answer nothing — or fail the row
/// once the deadline is spent. The wait is for the CONDITION, never for a span: on the way there
/// the registration may only be in the transient `initial` or already at `want`.
async fn settles_at(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    want: &(String, String, String),
) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let found = health(router, case, group).await;
        let settled = found.len() == 1 && found[0] == *want;
        if settled || Instant::now() >= deadline {
            assert!(
                settled,
                "case {case:?}: expected the registration to read {want:?}, got {found:?}"
            );
            return;
        }
        ::tokio::time::sleep(POLL).await;
    }
}

/// The spacing the store holds for the checks of `group`, read through the crate's own reading of
/// it so nothing here restates the handler's arithmetic.
fn spacing_of(engine: &Arc<engine::InMemoryEngine>, case: &str, group: &str) -> Duration {
    let state = elb::service_state(&**engine).expect("the shared engine holds the ELBv2 store");
    let store = state.lock();
    let held = store
        .target_groups
        .get(group)
        .unwrap_or_else(|| panic!("case {case:?}: the store holds the target group"));
    elb::health_check_interval(held)
}

/// RULE: a registration whose checks fail reaches the `unhealthy` verdict its group's threshold
/// counts, and the same registration returns to `healthy` — with no reason and no description —
/// once the load balancer behind it answers the checked port again; both inside the span this
/// emulator settles a move of its own clock in, whatever cadence the group carries.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_failing_registration_reaches_unhealthy_and_comes_back_when_it_answers_again() {
    let (router, engine) = emulator();

    // Every row stood up before anything is waited for, so their checks run on the one clock
    // rather than one row waiting out the next row's setup.
    let mut standing: Vec<(&Row, String, String)> = Vec::new();
    for (index, row) in ROWS.iter().enumerate() {
        // The load balancer that STANDS BEHIND the registration, answering the traffic port and
        // nothing else.
        let backing = load_balancer(
            &router,
            row.case,
            &format!("bothways-{}-backing", row.slug),
            "application",
        )
        .await;
        answering_listener(&router, row.case, &backing, TRAFFIC_PORT).await;

        let group = target_group(&router, row).await;
        register(&router, row.case, &group, &backing).await;

        // And the load balancer whose own checks decide the registration's health: a listener
        // forwarding to the group is what starts them.
        let front = load_balancer(
            &router,
            row.case,
            &format!("bothways-{}-front", row.slug),
            "network",
        )
        .await;
        let mut form = action("CreateListener");
        form.push(p("LoadBalancerArn", &front));
        form.push(p("Protocol", "TCP"));
        form.push(p(
            "Port",
            &(7_400 + i32::try_from(index).expect("the row count fits an i32")).to_string(),
        ));
        form.push(p("DefaultActions.member.1.Type", "forward"));
        form.push(p("DefaultActions.member.1.TargetGroupArn", &group));
        let reply = call(&router, &form).await;
        assert_eq!(
            reply.status, 200,
            "case {:?}: expected 200 from CreateListener, got {} body {}",
            row.case, reply.status, reply.body
        );

        standing.push((row, group, backing));
    }

    // THE SHAPE of every row's run, read off the stored schedule: the whole run either threshold
    // counts — and the one step before it a client waiting on the move may arrive on — is owed
    // inside the span this emulator settles a move of its own clock in.
    for (row, group, _) in &standing {
        let spacing = spacing_of(&engine, row.case, group);
        let steps = row.checks() + 1;
        let run = spacing * steps;
        assert!(
            !spacing.is_zero() && run <= elb::MAX_VERDICT_RUN,
            "case {:?}: expected the {steps} steps of the move, {spacing:?} apart, to be owed \
             inside {:?}, got {run:?}",
            row.case,
            elb::MAX_VERDICT_RUN
        );
    }

    // THE FIRST CONDITION: nothing answers the checked port, so the run of failing checks the
    // threshold counts reaches the verdict — under the reason and description the family making
    // the checks words that finding with, never a state left transient for ever.
    let unhealthy = (
        UNHEALTHY.to_string(),
        FAILED_CHECKS.0.to_string(),
        FAILED_CHECKS.1.to_string(),
    );
    for (row, group, _) in &standing {
        settles_at(&router, row.case, group, &unhealthy).await;
    }

    // THE REPAIR: the load balancer behind each registration starts answering exactly the port the
    // checks connect to.
    for (row, _, backing) in &standing {
        answering_listener(&router, row.case, backing, CHECKED_PORT).await;
    }

    // THE SECOND CONDITION: the run of passing checks the healthy threshold counts brings exactly
    // those registrations back, reported with the state alone — "if the target state is healthy, a
    // reason code is not provided", and no description either.
    let healthy = (HEALTHY.to_string(), String::new(), String::new());
    for (row, group, _) in &standing {
        settles_at(&router, row.case, group, &healthy).await;
    }

    // Nothing above reported the registration as a health no check had found: the state a read
    // answers is either one of the two verdicts or the transient `initial` the model words as the
    // load balancer still determining it.
    for (row, group, _) in &standing {
        let found = health(&router, row.case, group).await;
        assert!(
            found
                .iter()
                .all(|(state, _, _)| [INITIAL, HEALTHY, UNHEALTHY].contains(&state.as_str())),
            "case {:?}: expected every read to be one of the states the checks reach, got {found:?}",
            row.case
        );
    }

    // Nothing above depends on the engine outliving the router; naming it keeps the store the
    // schedule was read from alive for the whole run.
    drop::<Arc<engine::InMemoryEngine>>(engine);
}
