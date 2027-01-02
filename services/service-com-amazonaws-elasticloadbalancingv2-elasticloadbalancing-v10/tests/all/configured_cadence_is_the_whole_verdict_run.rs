// SPDX-License-Identifier: CC0-1.0

//! That the RUN of health checks a target-health verdict is counted from is the client's OWN
//! arithmetic — `UnhealthyThresholdCount`/`HealthyThresholdCount` checks, one
//! `HealthCheckIntervalSeconds` apart — never a single probe, and never longer than a client
//! polling for that verdict can wait, read over the wire and out of the one store the handlers
//! write.
//!
//! RULE under test: **the verdict a run of consecutive checks decides
//! (`UnhealthyThresholdCount`, "the number of consecutive health check failures required
//! before considering a target unhealthy", range 2-10, and the successes `HealthyThresholdCount`
//! counts) keeps the SHAPE the caller's own configuration gives it: as many checks as the
//! threshold counts, each one spacing after the one before it, the first of them one spacing
//! after the registration itself is in — and that spacing is the cadence the create asked for,
//! `HealthCheckIntervalSeconds` ("the approximate amount of time, in seconds, between health
//! checks of an individual target", range 5-300), held to the widest spacing that keeps the WHOLE
//! run inside the span this emulator settles a move of its own clock in. The verdict is a move
//! only the clock makes, so it is owed inside that span whatever cadence the group carries; what a
//! READ reports for the cadence is untouched by the pacing, and a group whose create asked for NO
//! cadence is checked at the span this emulator settles a transition of its own in, held under the
//! same ceiling.**
//!
//! Why it matters: `DescribeTargetHealth` is the one signal a deployment, a diagnosis or a
//! rollback gate has for whether the load balancer will route to a target, and every such client
//! is a poll loop — it registers or repairs a target, waits for the verdict, and only then does
//! anything else. A verdict reached out of a SINGLE probe would condemn a target the real service
//! would have re-probed, and one held to the minutes the real service spends on the run never ends
//! inside any such loop: the client cannot tell "still checking" from "will never finish". The
//! shape is the client's; the pace is this emulator's.
//!
//! The rows differ along what the rule generalises over: the cadence a create carries (both
//! published bounds of the member, the value one past each of them, the documented default, one
//! in between that no recording of this emulator cites, and none at all) crossed with the run its
//! thresholds count (both published bounds of the threshold range and one between them).
//!
//! Nothing here asserts on elapsed time: the SCHEDULE is read out of the store and held against
//! the arithmetic each row's own configuration states, and the verdict is POLLED for — on the
//! rows whose whole run the clock owes well inside a generous deadline — until it arrives or that
//! deadline passes.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::state as elb;
use smithy_server_runtime::MultiServiceRouter;

use crate::listener_rules::{create_listener, create_load_balancer};
use crate::provisioning_loop::{action, call, emulator, first_text, health_block, members, p};

/// How long a verdict is waited for, and how often it is looked for. Many times the longest run
/// any row below is polled on: the deadline is only here so a run that never reaches its verdict
/// fails the row instead of hanging it.
const DEADLINE: Duration = Duration::from_secs(60);
const POLL: Duration = Duration::from_millis(50);

/// The span this emulator owes a move of its own clock in, stated here rather than read back from
/// the handler: the whole run of checks a verdict is counted from fits inside it, whatever cadence
/// the group carries.
const CLOCK_OWED_SPAN: Duration = Duration::from_secs(3);

/// The `TargetHealthStateEnum` values this suite reads: the transient state a registration is
/// reported in while the run deciding its verdict is being made, and the verdict these checks
/// reach (`smithy_query(query="shape",shape="TargetHealthStateEnum")`).
const INITIAL: &str = "initial";
const HEALTHY: &str = "healthy";

/// The network every group below is created in, and the instance each registers. Only this
/// service is mounted, so the account holds no Amazon EC2 record contradicting the registration:
/// a check of it finds the port its group takes traffic on and passes, which is what makes the
/// `healthy` the polled rows reach the finding of checks that were really made at the row's own
/// cadence.
const VPC: &str = "vpc-0runarithmetic01";
const TARGET: &str = "i-0aaaaaaaaaaaaab77";

/// One row: the cadence its create carries (`None` for a create that names none at all) and the
/// run both of its thresholds count.
struct Row {
    case: &'static str,
    slug: &'static str,
    interval: Option<&'static str>,
    threshold: &'static str,
}

/// The shortest and the longest cadence `HealthCheckIntervalSeconds` admits ("the range is 5-300
/// seconds"), which is the range a write outside is refused at: a request carrying a figure past
/// either end is held to the end it passed.
const SHORTEST_CADENCE: &str = "5";
const LONGEST_CADENCE: &str = "300";

