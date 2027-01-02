// SPDX-License-Identifier: CC0-1.0

//! That the health checks of a registration are really MADE, and that they are made on the
//! schedule the target group CARRIES — read over the wire, with no assertion on elapsed time
//! anywhere.
//!
//! The RULE asserted here: **a verdict is a RUN of consecutive checks —
//! `UnhealthyThresholdCount` is "the number of consecutive health check failures required
//! before considering a target unhealthy" and `HealthyThresholdCount` the successes its
//! counterpart takes — and each check of that run is a step the clock owes one SPACING after
//! the one before it, the first of them one spacing into the checking; and that spacing is the
//! cadence the CALLER asked for, the group's own `HealthCheckIntervalSeconds` ("the approximate
//! amount of time, in seconds, between health checks of an individual target"), because a
//! client configures a cadence precisely to decide how fast this one signal may move, and
//! nothing shortens it short of the point where the whole run would outlast every poll loop a
//! client runs — the span this emulator settles a clock-owed move in (`elb::MAX_VERDICT_RUN`),
//! past which the run is paced into that span rather
//! than left beyond reach. A group
//! whose create asked for no cadence at all carries the documented default as a value a read
//! answers rather than a wait a client is on, so its checks come at the span this emulator owes
//! a transition of its own in, held so the whole run its thresholds count still fits one such
//! span.**
//!
//! Why it matters: `DescribeTargetHealth` is the only signal a client has for whether a load
//! balancer will route to a target, and a chain built on it — a deployment gate, a blue/green
//! cutover, a scheduler waiting to count a task towards its service's healthy total — settles
//! only once that signal has moved. A verdict published sooner than the run of checks it is
//! counted from could have been made is a verdict no load balancer could have reached.
//!
//! How it is asserted WITHOUT a clock assertion: the stored schedule is read out of the one
//! store the handlers write, against the crate's own reading of the group's spacing, so nothing
//! here restates the handler's arithmetic; and the verdict the checks really reach is POLLED
//! for until it arrives or a generous deadline passes. The condition is the state the
//! registration reaches, never how fast this host reached it.
//!
//! The rows differ along what the rule generalises over: the cadence the group was created with
//! (the shortest the member admits, the documented default written by hand, a minute, and the
//! longest it admits), a group created with no cadence at all, and the thresholds the verdict's
//! run is counted to. The SCHEDULE is asserted for every row; the verdict is waited for on the
//! rows whose run the clock owes inside the deadline below, which is what makes the schedule a
//! schedule really walked. What a READ reports for the member is untouched by any of it and is
//! the subject of `health_check_cadence_is_the_configured_one.rs` beside this one.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::state as elb;
use smithy_server_runtime::MultiServiceRouter;

use crate::listener_rules::{create_listener, create_load_balancer};
use crate::provisioning_loop::{action, call, emulator, first_text, health_block, members, p};

/// How long a verdict is waited for, and how often it is looked for. Generous: the deadline is
/// only here so a failure is a failure rather than a hang — the wait looks for its CONDITION.
const DEADLINE: Duration = Duration::from_secs(90);
const POLL: Duration = Duration::from_millis(50);

/// The `TargetHealthStateEnum` value this suite polls for.
const HEALTHY: &str = "healthy";

/// The network the target groups are created in, and the instance every group registers. The
/// account's EC2 inventory holds nothing for either — only this service is mounted — so a check
/// of such a registration observes nothing contradicting it and passes, which is what makes the
/// `healthy` below the finding of a check that was really made.
const VPC: &str = "vpc-0cadence00000007";
const TARGET: &str = "i-0aaaaaaaaaaaaaad1";

/// One row: the case, the `HealthCheckIntervalSeconds` the create carries (`None` for a create
/// that names none at all, which is left at the documented default), and the
/// `(HealthyThresholdCount, UnhealthyThresholdCount)` the verdict's run is counted to.
type Row = (&'static str, Option<&'static str>, (&'static str, &'static str));

/// The cadences and thresholds the rows drive: the ends of the member's published range ("the
/// range is 5-300"), the cadence AWS documents as the default, a minute, a create naming no
/// cadence, and the ends of the threshold range ("the range is 2-10").
const ROWS: [Row; 6] = [
    ("the shortest cadence the member admits", Some("5"), ("2", "2")),
    ("the documented default cadence", Some("30"), ("2", "2")),
    ("a one-minute cadence", Some("60"), ("2", "2")),
    (
        "the longest cadence the member admits",
        Some("300"),
        ("2", "2"),
    ),
    ("no cadence asked for at all", None, ("2", "2")),
    (
        "the longest cadence at the most consecutive checks the thresholds admit",
        Some("300"),
        ("10", "10"),
    ),
];

/// The longest spacing the checks of a row may come at: the crate's own ceiling on the whole run
/// of checks either of the row's thresholds counts (`elb::spacing_ceiling`), read from the crate
/// rather than re-derived here. A row whose cadence fits under that ceiling is checked at exactly
/// that cadence.
fn ceiling_of(row: &Row) -> Duration {
    let count = |threshold: &str| threshold.parse::<i32>().expect("the row states a threshold");
    elb::spacing_ceiling(count(row.2 .0), count(row.2 .1))
}

/// The spacing one row's checks really come at: the cadence its create asked for, held to
/// [`ceiling_of`], and the span this emulator owes a transition of its own in for a row that asked
/// for no cadence.
fn spacing_of(row: &Row) -> Duration {
    row.1.map_or(elb::SETTLE_AFTER.min(ceiling_of(row)), |interval| {
        Duration::from_secs(interval.parse::<u64>().expect("the row states a cadence"))
            .min(ceiling_of(row))
    })
}

