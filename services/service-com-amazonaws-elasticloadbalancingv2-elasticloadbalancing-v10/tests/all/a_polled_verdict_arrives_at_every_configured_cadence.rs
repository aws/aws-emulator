// SPDX-License-Identifier: CC0-1.0

//! That a client POLLING `DescribeTargetHealth` for the verdict of a target group's own health
//! checks reaches it — whatever cadence and threshold that group was created with — and that a
//! registration returned to service by a re-registration keeps the verdict those checks had
//! already reached, driven over the wire exactly as a client drives it.
//!
//! RULE under test: **the verdict a registration's health checks decide is a move only the CLOCK
//! makes, so it is owed inside a span this emulator chooses: the run keeps the SHAPE the
//! configuration gives it — `UnhealthyThresholdCount`/`HealthyThresholdCount` consecutive checks
//! ("the number of consecutive health check failures required before considering a target
//! unhealthy", range 2-10), each one `HealthCheckIntervalSeconds` after the one before it ("the
//! approximate amount of time, in seconds, between health checks of an individual target", range
//! 5-300), the first of them one such spacing after the registration itself is in — and the whole
//! of that run ends inside the span a clock-owed move is settled in, at the widest spacing that
//! fits where the configured cadence would carry it further. What a READ reports for the cadence is
//! untouched by that pacing, and a registration a deregistration put in `draining` and a
//! re-registration returned to service is the SAME registration, so it keeps the verdict its
//! checks reached rather than starting a fresh run.**
//!
//! Why it matters: `DescribeTargetHealth` is the one signal a deployment, a diagnosis or a
//! rollback gate has for whether the load balancer will route to a target, and every such client
//! is a poll loop — it registers, waits for the verdict, and only then does anything else. A run
//! held to the minutes the real service spends on it never ends inside any such loop: the client
//! cannot tell "still checking" from "will never finish" and everything behind that read is
//! unreachable, which is worse than a verdict reached sooner than the configured arithmetic says.
//! The same client then re-states the registrations it is diagnosing — deregister, register the
//! addresses it means to inspect — and a restatement that threw away the verdict would put it
//! back at the start of the run it had just waited out.
//!
//! The rows differ along what the rule generalises over: the cadence a create carries (both
//! published bounds of the member, the documented default, one in between that no recording of
//! this emulator cites, and a create that asks for none at all) crossed with the run its
//! thresholds count (both published bounds of the threshold range, one between them, and the
//! three-failure run a deployed estate's template writes); and, for the restatement, whether the
//! drain the deregistration started is still in progress when the registration is re-stated or
//! has already taken the registration out of the group.
//!
//! Nothing here asserts on elapsed time: the SCHEDULE is read out of the one store the handlers
//! write and held against the arithmetic each row's own configuration states, and every verdict is
//! POLLED for under a deadline that is there only so a run nothing will finish is a reported
//! failure rather than a hang.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::state as elb;
use smithy_server_runtime::MultiServiceRouter;

use crate::listener_rules::{create_listener, create_load_balancer};
use crate::provisioning_loop::{action, call, emulator, first_text, health_block, members, p};

/// How long a verdict is waited for, and how often it is looked for. Many times the longest run
/// any row below makes: the deadline is only here so a run that never reaches its verdict fails
/// the row instead of hanging it.
const DEADLINE: Duration = Duration::from_secs(90);
const POLL: Duration = Duration::from_millis(50);

/// The span this emulator owes a move of its own clock in — stated HERE rather than read back from
/// the handler, so what the rows are held to is the rule's arithmetic and not a restatement of the
/// code's.
const CLOCK_OWED_SPAN: Duration = Duration::from_secs(3);

/// The `TargetHealthStateEnum` values this suite polls for and reads on the way
/// (`smithy_query(query="shape",shape="TargetHealthStateEnum")`): the transient state a
/// registration is reported in while the run deciding it is being made, and the two verdicts that
/// run can decide.
const INITIAL: &str = "initial";
const SETTLED: [&str; 2] = ["healthy", "unhealthy"];

/// The attribute that holds how long a deregistering target drains
/// (`TargetGroupAttribute$Key`'s own catalog).
const DRAIN_ATTRIBUTE: &str = elb::DEREGISTRATION_DELAY_ATTRIBUTE;

/// The network every group below is created in, and the instance each one registers.
const VPC: &str = "vpc-0polledrun00001";
const TARGET: &str = "i-0aaaaaaaaaaaaaf42";