/// The rows: both published bounds of the cadence member, one past each of them, the documented
/// default, a value in between that no recording cites and a create that asks for no cadence at
/// all — crossed with both published bounds of the threshold range and one between them.
const ROWS: [Row; 8] = [
    Row {
        case: "the shortest cadence the member admits at the fewest consecutive checks",
        slug: "low",
        interval: Some(SHORTEST_CADENCE),
        threshold: "2",
    },
    Row {
        case: "the shortest cadence the member admits at the most consecutive checks",
        slug: "lowrun",
        interval: Some(SHORTEST_CADENCE),
        threshold: "10",
    },
    Row {
        case: "a ten-second cadence at the fewest consecutive checks",
        slug: "ten",
        interval: Some("10"),
        threshold: "2",
    },
    Row {
        case: "the documented default cadence at five consecutive checks",
        slug: "default",
        interval: Some("30"),
        threshold: "5",
    },
    Row {
        case: "a cadence between the bounds that no recording cites",
        slug: "mid",
        interval: Some("42"),
        threshold: "2",
    },
    Row {
        case: "the longest cadence the member admits at the most consecutive checks",
        slug: "high",
        interval: Some(LONGEST_CADENCE),
        threshold: "10",
    },
    Row {
        case: "no cadence asked for at all, at the fewest consecutive checks",
        slug: "unasked2",
        interval: None,
        threshold: "2",
    },
    Row {
        case: "no cadence asked for at all, at the most consecutive checks",
        slug: "unasked10",
        interval: None,
        threshold: "10",
    },
];

impl Row {
    /// How many consecutive checks this row's verdict is counted from.
    fn checks(&self) -> u32 {
        self.threshold
            .parse::<u32>()
            .expect("the row states a threshold")
    }

    /// The cadence this row's create asked for, and `None` for one that asked for none.
    fn asked_for(&self) -> Option<Duration> {
        self.interval.map(|interval| {
            Duration::from_secs(interval.parse::<u64>().expect("the row states a cadence"))
        })
    }

    /// The whole run this row's verdict is counted from where its create asked for a cadence: as
    /// many of its spacings as the threshold counts. `None` for a row that asked for none, whose
    /// run is a move this emulator makes on its own clock and is only bounded
    /// ([`CLOCK_OWED_SPAN`]).
    fn run(&self) -> Option<Duration> {
        self.spacing().map(|spacing| spacing * self.checks())
    }

    /// The spacing this row's checks really come at: the cadence its create asked for, held to the
    /// widest spacing that still keeps the whole run — the checks the threshold counts and the one
    /// more step a client waiting on the move may arrive on — inside [`CLOCK_OWED_SPAN`]. `None`
    /// for a row that asked for no cadence at all.
    fn spacing(&self) -> Option<Duration> {
        self.asked_for()
            .map(|cadence| cadence.min(CLOCK_OWED_SPAN / (self.checks() + 1)))
    }

    /// Whether that run is owed well inside [`DEADLINE`], which is what decides whether this row's
    /// verdict is polled for or only the schedule behind it read.
    fn verdict_is_waited_for(&self) -> bool {
        self.run().unwrap_or(CLOCK_OWED_SPAN) * 3 <= DEADLINE
    }
}

/// Create one row's HTTP target group and answer its ARN.
async fn target_group(router: &MultiServiceRouter, row: &Row) -> String {
    let mut form = action("CreateTargetGroup");
    form.push(p("Name", &format!("run-arith-{}-tg", row.slug)));
    form.push(p("Protocol", "HTTP"));
    form.push(p("Port", "80"));
    form.push(p("TargetType", "instance"));
    form.push(p("VpcId", VPC));
    if let Some(interval) = row.interval {
        form.push(p("HealthCheckIntervalSeconds", interval));
    }
    // Shorter than the shortest cadence a row asks for: the service refuses a timeout at or above
    // the interval ("health check interval must be greater than the timeout").
    form.push(p("HealthCheckTimeoutSeconds", "2"));
    form.push(p("HealthyThresholdCount", row.threshold));
    form.push(p("UnhealthyThresholdCount", row.threshold));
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

/// Put a load balancer in front of `group` — which is what starts the checks of its
/// registrations — and register [`TARGET`] with it.
async fn attach_and_register(router: &MultiServiceRouter, row: &Row, group: &str, port: i32) {
    let balancer = create_load_balancer(router, &format!("run-arith-{}-alb", row.slug)).await;
    create_listener(router, &balancer, group, port).await;
    let mut form = action("RegisterTargets");
    form.push(p("TargetGroupArn", group));
    form.push(p("Targets.member.1.Id", TARGET));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {:?}: expected 200 from RegisterTargets, got {} body {}",
        row.case, reply.status, reply.body
    );
}

