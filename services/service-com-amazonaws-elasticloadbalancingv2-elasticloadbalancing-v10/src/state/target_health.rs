// SPDX-License-Identifier: CC0-1.0

//! The TARGET HEALTH state machine of one target group: what `DescribeTargetHealth`
//! reports for a registration, and the spans the clock owes it.
//!
//! A registration is not born serving traffic and does not stop serving it the instant a
//! caller asks: `TargetHealthStateEnum`
//! (`smithy_query(query="shape",shape="TargetHealthStateEnum")`) names
//! `initial`/`healthy`/`unhealthy`/`unhealthy.draining`/`unused`/`draining`/`unavailable`, and
//! `TargetHealth$State`'s own documentation gives each of them a reason
//! (`TargetHealth$Reason`, the `TargetHealthReasonEnum` values quoted below). Three of
//! those states are TRANSIENT — the clock, not a caller, is what ends them — and this
//! module is the one place each is decided, so the read that REPORTS a target's health
//! and the data plane that decides whether a target may be sent a request cannot drift:
//!
//! * `initial` — "the load balancer is still sending the target the minimum number of
//!   health checks required to determine its health status" — which begins when health
//!   checking on the registration begins: when it is registered, or, for a target group
//!   no load balancer forwarded to yet, when the group first becomes one a load balancer
//!   forwards to ([`TargetGroupRecord::begin_health_checking`]). A group nothing forwards
//!   to has nothing checking its targets at all, which is the `unused` state below.
//! * `draining` — "the load balancer is draining connections to the target", the state
//!   `DeregisterTargets` puts a registration in: it stops receiving NEW requests
//!   immediately and leaves the target group only once the deregistration delay has
//!   passed ([`deregistration_delay`]) — the delay the attribute CARRIES, which is what a
//!   caller wrote and otherwise the documented default a read of the group reports.
//! * `unhealthy.draining` — the target the checks found unhealthy whose connections the load
//!   balancer was told to KEEP rather than terminate, for the interval its group carries
//!   ([`unhealthy_draining_interval`]); past that interval it is the plain `unhealthy` its own
//!   checks decided ([`UNHEALTHY_DRAINING_STATE`]).
//!
//! Past the registration span the state is the one the CHECKS reached, never a constant:
//! `unhealthy` once the group's `UnhealthyThresholdCount` consecutive checks failed, and the
//! second `initial` (`Elb.InitialHealthChecking`) until a check has FOUND this registration
//! healthy — while no check of it has been made at all, and while the checks made of it have
//! failed without reaching that threshold. `healthy` is a finding of the checks, so a
//! registration none of them has been made of is one whose health the load balancer has not
//! determined yet, and one whose checks are failing is never reported healthy on the way to its
//! verdict. Both of those verdicts are moves only the CLOCK makes, and a move this emulator owes
//! on its own clock is owed inside one transient span of its own ([`MAX_VERDICT_RUN`]), so the
//! whole RUN of checks either threshold counts is paced to land inside that span whatever cadence
//! the group carries: the first check is owed one of this group's check spacings after checking
//! begins ([`first_check_due_at`]), every later one comes one spacing after the last
//! ([`health_check_interval`]), and that spacing is the cadence the caller asked for — the
//! group's own `HealthCheckIntervalSeconds` — held to the widest one that still keeps the run
//! inside that span ([`spacing_ceiling`]). Pacing keeps the run's SHAPE — the checks one spacing
//! apart, the verdict as many of them as the threshold counts, the transient `initial` reported
//! while it is being made — and only that. WHY those checks failed
//! is reported with the verdict ([`CheckFailure`]): a check the target answered with a status
//! its group's `Matcher` does not accept is the model's own `Target.ResponseCodeMismatch`, one
//! that came back with an error or with an answer that is no response at all is its
//! `Target.FailedHealthChecks`, and one NOTHING answered is worded as the family of load
//! balancer making the checks words such a check — the `Target.Timeout` an Application and a
//! Gateway Load Balancer publish for a request that got no answer, and the
//! `Target.FailedHealthChecks` a Network Load Balancer publishes for a check it could get no
//! answer over ([`unanswered_report`]).
//! What one check observes is decided in [`super::host_counts`], against the effective
//! health-check port and the ports something behind the registration is listening on — the ones
//! its scheduler declared ([`ServedPorts`]) — the whole answer where it declares one, the empty
//! set included — and for an instance of this account the ones Amazon
//! EC2 holds for it. A registration whose checks pass keeps the `healthy` they found it, and one
//! whose checks found NOTHING — the invocation a `lambda` group's check is, where this emulator
//! could not carry it — is still one whose health no check has determined: silence neither fails
//! a registration nor finds it healthy.
//!
//! Every span is stored as the instant it comes due, never slept for; a read
//! materialises what the clock already owes ([`TargetGroupRecord::settle_draining`]) and
//! writes nothing else.
//!
//! A description carries two MEMBERS BESIDE that health, and this module is where both are
//! decided as well, so every reader of a registration reports them alike: the administrative
//! override in effect on the target ([`reported_administrative_override`]), which a description
//! carries while the target is IN SERVICE behind a load balancer, and the anomaly detection of
//! it ([`anomaly_detection`]), which is one of the optional blocks a request's `Include` options
//! select ([`IncludedBlocks`]).

use std::ops::RangeInclusive;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use crate::ops::types::{
    AdministrativeOverride, AnomalyDetection, TargetDescription, TargetHealth,
    TargetHealthDescription,
};

use super::target_servers::INSTANCE_TARGET_TYPE;
use super::{
    member_stated, target_group_attribute, targets_per_target_group, GuardingGroups,
    LoadBalancerFamily, RegisteredTarget, TargetGroupRecord, TargetKey, LAMBDA_TARGET_TYPE,
    LOAD_BALANCER_TARGET_TYPE, SETTLE_AFTER, UNHEALTHY_DRAINING_INTERVAL,
};

/// The target group attribute that holds how long a deregistering target drains, from
/// `TargetGroupAttribute$Key`'s own catalog: "`deregistration_delay.timeout_seconds` -
/// The amount of time, in seconds, for Elastic Load Balancing to wait before changing
/// the state of a deregistering target from `draining` to `unused`."
pub const DEREGISTRATION_DELAY_ATTRIBUTE: &str = "deregistration_delay.timeout_seconds";

/// How long a deregistering registration of `group` drains before it leaves the group: the
/// value a caller WROTE for [`DEREGISTRATION_DELAY_ATTRIBUTE`]
/// (`TargetGroupRecord::written_attribute`), and the span this emulator owes a transition of
/// its own in for a group no caller wrote it on.
///
/// A DURATION the caller WROTE is the value the attribute reports rather than a span of this
/// emulator's choosing: the whole point of the attribute is that a client can ask for the
/// drain it needs — or read the one it was given — and then observe exactly it. A client that
/// wants the registration released at once writes the zero the attribute admits, and one that
/// wrote a minute waits out a minute.
///
/// A group NO caller wrote the attribute on is waiting on no span of its own: the figure the
/// catalog carries it at is a default a READ answers, not a drain any client asked to wait out
/// — the same reading [`health_check_interval`] makes of a cadence no request named — so such
/// a deregistration is owed the span this emulator owes a transition of its own
/// ([`SETTLE_AFTER`]). What `DescribeTargetGroupAttributes` reports for the attribute is
/// untouched: it answers the documented default, which is what a client reads and what a
/// write of that very figure then makes into a drain of exactly that length.
///
/// Never zero for a group whose attribute is not zero, because a registration a
/// deregistration has just put in `draining` is still reported there — with the state and
/// reason that transition owes — to a caller acting straight after the call.
///
/// A target group the attribute does not apply to — "if the target is a Lambda function,
/// this attribute is not supported" — drains for no time at all, so such a deregistration
/// takes effect at once.
///
/// BOUNDED by the attribute's own documented range
/// (`super::AttributeDomain::integer_ceiling`), which is the range a write of it is refused
/// outside: the span is arithmetic on the clock, so it is held to what the collection
/// could legitimately carry rather than to whatever a number parses to. A domain stating
/// no range bounds nothing and the configured value stands as it is — the arithmetic on it
/// is checked either way ([`due_at`]).
pub fn deregistration_delay(group: &TargetGroupRecord) -> Duration {
    let Some(spec) = target_group_attribute(DEREGISTRATION_DELAY_ATTRIBUTE) else {
        return Duration::ZERO;
    };
    if !spec.applies_to(group) {
        return Duration::ZERO;
    }
    let Some(carried) = group.written_attribute(DEREGISTRATION_DELAY_ATTRIBUTE) else {
        return SETTLE_AFTER;
    };
    let ceiling = spec
        .domain
        .integer_ceiling()
        .and_then(|ceiling| u64::try_from(ceiling).ok());
    carried
        .trim()
        .parse::<u64>()
        .ok()
        .map_or(Duration::ZERO, |seconds| {
            Duration::from_secs(ceiling.map_or(seconds, |ceiling| seconds.min(ceiling)))
        })
}

/// The span between two health checks of one registration of `group`: the cadence a CALLER
/// asked for — the group's own `HealthCheckIntervalSeconds`, "the approximate amount of time,
/// in seconds, between health checks of an individual target" — and, for a group no caller
/// wrote that member on, the span this emulator owes a transition of its own in
/// ([`SETTLE_AFTER`]).
///
/// A cadence the caller CONFIGURED is the ORDER it asked its checks to be made in: it asked to
/// be checked that often and it reads the verdict those checks reach, so a verdict is never
/// reported in less time than the run of checks it is counted from could have been made in.
/// Reporting one sooner than its own run would answer `unhealthy` to a client polling for it
/// before the load balancer could have found the target failing as many times as the client's
/// own threshold asks for. The value the create MATERIALISED for a request that named no cadence
/// is no such ask — it is a default a read answers — so a group that asked for none is checked at
/// the emulator's own transient span.
///
/// KEPT at the value the request carries for as long as the whole run those checks make up lands
/// inside the span this emulator owes a clock-driven move in ([`spacing_ceiling`]): the cadence is
/// a duration the CALLER configured, and the run of checks a verdict is counted from is that many
/// of them, so a client that sized its threshold and its grace period around that number observes
/// that window rather than a verdict reported out of a single probe. Past that ceiling the
/// spacing is the widest one that still keeps the whole run inside that span: the verdict is a
/// move only the CLOCK makes, and a move this emulator owes on its own clock is owed inside a span
/// of its own choosing, whatever the minutes the real service spends on it — a run no poll loop
/// outlasts is a state a client never reads at all, which is worse than one reached sooner than
/// the configuration's arithmetic. What the ceiling never shortens is the SHAPE of the run: the
/// checks still come one spacing apart and the verdict still takes as many of them as the
/// threshold counts, so the transient `initial` and the order of the states are what the
/// configuration asks for.
/// A group that asked for NO cadence is waiting on no such number at all: the value its create
/// materialised is the documented default a read answers rather than a duration a client asked
/// to wait out, so its checks come at the span this emulator owes a transition of its own in,
/// held so the whole run its thresholds count still fits one such span the same way.
///
/// Read through the member's own documented range ("the range is 5-300 seconds") for the reason
/// the spans beside it are: the span is arithmetic on the clock, so it is held to what a target
/// group could legitimately carry rather than to whatever a stored number says.
///
/// What a READ reports is untouched: `HealthCheckIntervalSeconds` answers the value the write
/// stored, and the documented default for a group no caller configured one on. So is the RUN a
/// verdict takes — `UnhealthyThresholdCount` consecutive failures, "the number of consecutive
/// health check failures required before considering a target unhealthy", and the successes
/// `HealthyThresholdCount` takes — each one a step the clock owes after the one before it: what
/// this span decides is how far apart those steps are, never how many of them a verdict takes.
pub fn health_check_interval(group: &TargetGroupRecord) -> Duration {
    let ceiling = spacing_ceiling(
        group.health_check.healthy_threshold,
        group.health_check.unhealthy_threshold,
    );
    if !group.health_check.interval_asked_for {
        return SETTLE_AFTER.min(ceiling);
    }
    let configured = group.health_check.interval_seconds.clamp(
        MIN_HEALTH_CHECK_INTERVAL_SECONDS,
        MAX_HEALTH_CHECK_INTERVAL_SECONDS,
    );
    Duration::from_secs(configured.unsigned_abs().into()).min(ceiling)
}

/// How long the whole RUN of checks a verdict is counted from may take: the span this emulator
/// owes a clock-owed move in, measured over the run rather than over one check of it.
///
/// A CHOSEN span, exactly as the transient spans beside it are ([`SETTLE_AFTER`]), and it bounds
/// EVERY group's run, whatever cadence that group carries. Both verdicts — the `unhealthy` a run
/// of `UnhealthyThresholdCount` failures decides and the `healthy` a run of
/// `HealthyThresholdCount` successes gives back — are moves only the clock makes, so each of them
/// is a move this emulator owes inside one span of its own, and a client polling
/// `DescribeTargetHealth` has to see the verdict arrive inside one poll loop. A group that asked
/// for a cadence is checked at it ([`health_check_interval`]) wherever that cadence keeps the run
/// inside this span, and at the widest spacing that does where it would not: a run no poll loop
/// outlasts is a verdict no client ever reads — neither the condemnation of a target that stopped
/// serving nor the return to service of one that is serving again.
///
/// The run is `HealthyThresholdCount`/`UnhealthyThresholdCount` checks, each its own step, and the
/// client waiting on it may arrive one step before the first of them, so the step this leaves is
/// that fraction of it ([`spacing_ceiling`]) — a few hundred milliseconds for the two to ten
/// checks the thresholds admit, which is still long enough to be seen. What the run has to outlast
/// is the GAP BETWEEN TWO POLLS of the client waiting on it: the first
/// check of a registration is owed one spacing into its checking ([`first_check_due_at`]), so a
/// caller reading `DescribeTargetHealth` straight after the call that began the checking is
/// answered the `initial` the verdict was reached from — the floor the crate's own
/// `an_unhealthy_verdict_is_no_sooner_than_its_threshold_run` suite holds a verdict to.
pub const MAX_VERDICT_RUN: Duration = Duration::from_secs(3);

/// The longest spacing that keeps the whole run of checks a verdict takes inside
/// [`MAX_VERDICT_RUN`] for a group carrying `healthy_threshold` and `unhealthy_threshold`: that
/// span over the number of checks the LONGER of the two counts, plus the one more spacing the
/// registration may still be waiting out when the condition those checks are about CHANGES.
///
/// A client observes the move from the instant the thing behind the target started or stopped
/// answering, which is up to one spacing before the first check that can see it, so the run it
/// waits out is that wait followed by the threshold's own checks — and it is THAT whole move the
/// span above bounds.
///
/// Read for every group ([`health_check_interval`]): the one whose create asked for no cadence is
/// spaced out of this emulator's own clock entirely, and the one that asked for a cadence keeps it
/// wherever it is no wider than this.
///
/// A threshold of no checks at all counts as one, so the division is always of a run that has
/// at least one step in it.
///
/// `pub` because it is the rule's own arithmetic: the suites that assert the schedule a group
/// carries read it from here rather than re-deriving it, so one statement of the ceiling serves
/// the handler and every check of it.
#[must_use]
pub fn spacing_ceiling(healthy_threshold: i32, unhealthy_threshold: i32) -> Duration {
    let checks = u32::try_from(healthy_threshold.max(unhealthy_threshold))
        .unwrap_or(1)
        .max(1);
    MAX_VERDICT_RUN / checks.saturating_add(1)
}

/// The shortest cadence `HealthCheckIntervalSeconds` may be written at ("the range is 5-300
/// seconds").
pub(super) const MIN_HEALTH_CHECK_INTERVAL_SECONDS: i32 = 5;

/// The longest cadence that member may be written at; see [`MIN_HEALTH_CHECK_INTERVAL_SECONDS`].
pub(super) const MAX_HEALTH_CHECK_INTERVAL_SECONDS: i32 = 300;

/// When the FIRST health check of a registration made at `now` comes due: one spacing of this
/// group's checks ([`health_check_interval`]) after the registration itself is in, which is the
/// span this emulator settles that registration in ([`SETTLE_AFTER`]).
///
/// A registration is no FINDING about itself. `UnhealthyThresholdCount` is "the number of
/// consecutive health check failures required before considering a target unhealthy",
/// `HealthyThresholdCount` the consecutive successes its counterpart takes, and
/// `HealthCheckIntervalSeconds` "the approximate amount of time, in seconds, between health
/// checks of an individual target" — so the Nth check of a registration is N of those spans into
/// its checking, and a verdict either threshold takes is reached no earlier than that many spans
/// after checking on it began. Owing the first check at the instant checking begins instead would
/// put the whole run one span early and report a verdict in less time than the checks it is
/// counted from could have been made in.
///
/// And the checking itself begins once the REGISTRATION is in: `TargetHealth$Reason` gives the
/// transient state two reasons in order — "`Elb.RegistrationInProgress` - The target is in the
/// process of being registered with the load balancer", and then "`Elb.InitialHealthChecking` -
/// The load balancer is still sending the target the minimum number of health checks required to
/// determine its health status" — so a target is being registered before it is one the load
/// balancer is still checking, and the run of checks starts from the end of that span rather than
/// from inside it. That is what makes both reasons a state a client polling this read really
/// reads, in the order the model lists them, rather than one run that ends before the
/// registration does.
///
/// Until a check has been made the state is the `initial` the model words as the load balancer
/// still sending "the minimum number of health checks required to determine its health status"
/// ([`INITIAL_HEALTH_CHECKING`]), which is what a registration is reported in while that run is
/// being made.
pub fn first_check_due_at(group: &TargetGroupRecord, now: SystemTime) -> SystemTime {
    due_at(now, SETTLE_AFTER.saturating_add(health_check_interval(group)))
}

