// SPDX-License-Identifier: CC0-1.0

//! That the `unhealthy` verdict a registration's own checks reach is never published before the
//! RUN of checks that verdict takes could have been made — read over the wire, on the schedule
//! the store holds, with no assertion on elapsed time.
//!
//! The RULE asserted here: **`UnhealthyThresholdCount` is "the number of consecutive health check
//! failures required before considering a target unhealthy" and `HealthCheckIntervalSeconds` "the
//! approximate amount of time, in seconds, between health checks of an individual target", so the
//! verdict is a run of that many checks, each one of those spacings after the one before it: the
//! earliest a registration whose checks nothing answers can be reported `unhealthy` is
//! `UnhealthyThresholdCount` of its own group's check spacings into its health checking, and until
//! that run is in it is reported in the transient `initial` the model words as the load balancer
//! still sending "the minimum number of health checks required to determine its health status"
//! (`Elb.RegistrationInProgress` while the registration is coming up, then
//! `Elb.InitialHealthChecking`). Both factors are the target group's own configuration.**
//!
//! Why it matters: a client configures a threshold and a cadence precisely to decide how fast this
//! one signal may move — to suppress flapping, to gate a deployment, or to size a health-check
//! grace period — so a verdict answered sooner than its own run of checks could have been made is
//! a verdict no load balancer could have reached, and it condemns a target that would have been
//! re-probed. Anything measuring convergence (a blue/green cutover, an Auto Scaling ELB health
//! check, a waiter) then observes a timing that cannot occur.
//!
//! How it is asserted WITHOUT a clock assertion: the verdict is POLLED for until it arrives or a
//! generous deadline passes, and what is then asserted is the SCHEDULE the store holds for the
//! registration — the instant its health checking began and the instant its next check is due,
//! which every counted check moves one spacing on. The verdict's own last check therefore sits at
//! `checks_due_at` less one spacing, and the rule says that instant is at least
//! `UnhealthyThresholdCount` spacings into the checking. Nothing here measures how fast this host
//! ran, and nothing restates the handler's arithmetic: each row states the spacing its own
//! configuration asks for, held to the pace a run a client polls for is made at
//! ([`effective_spacing`]).
//!
//! The rows differ along what the rule generalises over: the cadence the group carries crossed
//! with the run its threshold makes — the shortest cadence the member admits ("the range is
//! 5-300") at the fewest consecutive failures the threshold admits ("the range is 2-10"), the same
//! cadence at a longer run, a ten-second cadence at three of them, and a group that asked for no
//! cadence at all, whose checks come at the span this emulator owes a transition of its own in.
//!
//! What the suites beside this one hold: [`crate::health_check_schedule_window`] asserts the
//! spacing a group of any cadence stores and that the checks are really made,
//! [`crate::both_health_verdicts_settle_at_any_schedule`] that both verdicts are REACHED and hold,
//! and this crate's own `state::target_health` tests drive the run of checks on stored instants.
//! This suite is about the FLOOR under the negative verdict, over the wire.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::state as elb;
use smithy_server_runtime::MultiServiceRouter;

use crate::listener_rules::{create_listener, create_load_balancer};
use crate::provisioning_loop::{
    account, action, call, emulator, first_text, health_block, members, p, REGION,
};

/// How long a verdict is waited for, and how often it is looked for. Many times the longest run of
/// checks a row below takes, because the deadline is only here so a failure is a failure rather
/// than a hang: every wait looks for its CONDITION.
const DEADLINE: Duration = Duration::from_secs(90);
const POLL: Duration = Duration::from_millis(50);

/// The `TargetHealthStateEnum` values this suite reads: the verdict it waits for and the transient
/// state a registration is reported in while the run of checks deciding it is being made
/// (`smithy_query(query="shape",shape="TargetHealthStateEnum")`).
const UNHEALTHY: &str = "unhealthy";
const INITIAL: &str = "initial";

/// The `TargetHealthReasonEnum` values the model gives the transient state — "`Elb.
/// RegistrationInProgress` - The target is in the process of being registered with the load
/// balancer" and "`Elb.InitialHealthChecking` - The load balancer is still sending the target the
/// minimum number of health checks required to determine its health status"
/// (`smithy_query(query="doc",shape="TargetHealth",member="Reason")`).
const INITIAL_REASONS: [&str; 2] = ["Elb.RegistrationInProgress", "Elb.InitialHealthChecking"];

/// The `TargetHealthReasonEnum` values AWS reports a check NOTHING answered under: "`Target.
/// Timeout` - The health check requests timed out" and "`Target.FailedHealthChecks` - The load
/// balancer received an error while establishing a connection to the target or the target response
/// was malformed" (same member's documentation).
const UNANSWERED_REASONS: [&str; 2] = ["Target.Timeout", "Target.FailedHealthChecks"];

/// The network the target groups are created in. Only this service is mounted, so the account
/// holds no EC2 records for it: the only thing a check of these registrations can observe is the
/// port, and the workload behind each of them runs in this emulator.
const VPC: &str = "vpc-0f100000000000007";

