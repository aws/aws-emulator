// SPDX-License-Identifier: CC0-1.0

//! Every wait a client polling a target group is held at is the wait that client's OWN
//! configuration asks for, and a wait it configured nothing for terminates inside a span this
//! emulator chooses — driven over the wire exactly as a
//! client drives it (`CreateTargetGroup`, `CreateListener`, `RegisterTargets`,
//! `ModifyTargetGroupAttributes`, `DeregisterTargets`, `DescribeTargetHealth`).
//!
//! RULE: **a wait a caller CONFIGURED is the wait it observes for as long as a client polling for
//! it can reach it, and a wait this emulator holds a
//! client's own poll at without being asked for one is owed a span of this emulator's own, never
//! the many minutes the real service takes.** Two such waits belong to a target group,
//! and this suite tables both:
//!
//! * the VERDICT of a registration's health checks. The run is the group's own threshold —
//!   `UnhealthyThresholdCount` is "the number of consecutive health check failures required
//!   before considering a target unhealthy" and `HealthyThresholdCount` the successes its
//!   counterpart takes — and the checks of that run come one spacing apart, that spacing being
//!   the cadence the caller asked for (`HealthCheckIntervalSeconds`, "the approximate amount of
//!   time, in seconds, between health checks of an individual target") at exactly the value the
//!   create carries. A group that asked for NO cadence is waiting on no such number — the figure
//!   its create materialised is a default a READ answers — so its checks come at the span this
//!   emulator owes a transition of its own in, held so the whole run falls inside one such span
//!   (`elb::MAX_VERDICT_RUN`), and `DescribeTargetHealth` reaches a settled verdict inside one
//!   poll loop. A group that asked for a cadence is reported in the transient `initial` until
//!   the run its own configuration asks for is in — that run being paced into that same span
//!   where its own cadence would carry it beyond every such loop;
//! * the DRAIN a deregistration waits out. A caller that WROTE
//!   `deregistration_delay.timeout_seconds` is waiting out exactly the value it wrote, down to
//!   the zero the attribute admits; a group no caller wrote it on is waiting on no span of its
//!   own — the figure the collection reports for it is a default a READ answers — so its
//!   registration leaves the group at the span this emulator owes a transition of its own in,
//!   and a client that deregisters and polls for the group to empty reads it empty.
//!
//! Why it matters: a client deploys a target group with the cadence its own runbook asks for —
//! half a minute between checks, a handful of consecutive failures before a target is condemned
//! — and then waits for the verdict before it diagnoses anything; the same client deregisters the
//! targets it has condemned and waits for the group to empty before tearing it down. Held to the
//! real service's spans, both waits outlast every poll loop a client runs, so the client cannot
//! tell "still working" from "will never finish" and nothing behind those two reads is ever
//! reached.
//!
//! The rows differ along what the rule generalises over: for the verdict, the cadence the group
//! carries (the shortest the member admits, the documented default, the longest it admits, and
//! none at all) crossed with the run its thresholds count (the fewest either admits, the run a
//! client that wants three strikes writes, and the most the member admits); for the drain, the
//! delay the group carries (none written at all, the documented default written by hand, a
//! minute, and the zero the attribute admits). Nothing here asserts on elapsed time: each leg
//! polls for its CONDITION under a deadline that is only there so a wait nothing will satisfy is
//! a reported failure rather than a hang — and a row whose own configuration puts its run beyond
//! that deadline is held to the transient state instead, which is the same rule read from the
//! other end.

use std::time::{Duration, Instant};

use service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::state as elb;
use smithy_server_runtime::MultiServiceRouter;

use crate::listener_rules::{create_listener, create_load_balancer};
use crate::provisioning_loop::{action, call, emulator, first_text, health_block, members, p};

/// How long a leg waits for the state it polls for, and how often it looks again. Generous: the
/// deadline is the backstop that turns a wait nothing will satisfy into a readable failure.
const DEADLINE: Duration = Duration::from_secs(90);
const POLL: Duration = Duration::from_millis(100);

/// The network the groups are created in, and the two addresses every `ip` group registers:
/// addresses inside that network that nothing answers on, which is what makes every check of
/// them a failing one.
const VPC: &str = "vpc-0wait00000000007";
const ADDRESSES: [&str; 2] = ["10.80.4.37", "10.80.8.112"];

/// The port the groups take traffic on, and the port their checks are pointed at — nothing
/// listens on either, so the run of failures each group's threshold counts really runs.
const TRAFFIC_PORT: &str = "443";