/// How long one health check of a registration of `group` waits for an answer: the group's own
/// `HealthCheckTimeoutSeconds` — "the amount of time, in seconds, during which no response from
/// a target means a failed health check".
///
/// A DURATION the caller configures, so it keeps the value the target group reports for it, and
/// BOUNDED by the member's own documented range ("the range is 2–120 seconds") for the same
/// reason the cadence above is: the span is arithmetic on the clock, so it is held to what a
/// target group could legitimately carry. A group carrying no timeout at all waits the shortest
/// the member allows.
///
/// Read where a check WAITS for an answer — the invocation a check of a `lambda` target group is
/// ([`crate::service::lambda_health_check`]) — so the wait and the value a client reads for the
/// member are the same span.
pub fn health_check_timeout(group: &TargetGroupRecord) -> Duration {
    let configured = group.health_check.timeout_seconds.clamp(
        MIN_HEALTH_CHECK_TIMEOUT_SECONDS,
        MAX_HEALTH_CHECK_TIMEOUT_SECONDS,
    );
    Duration::from_secs(configured.unsigned_abs().into())
}

/// The shortest wait `HealthCheckTimeoutSeconds` may be written at ("the range is 2–120
/// seconds").
const MIN_HEALTH_CHECK_TIMEOUT_SECONDS: i32 = 2;

/// The longest wait that member may be written at; see [`MIN_HEALTH_CHECK_TIMEOUT_SECONDS`].
const MAX_HEALTH_CHECK_TIMEOUT_SECONDS: i32 = 120;

/// The instant a span that starts `now` comes due.
///
/// The addition is CHECKED: a span the clock cannot represent an end for is due at once,
/// so no arithmetic on a caller-configured duration can end a request in a panic.
pub(super) fn due_at(now: SystemTime, span: Duration) -> SystemTime {
    now.checked_add(span).unwrap_or(now)
}

/// The `TargetHealthStateEnum` values this machine reports, and the
/// `TargetHealthReasonEnum` reason and description each is reported with — the model's
/// own words for the condition, so one state cannot be worded two ways.
const INITIAL: (&str, &str, &str) = (
    INITIAL_STATE,
    "Elb.RegistrationInProgress",
    "Target registration is in progress",
);
const DRAINING: (&str, &str, &str) = (
    "draining",
    "Target.DeregistrationInProgress",
    "Target deregistration is in progress",
);
/// The registration of a target group NOTHING forwards to: `TargetHealth$Reason` gives
/// `Target.NotInUse` two causes — "the target group is not used by any load balancer **or** the
/// target is in an Availability Zone that is not enabled for its load balancer" — and Elastic Load
/// Balancing words a description for each of them. This one is the description of the first: the
/// whole sentence is fixed text about the WIRING of the group, carrying no value from the request.
const UNUSED_NOT_IN_USE: (&str, &str, &str) = (
    "unused",
    "Target.NotInUse",
    "Target group is not configured to receive traffic from the load balancer",
);
/// The registration of a target group a load balancer DOES forward to, in an Availability Zone
/// that load balancer has not enabled: the second cause the same reason names, under the
/// description Elastic Load Balancing words THAT cause with.
///
/// The same state and the same reason code as the cause above — only the description tells the two
/// apart — because the two causes need opposite remedies: the group is wired to nothing, or the
/// group is wired and the zone the target sits in is not one of the load balancer's.
const UNUSED_ZONE_NOT_ENABLED: (&str, &str, &str) = (
    "unused",
    "Target.NotInUse",
    "Target is in an Availability Zone that is not enabled for the load balancer",
);
const UNUSED_NOT_REGISTERED: (&str, &str, &str) = (
    "unused",
    "Target.NotRegistered",
    "Target is not registered to the target group",
);
/// The registration of a target group whose health checking is OFF: the state, the reason
/// code and the whole of the description, which is fixed text about the TARGET whose health
/// nothing is checking rather than about the group that turned the checking off.
const UNAVAILABLE: (&str, &str, &str) = (
    "unavailable",
    "Target.HealthCheckDisabled",
    "Health checks are not enabled for this target",
);
/// The `unhealthy` an APPLICATION or a GATEWAY Load Balancer words a check nothing answered
/// with: "`Target.Timeout` - The health check requests timed out" (`TargetHealth$Reason`).
///
/// How that reason is DESCRIBED follows what the check IS: an HTTP-semantic check sends a
/// request for `HealthCheckPath` and reports the request that got no answer, while a check that
/// only opens a connection — a TCP or GENEVE-side probe, which has no path to request — reports
/// the connection that was never answered. Recorded behaviour for both wordings.
///
/// Which of the two REASONS a check nothing answered is reported under is the one the family
/// performing it publishes for such a check ([`unanswered_report`]).
const UNHEALTHY_REQUEST_TIMED_OUT: (&str, &str, &str) =
    (UNHEALTHY_STATE, "Target.Timeout", "Request timed out");
const UNHEALTHY_CONNECTION_TIMED_OUT: (&str, &str, &str) = (
    UNHEALTHY_STATE,
    "Target.Timeout",
    "Connection to target timed out",
);
/// The `unhealthy` of a check the load balancer got an ANSWER to that is no response at all,
/// and of one a NETWORK Load Balancer got no answer to: "`Target.FailedHealthChecks` - The load
/// balancer received an error while establishing a connection to the target or the target
/// response was malformed" (`TargetHealth$Reason`).
///
/// A different FINDING from the timeout beside it ([`UNHEALTHY_REQUEST_TIMED_OUT`], "the health
/// check requests timed out") wherever both are published for the family that performed the check
/// ([`unanswered_report`] says which family publishes which).
const UNHEALTHY_FAILED_CHECKS: (&str, &str, &str) = (
    UNHEALTHY_STATE,
    "Target.FailedHealthChecks",
    "Health checks failed",
);
/// The other `initial` the model names, for a registration whose checks have STARTED and
/// have not decided yet: "`Elb.InitialHealthChecking` - The load balancer is still sending
/// the target the minimum number of health checks required to determine its health status"
/// (`TargetHealth$Reason`).
const INITIAL_HEALTH_CHECKING: (&str, &str, &str) = (
    INITIAL_STATE,
    "Elb.InitialHealthChecking",
    "Initial health checks in progress",
);

/// The `TargetHealthReasonEnum` value an `unhealthy` registration whose checks the target
/// ANSWERED — with a status its group's `Matcher` does not count as a success — is reported
/// under: "`Target.ResponseCodeMismatch` - The health checks did not return an expected HTTP
/// code" (`TargetHealth$Reason`).
///
/// A different fact from the reasons beside it: those are a check nothing answered at all,
/// while this one is a check that WAS answered and whose answer failed the group's own success
/// criterion (`super::matcher_admits`).
const RESPONSE_CODE_MISMATCH_REASON: &str = "Target.ResponseCodeMismatch";

/// How that reason is DESCRIBED: the codes the checks were answered with, which is what the
/// load balancer observed about the mismatch — the status the target really answered, never a
/// constant — after the fixed text "Health checks failed with these codes: ".
///
/// HOW those codes are rendered is the publishing family's own, the way the reason itself is
/// ([`mismatch_report`]): an Application Load Balancer publishes the observed codes as a
/// bracketed list, and a Gateway Load Balancer publishes them bare. Recorded behaviour for both
/// wordings, which is why the rendering is read off the family rather than fixed for all of them:
/// a runbook matching the text of a gateway appliance's failure has to find a code there and not a
/// list.
fn response_code_mismatch_description(family: LoadBalancerFamily, status: u16) -> String {
    match family {
        LoadBalancerFamily::Gateway => format!("Health checks failed with these codes: {status}"),
        _ => format!("Health checks failed with these codes: [{status}]"),
    }
}

/// What one health check of a registration FOUND, as the load balancer performing it reports
/// the finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Observed {
    /// The check succeeded: something answered it, and its answer is one the target group's
    /// own success criterion accepts.
    Passed,
    /// The check did not succeed, for the condition that held.
    Failed(CheckFailure),
}

/// WHY one health check did not succeed, which is what decides the `TargetHealth$Reason` a
/// registration whose verdict those checks reached is reported with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckFailure {
    /// NOTHING answered the check: the probe got no answer within the check's own timeout,
    /// and no answer at all where the connection it is could not be made. Which reason the
    /// family performing it words that with is [`unanswered_report`]'s.
    Unanswered,
    /// The target ANSWERED, with the status carried here, and that status is not one its
    /// group's `Matcher` counts as a success ([`RESPONSE_CODE_MISMATCH_REASON`]).
    ResponseCode(u16),
    /// The check produced an ERROR instead of a response, or an answer that is no response at
    /// all — the condition the model words as "the load balancer received an error while
    /// establishing a connection to the target or the target response was malformed"
    /// ([`UNHEALTHY_FAILED_CHECKS`]).
    ///
    /// A different fact from both of the failures beside it: the check was not left without an
    /// answer within its own timeout, and nothing came back carrying a status to judge against
    /// the group's criterion, so there is no HTTP code to mismatch. Worded the same way
    /// whatever family of load balancer performed the check, because it is the model's own
    /// reason for that condition rather than one family's wording of an unanswered check.
    Malformed,
    /// The connection the check is was REFUSED: something stands at the address the
    /// registration names and nothing is listening on the port the check connects to, so the
    /// connection is answered with an error rather than left without an answer at all.
    ///
    /// The same `TargetHealth$Reason` as the condition above — "the load balancer received an
    /// error while establishing a connection to the target" ([`UNHEALTHY_FAILED_CHECKS`]) —
    /// because that is the model's own wording for a connection it could not establish, and a
    /// DIFFERENT fact from a check nothing answered: a probe sent where nothing holds the
    /// address at all is the one that is left to time out ([`unanswered_report`]).
    Refused,
}

impl Observed {
    /// Whether the check succeeded, which is what a verdict is counted from.
    fn passed(self) -> bool {
        matches!(self, Observed::Passed)
    }

    /// The condition a check that did not succeed found, and `None` for one that did.
    fn failure(self) -> Option<CheckFailure> {
        match self {
            Observed::Passed => None,
            Observed::Failed(failure) => Some(failure),
        }
    }
}

/// How an `unhealthy` verdict is REPORTED, given what its last failing check found and which
/// FAMILY of load balancer makes the checks of the group the registration belongs to.
///
/// A check that came back with an error or with an answer that is no response is the same finding
/// whoever checked it — "the load balancer received an error while establishing a connection to
/// the target or the target response was malformed" ([`UNHEALTHY_FAILED_CHECKS`],
/// `TargetHealth$Reason`).
///
/// The other two findings are worded as the family performing the checks publishes them: a check
/// the target ANSWERED with a status its group's criterion rejects ([`mismatch_report`]), and a
/// check NOTHING answered ([`unanswered_report`]) — which is also how a verdict whose failures are
/// no longer known is reported.
fn unhealthy_report(
    failure: Option<CheckFailure>,
    family: LoadBalancerFamily,
    http_check: bool,
) -> TargetHealth {
    match failure {
        Some(CheckFailure::ResponseCode(status)) => mismatch_report(family, status),
        Some(CheckFailure::Malformed) | Some(CheckFailure::Refused) => {
            reported(UNHEALTHY_FAILED_CHECKS)
        }
        Some(CheckFailure::Unanswered) | None => unanswered_report(family, http_check),
    }
}

/// How a verdict reached by checks the target ANSWERED outside its group's success criterion is
/// worded, which — like the verdict beside it ([`unanswered_report`]) — is the wording the family
/// of load balancer performing those checks publishes for such a check.
///
/// An Application and a Gateway Load Balancer publish the answer itself: "`Target.Response
/// CodeMismatch` - The health checks did not return an expected HTTP code"
/// (`TargetHealth$Reason`), described by the status the target really returned
/// ([`response_code_mismatch_description`]) — those families check over HTTP semantics, so the
/// code an answer carried is a finding they report.
///
/// A NETWORK Load Balancer publishes neither that reason nor the timeout beside it: its own
/// target-health reference carries one wording for every check that did not succeed —
/// "`Target.FailedHealthChecks` - The load balancer received an error while establishing a
/// connection to the target or the target response was malformed" ([`UNHEALTHY_FAILED_CHECKS`]) —
/// which is the same reading [`unanswered_report`] makes of an unanswered check of such a group.
fn mismatch_report(family: LoadBalancerFamily, status: u16) -> TargetHealth {
    match family {
        LoadBalancerFamily::Network => reported(UNHEALTHY_FAILED_CHECKS),
        LoadBalancerFamily::Application | LoadBalancerFamily::Gateway => TargetHealth {
            state: Some(UNHEALTHY_STATE.to_string()),
            reason: Some(RESPONSE_CODE_MISMATCH_REASON.to_string()),
            description: Some(response_code_mismatch_description(family, status)),
        },
    }
}

/// How a verdict reached by checks NOTHING answered is worded, which is the wording the family
/// of load balancer performing those checks publishes for such a check.
///
/// Both wordings are `TargetHealthReasonEnum` values of the `unhealthy` state, and which of
/// them a family reports is that family's own:
///
/// * an Application and a Gateway Load Balancer report the request that got no answer —
///   "`Target.Timeout` - The health check requests timed out" — which is the reason their own
///   target-health references publish for a probe the target left unanswered, DESCRIBED by what
///   the check itself is: the request an HTTP-semantic check makes, or the connection a check
///   that only opens one makes ([`UNHEALTHY_REQUEST_TIMED_OUT`],
///   [`UNHEALTHY_CONNECTION_TIMED_OUT`]);
/// * a Network Load Balancer reports the connection its check is as one it could not get an
///   answer over — "`Target.FailedHealthChecks` - The load balancer received an error while
///   establishing a connection to the target or the target response was malformed"
///   ([`UNHEALTHY_FAILED_CHECKS`]) — the reason its own reference publishes for a failed check,
///   whose table carries no timeout at all.
///
/// Recorded behaviour, for the discriminator alone: a Network Load Balancer's group whose
/// checks nothing answers is read back as the failed checks, while a Gateway Load Balancer's
/// group checking an address that answers nothing is read back as the connection that timed
/// out, and an Application Load Balancer's whose HTTP probe the target's own firewall drops as
/// the request that timed out.
fn unanswered_report(family: LoadBalancerFamily, http_check: bool) -> TargetHealth {
    match family {
        LoadBalancerFamily::Network => reported(UNHEALTHY_FAILED_CHECKS),
        LoadBalancerFamily::Application | LoadBalancerFamily::Gateway => reported(if http_check {
            UNHEALTHY_REQUEST_TIMED_OUT
        } else {
            UNHEALTHY_CONNECTION_TIMED_OUT
        }),
    }
}

/// The `TargetHealthStateEnum` value of a registration the load balancer can route to.
///
/// `TargetHealth$State`'s own documentation gives it no reason code ("a reason code is not
/// provided") and no description, so a healthy registration reports the state alone.
pub const HEALTHY_STATE: &str = "healthy";

/// The `TargetHealthStateEnum` value of a registration whose health checks the load balancer
/// could not get an answer to.
pub const UNHEALTHY_STATE: &str = "unhealthy";

/// The `TargetHealthStateEnum` value of a registration the checks found unhealthy whose
/// connections the load balancer is still draining
/// (`smithy_query(query="shape",shape="TargetHealthStateEnum")`).
///
/// A Network Load Balancer is the family whose target groups carry what to do with the
/// connections held to an unhealthy target, and a group told NOT to terminate them keeps them for
/// the interval it carries ([`unhealthy_draining_interval`]): over that interval the target is
/// one the load balancer has found unhealthy AND still has traffic on, which is this state, and
/// past it the target is reported as the plain `unhealthy` the verdict is. Every group but that
/// one terminates the connections at the verdict, so its unhealthy target is never in this state
/// at all.
pub const UNHEALTHY_DRAINING_STATE: &str = "unhealthy.draining";

