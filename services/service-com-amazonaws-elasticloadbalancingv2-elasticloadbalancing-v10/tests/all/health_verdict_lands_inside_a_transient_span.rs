// SPDX-License-Identifier: CC0-1.0

//! That the verdict a registration's health checks reach LANDS inside one span of this
//! emulator's own for the target group nobody asked a cadence of — and on the cadence the create
//! asked for where one was asked for — read over the wire.
//!
//! RULE under test: **the spacing a registration's health checks are MADE at is the cadence the
//! CALLER asked for, `HealthCheckIntervalSeconds` ("the approximate amount of time, in seconds,
//! between health checks of an individual target"), held to the widest spacing that still keeps
//! the whole run of checks a verdict is counted from inside the span this emulator settles a
//! clock-owed move in; and for a target group whose create named no
//! cadence at all it is the span this emulator owes a transition of its own in — the documented
//! default such a create materialised being a value a read ANSWERS rather than a duration a
//! client is waiting on. The verdict `HealthyThresholdCount` ("the number of consecutive health
//! checks successes required before considering an unhealthy target healthy") counts to is a run
//! of that many checks, so it lands that many spacings into the checking; and the cadence a read
//! of the group reports is the one its create asked for either way.**
//!
//! Why it matters: a client that configured a cadence is waiting on exactly it — it sized its
//! threshold and its grace period around that number — while a client that configured none is
//! waiting on nothing in particular and must still see the state move, so the two halves of the
//! rule are what let `DescribeTargetHealth` be polled by both.
//!
//! The rows differ along what the rule generalises over: a create naming no cadence crossed with
//! the run its threshold makes (the fewest consecutive checks the member admits and the most,
//! "the range is 2-10"), and creates naming a cadence — the shortest the member admits ("the
//! range is 5-300"), one in between that no recording of this emulator cites, and the longest.
//! Nothing here asserts on elapsed time: the SCHEDULE is read out of the one store the handlers
//! write, and each row whose whole run the clock owes inside the deadline below POLLS for its
//! verdict until it holds or that generous deadline passes, so what a row asserts is that the
//! verdict ARRIVES, never how fast this host ran.

use std::sync::Arc;
use std::time::{Duration, Instant};

use service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::state as elb;
use smithy_server_runtime::MultiServiceRouter;

use crate::listener_rules::{create_listener, create_load_balancer};
use crate::provisioning_loop::{action, call, emulator, first_text, health_block, members, p};

/// How long a verdict is waited for, and how often it is looked for. Generous on purpose — many
/// times the longest run of checks a row below is waited on — because the deadline is only here
/// so a step that never settles FAILS the row instead of hanging it.
const DEADLINE: Duration = Duration::from_secs(60);
const POLL: Duration = Duration::from_millis(50);

/// The `TargetHealthStateEnum` value the checks of these registrations reach, and the transient
/// one they leave (`smithy_query(query="shape", shape="TargetHealthStateEnum")`).
const HEALTHY: &str = "healthy";
const INITIAL: &str = "initial";

/// The network every group below is created in, and the instance each registers. Only this
/// service is mounted, so the account holds no Amazon EC2 record contradicting the registration
/// and the checks pass — which is what makes the `healthy` each row polls for the finding of
/// checks that were really made.
const VPC: &str = "vpc-0cadence00000008";
const TARGET: &str = "i-0aaaaaaaaaaaaaae1";

/// One row: the case, the `HealthCheckIntervalSeconds` the create carries (`None` for a create
/// that names none) and the `HealthyThresholdCount` its verdict's run is counted to.
struct Row {
    case: &'static str,
    slug: &'static str,
    interval: Option<&'static str>,
    threshold: &'static str,
}

/// The rows: a create naming no cadence at the fewest and at the most consecutive checks either
/// threshold admits, and creates naming both published bounds of the cadence member and one in
/// between that no recording cites.
const ROWS: [Row; 5] = [
    Row {
        case: "no cadence asked for at all",
        slug: "none",
        interval: None,
        threshold: "2",
    },
    Row {
        case: "no cadence asked for, at the most consecutive checks the threshold admits",
        slug: "nonerun",
        interval: None,
        threshold: "10",
    },
    Row {
        case: "the shortest cadence the member admits",
        slug: "low",
        interval: Some("5"),
        threshold: "2",
    },
    Row {
        case: "a cadence between the bounds",
        slug: "mid",
        interval: Some("42"),
        threshold: "2",
    },
    Row {
        case: "the longest cadence the member admits",
        slug: "high",
        interval: Some("300"),
        threshold: "2",
    },
];