/// `(the instant the registration was made, the instant its next counted check is due, the spacing
/// this group's checks come at)`, read out of the one store the handlers write.
fn scheduled(
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    arn: &str,
) -> (SystemTime, SystemTime, Duration) {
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
    (
        target.registered_at,
        target.checks_due_at,
        elb::health_check_interval(group),
    )
}

/// The `TargetHealth$State` of every registration of `group`, as a client reads it.
async fn states(router: &MultiServiceRouter, case: &str, group: &str) -> Vec<String> {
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
        // The health's own element, because the administrative override beside it carries members
        // of the same names ([`health_block`]).
        .map(|description| first_text(&health_block(description), "State").unwrap_or_default())
        .collect()
}

/// RULE: the checks of a registration are spaced by exactly the cadence its create asked for, so
/// the run its thresholds count takes that many of those cadences end to end — never a span of
/// this emulator's own, which is what only a group that asked for no cadence is checked at.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_run_a_verdict_takes_is_the_cadence_and_threshold_the_create_asked_for() {
    let (router, engine) = emulator();

    // Every group is stood up and registered before any verdict is waited for, so their checks
    // run on the one clock rather than one row waiting out the next row's setup.
    let mut groups: Vec<(&Row, String)> = Vec::new();
    for (index, row) in ROWS.iter().enumerate() {
        let group = target_group(&router, row).await;
        let port = 8_100 + i32::try_from(index).expect("the row count fits an i32");
        attach_and_register(&router, row, &group, port).await;
        groups.push((row, group));
    }

    for (row, group) in &groups {
        let case = row.case;
        let (registered_at, first_due, spacing) = scheduled(&engine, case, group);

        // THE SPACING: the cadence the create asked for wherever the whole run it makes fits the
        // span a clock-owed move is settled in, the widest spacing that keeps that run inside
        // [`CLOCK_OWED_SPAN`] past it, and a span of this emulator's own where the create asked for
        // no cadence at all.
        match row.spacing() {
            Some(expected) => assert_eq!(
                spacing, expected,
                "case {case:?}: expected the checks {expected:?} apart, got {spacing:?}"
            ),
            None => assert!(
                spacing <= CLOCK_OWED_SPAN,
                "case {case:?}: expected a group that asked for no cadence to be checked inside \
                 {CLOCK_OWED_SPAN:?}, got {spacing:?}"
            ),
        }

        // THE FIRST CHECK is one spacing after the registration itself is in rather than at the
        // instant it was made, so a caller acting straight after the call still reads the
        // registration coming up and the run of checks that follows is a state of its own.
        let into = first_due.duration_since(registered_at).unwrap_or_default();
        let owed = elb::SETTLE_AFTER + spacing;
        assert_eq!(
            into, owed,
            "case {case:?}: expected the first check one spacing of {spacing:?} past the \
             registration span, {owed:?} in, got it {into:?} in"
        );

        // THE RUN: that many checks of that spacing, which is the client's own SHAPE — never a
        // single probe — paced into the span this emulator settles a move of its own clock in.
        let run = spacing * row.checks();
        if let Some(expected) = row.run() {
            assert_eq!(
                run, expected,
                "case {case:?}: expected the run of {} checks the verdict counts to be \
                 {expected:?}, got {} checks {spacing:?} apart, which is {run:?}",
                row.checks(),
                row.checks()
            );
        }
        assert!(
            run <= CLOCK_OWED_SPAN,
            "case {case:?}: expected the run of {} checks to be owed inside {CLOCK_OWED_SPAN:?}, \
             got {run:?}",
            row.checks()
        );
        assert!(
            !spacing.is_zero(),
            "case {case:?}: expected the checks of the run to be spaced at all, got {spacing:?}"
        );
    }

    for (row, group) in &groups {
        let case = row.case;
        // THE CONDITION, on every row whose whole run the clock owes inside the deadline: the
        // verdict those checks reach is really reached, which is what makes the schedule above a
        // schedule really walked.
        if !row.verdict_is_waited_for() {
            let found = states(&router, case, group).await;
            assert!(
                !found.is_empty() && found.iter().all(|state| state == INITIAL),
                "case {case:?}: expected the registration to stay in {INITIAL} until the run of \
                 {} checks its own configuration asks for is in, got {found:?}",
                row.checks()
            );
            continue;
        }
        let deadline = Instant::now() + DEADLINE;
        loop {
            let found = states(&router, case, group).await;
            let settled = found.iter().any(|state| state == HEALTHY);
            if settled || Instant::now() >= deadline {
                assert!(
                    settled,
                    "case {case:?}: expected the registration to leave {INITIAL} for the verdict \
                     its run of {} checks makes, got {found:?}",
                    row.checks()
                );
                break;
            }
            ::tokio::time::sleep(POLL).await;
        }
    }

    // Nothing above depends on the engine outliving the router; naming it keeps the store the
    // schedule was read from alive for the whole run.
    drop::<Arc<engine::InMemoryEngine>>(engine);
}