/// How long an `unhealthy` registration of `group` keeps being reported as one whose connections
/// are draining before it is reported plainly unhealthy: the value a caller WROTE for
/// [`UNHEALTHY_DRAINING_INTERVAL`] — "the amount of time for Elastic Load Balancing to wait
/// before changing the state of an unhealthy target from `unhealthy.draining` to `unhealthy`".
///
/// A DURATION the caller configured, so it keeps the value the attribute reports, the same
/// reading [`deregistration_delay`] makes of the drain a deregistration waits out — and BOUNDED
/// by the attribute's own documented range for the same reason: the span is arithmetic on the
/// clock.
///
/// No time at all for the group the attribute does not apply to and for the group no caller wrote
/// it on: the figure the collection reports for it is a zero, and the documented default is the
/// attribute switched OFF ("the default value is 0 seconds"), so such a group terminates the
/// connections at the verdict rather than holding them for a span nobody asked for. That is a
/// different reading from the drain of a deregistration, which has a documented default that is
/// not zero.
fn unhealthy_draining_interval(group: &TargetGroupRecord) -> Duration {
    let Some(spec) = target_group_attribute(UNHEALTHY_DRAINING_INTERVAL) else {
        return Duration::ZERO;
    };
    if !spec.applies_to(group) {
        return Duration::ZERO;
    }
    let Some(carried) = group.written_attribute(UNHEALTHY_DRAINING_INTERVAL) else {
        return Duration::ZERO;
    };
    let ceiling = spec
        .domain
        .integer_ceiling()
        .and_then(|ceiling| u64::try_from(ceiling).ok());
    carried
        .trim()
        .parse::<u64>()
        .ok()
        .map_or(Duration::ZERO, |seconds| {
            Duration::from_secs(ceiling.map_or(seconds, |ceiling| seconds.min(ceiling)))
        })
}

/// The `TargetHealthStateEnum` value of a registration whose health the load balancer has NOT
/// determined yet: the one it reports both while the registration is coming up and while its
/// checks have begun without reaching a verdict ([`INITIAL`], [`INITIAL_HEALTH_CHECKING`]).
///
/// A registration in it is in neither host count, and a group holding one has no count to
/// report at all ([`TargetGroupRecord::reported_host_counts`]).
pub const INITIAL_STATE: &str = "initial";

/// Where the periodic health check of ONE registration has got to: what the checks have
/// observed in a row, and the verdict those runs have reached.
///
/// `UnhealthyThresholdCount` is "the number of consecutive health check failures required
/// before considering a target unhealthy" and `HealthyThresholdCount` "the number of
/// consecutive health check successes required before considering an unhealthy target
/// healthy", so the verdict only MOVES once that many consecutive checks disagree with it —
/// which is what [`TargetProbe::counted`] folds an observation into. Those checks are the ones
/// the group's own cadence makes due ([`health_check_interval`]), so a verdict is never
/// reached sooner than the threshold times that interval. A registration no check has
/// observed anything about carries the verdict it started with, which is the one the clock
/// owes it ([`TargetGroupRecord::health_of`]).
#[derive(Debug, Clone, Default)]
pub struct TargetProbe {
    /// Consecutive failing checks since the last passing one.
    failures: u32,
    /// Consecutive passing checks since the last failing one.
    passes: u32,
    /// What the runs have DECIDED: `Some(true)` once as many consecutive checks passed as
    /// the group's `HealthyThresholdCount`, `Some(false)` once as many failed as its
    /// `UnhealthyThresholdCount`, and `None` while neither threshold has been reached.
    verdict: Option<bool>,
    /// Whether a check has ever FOUND this registration passing, which is the only thing it is
    /// reported `healthy` on.
    ///
    /// `healthy` is a finding of the checks, never a state a registration carries before one
    /// found it: while nothing has found it passing and no verdict is in, the load balancer has
    /// not determined its health, which is the `initial` the model words as it "still sending
    /// the target the minimum number of health checks required to determine its health status"
    /// ([`Self::is_undetermined`]). So a registration no check of has been made, one whose
    /// checks are failing short of the threshold, and one whose checks could not be made at all
    /// are reported alike — as the registration whose health is still being determined.
    ///
    /// Kept across a later failing check, because a state the checks reached only moves once
    /// as many consecutive checks disagree with it as the group's own threshold takes
    /// ([`Self::counted`]): a registration the checks have found healthy is not reported as
    /// one whose health is still being determined on the way to an `unhealthy` verdict, and no
    /// read after a decided one gives the state back to `initial`.
    passed: bool,
    /// What the last FAILING check of this registration found, and `None` while none has
    /// failed: the condition an `unhealthy` verdict is reported with
    /// ([`unhealthy_report`]), which is a fact of the checks rather than of the caller.
    ///
    /// Kept across a passing check, so a verdict the failures reached is reported with the
    /// condition that reached it for as long as it stands; a later failing check replaces it,
    /// because the reason reported is the one the checks last found.
    failed_with: Option<CheckFailure>,
    /// The instant the verdict these checks reached BECAME `unhealthy`, and `None` while the
    /// verdict is anything else.
    ///
    /// What the load balancer does with the connections it holds to such a target is a span of
    /// its own ([`unhealthy_draining_interval`]), measured from the instant the verdict turned —
    /// so the instant is the checks' own fact and is kept for as long as that verdict stands: a
    /// later failing check does not restart the span, and a verdict that moves off `unhealthy`
    /// clears it.
    unhealthy_since: Option<SystemTime>,
}

impl TargetProbe {
    /// Keep what one look at this registration found, WITHOUT counting it toward a verdict:
    /// what this emulator can see about a registration it looks at more often than the
    /// group's cadence runs a check.
    ///
    /// A verdict is a number of consecutive CHECKS away, and the checks are the ones the
    /// configured interval makes due ([`TargetProbe::counted`]), so a look taken between two
    /// of them moves no verdict and finds no health. What it keeps is the CONDITION a failing
    /// look found, which is what the verdict those checks reach is then reported with
    /// ([`Self::failed_with`]).
    pub fn saw(&mut self, observed: Observed) {
        if let Some(failure) = observed.failure() {
            self.failed_with = Some(failure);
        }
    }

    /// Fold one check's observation into the verdict: `observed` is what the check found, `now`
    /// the instant that check was made at, and the two thresholds are the target group's own.
    ///
    /// A threshold the group reports as less than one still takes one check, so a verdict is
    /// never reached by no check at all.
    pub fn counted(
        &mut self,
        observed: Observed,
        healthy_threshold: i32,
        unhealthy_threshold: i32,
        now: SystemTime,
    ) {
        self.saw(observed);
        let threshold = |configured: i32| configured.max(1).unsigned_abs();
        if observed.passed() {
            self.passed = true;
            self.failures = 0;
            self.passes = self.passes.saturating_add(1);
            if self.passes >= threshold(healthy_threshold) {
                self.verdict = Some(true);
            }
        } else {
            self.passes = 0;
            self.failures = self.failures.saturating_add(1);
            if self.failures >= threshold(unhealthy_threshold) {
                self.verdict = Some(false);
            }
        }
        // Since WHEN the verdict has been `unhealthy`, which is what the span the load balancer
        // holds its connections to such a target for is measured from: the instant it turned,
        // kept for as long as it stands ([`Self::unhealthy_since`]).
        self.unhealthy_since = match (self.verdict, self.unhealthy_since) {
            (Some(false), Some(since)) => Some(since),
            (Some(false), None) => Some(now),
            _ => None,
        };
    }

    /// The instant the verdict these checks reached became `unhealthy`, and `None` while it is
    /// not that verdict.
    pub fn unhealthy_since(&self) -> Option<SystemTime> {
        self.unhealthy_since
    }

    /// Whether the checks have decided this registration is unhealthy.
    pub fn is_unhealthy(&self) -> bool {
        self.verdict == Some(false)
    }

    /// Whether the load balancer has NOT determined this registration's health yet, which is
    /// the `initial` the model words as "the load balancer is still sending the target the
    /// minimum number of health checks required to determine its health status"
    /// (`TargetHealth$Reason`).
    ///
    /// Its health is undetermined while no verdict is in and NO check has found it passing:
    /// `healthy` is a finding of the checks, never a state a registration is defaulted to
    /// before one found it. So a registration no check of has been made, one whose checks have
    /// only failed short of the group's threshold, and one whose checks could not be made at
    /// all are reported alike — the load balancer is still sending the checks its health is
    /// determined from.
    ///
    /// A registration a check has found passing is not this, even where a later check failed:
    /// a state the checks reached moves only once as many consecutive checks disagree with it
    /// as the group's own threshold takes, which is what [`Self::counted`] folds — and a
    /// registration that already HAS a verdict is reported as that verdict for the same
    /// reason. So the state machine never gives a decided registration back to `initial`.
    pub fn is_undetermined(&self) -> bool {
        self.verdict.is_none() && !self.passed
    }

    /// What the last FAILING check of this registration found, and `None` while none has
    /// failed — the condition an `unhealthy` verdict is reported with.
    pub fn failed_with(&self) -> Option<CheckFailure> {
        self.failed_with
    }
}

/// The ports the workload behind a registration SERVES, as inclusive ranges of port
/// numbers — one `start..=start` per single port.
///
/// What a health check of that registration can get an answer on: a check CONNECTS to the
/// effective health-check port ([`TargetGroupRecord::health_check_port_of`]), so a port the
/// workload does not serve is a port nothing answers on, however healthy the workload
/// itself is. An EMPTY list declares nothing: the registration of a bare address is one this
/// service knows no ports for, and a check of it observes what it observes about the address
/// alone.
///
/// SHARED, not copied: one workload's declared ports are the same list for every
/// registration that stands for it, so registering it in several target groups costs one
/// allocation and cloning a registration costs none.
pub type ServedPorts = Arc<[RangeInclusive<i32>]>;

/// One reported health, from a `(state, reason, description)` triple above.
fn reported(state: (&str, &str, &str)) -> TargetHealth {
    TargetHealth {
        state: Some(state.0.to_string()),
        reason: Some(state.1.to_string()),
        description: Some(state.2.to_string()),
    }
}

/// The administrative override a target NOTHING overrides is under: the
/// `TargetAdministrativeOverrideStateEnum` value that says so, the
/// `TargetAdministrativeOverrideReasonEnum` reason code for it, and how Elastic Load
/// Balancing describes that state
/// (`smithy_query(query="shape",shape="TargetAdministrativeOverrideStateEnum")` and its
/// reason enum beside it).
const NO_OVERRIDE: (&str, &str, &str) = (
    "no_override",
    "AdministrativeOverride.NoOverride",
    "No override is currently active on target",
);

/// What `TargetHealthDescription$AdministrativeOverride` carries for one reported target:
/// "the administrative override information for the target".
///
/// The states the model names are `no_override` and the ones a ZONAL SHIFT puts a target in
/// (`TargetAdministrativeOverrideStateEnum`). A zonal shift is another service's resource —
/// started, updated and cancelled through Amazon Application Recovery Controller and held in
/// that service's own store, which this one cannot read — and no call of this service, and
/// nothing this store holds, puts an override in effect on a target of a target group. So
/// every target a health read reports here is one no override is active on, and the member
/// carries exactly the state the model names for that, never nothing: a client reading it to
/// decide whether a target is administratively drained has to be able to tell "no override"
/// from "not reported".
///
/// WHICH descriptions carry it at all is [`reported_administrative_override`]'s.
pub fn administrative_override() -> AdministrativeOverride {
    AdministrativeOverride {
        state: Some(NO_OVERRIDE.0.to_string()),
        reason: Some(NO_OVERRIDE.1.to_string()),
        description: Some(NO_OVERRIDE.2.to_string()),
    }
}

/// The administrative override one description carries, given the health it reports.
///
/// An administrative override is what the load balancer is being told to do with the traffic it
/// sends a target IN SERVICE behind it, so it is reported for exactly those targets: the ones
/// the load balancer is checking and may route to — coming up, found healthy, or found
/// unhealthy — and the one whose checks the group turned off, which is in service all the same.
/// A target of a group no load balancer uses is behind none, and a draining one is leaving, so
/// neither has traffic to override and the member is absent from their descriptions entirely.
/// Recorded behaviour: a client tells a target in service from one that is not by the presence
/// of the block.
fn reported_administrative_override(health: &TargetHealth) -> Option<AdministrativeOverride> {
    let state = health.state.as_deref()?;
    (state != UNUSED_NOT_IN_USE.0 && state != DRAINING.0).then(administrative_override)
}

/// The `AnomalyResultEnum` value a target no anomaly has been detected for is reported
/// under: "if no anomalies were detected, the result is `normal`"
/// (`TargetHealthDescription$AnomalyDetection`).
const NO_ANOMALY_DETECTED: &str = "normal";

/// The `MitigationInEffectEnum` value reported where no anomaly mitigation is in progress —
/// `AnomalyDetection$MitigationInEffect` "indicates whether anomaly mitigation is in
/// progress".
const MITIGATION_NOT_IN_EFFECT: &str = "no";

/// What `TargetHealthDescription$AnomalyDetection` carries for one reported target: "the
/// anomaly detection result for the target".
///
/// `Result` is "the latest anomaly detection result", and the model gives its baseline: "if
/// no anomalies were detected, the result is `normal`". Nothing in this emulator has found a
/// target's traffic anomalous — an anomaly is a deviation the load balancer detects in the
/// responses a target gives the traffic it is sent, which nothing here records a finding of —
/// so every target is reported at that baseline. `MitigationInEffect` is whether mitigation
/// "is in progress", which takes an anomaly to mitigate, so no target is under mitigation
/// either.
///
/// Reported only where the request's `Include` options select the block
/// ([`IncludedBlocks`]), which is the whole observable effect of that member.
pub fn anomaly_detection() -> AnomalyDetection {
    AnomalyDetection {
        result: Some(NO_ANOMALY_DETECTED.to_string()),
        mitigation_in_effect: Some(MITIGATION_NOT_IN_EFFECT.to_string()),
    }
}

/// The `DescribeTargetHealthInputIncludeEnum` option that selects the anomaly-detection
/// block of a description (`smithy_query(query="shape",
/// shape="DescribeTargetHealthInputIncludeEnum")`).
pub const INCLUDE_ANOMALY_DETECTION: &str = "AnomalyDetection";

/// The option of that same enum that selects EVERY optional block, so a caller that wants
/// them all names one value rather than enumerating them.
pub const INCLUDE_ALL: &str = "All";

/// Which OPTIONAL blocks of a target health description a read reports.
///
/// `DescribeTargetHealthInput$Include` is "used to include anomaly detection information":
/// the member selects blocks that are otherwise left out, so a block it does not name is
/// absent from the answer and one it names is present on every description the answer
/// carries. Read once, where the request is read, so the handler and the descriptions it
/// builds cannot disagree about what was asked for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct IncludedBlocks {
    /// Whether the anomaly-detection block is part of the answer.
    pub anomaly_detection: bool,
}

impl IncludedBlocks {
    /// The blocks the `Include` options of a request select — none for a request that names
    /// no option at all, which is the answer without any optional block.
    ///
    /// The values are the enum's own ([`INCLUDE_ANOMALY_DETECTION`], [`INCLUDE_ALL`]); a
    /// value outside the enum never reaches here, because the member targets an enum and the
    /// request walk refuses one that is not among its values.
    pub fn selected_by(include: Option<&[String]>) -> Self {
        let options = include.unwrap_or_default();
        let selects = |option: &str| options.iter().any(|named| named == option);
        Self {
            anomaly_detection: selects(INCLUDE_ANOMALY_DETECTION) || selects(INCLUDE_ALL),
        }
    }

    /// The anomaly-detection block of one description under these options: the target's own
    /// anomaly detection where the options select it, and nothing where they do not.
    pub fn reported_anomaly_detection(self) -> Option<AnomalyDetection> {
        self.anomaly_detection.then(anomaly_detection)
    }
}

/// What another emulated service's SCHEDULER declares about one registration it makes in a
/// target group on behalf of a workload it runs ([`TargetGroupRecord::register_for`]).
///
/// Every member is the scheduler's own word about the workload, which is what this service
/// cannot know: where it is reached, and the two facts a health check of it is read against.
#[derive(Debug, Clone)]
pub struct SchedulerRegistration {
    /// The target's id: the address the load balancer reaches the workload at.
    pub id: String,
    /// The port it receives traffic on, and `None` for a registration that takes the target
    /// group's own port.
    pub port: Option<i32>,
    /// The Availability Zone the target is in, and `None` for one whose zone is unknown.
    pub availability_zone: Option<String>,
    /// The workload this registration stands for, which is what lets the scheduler that
    /// added it take it out again ([`TargetGroupRecord::scheduler_registrations`]).
    pub workload: String,
    /// The ports that workload LISTENS on ([`ServedPorts`]): a check of this registration
    /// gets an answer only on a port among them, so a health check the target group points
    /// at any other port is answered by nothing. `None` for a scheduler that declares
    /// nothing about them, which leaves the ports unknown; `Some` of an EMPTY set is a
    /// scheduler that holds the workload's servers and states it is listening on none.
    pub serves_ports: Option<ServedPorts>,
    /// The security groups GOVERNING that address ([`GuardingGroups`]): a check of this
    /// registration ARRIVES only if an inbound rule of one of them admits it from the load
    /// balancer performing it ([`super::health_check_firewall`]). A scheduler that declares
    /// none leaves the groups unknown, and the groups of the interface holding the address
    /// are read instead.
    pub guarded_by: GuardingGroups,
}