/// The port every group takes its registration's traffic on, which is the one port the workload
/// behind it listens on.
const TRAFFIC_PORT: i32 = 80;

/// The port every group's health check is pointed at, which no workload below listens on — so
/// every check of these registrations is answered by nothing and the run of failures the threshold
/// counts really runs.
const UNSERVED_PORT: &str = "8888";

/// One row: the schedule its target group is created with, and the floor that schedule puts under
/// the verdict.
struct Row {
    case: &'static str,
    /// What this row's resources are named after.
    slug: &'static str,
    /// `HealthCheckIntervalSeconds` as the create spells it, and `None` for a create that asks for
    /// no cadence at all.
    interval: Option<&'static str>,
    /// `UnhealthyThresholdCount`: how many consecutive failing checks the verdict's run takes.
    unhealthy_threshold: u32,
    /// The spacing this row's own configuration asks its checks to come at — stated by the row, so
    /// the floor below is the rule's arithmetic rather than a restatement of the handler's. A row
    /// that asked for no cadence is checked at the span this emulator owes a transition of its own
    /// in.
    spacing: Duration,
}

/// The `HealthyThresholdCount` every row's group is created with, the other threshold a verdict
/// of these groups could be counted to.
const HEALTHY_THRESHOLD: i32 = 2;

/// The spacing one row's checks really come at: the cadence it asked for, at the value its create
/// carries, held to the widest spacing that still keeps the whole run of checks the verdict is
/// counted from inside the span this emulator settles a clock-owed move in
/// (`elb::spacing_ceiling`, read from the crate rather than re-derived) — so a row states its
/// CONFIGURATION and the floor below is that configuration's own arithmetic at the pace the run is
/// really made at. A row that asked for no cadence is checked at the span this emulator
/// owes a transition of its own in.
fn effective_spacing(row: &Row) -> Duration {
    if row.interval.is_none() {
        return row.spacing;
    }
    let unhealthy = i32::try_from(row.unhealthy_threshold).expect("a threshold fits an i32");
    row.spacing
        .min(elb::spacing_ceiling(HEALTHY_THRESHOLD, unhealthy))
}

/// The rows: both configurations the rule crosses — the cadence a group carries and the run its
/// threshold makes — kept to the runs the clock owes inside one test's wait.
const ROWS: [Row; 4] = [
    Row {
        case: "the shortest cadence the member admits at the fewest consecutive failures",
        slug: "short",
        interval: Some("5"),
        unhealthy_threshold: 2,
        spacing: Duration::from_secs(5),
    },
    Row {
        case: "the shortest cadence the member admits at five consecutive failures",
        slug: "five",
        interval: Some("5"),
        unhealthy_threshold: 5,
        spacing: Duration::from_secs(5),
    },
    Row {
        case: "a ten-second cadence at three consecutive failures",
        slug: "ten",
        interval: Some("10"),
        unhealthy_threshold: 3,
        spacing: Duration::from_secs(10),
    },
    Row {
        case: "no cadence asked for at all, at the fewest consecutive failures",
        slug: "unasked",
        interval: None,
        unhealthy_threshold: 2,
        spacing: elb::SETTLE_AFTER,
    },
];

/// One registration as `DescribeTargetHealth` reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Reported {
    state: String,
    reason: String,
    description: String,
}

/// Create the `ip` target group one row describes and answer its ARN.
async fn target_group(router: &MultiServiceRouter, row: &Row) -> String {
    let mut form = action("CreateTargetGroup");
    form.push(p("Name", &format!("floor-{}-tg", row.slug)));
    form.push(p("Protocol", "HTTP"));
    form.push(p("Port", &TRAFFIC_PORT.to_string()));
    form.push(p("TargetType", "ip"));
    form.push(p("VpcId", VPC));
    if let Some(interval) = row.interval {
        form.push(p("HealthCheckIntervalSeconds", interval));
    }
    form.push(p("HealthCheckTimeoutSeconds", "2"));
    form.push(p("HealthyThresholdCount", &HEALTHY_THRESHOLD.to_string()));
    form.push(p(
        "UnhealthyThresholdCount",
        &row.unhealthy_threshold.to_string(),
    ));
    // Pointed at a port nothing behind the registration listens on, which is what makes every
    // check of it a failing one.
    form.push(p("HealthCheckPort", UNSERVED_PORT));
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

/// Register the workload of `index` as the one target of `arn`, declaring [`TRAFFIC_PORT`] as the
/// one port it listens on — the state seam another emulated service's scheduler registers a
/// workload's target through, because no operation of this service registers a workload.
fn register_workload(engine: &Arc<engine::InMemoryEngine>, case: &str, arn: &str, index: usize) {
    let state = elb::service_state(&**engine).expect("the shared engine holds the ELBv2 store");
    let mut store = state.lock();
    let group = store
        .target_groups
        .get_mut(arn)
        .unwrap_or_else(|| panic!("case {case:?}: the store holds the target group"));
    let added = group.register_for(
        &elb::SchedulerRegistration {
            id: format!("10.91.1.{}", 10 + index),
            port: Some(TRAFFIC_PORT),
            availability_zone: None,
            workload: format!(
                "arn:aws:ecs:{REGION}:{}:task/verdict-floor/{index:016x}",
                account()
            ),
            serves_ports: Some(std::iter::once(TRAFFIC_PORT..=TRAFFIC_PORT).collect()),
            // This suite's rule is about WHEN the verdict may be published, so it declares no
            // security groups: the account's EC2 inventory holds none for this VPC either, so
            // nothing can be observed about whether a check of these registrations arrives.
            guarded_by: Vec::new().into(),
        },
        SystemTime::now(),
    );
    assert!(
        added,
        "case {case:?}: the scheduler's registration must be added"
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
            // The health's own element, because the override beside it carries members of the
            // same names ([`health_block`]).
            let health = health_block(description);
            Reported {
                state: first_text(&health, "State").unwrap_or_default(),
                reason: first_text(&health, "Reason").unwrap_or_default(),
                description: first_text(&health, "Description").unwrap_or_default(),
            }
        })
        .collect()
}