/// One row of the verdict table: the cadence the create asks for (`None` for a create that asks
/// for none at all), the `HealthCheckTimeoutSeconds` that cadence admits (the service refuses a
/// timeout above the interval) and the `(HealthyThresholdCount, UnhealthyThresholdCount)` the run
/// is counted to.
struct Row {
    case: &'static str,
    slug: &'static str,
    interval: Option<&'static str>,
    timeout: &'static str,
    thresholds: (&'static str, &'static str),
}

/// The rows: every cadence the member admits at the ends of its range, the documented default at
/// the run a deployed estate's template writes, one cadence between the bounds at a run between
/// them, and a create that asks for no cadence at all.
const ROWS: [Row; 5] = [
    Row {
        case: "the documented default cadence at three consecutive failures",
        slug: "deployed",
        interval: Some("30"),
        timeout: "10",
        thresholds: ("2", "3"),
    },
    Row {
        case: "the shortest cadence the member admits at the fewest consecutive checks",
        slug: "short",
        interval: Some("5"),
        timeout: "2",
        thresholds: ("2", "2"),
    },
    Row {
        case: "a cadence between the bounds at a run between them",
        slug: "mid",
        interval: Some("42"),
        timeout: "10",
        thresholds: ("5", "5"),
    },
    Row {
        case: "the longest cadence the member admits at the most consecutive checks",
        slug: "longest",
        interval: Some("300"),
        timeout: "120",
        thresholds: ("10", "10"),
    },
    Row {
        case: "no cadence asked for at all",
        slug: "unasked",
        interval: None,
        timeout: "10",
        thresholds: ("2", "2"),
    },
];

impl Row {
    /// How many checks the LONGEST run either of this row's thresholds counts takes, which is the
    /// run a client may be waiting on.
    fn checks(&self) -> u32 {
        let count = |text: &str| text.parse::<u32>().expect("the row states a threshold");
        count(self.thresholds.0).max(count(self.thresholds.1)).max(1)
    }

    /// The cadence this row's create asked for, and `None` for one that asked for none.
    fn asked_for(&self) -> Option<Duration> {
        self.interval.map(|interval| {
            Duration::from_secs(interval.parse::<u64>().expect("the row states a cadence"))
        })
    }

    /// The spacing this row's checks come at where its create asked for a cadence: that cadence,
    /// held to the widest spacing that keeps the whole run — the checks the threshold counts and
    /// the one more step a client waiting on the move may arrive on — inside the span a clock-owed
    /// move is settled in. `None` for a row that asked for no cadence at all.
    fn asked_spacing(&self) -> Option<Duration> {
        self.asked_for()
            .map(|cadence| cadence.min(CLOCK_OWED_SPAN / (self.checks() + 1)))
    }

    /// The whole run this row's verdict is counted from where its create asked for a cadence: as
    /// many of those spacings as the threshold counts. `None` for a row that asked for no cadence
    /// at all, whose run is a move this emulator makes on its own clock and is only bounded
    /// ([`CLOCK_OWED_SPAN`]).
    fn run(&self) -> Option<Duration> {
        self.asked_spacing().map(|spacing| spacing * self.checks())
    }
}

/// Create one row's target group and answer its ARN.
async fn target_group(router: &MultiServiceRouter, row: &Row) -> String {
    let mut form = action("CreateTargetGroup");
    form.push(p("Name", &format!("polled-run-{}-tg", row.slug)));
    form.push(p("Protocol", "HTTP"));
    form.push(p("Port", "80"));
    form.push(p("TargetType", "instance"));
    form.push(p("VpcId", VPC));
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

/// Put a load balancer in front of `group` — which is what starts the checks of its registrations
/// — and register [`TARGET`] with it.
async fn attach_and_register(router: &MultiServiceRouter, case: &str, group: &str, port: i32) {
    let balancer = create_load_balancer(router, &format!("polled-run-{port}-alb")).await;
    create_listener(router, &balancer, group, port).await;
    register(router, case, group).await;
}

/// Register [`TARGET`] with `group`.
async fn register(router: &MultiServiceRouter, case: &str, group: &str) {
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

/// Deregister [`TARGET`] from `group`.
async fn deregister(router: &MultiServiceRouter, case: &str, group: &str) {
    let mut form = action("DeregisterTargets");
    form.push(p("TargetGroupArn", group));
    form.push(p("Targets.member.1.Id", TARGET));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from DeregisterTargets, got {} body {}",
        reply.status, reply.body
    );
}

/// Write `seconds` onto `group`'s drain, as a caller that wants a drain of its own does.
async fn write_drain(router: &MultiServiceRouter, case: &str, group: &str, seconds: &str) {
    let mut form = action("ModifyTargetGroupAttributes");
    form.push(p("TargetGroupArn", group));
    form.push(p("Attributes.member.1.Key", DRAIN_ATTRIBUTE));
    form.push(p("Attributes.member.1.Value", seconds));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from ModifyTargetGroupAttributes, got {} body {}",
        reply.status, reply.body
    );
}