/// The only Availability Zone a target of a `lambda` target group is in
/// (`TargetDescription$AvailabilityZone`: "if the target type is `lambda`, this parameter is
/// optional and the only supported value is `all`").
///
/// A Lambda function is invoked rather than reached at an address, so it sits in no one zone
/// of the target group's network: it is reachable from the load balancer nodes of every
/// enabled zone, which is what `all` means for this member ("an Availability Zone or `all`.
/// This determines whether the target receives traffic from the load balancer nodes in the
/// specified Availability Zone or from all enabled Availability Zones for the load
/// balancer").
pub const ALL_AVAILABILITY_ZONES: &str = "all";

/// The Availability Zone a registration is STORED under, and therefore the one every read of
/// it reports.
///
/// A target whose zone the group's network decides takes the zone that was resolved for it —
/// "if the target type is `ip` and the IP address is in a subnet of the VPC for the target
/// group, the Availability Zone is automatically detected" — else the zone the request named
/// for it. A target of a `lambda` group is in NO such zone and has only one supported value
/// for the member ([`ALL_AVAILABILITY_ZONES`]), so a registration of one carries that value
/// whether or not the request named it: the member is not a caller-chosen setting there but
/// the one fact the target type fixes.
pub fn registered_availability_zone(
    target_type: &str,
    resolved: Option<String>,
    declared: Option<&str>,
) -> Option<String> {
    if target_type == LAMBDA_TARGET_TYPE {
        return Some(ALL_AVAILABILITY_ZONES.to_string());
    }
    resolved.or_else(|| declared.map(str::to_string))
}

/// The target types whose targets sit in the zone their own RESOURCE is in, so a registration
/// of one names no zone of its own: "this parameter is not supported if the target type of the
/// target group is `instance` or `alb`" (`TargetDescription$AvailabilityZone`).
///
/// An `instance` target is an EC2 instance, and an `alb` target a load balancer, each already
/// placed in the zones of its own network interfaces; an `ip` target is a bare address, which is
/// why that target type is the one the member is documented for ("if the target type is `ip` and
/// the IP address is in a subnet of the VPC for the target group, the Availability Zone is
/// automatically detected and this parameter is optional"), and a `lambda` target is in no one
/// zone at all ([`ALL_AVAILABILITY_ZONES`]).
const TARGET_TYPES_PLACED_BY_THEIR_RESOURCE: [&str; 2] =
    [INSTANCE_TARGET_TYPE, LOAD_BALANCER_TARGET_TYPE];

/// Refuse a registration that OVERRIDES the Availability Zone of a target whose zone its own
/// resource fixes ([`TARGET_TYPES_PLACED_BY_THEIR_RESOURCE`]).
///
/// The member is documented as unsupported for those target types, and the model declares it on
/// `TargetDescription` without stating the dependency on the group's `TargetType`, so the
/// boundary validator passes the combination and this is the only gate: a zone named for a
/// target the group's own target type already places is a value the request has to drop rather
/// than an override to store, which is this service's `ValidationError`. The sentence is Elastic
/// Load Balancing's own for that class (recorded behaviour): fixed text whose one variable part
/// is the target type the group holds, which is what the caller has to act on.
///
/// A member carrying nothing states no zone, so it names no override — an awsQuery request can
/// carry an empty member, and such a member asks for nothing.
pub fn check_registered_availability_zone(
    target_type: &str,
    declared: Option<&str>,
) -> Result<(), String> {
    if !TARGET_TYPES_PLACED_BY_THEIR_RESOURCE.contains(&target_type) {
        return Ok(());
    }
    if !member_stated(declared) {
        return Ok(());
    }
    Err(format!(
        "If the target type is {target_type}, you cannot override the Availability Zone"
    ))
}

impl RegisteredTarget {
    /// Whether the workload behind this registration answers on `port` — `None` when
    /// nothing declares which ports it serves ([`ServedPorts`]), which is no answer either
    /// way rather than a port it does not serve.
    ///
    /// A scheduler that declares the EMPTY set is answered `false` for every port: such a
    /// scheduler holds the workload's own servers, so the set it declares is the whole of
    /// what listens behind the registration and a workload running no server at all answers
    /// nowhere. Only a declaration that was never made is silence.
    ///
    /// The one reading of [`RegisteredTarget::serves_ports`], so the health check and any
    /// later reader of a registration's ports agree on what a declared set means.
    pub fn serves(&self, port: i32) -> Option<bool> {
        let declared = self.serves_ports.as_ref()?;
        Some(declared.iter().any(|range| range.contains(&port)))
    }
}

impl TargetGroupRecord {
    /// Health checking on this group's registrations BEGINS now: every registration it
    /// already holds owes its move out of `initial` a settling span from this instant, and
    /// its FIRST check is owed one of this group's check intervals into it.
    ///
    /// Called where a target group becomes one a load balancer forwards to, which is what
    /// starts the health checks: before that nothing is checking these targets, so their
    /// reported state is `unused` rather than a health, and the `initial` their first
    /// check runs under has not started. A registration that is DRAINING is not checked
    /// again — it is leaving the group — so its spans are left alone.
    ///
    /// The first check is owed one of those intervals into the checking
    /// ([`first_check_due_at`]) and every later one comes one interval after the last
    /// ([`Self::observed_check`]): a verdict is a RUN of consecutive checks, so the run that
    /// decides one takes as many intervals as it takes checks. Until that run is in, the
    /// registration is in the `initial` `TargetHealth$Reason` words as the load balancer still
    /// sending "the minimum number of health checks required to determine its health status".
    pub fn begin_health_checking(&mut self, now: SystemTime) {
        let first_check = first_check_due_at(self, now);
        for target in self.targets.values_mut() {
            if target.draining_until.is_none() {
                target.healthy_at = due_at(now, SETTLE_AFTER);
                target.checks_due_at = first_check;
            }
        }
    }

    /// Hold every pending check of this group to one spacing from `now`: no registration
    /// waits longer than that for its next check ([`health_check_interval`]).
    ///
    /// Called where `ModifyTargetGroup` writes the health check a group carries. A write to the
    /// check is in force from the moment it is made, so a registration whose next check sits
    /// further off than one spacing of the cadence the write stored is brought forward to it and
    /// one due sooner keeps the instant the group already owes it: a modify never postpones a
    /// check. What this re-bases is therefore a schedule made under the PREVIOUS cadence — a
    /// registration scheduled under the one now in force already waits no longer.
    pub fn reschedule_checks(&mut self, now: SystemTime) {
        let due = due_at(now, health_check_interval(self));
        for target in self.targets.values_mut() {
            if target.draining_until.is_none() {
                target.checks_due_at = target.checks_due_at.min(due);
            }
        }
    }

    /// Fold what ONE look at the registration `key` names observed into its probe, and move
    /// that registration on to its next check.
    ///
    /// A look taken once the group's own cadence has made a check due IS that check: its next
    /// one comes due one `HealthCheckIntervalSeconds` later ([`health_check_interval`]), so
    /// `UnhealthyThresholdCount` consecutive failures take that many intervals to be in, and
    /// what the check observed is counted toward the verdict. A look taken between two checks
    /// counts toward no verdict and only keeps the condition it found ([`TargetProbe::saw`]),
    /// which is what the verdict those checks reach is then reported with.
    ///
    /// `observed` is `None` for a check that observed NOTHING — a registration this reading
    /// performs no check of at all ([`super::host_counts`]). The cadence moves on, and the
    /// probe keeps the verdict it has: nothing is failed on silence, and nothing is found
    /// healthy on it either.
    ///
    /// A key this group no longer holds is skipped: the look ran with no guard held, so a
    /// deregistration may have taken that registration out in the meantime.
    pub fn observed_check(&mut self, key: &TargetKey, observed: Option<Observed>, now: SystemTime) {
        let interval = health_check_interval(self);
        let (healthy_threshold, unhealthy_threshold) = (
            self.health_check.healthy_threshold,
            self.health_check.unhealthy_threshold,
        );
        let Some(target) = self.targets.get_mut(key) else {
            return;
        };
        let due = now >= target.checks_due_at;
        if due {
            target.checks_due_at = due_at(now, interval);
        }
        let Some(observed) = observed else {
            return;
        };
        if due {
            target.probe.counted(
                observed,
                healthy_threshold,
                unhealthy_threshold,
                now,
            );
        } else {
            target.probe.saw(observed);
        }
    }

    /// When the next check of one of this group's registrations comes due, as the span from
    /// `now` — `None` for a group holding no registration to check.
    ///
    /// What the one publisher clock reads so that it wakes for a check rather than sleeping
    /// past it ([`super::host_counts`]): a verdict is a number of checks away, so a check
    /// that is due has to be taken for the verdict to arrive on the cadence the caller
    /// configured. A check already past its due instant is owed at once, which is a span of
    /// no time.
    pub fn next_check_in(&self, now: SystemTime) -> Option<Duration> {
        self.targets
            .values()
            .map(|target| {
                target
                    .checks_due_at
                    .duration_since(now)
                    .unwrap_or(Duration::ZERO)
            })
            .min()
    }

    /// Whether a LOAD BALANCER has connections to this target group's registrations to
    /// drain, which is what a deregistration of one waits out.
    ///
    /// Connection draining is something the load balancer does: it "stops sending requests
    /// to targets that are deregistering, but uses connection draining to ensure that
    /// in-flight traffic completes on the existing connections" (`DeregisterTargets`), and
    /// `draining` is the state of a target the load balancer "is draining connections to"
    /// (`TargetHealthStateEnum`). A target group no load balancer forwards to is therefore
    /// one nothing has ever sent a request through — its registrations are reported
    /// `unused`/`Target.NotInUse` for exactly that reason ([`Self::health_of`]) — so there
    /// is no in-flight traffic on it to let finish.
    pub fn drains_connections(&self) -> bool {
        !self.load_balancer_arns.is_empty()
    }

    /// How long a deregistration from this target group drains for: the drain the group
    /// carries ([`deregistration_delay`]) where a load balancer has connections to it to
    /// drain, and no time at all where none has ([`Self::drains_connections`]).
    fn drain_of_a_deregistration(&self) -> Duration {
        if !self.drains_connections() {
            return Duration::ZERO;
        }
        deregistration_delay(self)
    }

    /// Deregister the registration `key` names: the state transition
    /// `DeregisterTargets` performs.
    ///
    /// A deregistering registration enters `draining` and stays in the group until
    /// [`deregistration_delay`] has passed — "the amount of time ... to wait before
    /// changing the state of a deregistering target from `draining` to `unused`" — which
    /// is the contract a client that drains connections before tearing a target down
    /// waits on. Only a drain that takes no time at all — a group whose attribute is
    /// written to zero, one the attribute does not apply to, or one with no connections to
    /// drain at all ([`Self::drains_connections`]) — removes the registration at once. A
    /// deregistration asked for twice keeps the instant the first one set: the drain does
    /// not restart.
    pub fn deregister(&mut self, key: &TargetKey, now: SystemTime) {
        let drains_for = self.drain_of_a_deregistration();
        if drains_for.is_zero() {
            self.targets.remove(key);
            return;
        }
        if let Some(target) = self.targets.get_mut(key) {
            if target.draining_until.is_none() {
                target.draining_until = Some(due_at(now, drains_for));
            }
        }
    }

    /// The registrations of this group that another emulated service's SCHEDULER owns,
    /// each as the key it is stored under and the workload it stands for
    /// ([`RegisteredTarget::registered_for`]).
    ///
    /// What a scheduler reconciling its workload's registrations may act on: a
    /// registration a `RegisterTargets` caller made is absent from this, so a reconcile
    /// cannot take a caller's own target out of the group. It answers EVERY scheduler's,
    /// because this service cannot know whose a workload is — the caller filters the answer
    /// to the workloads it owns, so two schedulers sharing one group leave each other's
    /// registrations alone.
    pub fn scheduler_registrations(&self) -> Vec<(TargetKey, String)> {
        self.targets
            .iter()
            .filter_map(|(key, target)| {
                target
                    .registered_for
                    .as_ref()
                    .map(|workload| (key.clone(), workload.clone()))
            })
            .collect()
    }

    /// Register the target `declared` describes, on behalf of the emulated service whose
    /// scheduler owns the workload it stands for — the Amazon ECS service registering a task
    /// its `loadBalancers` bind.
    ///
    /// The registration is this group's own in every respect a reader sees: it is keyed and
    /// health-checked exactly as `RegisterTargets` keys and checks one, so it begins
    /// `initial` and is reported whatever its checks then determine
    /// ([`TargetGroupRecord::health_of`]). It carries the workload it stands for, which is
    /// what lets the scheduler that added it take it out again.
    ///
    /// A registration IN SERVICE is not replaced: a key this group already holds — whether a
    /// caller registered it or the same workload did — is left exactly as it is, so a
    /// reconcile does not restart a health check. One that is DRAINING is returned to
    /// service, exactly as `RegisterTargets` returns one (`crate::ops::register_targets`):
    /// `draining` is the state of a target "in the process of being deregistered and the
    /// deregistration delay period has not expired" (`TargetHealth$Reason`
    /// `Target.DeregistrationInProgress`), which a target registered again is not — so the
    /// deregistration is cancelled and the registration is checked from now, rather than
    /// waiting out a drain it is no longer in and leaving the workload reachable through
    /// nothing in the meantime. A group already holding its quota of targets
    /// ([`targets_per_target_group`]) takes no further registration, the same bound
    /// `RegisterTargets` refuses past; a key already held takes up no further room, so
    /// returning one to service is not held to that bound.
    ///
    /// Answers whether this call put a registration in service.
    pub fn register_for(&mut self, declared: &SchedulerRegistration, now: SystemTime) -> bool {
        let key: TargetKey = (declared.id.clone(), declared.port.or(self.port));
        match self.targets.get(&key) {
            // Being deregistered: this call cancels that, and the record below replaces it.
            Some(held) if held.draining_until.is_some() => {}
            Some(_) => return false,
            None if self.targets.len() >= targets_per_target_group(self) => return false,
            None => {}
        }
        // The zone this registration is stored under, read off the group before it is
        // written to: a target type whose targets are in no one zone of the group's network
        // carries the one value the member supports there
        // ([`registered_availability_zone`]).
        let availability_zone = registered_availability_zone(
            &self.target_type,
            declared.availability_zone.clone(),
            None,
        );
        // And when the first check of it comes due, read off the group the same way
        // ([`first_check_due_at`]).
        let first_check = first_check_due_at(self, now);
        self.targets.insert(
            key.clone(),
            RegisteredTarget {
                id: key.0,
                port: key.1,
                availability_zone,
                registered_at: now,
                healthy_at: due_at(now, SETTLE_AFTER),
                // This record REPLACES whatever the key held, so a target that was being
                // deregistered is no longer in a drain and no longer leaves the group when
                // that drain runs out.
                draining_until: None,
                // The first check of it is owed one health-check interval into its checking
                // ([`first_check_due_at`]), and every later one comes one interval after the
                // last — so the run of consecutive checks a verdict takes takes that many
                // intervals.
                checks_due_at: first_check,
                probe: TargetProbe::default(),
                registered_for: Some(declared.workload.clone()),
                serves_ports: declared.serves_ports.clone(),
                guarded_by: GuardingGroups::clone(&declared.guarded_by),
            },
        );
        true
    }

    /// Bring what the SCHEDULER that owns a registration declares about its workload in line
    /// with what it holds NOW: the ports something behind the workload is listening on and the
    /// security groups governing its address.
    ///
    /// Both members are the scheduler's own word about a workload it RUNS, and what it holds
    /// changes while that workload does — a server its containers start or stop, the groups a
    /// placement gave its interface. A reconcile therefore brings them in line on every pass,
    /// exactly as it brings the SET of registrations in line
    /// ([`Self::register_for`]), so a health check is read against what is behind the
    /// registration now rather than against what was behind it at the instant it was made.
    /// Everything the check itself depends on otherwise is left untouched — the probe, the
    /// schedule the next check is due on, the drain — so this restarts no check and decides no
    /// health.
    ///
    /// Only a registration this group holds AS that scheduler's workload is touched: a
    /// `RegisterTargets` caller's own declares neither member, and one another workload's
    /// scheduler owns is none of this caller's business, which is what the stored workload
    /// tells apart ([`RegisteredTarget::registered_for`]).
    pub fn redeclare_for(&mut self, declared: &SchedulerRegistration) {
        let key: TargetKey = (declared.id.clone(), declared.port.or(self.port));
        let Some(target) = self.targets.get_mut(&key) else {
            return;
        };
        if target.registered_for.as_deref() != Some(declared.workload.as_str()) {
            return;
        }
        target.serves_ports = declared.serves_ports.clone();
        target.guarded_by = GuardingGroups::clone(&declared.guarded_by);
    }