/// `(the instant health checking of the one registration of `arn` began, the instant its next
/// counted check is due, the spacing this group's checks come at)`, read out of the one store the
/// handlers write.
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

/// RULE: the `unhealthy` verdict is the finding of `UnhealthyThresholdCount` consecutive checks
/// spaced by the group's own `HealthCheckIntervalSeconds`, so it is published no sooner than that
/// many spacings into the registration's health checking, and the registration is reported in the
/// transient `initial` until then.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_unhealthy_verdict_waits_out_the_run_of_checks_its_group_asks_for() {
    let (router, engine) = emulator();
    let load_balancer = create_load_balancer(&router, "verdict-floor-alb").await;

    // Every row stood up and registered before anything is waited for, so their checks run on the
    // one clock rather than one row waiting out the next row's setup.
    let mut groups: Vec<(&Row, String)> = Vec::new();
    for (index, row) in ROWS.iter().enumerate() {
        let group = target_group(&router, row).await;
        // A listener forwarding to the group is what makes it one the load balancer checks.
        create_listener(
            &router,
            &load_balancer,
            &group,
            7100 + i32::try_from(index).expect("the row count fits an i32"),
        )
        .await;
        register_workload(&engine, row.case, &group, index);

        // The schedule the group stored, read before anything is waited for: the checks come at
        // the cadence this row asked for, and the first of them is owed one such spacing after the
        // registration itself is in rather than at the instant it was made
        // (`state::health_check_interval` states what a group that asked for no cadence at all is
        // checked at).
        let (began, first_due, spacing) = scheduled(&engine, row.case, &group);
        let expected = effective_spacing(row);
        assert_eq!(
            spacing, expected,
            "case {:?}: expected the checks {expected:?} apart, got {spacing:?}",
            row.case
        );
        let into = first_due.duration_since(began).unwrap_or_default();
        let owed = elb::SETTLE_AFTER + expected;
        assert_eq!(
            into, owed,
            "case {:?}: expected the first check one spacing of {expected:?} past the registration \
             span, {owed:?} in, got it {into:?} in",
            row.case
        );
        groups.push((row, group));
    }

    for (row, group) in &groups {
        let case = row.case;
        let floor = effective_spacing(row) * row.unhealthy_threshold;
        let (began, _, spacing) = scheduled(&engine, case, group);

        // THE CONDITION: the verdict the run of failing checks decides. Polled for — the deadline
        // is only here so a schedule that never reaches it fails rather than hangs.
        let deadline = Instant::now() + DEADLINE;
        let settled = loop {
            let found = health(&router, case, group).await;
            assert_eq!(
                found.len(),
                1,
                "case {case:?}: expected the one registration, got {found:?}"
            );
            let report = found[0].clone();
            // The schedule is read AFTER the health, so what it says about the checks counted is
            // never less than what had been counted when that health was reported.
            let (_, due_at, _) = scheduled(&engine, case, group);
            if report.state == UNHEALTHY {
                break (report, due_at);
            }
            // Short of the verdict the load balancer has not determined this registration's
            // health: nothing answers its checks, so it is never found healthy on the way there.
            assert_eq!(
                report.state, INITIAL,
                "case {case:?}: expected {INITIAL} until the run of {} checks is in, got {report:?}",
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
        let (report, due_at) = settled;

        // THE FLOOR: every counted check moves the next one a spacing on, so the verdict's own
        // last check sits one spacing before the instant now due — and that check is at least
        // `UnhealthyThresholdCount` spacings into the checking.
        let last_check = due_at
            .checked_sub(spacing)
            .expect("the clock represents the instant of the last counted check");
        let reached = last_check.duration_since(began).unwrap_or_default();
        assert!(
            reached >= floor,
            "case {case:?}: expected the {} consecutive failing checks the verdict takes to put it \
             no sooner than {floor:?} into the checking, got its last check {reached:?} in",
            row.unhealthy_threshold
        );

        // And the verdict is reported as the condition its checks found: a check nothing answered,
        // under the reason the family of load balancer performing it words that with, described.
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