/// Every `TargetHealth$State` `DescribeTargetHealth` reports for `group`.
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
        // of the same names.
        .map(|description| first_text(&health_block(description), "State").unwrap_or_default())
        .collect()
}

/// What `DescribeTargetGroups` reports for `group`'s cadence, which a client reads back to
/// confirm the configuration it deployed.
async fn reported_cadence(router: &MultiServiceRouter, case: &str, group: &str) -> String {
    let mut form = action("DescribeTargetGroups");
    form.push(p("TargetGroupArns.member.1", group));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from DescribeTargetGroups, got {} body {}",
        reply.status, reply.body
    );
    first_text(&reply.body, "HealthCheckIntervalSeconds")
        .unwrap_or_else(|| panic!("case {case:?}: no cadence in {}", reply.body))
}

/// `(the instant the one registration of `group` was made, the instant its next counted check is
/// due, the spacing this group's checks come at)`, read out of the one store the handlers write.
fn scheduled(
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    group: &str,
) -> (SystemTime, SystemTime, Duration) {
    let state = elb::service_state(&**engine).expect("the shared engine holds the ELBv2 store");
    let store = state.lock();
    let held = store
        .target_groups
        .get(group)
        .unwrap_or_else(|| panic!("case {case:?}: the store holds the target group"));
    let target = held
        .targets
        .values()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: the group holds the registration"));
    (
        target.registered_at,
        target.checks_due_at,
        elb::health_check_interval(held),
    )
}

/// Poll `group` until every registration it reports is in one of the states `wanted` names, and
/// answer those states. Polls for the CONDITION: nothing here asserts how long it took.
async fn reaching(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    wanted: &[&str],
) -> Vec<String> {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let found = states(router, case, group).await;
        if !found.is_empty() && found.iter().all(|state| wanted.contains(&state.as_str())) {
            return found;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected every registration to reach one of {wanted:?}, got {found:?}"
        );
        ::tokio::time::sleep(POLL).await;
    }
}

/// RULE: a client polling `DescribeTargetHealth` reaches the verdict its group's checks decide at
/// every cadence and threshold a create may carry — the run keeping the shape the configuration
/// gives it, inside the span such a client is held at — while the read still reports the cadence
/// the create asked for.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_polled_verdict_arrives_at_every_configured_cadence() {
    let (router, engine) = emulator();

    // Every row's group is stood up, routed to and registered before anything is waited for, so
    // the rows' checks run on the one clock rather than one row waiting out the next row's setup.
    let mut groups: Vec<(&Row, String)> = Vec::new();
    for (index, row) in ROWS.iter().enumerate() {
        let group = target_group(&router, row).await;
        let port = 8_400 + i32::try_from(index).expect("the row count fits an i32");
        attach_and_register(&router, row.case, &group, port).await;
        groups.push((row, group));
    }

    for (row, group) in &groups {
        let case = row.case;

        // What a READ answers for the cadence is the value the create asked for: the pacing below
        // changes nothing a client reads back.
        if let Some(interval) = row.interval {
            let carried = reported_cadence(&router, case, group).await;
            assert_eq!(
                carried, interval,
                "case {case:?}: expected the group to report the cadence its create asked for, \
                 got {carried:?}"
            );
        }

        // THE SHAPE of the run, read off the stored schedule: its checks come one spacing apart
        // and the FIRST of them is one spacing after the registration itself is in rather than at
        // the instant it was made — so the verdict is the finding of a run of checks and never of
        // a single probe, and a caller acting straight after the call still reads the transient
        // state.
        let (registered_at, first_due, spacing) = scheduled(&engine, case, group);
        let into = first_due.duration_since(registered_at).unwrap_or_default();
        let owed = elb::SETTLE_AFTER + spacing;
        assert_eq!(
            into, owed,
            "case {case:?}: expected the first check one spacing of {spacing:?} past the \
             registration span, {owed:?} in, got it {into:?} in"
        );
        assert!(
            !spacing.is_zero(),
            "case {case:?}: expected the checks of the run to be spaced at all, got {spacing:?}"
        );

        // THE RUN: as many of those spacings as the threshold counts, which is the cadence the
        // create asked for wherever the whole run fits the span a clock-owed move is settled in,
        // and the pace that keeps it inside that span past it.
        let run = spacing * row.checks();
        match (row.asked_spacing(), row.run()) {
            (Some(asked), Some(owed)) => {
                assert_eq!(
                    run, owed,
                    "case {case:?}: expected the run of {} checks the verdict counts to be \
                     {owed:?}, got {} checks {spacing:?} apart, which is {run:?}",
                    row.checks(),
                    row.checks()
                );
                assert_eq!(
                    spacing, asked,
                    "case {case:?}: expected the checks the cadence its create asked for apart, \
                     held to the pace that keeps the whole run inside {CLOCK_OWED_SPAN:?}, got \
                     {spacing:?}"
                );
            }
            _ => assert!(
                run <= CLOCK_OWED_SPAN,
                "case {case:?}: expected the run of a group that asked for no cadence to be owed \
                 inside {CLOCK_OWED_SPAN:?}, got {run:?}"
            ),
        }
    }

    // THE CONDITION, on every row: a poll of `DescribeTargetHealth` reaches the verdict the run
    // decided. Polled for — nothing here asserts how long it took, only that a poll reaches it.
    for (row, group) in &groups {
        reaching(&router, row.case, group, &SETTLED).await;
    }

    // Nothing above depends on the engine outliving the router; naming it keeps the store the
    // schedule was read from alive for the whole run.
    drop::<Arc<engine::InMemoryEngine>>(engine);
}