    /// Materialise what the clock already owes this group: a registration whose draining
    /// span is over has LEFT the target group, whether or not anything called in the
    /// meantime.
    ///
    /// Called by the operations that read or write this group's registrations, so the
    /// removal a deregistration already made due is what a later caller sees. It owes the
    /// same removal at the same instant to every caller, so this moves no state a call of
    /// its own would not have moved.
    pub fn settle_draining(&mut self, now: SystemTime) {
        self.targets
            .retain(|_, target| target.draining_until.is_none_or(|due| now < due));
    }

    /// Release every registration that is draining connections this target group no longer
    /// has: the removal the deregistration of it owes once nothing routes to the group.
    ///
    /// The drain of a deregistration is the LOAD BALANCER letting in-flight traffic finish
    /// on the connections it holds ([`Self::drains_connections`]), so it lasts only while a
    /// load balancer routes to the group — the same reading that decides whether a
    /// deregistration drains at all ([`Self::deregister`]). A group the last
    /// forwarding action has been taken away from holds no such connection any more, so
    /// what was still draining through it has nothing left to finish and leaves the group
    /// at once, exactly as a deregistration from a group nothing routes to does.
    ///
    /// Called where a target group STOPS being one a load balancer forwards to — the
    /// listener or the load balancer behind it going away, or its actions being pointed
    /// elsewhere — so the release is made by the call that took the routing away rather
    /// than by whatever reads the group next.
    pub fn release_drains_without_connections(&mut self) {
        if self.drains_connections() {
            return;
        }
        self.targets
            .retain(|_, target| target.draining_until.is_none());
    }

    /// Whether anything routes to the Availability Zone this registration sits in: one the
    /// load balancers forwarding to this group have ENABLED.
    ///
    /// `TargetHealth$Reason` words a registration nothing routes to as "`Target.NotInUse` - The
    /// target group is not used by any load balancer or the target is in an Availability Zone
    /// that is not enabled for its load balancer", and
    /// `TargetDescription$AvailabilityZone` says what the member decides: "an Availability Zone
    /// or `all`. This determines whether the target receives traffic from the load balancer
    /// nodes in the specified Availability Zone or from all enabled Availability Zones for the
    /// load balancer". A zone no load balancer of this group is attached to therefore has no
    /// node to reach the target from, so the target is not health-checked at all and the read
    /// reports the WIRING rather than a health ([`Self::health_of`]).
    ///
    /// `true` wherever the question is not decided, because a registration is not reported out
    /// of use against something this store could not read:
    ///
    /// * a registration carrying NO zone — a target type whose targets are placed by their own
    ///   resource, which names none of its own
    ///   ([`TARGET_TYPES_PLACED_BY_THEIR_RESOURCE`]);
    /// * one in every enabled zone at once ([`ALL_AVAILABILITY_ZONES`], the only value a
    ///   `lambda` group's registration carries), which is what that value means;
    /// * a group whose load balancers are attached to no zone this store holds
    ///   ([`TargetGroupRecord::serving_zones`] empty), which names no zone to compare against.
    pub fn serves_the_zone_of(&self, target: &RegisteredTarget) -> bool {
        let Some(zone) = target.availability_zone.as_deref() else {
            return true;
        };
        if zone == ALL_AVAILABILITY_ZONES || self.serving_zones.is_empty() {
            return true;
        }
        self.serving_zones.iter().any(|enabled| enabled == zone)
    }

    /// The health of one registered target, derived from what is stored plus the clock:
    /// a deregistering target is draining, a target group no load balancer forwards to
    /// has nothing checking its targets, a group whose health checks are off reports them
    /// unavailable, a registration whose checking has not settled yet is still coming
    /// up, and one whose health the checks have not determined yet is still being checked.
    pub fn health_of(&self, target: &RegisteredTarget, now: SystemTime) -> TargetHealth {
        if let Some(due) = target.draining_until {
            // The drain the caller asked for, until the instant it is over — past which
            // the registration has left the group ([`Self::settle_draining`]) and is no
            // registration of this group at all.
            return reported(if now < due { DRAINING } else { UNUSED_NOT_REGISTERED });
        }
        if self.load_balancer_arns.is_empty() {
            return reported(UNUSED_NOT_IN_USE);
        }
        if !self.serves_the_zone_of(target) {
            // Nothing routes to the zone this registration sits in, so no load balancer node
            // reaches it and none health-checks it: the same `unused` and the same reason code as
            // the group nothing forwards to, which the model gives both readings of ("the target
            // group is not used by any load balancer OR the target is in an Availability Zone that
            // is not enabled for its load balancer") — under the description Elastic Load Balancing
            // words THIS reading with, because a load balancer does forward to the group and what
            // the client has to act on is the zone ([`UNUSED_ZONE_NOT_ENABLED`]).
            return reported(UNUSED_ZONE_NOT_ENABLED);
        }
        if !self.health_check.enabled {
            return reported(UNAVAILABLE);
        }
        if now < target.healthy_at {
            return reported(INITIAL);
        }
        if target.probe.is_unhealthy() {
            // The checks have run and this registration did not pass them: the load balancer
            // considers a target unhealthy once the group's threshold of consecutive failures
            // is reached, and `TargetHealth$Reason` words the condition those checks found —
            // an answer the group's success criterion rejects, a check that came back with no
            // response, or a check nothing answered at all, which the family making the checks
            // of this group words as its own ([`unhealthy_report`]).
            let report = unhealthy_report(
                target.probe.failed_with(),
                self.family(),
                self.health_check_is_http(),
            );
            // And while the group is one that keeps the connections it holds to such a target,
            // the state is the one the model gives a target that is unhealthy with traffic still
            // on it, until the interval the group carries has passed since the verdict turned
            // ([`UNHEALTHY_DRAINING_STATE`]).
            return self.draining_unhealthy(target, report, now);
        }
        if target.probe.is_undetermined() {
            // The load balancer has not determined this registration's health: no check of it
            // has found it passing — none has been made yet, the ones made have failed without
            // reaching the group's threshold, or none could be made at all. `healthy` is a
            // finding of the checks, so until one has found it the state is the `initial`
            // `TargetHealth$Reason` words as the minimum number of checks still being sent,
            // and a registration whose checks are failing is not reported healthy on the way
            // to its verdict.
            return reported(INITIAL_HEALTH_CHECKING);
        }
        // What the checks FOUND: a registration one of them found passing, which is the only
        // thing this state is reported on.
        TargetHealth {
            state: Some(HEALTHY_STATE.to_string()),
            reason: None,
            description: None,
        }
    }

    /// The `unhealthy` verdict `report` words, as the state a target whose connections this
    /// group is still DRAINING is reported in.
    ///
    /// The reason and the description are the verdict's own either way — they are what the checks
    /// found — and only the state differs: a target group told to keep the connections it holds
    /// to an unhealthy target keeps them for the interval it carries
    /// ([`unhealthy_draining_interval`]), and over that interval the target is reported as one
    /// that is unhealthy with traffic still on it ([`UNHEALTHY_DRAINING_STATE`]). Past the
    /// interval, and for every group that carries none, the state is the plain `unhealthy` the
    /// verdict is.
    ///
    /// The interval is measured from the instant the verdict TURNED unhealthy
    /// ([`TargetProbe::unhealthy_since`]), which is a fact of the checks: a registration whose
    /// checks go on failing does not restart it, and one whose checks bring it back out of the
    /// verdict leaves the state behind with the verdict.
    fn draining_unhealthy(
        &self,
        target: &RegisteredTarget,
        report: TargetHealth,
        now: SystemTime,
    ) -> TargetHealth {
        let interval = unhealthy_draining_interval(self);
        if interval.is_zero() {
            return report;
        }
        let Some(since) = target.probe.unhealthy_since() else {
            return report;
        };
        if now >= due_at(since, interval) {
            return report;
        }
        TargetHealth {
            state: Some(UNHEALTHY_DRAINING_STATE.to_string()),
            ..report
        }
    }

    /// The description of a target that is not registered with this group.
    ///
    /// It carries the same `HealthCheckPort` a registered target's does
    /// (`TargetGroupRecord::health_check_port_for`): the port is the group's health-check
    /// configuration read against the target the request named, which an unregistered
    /// target has as much as a registered one.
    ///
    /// And the same `Target$Port`: the port the request named, else the target group's own
    /// ("the port on which the targets receive traffic … you can override the port for a
    /// target when you register it"), which is the port the registration this target would
    /// be is keyed by. So a read answers the port the traffic to that target would go to,
    /// whether or not anything is registered on it.
    pub fn unregistered_health_description(
        &self,
        target: &TargetDescription,
        included: IncludedBlocks,
    ) -> TargetHealthDescription {
        let health = reported(UNUSED_NOT_REGISTERED);
        TargetHealthDescription {
            target: Some(TargetDescription {
                port: target.port.or(self.port),
                ..target.clone()
            }),
            health_check_port: self.health_check_port_for(target.port),
            // The optional block the request asked for, and the override in effect on a target
            // in service behind a load balancer — which a target this group holds no
            // registration of is not ([`anomaly_detection`],
            // [`reported_administrative_override`]).
            anomaly_detection: included.reported_anomaly_detection(),
            administrative_override: reported_administrative_override(&health),
            target_health: Some(health),
        }
    }