/// The `TargetHealthStateEnum` values this suite polls for and reads on the way
/// (`smithy_query(query="shape",shape="TargetHealthStateEnum")`): the transient state a
/// registration is reported in while the run of checks deciding it is being made, and the two
/// verdicts that run can decide.
const INITIAL: &str = "initial";
const SETTLED: [&str; 2] = ["healthy", "unhealthy"];

/// The attribute that holds how long a deregistering target drains, from
/// `TargetGroupAttribute$Key`'s own catalog.
const DRAIN_ATTRIBUTE: &str = elb::DEREGISTRATION_DELAY_ATTRIBUTE;

/// One row of the verdict table: the cadence the create asks for (`None` for a create that asks
/// for none at all) and the `(HealthyThresholdCount, UnhealthyThresholdCount)` its run is counted
/// to.
struct Verdict {
    case: &'static str,
    slug: &'static str,
    interval: Option<&'static str>,
    /// `HealthCheckTimeoutSeconds`, which the service refuses at or above the cadence ("health
    /// check interval must be greater than the timeout"), so a row carries the one its own
    /// cadence admits.
    timeout: &'static str,
    thresholds: (&'static str, &'static str),
}

/// The verdict rows: the cadence a deployed template really writes beside the ends of the
/// member's published range and a create that writes none, each crossed with a run its
/// thresholds count.
const VERDICTS: [Verdict; 5] = [
    Verdict {
        // A cadence a client that wants a fast verdict writes: its whole run is a handful of
        // seconds.
        case: "a five-second cadence at the fewest checks either threshold admits",
        slug: "short",
        interval: Some("5"),
        timeout: "2",
        thresholds: ("2", "2"),
    },
    Verdict {
        // The configuration a deployed estate carries: half a minute between checks and three
        // consecutive failures before a target is condemned.
        case: "the documented default cadence at three consecutive failures",
        slug: "deployed",
        interval: Some("30"),
        timeout: "10",
        thresholds: ("2", "3"),
    },
    Verdict {
        case: "the longest cadence the member admits at the fewest checks",
        slug: "long",
        interval: Some("300"),
        timeout: "120",
        thresholds: ("2", "2"),
    },
    Verdict {
        case: "the longest cadence the member admits at the most checks it admits",
        slug: "longest",
        interval: Some("300"),
        timeout: "120",
        thresholds: ("10", "10"),
    },
    Verdict {
        case: "no cadence asked for at all",
        slug: "unasked",
        interval: None,
        timeout: "10",
        thresholds: ("2", "2"),
    },
];

impl Verdict {
    /// How many checks the LONGEST run either of this row's thresholds counts takes, which is the
    /// run this row's cadence is walked through.
    fn longest_run(&self) -> u32 {
        let count = |text: &str| text.parse::<u32>().expect("the row states a threshold");
        count(self.thresholds.0).max(count(self.thresholds.1)).max(1)
    }

    /// The spacing this row's checks really come at: the cadence it asked for, at the value its
    /// create carries, held to the widest spacing that still keeps the whole run of checks inside
    /// the span this emulator settles a clock-owed move in ([`elb::spacing_ceiling`]). A row
    /// that asked for no cadence is checked at the span this emulator owes a transition of its own
    /// in, held to that same ceiling — read from the crate rather than re-derived, so a row states
    /// its CONFIGURATION and the rule's arithmetic stays the rule's.
    fn spacing(&self) -> Duration {
        let count = |text: &str| text.parse::<i32>().expect("the row states a threshold");
        let ceiling = elb::spacing_ceiling(count(self.thresholds.0), count(self.thresholds.1));
        self.interval
            .map_or(elb::SETTLE_AFTER.min(ceiling), |interval| {
                Duration::from_secs(interval.parse::<u64>().expect("the row states a cadence"))
                    .min(ceiling)
            })
    }

    /// Whether the whole run this row's own configuration asks for is owed well inside
    /// [`DEADLINE`], which is what decides whether the verdict is polled for or the transient
    /// state it is still in is asserted instead.
    fn verdict_is_waited_for(&self) -> bool {
        self.spacing() * self.longest_run() * 3 <= DEADLINE
    }
}

/// One row of the drain table: the delay written onto the group (`None` for a group no caller
/// writes one on) and whether the deregistered registration is still in the group right after the
/// call that deregistered it.
struct Drain {
    case: &'static str,
    slug: &'static str,
    written: Option<&'static str>,
    /// Whether a read taken straight after the deregistration still reports the registration
    /// `draining`: a drain the caller asked for is one it observes, and only the zero the
    /// attribute admits takes the registration away at once.
    drains: bool,
}