impl Row {
    /// The spacing this row's own configuration asks its checks to come at — stated from the
    /// row: the cadence its create asked for, at the value it carries, held to the widest spacing
    /// that keeps the whole run of checks its thresholds count inside the span this emulator
    /// settles a clock-owed move in (`elb::spacing_ceiling`, read from the crate rather than
    /// re-derived). A row that asked for NO cadence is checked at the span this emulator owes a
    /// transition of its own in, held under that same ceiling — so the wait below is the rule's
    /// arithmetic rather than a restatement of the handler's.
    fn spacing(&self) -> Duration {
        let threshold = self
            .threshold
            .parse::<i32>()
            .expect("the row states a threshold");
        // Both thresholds are written from this one value ([`target_group`]).
        let ceiling = elb::spacing_ceiling(threshold, threshold);
        self.interval
            .map_or(elb::SETTLE_AFTER.min(ceiling), |interval| {
                Duration::from_secs(interval.parse::<u64>().expect("the row states a cadence"))
                    .min(ceiling)
            })
    }

    /// Whether the whole run of checks this row's verdict takes is owed well inside [`DEADLINE`],
    /// which is what decides if the verdict is waited for or only its schedule read.
    fn verdict_is_waited_for(&self) -> bool {
        let checks = self.threshold.parse::<u32>().expect("the row states a threshold");
        self.spacing() * checks * 3 <= DEADLINE
    }
}

/// Create one row's HTTP target group and answer `(its ARN, the cadence a read reports for it)`.
async fn target_group(router: &MultiServiceRouter, row: &Row) -> (String, String) {
    let mut form = action("CreateTargetGroup");
    form.push(p("Name", &format!("verdict-span-{}-tg", row.slug)));
    form.push(p("Protocol", "HTTP"));
    form.push(p("Port", "80"));
    form.push(p("TargetType", "instance"));
    form.push(p("VpcId", VPC));
    if let Some(interval) = row.interval {
        form.push(p("HealthCheckIntervalSeconds", interval));
    }
    form.push(p("HealthCheckTimeoutSeconds", "2"));
    form.push(p("HealthyThresholdCount", row.threshold));
    form.push(p("UnhealthyThresholdCount", row.threshold));
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case {:?}: expected 200 from CreateTargetGroup, got {} body {}",
        row.case, reply.status, reply.body
    );
    let arn = reply
        .text("TargetGroupArn")
        .unwrap_or_else(|| panic!("case {:?}: no TargetGroupArn in {}", row.case, reply.body));
    let reported = first_text(&reply.body, "HealthCheckIntervalSeconds").unwrap_or_else(|| {
        panic!(
            "case {:?}: no HealthCheckIntervalSeconds in {}",
            row.case, reply.body
        )
    });
    (arn, reported)
}

/// Put a load balancer in front of `group` — which is what starts the checks of its
/// registrations — and register [`TARGET`] with it.
async fn attach_and_register(router: &MultiServiceRouter, row: &Row, group: &str) {
    let balancer = create_load_balancer(router, &format!("verdict-span-{}-alb", row.slug)).await;
    create_listener(router, &balancer, group, 80).await;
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
        .map(|description| first_text(&health_block(description), "State").unwrap_or_default())
        .collect()
}

/// RULE: a registration's checks are made at the cadence its create asked for, and at this
/// emulator's own transient span for a create that asked for none — whose verdict therefore
/// lands inside that span times the run its threshold takes — while the cadence a read of the
/// group reports is the one its create asked for either way.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_registration_reaches_its_verdict_inside_this_emulators_own_span() {
    let (router, engine) = emulator();

    // Every group is stood up and registered before any verdict is waited for, so their checks
    // run on the one clock rather than one row waiting out the next row's setup.
    let mut groups: Vec<(&Row, String, String)> = Vec::new();
    for row in &ROWS {
        let (group, reported) = target_group(&router, row).await;
        attach_and_register(&router, row, &group).await;
        groups.push((row, group, reported));
    }

    for (row, group, reported) in &groups {
        let case = row.case;
        // What a READ answers for the member is the value the create asked for, and the
        // documented default for a create that asked for none: the spacing below changes
        // nothing a client reads back.
        if let Some(interval) = row.interval {
            assert_eq!(
                reported, interval,
                "case {case:?}: expected the group to report the cadence its create asked for"
            );
        }
        // And the spacing its checks are MADE at is that same cadence, held to the span a
        // clock-owed move is settled in — the crate's own reading of it, so nothing here restates
        // the handler's arithmetic — and this emulator's own transient span for the group that
        // asked for none.
        let spacing = {
            let state =
                elb::service_state(&*engine).expect("the shared engine holds the ELBv2 store");
            let store = state.lock();
            let held = store
                .target_groups
                .get(group)
                .unwrap_or_else(|| panic!("case {case:?}: the store holds the target group"));
            elb::health_check_interval(held)
        };
        let expected = row.spacing();
        assert_eq!(
            spacing, expected,
            "case {case:?}: expected the checks {expected:?} apart, got {spacing:?}"
        );

        // THE CONDITION: on every row whose whole run the clock owes inside the deadline, the
        // verdict those checks reach is really reached.
        if !row.verdict_is_waited_for() {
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
                     its run of checks makes, got {found:?}"
                );
                break;
            }
            ::tokio::time::sleep(POLL).await;
        }
    }

    // Nothing above depends on the engine outliving the router; naming it keeps the store the
    // spacing was read from alive for the whole run.
    drop::<Arc<engine::InMemoryEngine>>(engine);
}