    /// The health description of one registered target.
    ///
    /// `included` is what the request's `Include` options select ([`IncludedBlocks`]), which
    /// decides the optional blocks this description carries; the `AdministrativeOverride` is
    /// not one of those — it is reported for every target IN SERVICE behind a load balancer
    /// ([`reported_administrative_override`]).
    pub fn health_description_of(
        &self,
        target: &RegisteredTarget,
        now: SystemTime,
        included: IncludedBlocks,
    ) -> TargetHealthDescription {
        let health = self.health_of(target, now);
        TargetHealthDescription {
            target: Some(TargetDescription {
                id: target.id.clone(),
                port: target.port,
                availability_zone: target.availability_zone.clone(),
                quic_server_id: None,
            }),
            health_check_port: self.health_check_port_of(target),
            anomaly_detection: included.reported_anomaly_detection(),
            administrative_override: reported_administrative_override(&health),
            target_health: Some(health),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The three members one reported health carries, which is what the suites below compare.
    fn members(health: &TargetHealth) -> (&str, &str, &str) {
        (
            health.state.as_deref().unwrap_or_default(),
            health.reason.as_deref().unwrap_or_default(),
            health.description.as_deref().unwrap_or_default(),
        )
    }

    /// A target group carrying `configured` as its deregistration delay.
    fn group_with(configured: Option<&str>) -> TargetGroupRecord {
        let mut group = TargetGroupRecord {
            protocol: Some("HTTP".to_string()),
            target_type: "instance".to_string(),
            load_balancer_arns: vec!["an-attached-load-balancer".to_string()],
            ..TargetGroupRecord::default()
        };
        if let Some(configured) = configured {
            group.attributes.insert(
                DEREGISTRATION_DELAY_ATTRIBUTE.to_string(),
                configured.to_string(),
            );
        }
        group
    }

    /// One row of the cadence table: the case, the cadence a CALLER asked for (`None` for a
    /// target group no caller wrote the member on, which carries the documented default), the
    /// stored `(HealthyThresholdCount, UnhealthyThresholdCount)`, and the spacing the rule gives
    /// it.
    type CadenceCase = (&'static str, Option<i32>, (i32, i32), Duration);
    /// The most consecutive checks `HealthCheckThresholdCount` may ask for ("the range is
    /// 2-10"), which the rows below take as the longest run a group's threshold can state.
    const MAX_HEALTH_CHECK_THRESHOLD_COUNT: i32 = 10;

    /// The shortest and the longest cadence `HealthCheckIntervalSeconds` may be written at ("the
    /// range is 5-300"), which is the range a write of it is refused outside: the rows below take
    /// them as the ends of what a target group can legitimately carry.
    const MIN_HEALTH_CHECK_INTERVAL_SECONDS: i32 = 5;
    const MAX_HEALTH_CHECK_INTERVAL_SECONDS: i32 = 300;

    /// RULE: the span between two checks of a registration is the cadence a CALLER asked for —
    /// `HealthCheckIntervalSeconds`, at the value the request carries — bounded by
    /// that member's published range, so a figure no write of it could have stored is checked at
    /// the shortest spacing it admits, and held to the widest spacing that still keeps the whole
    /// run of checks either threshold counts inside the span this emulator settles a clock-owed
    /// move in ([`MAX_VERDICT_RUN`], shared out over that run by [`spacing_ceiling`]): a run no
    /// poll loop outlasts is a verdict a client never reads. A group that asked for NO cadence is
    /// waiting on no number of its own — the default the create materialised being a value a read
    /// answers rather than a duration a client is waiting on — so it is checked at the span this
    /// emulator settles a transition of its own in, held under that same ceiling.
    /// The FIRST of those checks is owed one such spacing into
    /// the checking and never at the instant it begins, so a caller acting straight after the
    /// call that began it still reads the transient state.
    ///
    /// The rows span what the rule generalises over: each published bound of the member, one
    /// value past each of them, the documented default written by hand, a figure no write could
    /// have stored, a group that asked for no cadence at all,
    /// and — crossed with those — how many consecutive checks the group's thresholds make the
    /// verdict's run, which decides both how many spacings that run takes and, past the ceiling,
    /// how wide each of them may be.
    #[test]
    fn the_checks_are_spaced_by_the_cadence_the_caller_asked_for() {
        let rows: [CadenceCase; 14] = [
            // Every row's configured cadence would carry the run past the ceiling — the shortest
            // the member admits is already wider than the whole span a clock-owed move is settled
            // in — so each is checked at the widest spacing that keeps the run inside it, which is
            // that span over the checks the longer threshold counts and the one more spacing a
            // client may arrive on ([`spacing_ceiling`]).
            (
                "the documented default cadence at the documented default thresholds",
                Some(30),
                (5, 2),
                MAX_VERDICT_RUN / 6,
            ),
            (
                "the documented default cadence at the fewest checks either threshold asks for",
                Some(30),
                (2, 2),
                MAX_VERDICT_RUN / 3,
            ),
            (
                "the shortest cadence the member admits, at the fewest failing checks the \
                 threshold asks for",
                Some(MIN_HEALTH_CHECK_INTERVAL_SECONDS),
                (2, 2),
                MAX_VERDICT_RUN / 3,
            ),
            (
                "the shortest cadence the member admits, at the most failing checks the \
                 threshold admits",
                Some(MIN_HEALTH_CHECK_INTERVAL_SECONDS),
                (2, MAX_HEALTH_CHECK_THRESHOLD_COUNT),
                MAX_VERDICT_RUN / 11,
            ),
            (
                "a ten-second cadence at the fewest failing checks the threshold asks for",
                Some(10),
                (2, 2),
                MAX_VERDICT_RUN / 3,
            ),
            (
                "the longest cadence the member admits",
                Some(MAX_HEALTH_CHECK_INTERVAL_SECONDS),
                (2, 2),
                MAX_VERDICT_RUN / 3,
            ),
            (
                "one second under the shortest, held to the shortest the member admits",
                Some(MIN_HEALTH_CHECK_INTERVAL_SECONDS - 1),
                (2, 2),
                MAX_VERDICT_RUN / 3,
            ),
            (
                "one second over the longest, held to the longest the member admits",
                Some(MAX_HEALTH_CHECK_INTERVAL_SECONDS + 1),
                (5, 2),
                MAX_VERDICT_RUN / 6,
            ),
            (
                "a twenty-second cadence at the most failing checks the threshold admits",
                Some(20),
                (2, MAX_HEALTH_CHECK_THRESHOLD_COUNT),
                MAX_VERDICT_RUN / 11,
            ),
            (
                "a cadence of no time at all",
                Some(0),
                (2, 2),
                MAX_VERDICT_RUN / 3,
            ),
            (
                "a cadence no write could have stored",
                Some(-7),
                (2, 2),
                MAX_VERDICT_RUN / 3,
            ),
            (
                "a threshold no write could have stored",
                Some(30),
                (0, -3),
                MAX_VERDICT_RUN / 2,
            ),
            // The two rows no caller asked a cadence of: the value the create materialised is
            // the documented default, and the checks come at the span this emulator owes a
            // transition of its own in whatever that default is.
            (
                "no cadence asked for, at the documented default thresholds",
                None,
                (5, 2),
                SETTLE_AFTER,
            ),
            (
                "no cadence asked for, at the most failing checks the threshold admits",
                None,
                (2, MAX_HEALTH_CHECK_THRESHOLD_COUNT),
                MAX_VERDICT_RUN / 11,
            ),
        ];
        for (case, asked_for, (healthy, unhealthy), expected) in rows {
            let mut group = group_with(None);
            // The documented default is what a create materialises for a request that named no
            // cadence, so the stored VALUE is a cadence either way and only the asking differs.
            group.health_check.interval_seconds = asked_for.unwrap_or(30);
            group.health_check.interval_asked_for = asked_for.is_some();
            group.health_check.healthy_threshold = healthy;
            group.health_check.unhealthy_threshold = unhealthy;
            let interval = health_check_interval(&group);
            assert_eq!(
                interval, expected,
                "case {case:?}: expected the checks {expected:?} apart, got {interval:?}"
            );
            // The FIRST of them is owed one spacing after the registration itself is in, and
            // never at the instant the registration was made: a caller acting straight after the
            // call still reads the registration coming up, and the run of checks that follows is
            // a state of its own ([`first_check_due_at`]).
            let began = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
            let first = first_check_due_at(&group, began);
            let owed = first
                .duration_since(began)
                .expect("the first check is owed after checking begins");
            let into = SETTLE_AFTER + interval;
            assert_eq!(
                owed, into,
                "case {case:?}: expected the first check one spacing of {interval:?} past the \
                 registration span, {into:?} in, got {owed:?}"
            );
        }
    }

    /// RULE: a registration nothing answers reaches its `unhealthy` verdict on the schedule its
    /// own target group carries — the checks are MADE, each at the instant that schedule owes
    /// it, the registration is reported `initial` for every check short of the run, and the
    /// verdict the last of them decides lands `UnhealthyThresholdCount` spacings after checking
    /// began: never sooner than that many of the cadence the group carries, which is the floor
    /// a caller polling `DescribeTargetHealth` for the verdict observes.
    ///
    /// Driven on stored instants rather than on the wall clock: each check is folded in at the
    /// instant the registration's own `checks_due_at` names, so what this measures is the
    /// SCHEDULE and never how fast this host runs. The rows span what the rule generalises
    /// over: the cadence the group carries (both ends of the member's published range, the
    /// documented default, a value no write could have stored) crossed with the run its
    /// threshold makes (the fewest the member admits, the most, a count the recorded ip-target
    /// group carries, and one past the published range).
    #[test]
    fn a_verdict_lands_on_the_schedule_its_target_group_carries() {
        let rows: [ScheduleCase; 8] = [
            ("the shortest cadence the member admits", 5, 2),
            ("the longest cadence the member admits", 300, 2),
            (
                "the longest cadence at the most consecutive failures the threshold admits",
                300,
                MAX_HEALTH_CHECK_THRESHOLD_COUNT,
            ),
            ("a ten-second cadence", 10, 2),
            (
                "the documented default cadence at the documented default threshold",
                30,
                2,
            ),
            (
                "the default cadence at three consecutive failures, as the recorded ip-target \
                 group carries",
                30,
                3,
            ),
            ("a cadence no write could have stored", -7, 2),
            ("a threshold past the range the member publishes", 300, 1_000),
        ];
        let failed = Observed::Failed(CheckFailure::ResponseCode(404));
        for (case, cadence, unhealthy) in rows {
            let mut group = group_with(None);
            group.health_check.enabled = true;
            group.health_check.interval_seconds = cadence;
            // A caller asked for this cadence, so it is the span the checks are made at.
            group.health_check.interval_asked_for = true;
            group.health_check.healthy_threshold = 2;
            group.health_check.unhealthy_threshold = unhealthy;
            let begun = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
            let key: TargetKey = ("10.0.0.9".to_string(), Some(80));
            group.targets.insert(key.clone(), registered_at(begun));
            group.begin_health_checking(begun);
            // The run the verdict takes, and the instant the schedule puts its last check at:
            // the registration span first, then one spacing per check ([`first_check_due_at`]).
            let spacing = health_check_interval(&group);
            let checks = unhealthy.max(1).unsigned_abs();
            let verdict_at = due_at(begun, SETTLE_AFTER + spacing * checks);
            // Every check that run takes, folded at the instant the schedule owes it.
            let mut made = 0_u32;
            let mut at = begun;
            while made < checks {
                let target = group.targets.get(&key).expect("the registration is held");
                at = target.checks_due_at;
                group.observed_check(&key, Some(failed), at);
                made += 1;
                let target = group.targets.get(&key).expect("the registration is held");
                let reported = group.health_of(target, at);
                let expected = if made < checks {
                    // Short of the run, the load balancer has not determined the health yet.
                    Some(INITIAL_STATE)
                } else {
                    Some(UNHEALTHY_STATE)
                };
                assert_eq!(
                    reported.state.as_deref(),
                    expected,
                    "case {case:?}: with {made} of the {checks} checks the verdict takes in, \
                     expected {expected:?}, got {reported:?}"
                );
            }
            assert_eq!(
                at, verdict_at,
                "case {case:?}: expected the verdict's last check {:?} into the checking, got \
                 it {:?} in",
                verdict_at.duration_since(begun).unwrap_or_default(),
                at.duration_since(begun).unwrap_or_default()
            );
            // ...and never sooner than the run of checks it takes: as many of the group's own
            // check spacings as its threshold asks for consecutive failures.
            let reached = at.duration_since(begun).unwrap_or_default();
            let floor = spacing * checks;
            assert!(
                reached >= floor,
                "case {case:?}: expected the run of {checks} checks to take at least {floor:?}, \
                 got its last check {reached:?} in"
            );
        }
    }

    /// One registration of a target group, registered at `now` with its first check due then —
    /// what the suites that drive a run of checks start from, so the run they drive is the
    /// schedule the group gives it and not a registration each sets up differently.
    fn registered_at(now: SystemTime) -> RegisteredTarget {
        RegisteredTarget {
            id: "10.0.0.9".to_string(),
            port: Some(80),
            availability_zone: None,
            registered_at: now,
            healthy_at: now,
            draining_until: None,
            checks_due_at: now,
            probe: TargetProbe::default(),
            registered_for: None,
            serves_ports: None,
            guarded_by: Vec::new().into(),
        }
    }

    /// One registration of `group`, declaring `serves` as the ports its workload listens on.
    fn registered_declaring(serves: Option<&[(i32, i32)]>) -> RegisteredTarget {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        RegisteredTarget {
            id: "10.0.0.9".to_string(),
            port: Some(80),
            availability_zone: None,
            registered_at: now,
            healthy_at: now,
            draining_until: None,
            checks_due_at: now,
            probe: TargetProbe::default(),
            registered_for: Some("a-workload".to_string()),
            serves_ports: serves
                .map(|serves| serves.iter().map(|(first, last)| *first..=*last).collect()),
            guarded_by: Vec::new().into(),
        }
    }

    /// One row of the declared-ports table: the case, the ports the registration's scheduler
    /// declared as inclusive pairs (`None` for one that declared nothing), the port a check
    /// connects to, and the answer the rule gives for it.
    type DeclaredPortsCase = (&'static str, Option<&'static [(i32, i32)]>, i32, Option<bool>);

    /// RULE: the ports a registration's scheduler DECLARED are the whole answer about what
    /// listens behind it — a port outside them is one it answers nowhere on, the empty set
    /// included, which is a scheduler holding the workload's servers and stating it listens on
    /// none. Only a registration nothing declared ports for is silence
    /// ([`RegisteredTarget::serves`]).
    ///
    /// The rows span what the rule generalises over: a single declared port, several of them, a
    /// range, the empty set, no declaration at all, and — crossed with those — a port inside the
    /// declaration, one beside it, and the bounds of a declared range.
    #[test]
    fn a_declared_set_of_ports_is_the_whole_answer_about_what_listens_behind_a_registration() {
        let rows: [DeclaredPortsCase; 10] = [
            ("the one port declared", Some(&[(80, 80)]), 80, Some(true)),
            ("a port beside the one declared", Some(&[(80, 80)]), 8888, Some(false)),
            ("a port one away from the one declared", Some(&[(80, 80)]), 81, Some(false)),
            (
                "the second of two declared ports",
                Some(&[(80, 80), (8080, 8080)]),
                8080,
                Some(true),
            ),
            ("inside a declared range", Some(&[(8000, 8100)]), 8050, Some(true)),
            ("the low bound of a declared range", Some(&[(8000, 8100)]), 8000, Some(true)),
            ("the high bound of a declared range", Some(&[(8000, 8100)]), 8100, Some(true)),
            ("one past the high bound of a declared range", Some(&[(8000, 8100)]), 8101, Some(false)),
            ("a workload declared to listen on nothing", Some(&[]), 80, Some(false)),
            ("a registration nothing declared ports for", None, 80, None),
        ];
        for (case, serves, port, expected) in rows {
            let target = registered_declaring(serves);
            let answered = target.serves(port);
            assert_eq!(
                answered, expected,
                "case {case:?}: expected port {port} answered {expected:?}, got {answered:?}"
            );
        }
    }

    /// RULE: the drain a deregistration waits out is the value a caller WROTE for the
    /// attribute, bounded by the attribute's documented range — so a figure no write of the
    /// attribute could have stored cannot become a span, and no value makes the clock
    /// arithmetic leave what it can represent — and for a group no caller wrote the attribute
    /// on it is the span this emulator owes a transition of its own, since the catalog's
    /// figure is a default a read answers rather than a drain any client asked to wait out.
    #[test]
    fn the_drain_is_the_carried_value_bounded_by_the_attributes_own_range() {
        let ceiling = u64::try_from(
            target_group_attribute(DEREGISTRATION_DELAY_ATTRIBUTE)
                .and_then(|spec| spec.domain.integer_ceiling())
                .unwrap_or_default(),
        )
        .unwrap_or_default();

        for (case, configured, expected) in [
            ("nothing configured", None, Some(SETTLE_AFTER)),
            ("the documented default written by hand", Some("300"), Some(Duration::from_secs(300))),
            ("no delay", Some("0"), Some(Duration::ZERO)),
            ("one second", Some("1"), Some(Duration::from_secs(1))),
            ("the range's ceiling", Some("3600"), None),
            ("one past the ceiling", Some("3601"), None),
            ("the largest figure a u64 carries", Some("18446744073709551615"), None),
            ("a figure no number parses", Some("not-a-number"), Some(Duration::ZERO)),
        ] {
            let expected = expected.unwrap_or(Duration::from_secs(ceiling));
            let group = group_with(configured);
            let delay = deregistration_delay(&group);
            assert_eq!(
                delay, expected,
                "case {case:?}: expected {expected:?}, got {delay:?}"
            );
            // Whatever the figure, the instant the drain comes due is representable.
            let now = SystemTime::now();
            assert!(
                due_at(now, delay) >= now,
                "case {case:?}: the due instant must be representable, got {:?}",
                due_at(now, delay)
            );
        }
    }

    /// A target group the attribute does not apply to drains for no time at all.
    #[test]
    fn a_lambda_target_group_drains_for_no_time() {
        let mut group = group_with(Some("3600"));
        group.target_type = "lambda".to_string();
        group.protocol = None;
        let delay = deregistration_delay(&group);
        assert_eq!(
            delay,
            Duration::ZERO,
            "case a lambda target group: the attribute is not supported for it, got {delay:?}"
        );
    }

    /// RULE: a pending check is held to one spacing from the instant a write to the group's
    /// health check is made — one further off than that spacing is brought forward to it, one
    /// already due sooner keeps the instant the group owes it, and a draining registration is
    /// not checked again at all.
    ///
    /// The rows span what the re-basing generalises over: a pending check further off than one
    /// spacing, one exactly one spacing off, one already due, and a draining registration,
    /// which is not checked again at all. Each row states the span the next check must end up
    /// at, so the assertion does not re-derive what the code does.
    #[test]
    fn a_write_to_the_health_check_rebases_the_pending_checks_and_postpones_none() {
        let now = SystemTime::now();
        let was = Duration::from_secs(300);
        // The spacing a registration's checks come at ([`health_check_interval`]): the cadence
        // the write below asks for. Read once, so the rows state their spans relative to it
        // rather than restating that arithmetic.
        let spacing = {
            let mut group = group_with(None);
            group.health_check.interval_seconds = 5;
            group.health_check.interval_asked_for = true;
            health_check_interval(&group)
        };
        let rows: [(&str, Duration, bool, Duration); 4] = [
            // Scheduled before this spacing was the one in force; it is brought forward to it.
            (
                "a check an earlier schedule put five minutes off",
                was,
                false,
                spacing,
            ),
            ("a check one spacing off", spacing, false, spacing),
            ("a check already due", Duration::ZERO, false, Duration::ZERO),
            // Not re-based at all: it is leaving the group.
            ("a draining registration", was, true, was),
        ];
        for (case, pending, draining, expected) in rows {
            let mut group = group_with(None);
            group.health_check.interval_seconds = 300;
            group.health_check.interval_asked_for = true;
            let key: TargetKey = ("10.0.0.7".to_string(), Some(80));
            group.targets.insert(
                key.clone(),
                RegisteredTarget {
                    id: key.0.clone(),
                    port: key.1,
                    availability_zone: None,
                    registered_at: now,
                    healthy_at: now,
                    draining_until: draining.then(|| due_at(now, was)),
                    checks_due_at: due_at(now, pending),
                    probe: TargetProbe::default(),
                    registered_for: None,
                    serves_ports: None,
                    guarded_by: Vec::new().into(),
                },
            );
            // The modify stores the new interval, then re-bases what is pending.
            group.health_check.interval_seconds = 5;
            group.reschedule_checks(now);

            let due = group
                .targets
                .get(&key)
                .expect("the registration is held")
                .checks_due_at;
            let expected = due_at(now, expected);
            assert_eq!(
                due, expected,
                "case {case:?}: expected the next check at {expected:?}, got {due:?}"
            );
        }
    }

    /// RULE: an `unhealthy` verdict is WORDED by the condition its last failing check found and by
    /// the FAMILY of load balancer performing it — an error or an answer that is no response as the
    /// model's failed checks, whoever performed the check; a check NOTHING answered and one the
    /// target ANSWERED outside its group's criterion as that family words them: the model's own
    /// timeout and response-code mismatch for an Application and a Gateway Load Balancer — the
    /// timeout described by what that check IS, a request for a path or a connection, and the
    /// mismatch by the status the answer carried — and its failed checks for a Network Load
    /// Balancer, whose own reference carries neither of the two.
    ///
    /// The rows span every condition a check can fail on, each against every family that can be
    /// checking the group and each kind of probe it can be making, and the answered ones several
    /// statuses — so the description is the code the target really answered rather than a
    /// constant. WHICH condition a check of a target group of each family finds is
    /// `super::host_counts`'; that a Network Load Balancer's target whose checks never arrive
    /// reports the failed checks is read end to end in
    /// `tests/all/target_health_verdict_span.rs`.
    #[test]
    fn an_unhealthy_verdict_is_worded_by_the_condition_its_checks_found() {
        // Every family that can be making the checks of a target group.
        let families = [
            ("an Application Load Balancer", LoadBalancerFamily::Application),
            ("a Network Load Balancer", LoadBalancerFamily::Network),
            ("a Gateway Load Balancer", LoadBalancerFamily::Gateway),
        ];
        // And each kind of probe it can be making: a request for a path, or a connection.
        for (probe, http_check) in [("an HTTP probe", true), ("a connection probe", false)] {
            for (checked_by, family) in families {
                // A check the target ANSWERED: the reason the family publishes for it, described
                // by that answer's own status wherever the family publishes the mismatch at all.
                for status in [500_u16, 503, 404, 301] {
                    let report = unhealthy_report(
                        Some(CheckFailure::ResponseCode(status)),
                        family,
                        http_check,
                    );
                    let described = response_code_mismatch_description(family, status);
                    let expected = match family {
                        LoadBalancerFamily::Network => (
                            UNHEALTHY_FAILED_CHECKS.0,
                            UNHEALTHY_FAILED_CHECKS.1,
                            UNHEALTHY_FAILED_CHECKS.2,
                        ),
                        _ => (UNHEALTHY_STATE, RESPONSE_CODE_MISMATCH_REASON, described.as_str()),
                    };
                    assert_eq!(
                        members(&report),
                        expected,
                        "case answered {status} under {checked_by} over {probe}: expected \
                         {expected:?}, got {:?}",
                        members(&report)
                    );
                }
                // A check that came back with an error or an answer that is no response: the
                // model's own reason for that condition, with no code to mismatch, whichever
                // family asked.
                let report = unhealthy_report(Some(CheckFailure::Malformed), family, http_check);
                assert_eq!(
                    members(&report),
                    UNHEALTHY_FAILED_CHECKS,
                    "case an error in place of a response under {checked_by} over {probe}: \
                     expected {UNHEALTHY_FAILED_CHECKS:?}, got {:?}",
                    members(&report)
                );
                // A check nothing answered, and a verdict whose failures are no longer known:
                // the wording the family performing the checks publishes for such a check, of
                // the probe it was making.
                let unanswered = match (family, http_check) {
                    (LoadBalancerFamily::Network, _) => UNHEALTHY_FAILED_CHECKS,
                    (_, true) => UNHEALTHY_REQUEST_TIMED_OUT,
                    (_, false) => UNHEALTHY_CONNECTION_TIMED_OUT,
                };
                for (case, failure) in [
                    ("a check nothing answered", Some(CheckFailure::Unanswered)),
                    ("a verdict whose failures are unknown", None),
                ] {
                    let report = unhealthy_report(failure, family, http_check);
                    assert_eq!(
                        members(&report),
                        unanswered,
                        "case {case} under {checked_by} over {probe}: expected {unanswered:?}, \
                         got {:?}",
                        members(&report)
                    );
                }
            }
        }
    }

    /// RULE: the description reported beside a `TargetHealth$Reason` is the FIXED text Elastic
    /// Load Balancing words that condition with — only the response-code mismatch names
    /// something it observed — so every registration of a target group whose health checking is
    /// off is reported with one and the same `unavailable` wording, about the target whose
    /// health nothing is checking, and nothing in it is taken from the request or from state.
    ///
    /// The rows span what the rule generalises over: the group's target type, whether a caller
    /// configured its health check at all, what its checks had found before the checking was
    /// turned off, and whether the registration's own span has passed.
    #[test]
    fn a_target_whose_checks_are_off_is_described_with_one_fixed_wording() {
        // What Elastic Load Balancing reports for such a registration, written out rather than
        // read from the catalog this module keeps, so the wording itself is what is pinned.
        let expected = (
            "unavailable",
            "Target.HealthCheckDisabled",
            "Health checks are not enabled for this target",
        );
        let failed = Observed::Failed(CheckFailure::ResponseCode(404));
        let passed = Observed::Passed;
        // Each row: the case, the group's target type, the checks taken before the checking was
        // turned off, and whether the registration span has passed by the time the health is
        // read.
        type Row<'a> = (&'a str, &'a str, &'a [Observed], bool);
        let rows: [Row<'_>; 6] = [
            ("a lambda target nothing ever checked", LAMBDA_TARGET_TYPE, &[], true),
            (
                "a lambda target still being registered",
                LAMBDA_TARGET_TYPE,
                &[],
                false,
            ),
            ("an instance target nothing ever checked", "instance", &[], true),
            (
                "an ip target whose checks had reached an unhealthy verdict",
                "ip",
                &[failed, failed],
                true,
            ),
            (
                "an instance target whose checks had found it healthy",
                "instance",
                &[passed, passed],
                true,
            ),
            (
                "an ip target with one undecided failing check",
                "ip",
                &[failed],
                true,
            ),
        ];
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        for (case, target_type, checks, span_passed) in rows {
            let mut group = group_with(None);
            group.target_type = target_type.to_string();
            group.port = Some(80);
            // Checking is ON while the checks below are taken, and the caller turns it off
            // afterwards, so each row reaches the reading with a different history behind it.
            group.health_check.enabled = true;
            group.health_check.interval_seconds = 5;
            group.health_check.interval_asked_for = true;
            group.health_check.healthy_threshold = 2;
            group.health_check.unhealthy_threshold = 2;
            let key: TargetKey = ("10.0.0.21".to_string(), Some(80));
            group.targets.insert(
                key.clone(),
                RegisteredTarget {
                    id: key.0.clone(),
                    port: key.1,
                    availability_zone: None,
                    registered_at: now,
                    healthy_at: if span_passed {
                        now
                    } else {
                        due_at(now, SETTLE_AFTER)
                    },
                    draining_until: None,
                    checks_due_at: now,
                    probe: TargetProbe::default(),
                    registered_for: None,
                    serves_ports: None,
                    guarded_by: Vec::new().into(),
                },
            );
            for observed in checks {
                group.observed_check(&key, Some(*observed), now);
            }
            group.health_check.enabled = false;

            let target = group.targets.get(&key).expect("the registration is held");
            let reported = group.health_of(target, now);
            assert_eq!(
                members(&reported),
                expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                members(&reported)
            );
        }
    }

    /// RULE: a registration leaves `initial` only once the CHECKS have determined its health —
    /// `healthy` once one of them has found it passing, `unhealthy` once as many consecutive
    /// checks failed as the group's threshold takes — so a registration no check has been made
    /// of, one whose checks have only failed, and one whose checks observed nothing at all are
    /// reported as the load balancer still sending the checks its health is determined from;
    /// and a health the checks reached is not given back to `initial`.
    ///
    /// The rows span what the rule generalises over: how many checks were taken, what each
    /// found (an answer the criterion rejects, nothing at all, an answer it accepts), the order
    /// they came in, and whether a look between two checks saw a failure. The clock each row
    /// reads at is PASSED IN, so no row waits for one.
    #[test]
    fn a_registration_is_healthy_only_once_a_check_has_found_it_so() {
        /// The pair a row compares: the state and the reason it is reported under.
        fn reported_pair(health: &TargetHealth) -> (&str, &str) {
            let (state, reason, _) = members(health);
            (state, reason)
        }
        let failed = Observed::Failed(CheckFailure::ResponseCode(500));
        let passed = Observed::Passed;
        let initial_checking = (INITIAL_STATE, INITIAL_HEALTH_CHECKING.1);
        let healthy = (HEALTHY_STATE, "");
        let unhealthy = (UNHEALTHY_STATE, RESPONSE_CODE_MISMATCH_REASON);
        // Each row: the checks the clock took, the looks taken between checks, and the pair the
        // registration must then be reported as. A threshold of two checks either way.
        type Row<'a> = (
            &'a str,
            &'a [Option<Observed>],
            &'a [Observed],
            (&'a str, &'a str),
        );
        let rows: [Row<'_>; 11] = [
            ("no check taken at all", &[], &[], initial_checking),
            (
                "one failing check of the two a verdict takes",
                &[Some(failed)],
                &[],
                initial_checking,
            ),
            (
                "the threshold of failing checks",
                &[Some(failed), Some(failed)],
                &[],
                unhealthy,
            ),
            (
                "one check that observed nothing at all",
                &[None],
                &[],
                initial_checking,
            ),
            (
                "more checks that observed nothing than either threshold takes",
                &[None, None, None],
                &[],
                initial_checking,
            ),
            (
                "checks that observed nothing and then one that found it passing",
                &[None, None, Some(passed)],
                &[],
                healthy,
            ),
            (
                "checks that observed nothing and then the threshold of failing ones",
                &[None, Some(failed), Some(failed)],
                &[],
                unhealthy,
            ),
            (
                "one passing check of the two a healthy verdict takes",
                &[Some(passed)],
                &[],
                healthy,
            ),
            (
                "a passing check and then a failing one, short of the threshold",
                &[Some(passed), Some(failed)],
                &[],
                healthy,
            ),
            (
                "no check taken, and a look between checks that failed",
                &[],
                &[failed],
                initial_checking,
            ),
            (
                "a passing check, and a look between checks that failed",
                &[Some(passed)],
                &[failed],
                healthy,
            ),
        ];
        for (case, checks, looks, expected) in rows {
            let mut group = group_with(None);
            group.health_check.enabled = true;
            group.health_check.interval_seconds = 5;
            group.health_check.interval_asked_for = true;
            group.health_check.healthy_threshold = 2;
            group.health_check.unhealthy_threshold = 2;
            let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
            let key: TargetKey = ("10.0.0.9".to_string(), Some(80));
            group.targets.insert(
                key.clone(),
                RegisteredTarget {
                    id: key.0.clone(),
                    port: key.1,
                    availability_zone: None,
                    registered_at: now,
                    // The registration span is behind it, so what is read is the health its
                    // checks decided rather than the registration being made.
                    healthy_at: now,
                    draining_until: None,
                    checks_due_at: now,
                    probe: TargetProbe::default(),
                    registered_for: None,
                    serves_ports: None,
                    guarded_by: Vec::new().into(),
                },
            );
            let mut at = now;
            for observed in checks {
                group.observed_check(&key, *observed, at);
                at += health_check_interval(&group);
            }
            // A look taken BETWEEN two checks: folded against an instant before the next check
            // of the registration is due, so it counts toward no verdict.
            for observed in looks {
                group.observed_check(&key, Some(*observed), at - Duration::from_secs(1));
            }
            let target = group.targets.get(&key).expect("the registration is held");
            let health = group.health_of(target, at);
            assert_eq!(
                reported_pair(&health),
                expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                reported_pair(&health)
            );
        }
    }

    /// A scheduler's declaration of one registration: `id` reached on `port`, standing for
    /// `workload`.
    fn declared_by_a_scheduler(
        id: &str,
        port: Option<i32>,
        workload: &str,
    ) -> SchedulerRegistration {
        SchedulerRegistration {
            id: id.to_string(),
            port,
            availability_zone: None,
            workload: workload.to_string(),
            serves_ports: None,
            guarded_by: Vec::new().into(),
        }
    }

    /// What one key of a group holds before the scheduler registers it again.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Held {
        /// Nothing: the key is free.
        Nothing,
        /// A registration IN SERVICE, made by the same scheduler.
        InServiceForAScheduler,
        /// A registration IN SERVICE that a `RegisterTargets` caller made.
        InServiceForACaller,
        /// A registration being DEREGISTERED, made by the same scheduler.
        DrainingForAScheduler,
        /// A registration being DEREGISTERED that a `RegisterTargets` caller made.
        DrainingForACaller,
    }