/// Create an HTTP target group under one row's schedule, and answer its ARN.
async fn target_group(router: &MultiServiceRouter, row: &Row, name: &str) -> String {
    let (case, interval, (healthy, unhealthy)) = row;
    let mut form = action("CreateTargetGroup");
    form.push(p("Name", name));
    form.push(p("Protocol", "HTTP"));
    form.push(p("Port", "80"));
    form.push(p("TargetType", "instance"));
    form.push(p("VpcId", VPC));
    if let Some(interval) = interval {
        form.push(p("HealthCheckIntervalSeconds", interval));
    }
    form.push(p("HealthCheckTimeoutSeconds", "2"));
    form.push(p("HealthyThresholdCount", healthy));
    form.push(p("UnhealthyThresholdCount", unhealthy));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from CreateTargetGroup, got {} body {}",
        reply.status, reply.body
    );
    reply
        .text("TargetGroupArn")
        .unwrap_or_else(|| panic!("case {case:?}: no TargetGroupArn in {}", reply.body))
}

/// Attach a load balancer to `group` — which is what starts its checks — and register [`TARGET`]
/// with it.
async fn attach_and_register(router: &MultiServiceRouter, case: &str, slug: &str, group: &str) {
    let balancer = create_load_balancer(router, &format!("cadence-{slug}-alb")).await;
    create_listener(router, &balancer, group, 80).await;
    let mut form = action("RegisterTargets");
    form.push(p("TargetGroupArn", group));
    form.push(p("Targets.member.1.Id", TARGET));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from RegisterTargets, got {} body {}",
        reply.status, reply.body
    );
}

/// The `TargetHealth$State` of every registration the target group `arn` holds, as a client
/// reads it.
async fn states(router: &MultiServiceRouter, case: &str, arn: &str) -> Vec<String> {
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
        // The health's own element, because the override beside it carries members of the same
        // names ([`health_block`]).
        .map(|description| first_text(&health_block(description), "State").unwrap_or_default())
        .collect()
}

/// `(the instant the registration was made, the instant its next check is due, the spacing the
/// group's checks come at)` for the one registration of `arn`, read out of the store the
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

/// RULE: a registration's checks are spaced by the cadence its own target group carries, the
/// first of them is owed one such spacing into the checking, and the verdict its run of checks
/// reaches is really reached — polled for over the wire on the rows whose run the clock owes
/// inside the deadline below.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_checks_of_a_registration_are_made_on_the_cadence_its_group_carries() {
    let (router, engine) = emulator();

    // Every group stood up and registered before anything is waited for, so their checks run on
    // the one clock rather than one row waiting out the next row's setup.
    let mut groups: Vec<(&Row, String)> = Vec::new();
    for (index, row) in ROWS.iter().enumerate() {
        let group = target_group(&router, row, &format!("cadence-window-{index}-tg")).await;
        attach_and_register(&router, row.0, &format!("window-{index}"), &group).await;
        groups.push((row, group));
    }

    // The run of checks a verdict takes, past which a row's verdict is waited for rather than
    // only its schedule read: a row is waited on only where the schedule its own configuration
    // asks for puts the whole run well inside the deadline above.
    let waited_for = |row: &Row| {
        let spacing = spacing_of(row);
        let checks = row.2 .0.parse::<u32>().expect("the row states a threshold");
        spacing * checks * 3 <= DEADLINE
    };

    for (row, group) in &groups {
        let (case, interval, _) = row;
        // THE SCHEDULE the group stored: the checks are spaced by the cadence the create asked
        // for — and by the span this emulator owes a transition of its own in for a create that
        // asked for none — and the first of them is owed one such spacing after the registration
        // itself is in rather than at the instant it was made, so a caller acting straight after
        // the call still reads the transient state.
        let (registered_at, checks_due_at, spacing) = scheduled(&engine, case, group);
        let configured = interval.map(|interval| {
            Duration::from_secs(interval.parse::<u64>().expect("the row states a cadence"))
        });
        // ...and every row's spacing is held under the ceiling the rule puts on the
        // whole run of checks either threshold counts ([`ceiling_of`]): the span this emulator owes
        // a move of its own in, shared out over that run.
        let expected = spacing_of(row);
        assert_eq!(
            spacing, expected,
            "case {case:?}: expected the checks {expected:?} apart, got {spacing:?}"
        );
        assert!(
            configured.is_none_or(|configured| spacing == configured.min(ceiling_of(row))),
            "case {case:?}: expected the checks the cadence the group carries ({configured:?}) \
             apart, held to {:?}, got {spacing:?}",
            ceiling_of(row)
        );
        let into = checks_due_at
            .duration_since(registered_at)
            .unwrap_or_default();
        let owed = elb::SETTLE_AFTER + spacing;
        assert_eq!(
            into, owed,
            "case {case:?}: expected the first check one spacing of {spacing:?} past the \
             registration span, {owed:?} in, got it {into:?} in"
        );
    }

    // THE CONDITION: a group whose run of checks the clock owes inside the deadline reaches the
    // finding those checks make, which is what makes the schedule above a schedule really walked.
    for (row, group) in &groups {
        let case = row.0;
        if !waited_for(row) {
            continue;
        }
        let deadline = Instant::now() + DEADLINE;
        loop {
            let found = states(&router, case, group).await;
            let settled = found.iter().any(|state| state == HEALTHY);
            if settled || Instant::now() >= deadline {
                assert!(
                    settled,
                    "case {case:?}: expected the registration to reach {HEALTHY} on the verdict \
                     its run of checks makes, got {found:?}"
                );
                break;
            }
            ::tokio::time::sleep(POLL).await;
        }
    }
}