/// The drain rows: no delay written at all, the documented default written by hand, a minute,
/// and the zero the attribute admits.
const DRAINS: [Drain; 4] = [
    Drain {
        case: "no drain written at all",
        slug: "unwritten",
        written: None,
        drains: true,
    },
    Drain {
        case: "the documented default written by hand",
        slug: "default",
        written: Some("300"),
        drains: true,
    },
    Drain {
        case: "a one-minute drain",
        slug: "minute",
        written: Some("60"),
        drains: true,
    },
    Drain {
        case: "no delay at all",
        slug: "zero",
        written: Some("0"),
        drains: false,
    },
];

/// Create the `ip` target group a row describes and answer its ARN.
async fn create_group(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    interval: Option<&str>,
    timeout: &str,
    thresholds: (&str, &str),
) -> String {
    let mut form = action("CreateTargetGroup");
    form.push(p("Name", name));
    form.push(p("Protocol", "HTTPS"));
    form.push(p("Port", TRAFFIC_PORT));
    form.push(p("TargetType", "ip"));
    form.push(p("VpcId", VPC));
    form.push(p("HealthCheckProtocol", "HTTPS"));
    form.push(p("HealthCheckPort", TRAFFIC_PORT));
    form.push(p("HealthCheckPath", "/_cluster/health"));
    if let Some(interval) = interval {
        form.push(p("HealthCheckIntervalSeconds", interval));
    }
    form.push(p("HealthCheckTimeoutSeconds", timeout));
    form.push(p("HealthyThresholdCount", thresholds.0));
    form.push(p("UnhealthyThresholdCount", thresholds.1));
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

/// Register both addresses with `group`, on the port the group takes traffic on.
async fn register(router: &MultiServiceRouter, case: &str, group: &str) {
    let mut form = action("RegisterTargets");
    form.push(p("TargetGroupArn", group));
    for (index, address) in ADDRESSES.iter().enumerate() {
        let member = index + 1;
        form.push(p(&format!("Targets.member.{member}.Id"), address));
        form.push(p(&format!("Targets.member.{member}.Port"), TRAFFIC_PORT));
    }
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from RegisterTargets, got {} body {}",
        reply.status, reply.body
    );
}

/// Deregister both addresses from `group`.
async fn deregister(router: &MultiServiceRouter, case: &str, group: &str) {
    let mut form = action("DeregisterTargets");
    form.push(p("TargetGroupArn", group));
    for (index, address) in ADDRESSES.iter().enumerate() {
        let member = index + 1;
        form.push(p(&format!("Targets.member.{member}.Id"), address));
        form.push(p(&format!("Targets.member.{member}.Port"), TRAFFIC_PORT));
    }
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

/// Every `(target id, state)` `DescribeTargetHealth` reports for `group`.
async fn reported(router: &MultiServiceRouter, case: &str, group: &str) -> Vec<(String, String)> {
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
            (
                first_text(description, "Id").unwrap_or_default(),
                // The health's own element, because the administrative override beside it
                // carries members of the same names.
                first_text(&health_block(description), "State").unwrap_or_default(),
            )
        })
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