    /// RULE: a scheduler registering a target puts it IN SERVICE — the registration is
    /// reported `initial` while its first checks are sent and carries the workload it stands
    /// for — whether that key was free or held a registration being DEREGISTERED, because
    /// `draining` is the state of a target "in the process of being deregistered and the
    /// deregistration delay period has not expired" (`TargetHealth$Reason`
    /// `Target.DeregistrationInProgress`), which a target registered again is not; a key
    /// holding a registration that is in service is left exactly as it is, so a reconcile
    /// that moved nothing restarts no check.
    ///
    /// The rows span what the rule generalises over: what the key held (nothing, a
    /// registration in service, one being deregistered) and WHOSE it was (the same
    /// scheduler's, and a `RegisterTargets` caller's), each at the group's own port and at a
    /// port the registration overrides.
    #[test]
    fn a_scheduler_registering_a_draining_target_returns_it_to_service() {
        let rows: [(&str, Held, bool); 5] = [
            ("a key the group holds nothing at", Held::Nothing, true),
            (
                "a registration of the same workload that is in service",
                Held::InServiceForAScheduler,
                false,
            ),
            (
                "a registration a RegisterTargets caller made and is in service",
                Held::InServiceForACaller,
                false,
            ),
            (
                "a registration of an earlier workload that is being deregistered",
                Held::DrainingForAScheduler,
                true,
            ),
            (
                "a registration a RegisterTargets caller made and is deregistering",
                Held::DrainingForACaller,
                true,
            ),
        ];
        // The ports the registration may receive traffic on: the group's own, and one the
        // registration overrides ("you can override the port for a target when you register
        // it", `RegisterTargets`).
        let ports: [(&str, Option<i32>); 2] = [
            ("the group's own port", None),
            ("an overridden port", Some(8080)),
        ];
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let address = "10.0.0.9";
        let earlier = "arn:aws:ecs:us-east-1:000000000000:task/served/earlier";
        let placed = "arn:aws:ecs:us-east-1:000000000000:task/served/placed";
        for (port_case, port) in ports {
            for (case, held, expected_in_service) in rows {
                let case = format!("{case} at {port_case}");
                let mut group = group_with(None);
                group.port = Some(80);
                group.health_check.enabled = true;
                let key: TargetKey = (address.to_string(), port.or(group.port));
                let draining_before =
                    matches!(held, Held::DrainingForAScheduler | Held::DrainingForACaller);
                let scheduler_owned_before = matches!(
                    held,
                    Held::InServiceForAScheduler | Held::DrainingForAScheduler
                );
                if held != Held::Nothing {
                    let drain = due_at(now, deregistration_delay(&group));
                    group.targets.insert(
                        key.clone(),
                        RegisteredTarget {
                            id: key.0.clone(),
                            port: key.1,
                            availability_zone: None,
                            registered_at: now,
                            healthy_at: now,
                            draining_until: draining_before.then_some(drain),
                            checks_due_at: now,
                            probe: TargetProbe::default(),
                            registered_for: scheduler_owned_before
                                .then(|| earlier.to_string()),
                            serves_ports: None,
                            guarded_by: Vec::new().into(),
                        },
                    );
                }

                let answered = group.register_for(
                    &declared_by_a_scheduler(address, port, placed),
                    now + Duration::from_secs(1),
                );
                assert_eq!(
                    answered, expected_in_service,
                    "case {case:?}: expected register_for to answer {expected_in_service}, got \
                     {answered}"
                );

                let target = group
                    .targets
                    .get(&key)
                    .unwrap_or_else(|| panic!("case {case:?}: the group holds the registration"));
                let state = group
                    .health_of(target, now + Duration::from_secs(1))
                    .state
                    .unwrap_or_default();
                if expected_in_service {
                    assert_eq!(
                        state, INITIAL_STATE,
                        "case {case:?}: a registration put in service is checked from now, so it \
                         is reported {INITIAL_STATE}, got {state:?}"
                    );
                    assert_eq!(
                        target.registered_for.as_deref(),
                        Some(placed),
                        "case {case:?}: the registration stands for the workload this call \
                         declared, got {:?}",
                        target.registered_for
                    );
                    assert_eq!(
                        target.draining_until, None,
                        "case {case:?}: a registration in service is in no drain, got {:?}",
                        target.draining_until
                    );
                } else {
                    assert_eq!(
                        target.registered_at, now,
                        "case {case:?}: a registration already in service keeps the instant it \
                         was made at, got {:?}",
                        target.registered_at
                    );
                    // Left exactly as it is: whose it is, and the checking it is already
                    // under, are untouched by a registration this call did not make.
                    assert_eq!(
                        target.registered_for.as_deref(),
                        scheduler_owned_before.then_some(earlier),
                        "case {case:?}: a registration already in service keeps the workload it \
                         stood for, got {:?}",
                        target.registered_for
                    );
                    assert_eq!(
                        target.checks_due_at, now,
                        "case {case:?}: a registration already in service keeps the instant its \
                         next check is due at, got {:?}",
                        target.checks_due_at
                    );
                    assert_ne!(
                        state, DRAINING.0,
                        "case {case:?}: a registration already in service is in no drain, got \
                         {state:?}"
                    );
                }
            }
        }
    }