/// One row of the restatement table: the drain the group carries when the registration is
/// deregistered, and whether that drain is still in progress when the registration is re-stated.
struct Restated {
    case: &'static str,
    slug: &'static str,
    /// The value written for `deregistration_delay.timeout_seconds`, `None` for a group no caller
    /// wrote one on — whose drain is the span this emulator owes a transition of its own in, so
    /// the registration really does leave the group while the row waits for it to.
    drain: Option<&'static str>,
    /// Whether the drain is still in progress when `RegisterTargets` arrives, which is what
    /// decides whether the registration is the one that was there or a new one.
    still_draining: bool,
}

/// The rows: a drain so long it cannot run out inside this test, and a drain the row waits out
/// until the group is empty.
const RESTATEMENTS: [Restated; 2] = [
    Restated {
        case: "a drain still in progress when the registration is re-stated",
        slug: "held",
        drain: Some("3600"),
        still_draining: true,
    },
    Restated {
        case: "a drain that took the registration out of the group first",
        slug: "gone",
        drain: None,
        still_draining: false,
    },
];

/// RULE: a registration a deregistration put in `draining` and a re-registration returned to
/// service is the SAME registration — the checks of it never stopped, so it keeps the verdict they
/// reached — while a key the group no longer holds is a new registration whose own run of checks
/// begins then.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_re_registration_keeps_the_verdict_a_drain_did_not_interrupt() {
    let (router, _engine) = emulator();

    // Both rows are stood up and registered before either verdict is waited for, so they are
    // decided on the one clock.
    let mut groups: Vec<(&Restated, String)> = Vec::new();
    for (index, row) in RESTATEMENTS.iter().enumerate() {
        let group = target_group(
            &router,
            &Row {
                case: row.case,
                slug: row.slug,
                // The cadence and run a deployed estate's template writes, so the run is long
                // enough that a registration whose checks start afresh is still undecided when
                // this row reads it.
                interval: Some("30"),
                timeout: "10",
                thresholds: ("2", "3"),
            },
        )
        .await;
        let port = 8_500 + i32::try_from(index).expect("the row count fits an i32");
        attach_and_register(&router, row.case, &group, port).await;
        if let Some(drain) = row.drain {
            write_drain(&router, row.case, &group, drain).await;
        }
        groups.push((row, group));
    }

    for (row, group) in &groups {
        let case = row.case;
        // The verdict the group's own checks reached, polled for rather than waited out.
        let verdict = reaching(&router, case, group, &SETTLED).await;
        let settled = verdict
            .first()
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: the group reports its registration"));

        deregister(&router, case, group).await;
        if !row.still_draining {
            // The condition this row needs before it re-states anything: the registration has
            // really left the group, which is what makes the re-registration a new one.
            let deadline = Instant::now() + DEADLINE;
            loop {
                let found = states(&router, case, group).await;
                if found.is_empty() {
                    break;
                }
                assert!(
                    Instant::now() < deadline,
                    "case {case:?}: expected the drain to take the registration out of the \
                     group, got {found:?}"
                );
                ::tokio::time::sleep(POLL).await;
            }
        }

        register(&router, case, group).await;

        let found = states(&router, case, group).await;
        if row.still_draining {
            assert_eq!(
                found,
                vec![settled.clone()],
                "case {case:?}: expected the re-stated registration to keep the {settled:?} its \
                 checks reached, got {found:?}"
            );
        } else {
            assert_eq!(
                found,
                vec![INITIAL.to_string()],
                "case {case:?}: expected a registration the group no longer held to begin its own \
                 run of checks, got {found:?}"
            );
        }
    }
}