/// RULE: a client polling `DescribeTargetHealth` reaches the verdict its group's checks decide on
/// the schedule that group carries — the run is the threshold's and the spacing is the cadence the
/// create asked for, at exactly the value it carries — while a group that asked for no cadence at
/// all reaches its verdict inside a span of this emulator's own.
///
/// WHICH verdict that run decides is not this suite's subject and is not asserted: only this
/// service is mounted, so what a check of an address can observe is what the suites of the
/// crates carrying the other services drive. What is asserted is that the registration leaves
/// the transient `initial` for one of the two verdicts a run can decide.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_polling_client_reaches_the_verdict_of_every_cadence() {
    let (router, _engine) = emulator();
    let load_balancer = create_load_balancer(&router, "poll-verdict-alb").await;

    // Every row's group is stood up, routed to and registered before anything is waited for, so
    // the rows' checks run on the one clock rather than one row waiting out the next row's setup.
    let mut groups: Vec<(&Verdict, String)> = Vec::new();
    for (index, row) in VERDICTS.iter().enumerate() {
        let group = create_group(
            &router,
            row.case,
            &format!("poll-verdict-{}-tg", row.slug),
            row.interval,
            row.timeout,
            row.thresholds,
        )
        .await;
        // A listener forwarding to the group is what makes it one the load balancer checks at
        // all: a group nothing routes to is reported `unused` instead.
        create_listener(
            &router,
            &load_balancer,
            &group,
            7200 + i32::try_from(index).expect("the row count fits an i32"),
        )
        .await;
        register(&router, row.case, &group).await;
        groups.push((row, group));
    }

    for (row, group) in &groups {
        let case = row.case;
        // What a READ reports for the cadence is the caller's own value, untouched by the span
        // the checks are really made at: the configuration is the client's, the schedule is this
        // emulator's.
        if let Some(interval) = row.interval {
            let carried = reported_cadence(&router, case, group).await;
            assert_eq!(
                carried, interval,
                "case {case:?}: expected the group to report the cadence its create asked for, \
                 got {carried:?}"
            );
        }

        // A row whose own cadence puts its run beyond the deadline is held to the OTHER end of
        // the rule: short of the run its configuration asks for, the load balancer has not
        // determined these registrations' health, and the model's own word for that is `initial`.
        if !row.verdict_is_waited_for() {
            let found = reported(&router, case, group).await;
            assert!(
                found.len() == ADDRESSES.len()
                    && found.iter().all(|(_, state)| state == INITIAL),
                "case {case:?}: expected both registrations in {INITIAL} until the run of {:?} \
                 spacings of {:?} its own cadence asks for is in, got {found:?}",
                row.longest_run(),
                row.spacing()
            );
            continue;
        }

        // THE CONDITION: the verdict the run of checks decides. Polled for — nothing
        // here asserts how long it took, only that a poll reaches it.
        let deadline = Instant::now() + DEADLINE;
        loop {
            let found = reported(&router, case, group).await;
            assert_eq!(
                found.len(),
                ADDRESSES.len(),
                "case {case:?}: expected both registrations, got {found:?}"
            );
            if found
                .iter()
                .all(|(_, state)| SETTLED.contains(&state.as_str()))
            {
                break;
            }
            // Short of the run the thresholds count, the load balancer has not determined these
            // registrations' health, and the model's own word for that is `initial`.
            assert!(
                found
                    .iter()
                    .all(|(_, state)| state == INITIAL || SETTLED.contains(&state.as_str())),
                "case {case:?}: expected {INITIAL} until the run of checks is in, got {found:?}"
            );
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected a poll to reach the verdict its own configuration asks \
                 for (a run of {:?} spacings of {:?}), got {found:?}",
                row.longest_run(),
                row.spacing()
            );
            ::tokio::time::sleep(POLL).await;
        }
    }
}

/// RULE: the drain a deregistration waits out is the delay a caller WROTE — observed as the
/// `draining` a read straight after the call reports — while a group no caller wrote one on
/// releases the registration at the span this emulator owes a transition of its own in, so a
/// client that deregisters and polls for the group to empty reads it empty.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_polling_client_reaches_an_empty_group_after_every_drain() {
    let (router, _engine) = emulator();
    let load_balancer = create_load_balancer(&router, "poll-drain-alb").await;

    for (index, row) in DRAINS.iter().enumerate() {
        let case = row.case;
        let group = create_group(
            &router,
            case,
            &format!("poll-drain-{}-tg", row.slug),
            Some("5"),
            "2",
            ("2", "2"),
        )
        .await;
        // Routed to, because connection draining is what a LOAD BALANCER does: a group nothing
        // forwards to has no connection to drain and releases a deregistration at once.
        create_listener(
            &router,
            &load_balancer,
            &group,
            7300 + i32::try_from(index).expect("the row count fits an i32"),
        )
        .await;
        if let Some(written) = row.written {
            write_drain(&router, case, &group, written).await;
        }
        register(&router, case, &group).await;

        deregister(&router, case, &group).await;

        // The read a client takes straight after the call that deregistered: a drain it asked for
        // is one it observes.
        let straight_after = reported(&router, case, &group).await;
        if row.drains {
            assert!(
                straight_after
                    .iter()
                    .all(|(_, state)| state == "draining" || state == "unhealthy.draining"),
                "case {case:?}: expected the registrations to be draining straight after the \
                 deregistration, got {straight_after:?}"
            );
        } else {
            assert!(
                straight_after.is_empty(),
                "case {case:?}: with no delay at all the registrations are gone at once, got \
                 {straight_after:?}"
            );
        }

        // THE CONDITION for a group no caller wrote a drain on: it empties, which is what a
        // client that drains a group before tearing it down polls for. A group carrying a drain
        // a caller WROTE is waiting out exactly that value and is not polled for here — the
        // crate's own `target_deregistration_and_health_spans.rs` tables the clock end of those.
        if row.written.is_none() {
            let deadline = Instant::now() + DEADLINE;
            loop {
                let found = reported(&router, case, &group).await;
                if found.is_empty() {
                    break;
                }
                assert!(
                    Instant::now() < deadline,
                    "case {case:?}: expected a poll to read the group empty, got {found:?}"
                );
                ::tokio::time::sleep(POLL).await;
            }
        }
    }
}