    /// One row of the schedule table: the case, the stored cadence and the stored
    /// `UnhealthyThresholdCount`.
    type ScheduleCase = (&'static str, i32, i32);

    /// RULE: the Nth health check of a registration falls N check spacings after health
    /// checking on it began ([`first_check_due_at`], [`health_check_interval`]), so the run of
    /// consecutive checks a verdict takes — `UnhealthyThresholdCount` failures, and the
    /// passes `HealthyThresholdCount` takes alike — is in no earlier than that many spacings
    /// after checking began, and the registration is reported in one of the model's two
    /// `initial` reasons for the whole of it.
    ///
    /// The rows span what the rule generalises over: the cadence the group carries (the
    /// documented default, each published bound of the member, a value no write could have
    /// stored) crossed with how many consecutive failing checks the threshold makes the run (the
    /// fewest the member admits, the most, and a count no write could have stored).
    #[test]
    fn a_verdict_is_reached_no_earlier_than_the_run_of_checks_it_takes() {
        let rows: [ScheduleCase; 6] = [
            ("a ten-second cadence and two failing checks", 10, 2),
            ("the shortest cadence the member admits", 5, 2),
            ("the longest cadence the member admits", 300, 2),
            (
                "the most consecutive failures the threshold admits",
                30,
                MAX_HEALTH_CHECK_THRESHOLD_COUNT,
            ),
            ("a cadence no write could have stored", -7, 2),
            ("a threshold no write could have stored", 10, 0),
        ];
        // What one check of these groups is answered with: a status the group's `Matcher` does
        // not accept, which is the model's own `Target.ResponseCodeMismatch`.
        let failed = Observed::Failed(CheckFailure::ResponseCode(404));
        for (case, cadence, unhealthy) in rows {
            let mut group = group_with(None);
            group.health_check.enabled = true;
            group.health_check.interval_seconds = cadence;
            // A caller asked for this cadence, so it is the span the checks are made at.
            group.health_check.interval_asked_for = true;
            group.health_check.healthy_threshold = 2;
            group.health_check.unhealthy_threshold = unhealthy;
            let begun = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
            let key: TargetKey = ("10.0.0.9".to_string(), Some(80));
            group.targets.insert(key.clone(), registered_at(begun));
            // Health checking BEGINS here, which is what schedules the first check of it.
            group.begin_health_checking(begun);
            let spacing = health_check_interval(&group);
            let first = group
                .targets
                .get(&key)
                .expect("the registration is held")
                .checks_due_at;
            assert_eq!(
                first,
                due_at(begun, SETTLE_AFTER + spacing),
                "case {case:?}: expected the first check one spacing of {spacing:?} past the \
                 registration span, got it {:?} in",
                first.duration_since(begun).unwrap_or_default()
            );
            // Every check the run takes, folded at the instant the schedule owes it, with a
            // LOOK at the registration halfway to it that counts toward no verdict.
            //
            // WHICH of the model's two `initial` reasons an undecided registration carries at an
            // instant is decided by the registration's own settling span: inside it the load
            // balancer reports the registration still in progress, and past it the checks still
            // determining its health ([`TargetGroupRecord::health_of`]).
            let initial_reason = |when: SystemTime| {
                if when < due_at(begun, SETTLE_AFTER) {
                    INITIAL.1
                } else {
                    INITIAL_HEALTH_CHECKING.1
                }
            };
            let checks = unhealthy.max(1).unsigned_abs();
            for taken in 1..=checks {
                let at = due_at(begun, SETTLE_AFTER + spacing * taken);
                let between = at - spacing / 2;
                group.observed_check(&key, Some(failed), between);
                let target = group.targets.get(&key).expect("the registration is held");
                let before = group.health_of(target, between);
                assert_eq!(
                    (before.state.as_deref(), before.reason.as_deref()),
                    (Some(INITIAL_STATE), Some(initial_reason(between))),
                    "case {case:?}: with {} of the {checks} checks the verdict takes in, the \
                     registration is still one the load balancer is determining the health of, \
                     got {before:?}",
                    taken - 1
                );
                group.observed_check(&key, Some(failed), at);
                let target = group.targets.get(&key).expect("the registration is held");
                let reported = group.health_of(target, at);
                let pair = (reported.state.as_deref(), reported.reason.as_deref());
                let expected = if taken < checks {
                    // Short of the run the verdict takes, the registration's health is still
                    // undetermined, under the `initial` reason that instant stands at.
                    (Some(INITIAL_STATE), Some(initial_reason(at)))
                } else {
                    (Some(UNHEALTHY_STATE), Some(RESPONSE_CODE_MISMATCH_REASON))
                };
                assert_eq!(
                    pair, expected,
                    "case {case:?}: with {taken} of the {checks} checks the verdict takes in, \
                     expected {expected:?}, got {pair:?}"
                );
            }
        }
    }

    /// RULE: the description of `Target.ResponseCodeMismatch` is the fixed text Elastic Load
    /// Balancing words that finding with — "Health checks failed with these codes: " — followed by
    /// the status the check was really answered with, RENDERED the way the family of load balancer
    /// making the check publishes it: an Application Load Balancer publishes the observed codes as
    /// a bracketed list, and a Gateway Load Balancer publishes them bare. A Network Load Balancer
    /// publishes neither the reason nor a code at all, so a check of its group that was answered
    /// outside the criterion reads the one wording its own reference carries.
    ///
    /// The literal sentences are stated HERE rather than computed from the handler, so what this
    /// holds is the wording and not the handler's own arithmetic. The rows cross every family that
    /// can be making the checks with several statuses, including one the group's own default
    /// matcher would have admitted, so the description is the code the target really answered.
    #[test]
    fn a_response_code_mismatch_is_described_as_its_family_publishes_it() {
        /// One row: the case, the family making the checks, the status the check was answered
        /// with, and the `(Reason, Description)` that family publishes for it.
        type MismatchCase = (
            &'static str,
            LoadBalancerFamily,
            u16,
            (&'static str, &'static str),
        );
        let rows: [MismatchCase; 8] = [
            (
                "an Application Load Balancer, answered 404",
                LoadBalancerFamily::Application,
                404,
                (
                    "Target.ResponseCodeMismatch",
                    "Health checks failed with these codes: [404]",
                ),
            ),
            (
                "an Application Load Balancer, answered 503",
                LoadBalancerFamily::Application,
                503,
                (
                    "Target.ResponseCodeMismatch",
                    "Health checks failed with these codes: [503]",
                ),
            ),
            (
                "an Application Load Balancer, answered a redirect",
                LoadBalancerFamily::Application,
                301,
                (
                    "Target.ResponseCodeMismatch",
                    "Health checks failed with these codes: [301]",
                ),
            ),
            (
                "a Gateway Load Balancer, answered 503",
                LoadBalancerFamily::Gateway,
                503,
                (
                    "Target.ResponseCodeMismatch",
                    "Health checks failed with these codes: 503",
                ),
            ),
            (
                "a Gateway Load Balancer, answered 404",
                LoadBalancerFamily::Gateway,
                404,
                (
                    "Target.ResponseCodeMismatch",
                    "Health checks failed with these codes: 404",
                ),
            ),
            (
                "a Gateway Load Balancer, answered 200",
                LoadBalancerFamily::Gateway,
                200,
                (
                    "Target.ResponseCodeMismatch",
                    "Health checks failed with these codes: 200",
                ),
            ),
            (
                "a Network Load Balancer, answered 503",
                LoadBalancerFamily::Network,
                503,
                ("Target.FailedHealthChecks", "Health checks failed"),
            ),
            (
                "a Network Load Balancer, answered 404",
                LoadBalancerFamily::Network,
                404,
                ("Target.FailedHealthChecks", "Health checks failed"),
            ),
        ];
        for (case, family, status, (reason, description)) in rows {
            for http_check in [true, false] {
                let report =
                    unhealthy_report(Some(CheckFailure::ResponseCode(status)), family, http_check);
                let expected = (UNHEALTHY_STATE, reason, description);
                assert_eq!(
                    members(&report),
                    expected,
                    "case {case:?} over {} probe: expected {expected:?}, got {:?}",
                    if http_check { "an HTTP" } else { "a connection" },
                    members(&report)
                );
            }
        }
    }

    /// RULE: `TargetHealth$Reason` gives `Target.NotInUse` two causes — "the target group is not
    /// used by any load balancer **or** the target is in an Availability Zone that is not enabled
    /// for its load balancer" — and Elastic Load Balancing words a DESCRIPTION for each of them:
    /// the group that nothing forwards to is described as a group configured to receive no traffic,
    /// and the target of a group a load balancer DOES forward to that sits outside the zones that
    /// load balancer enabled is described as the zone that is not enabled. The state and the reason
    /// code are the same in both; only the description tells the causes apart, and each sentence is
    /// fixed text carrying nothing from the request.
    ///
    /// The rows span what the rule generalises over: whether a load balancer forwards to the group
    /// at all, whether the registration's zone is one of the enabled set, which end of the set it
    /// is, a registration naming no zone of its own and one naming every zone at once — and a
    /// group whose enabled set this store holds nothing of, which names no zone to hold the
    /// registration against.
    #[test]
    fn a_target_nothing_routes_to_is_described_by_the_cause_that_holds() {
        /// One row: the case, whether a load balancer forwards to the group, the zones its load
        /// balancers are attached to, the zone the registration carries, and the
        /// `(State, Reason, Description)` expected — `None` where the registration is not reported
        /// out of use at all and reads what its own checks found.
        type UnusedCase = (
            &'static str,
            bool,
            &'static [&'static str],
            Option<&'static str>,
            Option<(&'static str, &'static str, &'static str)>,
        );
        let rows: [UnusedCase; 7] = [
            (
                "a group no load balancer forwards to",
                false,
                &[],
                Some("us-west-2a"),
                Some(UNUSED_NOT_IN_USE),
            ),
            (
                "a group nothing forwards to, whose target names no zone",
                false,
                &[],
                None,
                Some(UNUSED_NOT_IN_USE),
            ),
            (
                "a forwarded-to group, the target in the one enabled zone",
                true,
                &["us-west-2a"],
                Some("us-west-2a"),
                None,
            ),
            (
                "a forwarded-to group, the target outside the enabled zone",
                true,
                &["us-west-2a"],
                Some("us-west-2b"),
                Some(UNUSED_ZONE_NOT_ENABLED),
            ),
            (
                "a forwarded-to group, the target outside the other end of the enabled set",
                true,
                &["us-west-2b", "us-west-2c"],
                Some("us-west-2a"),
                Some(UNUSED_ZONE_NOT_ENABLED),
            ),
            (
                "a forwarded-to group whose target names every enabled zone at once",
                true,
                &["us-west-2a"],
                Some(ALL_AVAILABILITY_ZONES),
                None,
            ),
            (
                "a forwarded-to group whose enabled set this store holds nothing of",
                true,
                &[],
                Some("us-west-2b"),
                None,
            ),
        ];
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        for (case, forwarded, serving, zone, expected) in rows {
            let mut group = group_with(None);
            group.health_check.enabled = true;
            if !forwarded {
                group.load_balancer_arns.clear();
            }
            group.serving_zones = serving.iter().map(|zone| (*zone).to_string()).collect();
            let mut target = registered_at(now);
            target.availability_zone = zone.map(str::to_string);
            let reported = group.health_of(&target, now);
            match expected {
                Some(expected) => assert_eq!(
                    members(&reported),
                    expected,
                    "case {case:?}: expected {expected:?}, got {:?}",
                    members(&reported)
                ),
                None => assert_ne!(
                    members(&reported).0,
                    UNUSED_NOT_IN_USE.0,
                    "case {case:?}: expected a registration nothing holds out of use to read what \
                     its own checks found, got {:?}",
                    members(&reported)
                ),
            }
        }
    }

    /// RULE: a target group told NOT to terminate the connections it holds to a target its checks
    /// found unhealthy keeps them for the interval it carries
    /// (`target_health_state.unhealthy.draining_interval_seconds`, "the amount of time for Elastic
    /// Load Balancing to wait before changing the state of an unhealthy target from
    /// `unhealthy.draining` to `unhealthy`"), so over that interval the registration is reported in
    /// the `TargetHealthStateEnum` value for a target that is unhealthy with traffic still on it,
    /// and past it as the plain `unhealthy` its checks decided. The reason and the description are
    /// the verdict's own throughout — only the state differs — and a group carrying no such
    /// interval, at the zero the attribute defaults to, is never in that state at all.
    ///
    /// The rows span what the rule generalises over: no interval written, the zero the attribute
    /// admits, a short one, a long one, one past the documented ceiling, and a group of a family
    /// the attribute does not apply to at all.
    #[test]
    fn an_unhealthy_target_whose_connections_are_kept_is_reported_draining_for_its_interval() {
        /// The longest interval the attribute admits ("the range is 0-360000 seconds"), which is
        /// the ceiling a value past it is held to.
        const MAX_DRAINING_INTERVAL_SECONDS: u64 = 360_000;
        /// One row: the case, the protocol the group carries (which decides the family the
        /// attribute applies to), the interval written on it, and how long the registration is
        /// reported draining for.
        type DrainingCase = (&'static str, &'static str, Option<&'static str>, Duration);
        let rows: [DrainingCase; 6] = [
            ("no interval written at all", "TCP", None, Duration::ZERO),
            (
                "the zero the attribute defaults to",
                "TCP",
                Some("0"),
                Duration::ZERO,
            ),
            (
                "a minute of kept connections",
                "TCP",
                Some("60"),
                Duration::from_secs(60),
            ),
            (
                "an hour of kept connections",
                "TCP",
                Some("3600"),
                Duration::from_secs(3600),
            ),
            (
                "an interval past the ceiling the attribute publishes",
                "TCP",
                Some("999999999"),
                Duration::from_secs(MAX_DRAINING_INTERVAL_SECONDS),
            ),
            (
                "a family the attribute does not apply to",
                "HTTP",
                Some("3600"),
                Duration::ZERO,
            ),
        ];
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        for (case, protocol, written, draining_for) in rows {
            let mut group = group_with(None);
            group.protocol = Some(protocol.to_string());
            group.target_type = "ip".to_string();
            group.health_check.enabled = true;
            group.health_check.healthy_threshold = 2;
            group.health_check.unhealthy_threshold = 1;
            if let Some(written) = written {
                group.attributes.insert(
                    UNHEALTHY_DRAINING_INTERVAL.to_string(),
                    written.to_string(),
                );
                // The pair is one policy: an interval at all is only admitted on a group told not
                // to terminate those connections, which is what the collection carries here.
                group.attributes.insert(
                    super::super::UNHEALTHY_CONNECTION_TERMINATION.to_string(),
                    "false".to_string(),
                );
            }
            let key: TargetKey = ("10.0.0.9".to_string(), Some(80));
            group.targets.insert(key.clone(), registered_at(now));
            // One failing check, which is the whole run this group's threshold counts: the verdict
            // is `unhealthy` from this instant on.
            group.observed_check(&key, Some(Observed::Failed(CheckFailure::Unanswered)), now);
            let target = group.targets.get(&key).expect("the registration is held");
            let verdict = unhealthy_report(
                Some(CheckFailure::Unanswered),
                group.family(),
                group.health_check_is_http(),
            );
            let settled = members(&verdict);
            let draining = (UNHEALTHY_DRAINING_STATE, settled.1, settled.2);
            // Straight after the verdict, and a moment before the interval runs out: the state is
            // the one for a target with traffic still on it wherever the group carries an interval.
            let before = draining_for
                .checked_sub(Duration::from_millis(1))
                .map(|held| due_at(now, held));
            for when in std::iter::once(now).chain(before) {
                let reported = group.health_of(target, when);
                let expected = if draining_for.is_zero() {
                    settled
                } else {
                    draining
                };
                assert_eq!(
                    members(&reported),
                    expected,
                    "case {case:?}: {:?} into the verdict, expected {expected:?}, got {:?}",
                    when.duration_since(now).unwrap_or_default(),
                    members(&reported)
                );
            }
            // And at the instant the interval is over, and past it, the verdict itself.
            for when in [
                due_at(now, draining_for),
                due_at(now, draining_for + Duration::from_secs(1)),
            ] {
                let reported = group.health_of(target, when);
                assert_eq!(
                    members(&reported),
                    settled,
                    "case {case:?}: {:?} into the verdict, expected {settled:?}, got {:?}",
                    when.duration_since(now).unwrap_or_default(),
                    members(&reported)
                );
            }
        }
    }

    /// RULE: both verdicts a registration's checks decide — the `unhealthy` a run of
    /// `UnhealthyThresholdCount` consecutive failures decides and the `healthy` a run of
    /// `HealthyThresholdCount` consecutive successes gives back — are moves only the CLOCK makes,
    /// so the whole run of checks either of them takes is owed inside the one span this emulator
    /// settles such a move in ([`MAX_VERDICT_RUN`]), whatever cadence the target group carries.
    /// The move a client waits out begins when the thing behind the target started or stopped
    /// answering, which is up to one spacing before the first check that can see it, so that step
    /// is inside the span too.
    ///
    /// The rows span what the rule generalises over: every cadence a group can carry (both
    /// published bounds of the member, the documented default, a figure no write could have stored,
    /// and none asked for at all) crossed with the runs its thresholds can count (both published
    /// bounds of the threshold range, the documented defaults, and a count no write could have
    /// stored).
    #[test]
    fn every_verdict_run_is_owed_inside_one_clock_span() {
        let cadences: [(&str, Option<i32>); 6] = [
            ("the shortest cadence the member admits", Some(5)),
            ("the documented default cadence", Some(30)),
            ("the longest cadence the member admits", Some(300)),
            ("a cadence past the longest the member admits", Some(4_000)),
            ("a cadence no write could have stored", Some(-7)),
            ("no cadence asked for at all", None),
        ];
        let thresholds: [(&str, (i32, i32)); 5] = [
            ("the documented default thresholds", (5, 2)),
            ("the fewest checks either threshold admits", (2, 2)),
            ("the most checks either threshold admits", (10, 10)),
            ("a long healthy run at the fewest failures", (10, 2)),
            ("thresholds no write could have stored", (0, -3)),
        ];
        for (cadence_case, asked_for) in cadences {
            for (threshold_case, (healthy, unhealthy)) in thresholds {
                let mut group = group_with(None);
                group.health_check.interval_seconds = asked_for.unwrap_or(30);
                group.health_check.interval_asked_for = asked_for.is_some();
                group.health_check.healthy_threshold = healthy;
                group.health_check.unhealthy_threshold = unhealthy;
                let spacing = health_check_interval(&group);
                let case = format!("{cadence_case} at {threshold_case}");
                assert!(
                    !spacing.is_zero(),
                    "case {case:?}: expected the checks of a run to be spaced at all, got \
                     {spacing:?}"
                );
                // Every run either threshold counts, and the one step before it a client waiting on
                // the move may arrive on.
                let steps = healthy.max(unhealthy).max(1).unsigned_abs() + 1;
                let run = spacing * steps;
                assert!(
                    run <= MAX_VERDICT_RUN,
                    "case {case:?}: expected the {steps} steps the move takes, {spacing:?} apart, \
                     to be owed inside {MAX_VERDICT_RUN:?}, got {run:?}"
                );
            }
        }
    }
}
