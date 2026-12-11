// SPDX-License-Identifier: CC0-1.0

//! Engine state for the com-amazonaws-securityir-securityincidentresponse service.
//!
//! The service's primary resource is the `case`. A case is stored once, keyed by its
//! `caseId`, and every operation — `CreateCase`, `GetCase`, `ListCases`,
//! `CreateCaseComment`, `ListComments`, `CloseCase` — reads and writes THIS struct, so a
//! write made by one request is what the next request reads back.
//!
//! The service's other resource is the `membership`, which scopes the finding-lifecycle
//! metrics: `CreateMembership` stores one, and `GetMembership` and `GetFindingMetrics`
//! answer from the record it wrote.

use std::collections::{BTreeMap, HashMap, VecDeque};

use crate::ops::types::{
    ImpactedAwsRegion, IncidentResponder, OptInFeature, ThreatActorIp, Watcher,
};

/// The `CaseStatus` a freshly created case carries. One of
/// [`crate::ops::types::CASE_STATUS_VALUES`].
pub const CASE_STATUS_SUBMITTED: &str = "Submitted";

/// The `CaseStatus` a closed case carries. One of
/// [`crate::ops::types::CASE_STATUS_VALUES`].
pub const CASE_STATUS_CLOSED: &str = "Closed";

/// The `PendingAction` of a case that is not waiting on customer input. One of
/// [`crate::ops::types::PENDING_ACTION_VALUES`].
pub const PENDING_ACTION_NONE: &str = "None";

/// The page size a request that omits `maxResults` gets: the `@default` both
/// `ListCasesRequest$maxResults` and `ListCommentsRequest$maxResults` declare.
pub const DEFAULT_MAX_RESULTS: i32 = 25;

/// The largest page either paginated operation will build, whatever `maxResults` asks
/// for. This ceiling is the bound: it is applied in the handler ([`page_keys`] and each
/// operation's own `page_size`), so no number a request carries can size a response or
/// the allocation that builds it, whatever any other layer does or does not refuse.
/// (The emulator's boundary validator does in fact refuse `maxResults` outside 1..=25
/// before a handler runs — pinned by the integration suite's
/// `a_max_results_outside_its_modelled_range_is_refused` — but this ceiling does not
/// depend on that.)
pub const MAX_PAGE_SIZE: i32 = 25;

/// The most cases this store holds. Bounds the memory one emulator process can be made
/// to hold through repeated `CreateCase` calls: at `CaseDescription`'s modelled maximum
/// of 8,000 characters plus a 300-character title, a full store is a few megabytes.
/// `CreateCase` refuses past it rather than growing without limit.
pub const MAX_STORED_CASES: usize = 1_000;

/// The most comments one case holds. Bounds per-case memory the same way (`CommentBody`
/// is modelled up to 12,000 characters) and stays well inside the `^\d{6}$` id space, so
/// [`Case::allocate_comment_id`] can never be asked for a seventh digit.
pub const MAX_COMMENTS_PER_CASE: usize = 1_000;

/// The most idempotency replays remembered at once. Each distinct caller-supplied
/// `clientToken` adds one entry, so the map is bounded and the oldest entries are
/// evicted first ([`ComAmazonawsSecurityirSecurityincidentresponseState::record_idempotency`]).
pub const MAX_IDEMPOTENCY_ENTRIES: usize = 10_000;

/// A stored comment on a case.
#[derive(Debug, Clone)]
pub struct CaseComment {
    /// Six digits, matching `CommentId`'s `^\d{6}$`.
    pub comment_id: String,
    pub body: String,
    pub creator: String,
    pub last_updated_by: String,
    pub created_date: ::aws_smithy_types::DateTime,
    pub last_updated_date: ::aws_smithy_types::DateTime,
}

/// A stored case: every member `CreateCase` accepted, plus the server-assigned
/// identity, status and timestamps the read operations project.
#[derive(Debug, Clone)]
pub struct Case {
    /// Ten digits, matching `CaseId`'s `^\d{10,32}` and `CaseArn`'s `case/[0-9]{10}`.
    pub case_id: String,
    pub case_arn: String,
    pub title: String,
    pub description: String,
    /// A `CaseStatus` value.
    pub case_status: String,
    /// An `EngagementType` value.
    pub engagement_type: String,
    /// A `ResolverType` value.
    pub resolver_type: String,
    pub reported_incident_start_date: ::aws_smithy_types::DateTime,
    pub actual_incident_start_date: Option<::aws_smithy_types::DateTime>,
    pub impacted_accounts: Vec<String>,
    pub impacted_aws_regions: Vec<ImpactedAwsRegion>,
    pub impacted_services: Vec<String>,
    pub threat_actor_ip_addresses: Vec<ThreatActorIp>,
    pub watchers: Vec<Watcher>,
    /// A `PendingAction` value.
    pub pending_action: Option<String>,
    /// A `ClosureCode` value. Stays unset until something sets it: neither
    /// `CloseCase` nor `CreateCase` takes one.
    pub closure_code: Option<String>,
    pub created_date: ::aws_smithy_types::DateTime,
    pub last_updated_date: ::aws_smithy_types::DateTime,
    pub closed_date: Option<::aws_smithy_types::DateTime>,
    pub tags: BTreeMap<String, String>,
    /// Comments keyed by `commentId`, so `ListComments` pages deterministically.
    pub comments: BTreeMap<String, CaseComment>,
    /// Monotonic source of this case's `commentId`s.
    pub next_comment_id: u32,
}

impl Case {
    /// Whether this case can hold another comment, i.e. is below
    /// [`MAX_COMMENTS_PER_CASE`].
    pub fn accepts_another_comment(&self) -> bool {
        self.comments.len() < MAX_COMMENTS_PER_CASE
    }

    /// Allocate the next `commentId` for this case: six digits, matching
    /// `CommentId`'s `^\d{6}$`.
    ///
    /// `None` once the case is at [`MAX_COMMENTS_PER_CASE`], which is what keeps the
    /// counter inside the six-digit space the pattern allows: the caller refuses the
    /// request instead of minting a wider id or overwriting an existing comment.
    pub fn allocate_comment_id(&mut self) -> Option<String> {
        if !self.accepts_another_comment() {
            return None;
        }
        self.next_comment_id = self.next_comment_id.saturating_add(1);
        Some(format!("{:06}", self.next_comment_id))
    }
}

/// The most memberships this store holds. Bounds the memory repeated
/// `CreateMembership` calls can make one emulator process hold: a membership carries an
/// incident response team of at most ten responders and at most 200 tags, so a full
/// store is a few megabytes. `CreateMembership` refuses past it rather than growing
/// without limit.
pub const MAX_STORED_MEMBERSHIPS: usize = 1_000;

/// The `MembershipStatus` a stored membership carries while it is in force. One of
/// [`crate::ops::types::MEMBERSHIP_STATUS_VALUES`]; the enum models no transient state,
/// so a created membership is in force at once.
pub const MEMBERSHIP_STATUS_ACTIVE: &str = "Active";

/// The `CustomerType` of a membership that covers an entire AWS Organization. One of
/// [`crate::ops::types::CUSTOMER_TYPE_VALUES`].
pub const CUSTOMER_TYPE_ORGANIZATION: &str = "Organization";

/// The `CustomerType` of a membership that covers only the account that created it. One
/// of [`crate::ops::types::CUSTOMER_TYPE_VALUES`].
pub const CUSTOMER_TYPE_STANDALONE: &str = "Standalone";

/// Seconds in a UTC day — the width of the day-aligned buckets a membership's
/// finding-lifecycle tallies are kept in, because `GetFindingMetrics` is documented to
/// scope its metrics to a day-aligned UTC date range.
const SECONDS_PER_UTC_DAY: i64 = 86_400;

/// The UTC day `at` falls in, counted in whole days from the epoch.
///
/// Euclidean division, so a timestamp before the epoch floors to the day that CONTAINS
/// it rather than towards zero. Every instant of one UTC day maps to the same number, so
/// two timestamps are in the same day-aligned bucket exactly when this agrees on them.
#[must_use]
pub fn utc_day(at: ::aws_smithy_types::DateTime) -> i64 {
    at.secs().div_euclid(SECONDS_PER_UTC_DAY)
}

/// One UTC day's finding-lifecycle counters for a membership: one counter per member of
/// `GetFindingMetricsResponse`, which is what `GetFindingMetrics` sums over the days its
/// requested window covers.
///
/// The counters are named after the modelled members they answer, so the projection in
/// the handler is a rename and nothing else.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FindingTally {
    /// `findingsIngestedSecurityHub`.
    pub ingested_security_hub: i64,
    /// `findingsIngestedGuardDuty`.
    pub ingested_guard_duty: i64,
    /// `findingsTriaged`.
    pub triaged: i64,
    /// `findingsTriagedFalsePositive`.
    pub triaged_false_positive: i64,
    /// `findingsTriagedInProgress`: triaged with no triage outcome yet.
    pub triaged_in_progress: i64,
    /// `postureFindings`: triaged out as posture or low-fidelity.
    pub posture: i64,
    /// `totalFindingsInvestigated`: every finding attached to an investigation, before
    /// deduplicating to origin findings.
    pub total_investigated: i64,
    /// `findingsInvestigated`: the deduplicated (origin-finding) subset of
    /// [`total_investigated`](Self::total_investigated).
    pub investigated: i64,
    /// `findingsInvestigatedFalsePositive`.
    pub investigated_false_positive: i64,
    /// `findingsInvestigatedInProgress`.
    pub investigated_in_progress: i64,
    /// `findingsEscalated`.
    pub escalated: i64,
    /// `findingsEscalatedFalsePositive`.
    pub escalated_false_positive: i64,
    /// `findingsEscalatedInProgress`.
    pub escalated_in_progress: i64,
    /// `findingsTruePositive`.
    pub true_positive: i64,
}

impl FindingTally {
    /// This tally plus `other`, counter by counter — how one window's metrics are built
    /// from the days it covers. Saturating, so a sum can never wrap.
    #[must_use]
    pub fn plus(self, other: Self) -> Self {
        Self {
            ingested_security_hub: self
                .ingested_security_hub
                .saturating_add(other.ingested_security_hub),
            ingested_guard_duty: self
                .ingested_guard_duty
                .saturating_add(other.ingested_guard_duty),
            triaged: self.triaged.saturating_add(other.triaged),
            triaged_false_positive: self
                .triaged_false_positive
                .saturating_add(other.triaged_false_positive),
            triaged_in_progress: self
                .triaged_in_progress
                .saturating_add(other.triaged_in_progress),
            posture: self.posture.saturating_add(other.posture),
            total_investigated: self
                .total_investigated
                .saturating_add(other.total_investigated),
            investigated: self.investigated.saturating_add(other.investigated),
            investigated_false_positive: self
                .investigated_false_positive
                .saturating_add(other.investigated_false_positive),
            investigated_in_progress: self
                .investigated_in_progress
                .saturating_add(other.investigated_in_progress),
            escalated: self.escalated.saturating_add(other.escalated),
            escalated_false_positive: self
                .escalated_false_positive
                .saturating_add(other.escalated_false_positive),
            escalated_in_progress: self
                .escalated_in_progress
                .saturating_add(other.escalated_in_progress),
            true_positive: self.true_positive.saturating_add(other.true_positive),
        }
    }
}

/// A stored membership: every member `CreateMembership` accepted, plus the
/// server-assigned identity, status and timestamps the read operations project.
#[derive(Debug, Clone)]
pub struct Membership {
    /// `m-` and ten digits, matching `MembershipId`'s `^m-[a-z0-9]{10,32}$` and the
    /// `membership/m-[a-z0-9]{10,32}` tail of `MembershipArn`.
    pub membership_id: String,
    pub membership_arn: String,
    pub membership_name: String,
    /// The account the membership belongs to: this emulator's own.
    pub account_id: String,
    /// An `AwsRegion` value — the region the creating request was signed into, when the
    /// enum names it.
    pub region: Option<String>,
    /// A `MembershipStatus` value.
    pub membership_status: String,
    /// A `CustomerType` value, decided by whether the membership covers the whole
    /// organization.
    pub customer_type: String,
    pub incident_response_team: Vec<IncidentResponder>,
    /// Left unset when the creating request carried none: nothing opts a membership into
    /// a feature it did not ask for.
    pub opt_in_features: Option<Vec<OptInFeature>>,
    pub cover_entire_organization: bool,
    /// The accounts this membership covers, as this emulator knows them. One emulator
    /// presents one account, so organization-wide coverage covers that one account —
    /// `numberOfAccountsCovered` is this list's length, never a number nothing backs.
    pub covered_accounts: Vec<String>,
    pub activation_timestamp: ::aws_smithy_types::DateTime,
    /// Set when a membership stops being in force; `CreateMembership` sets none.
    pub deactivation_timestamp: Option<::aws_smithy_types::DateTime>,
    pub tags: BTreeMap<String, String>,
    /// Finding-lifecycle counters keyed by the UTC day ([`utc_day`]) they were tallied
    /// in, which is the granularity `GetFindingMetrics` reports at.
    ///
    /// A day appears only once something tallies a finding in it. Findings reach a real
    /// membership from AWS Security Hub and Amazon GuardDuty, and no operation this
    /// service models ingests one, so a window over days nothing tallied sums to zero —
    /// which is the count, not a placeholder for one.
    pub finding_tallies: BTreeMap<i64, FindingTally>,
}

impl Membership {
    /// This membership's finding-lifecycle metrics over the inclusive, day-aligned UTC
    /// window `start_day..=end_day`: the sum of every day's tally that falls inside it.
    ///
    /// A window that covers no tallied day sums to zero. A window whose end precedes its
    /// start covers no day at all, so it sums to zero too — the handler refuses such a
    /// request before asking, and this stays total rather than panicking on the range.
    #[must_use]
    pub fn finding_metrics(&self, start_day: i64, end_day: i64) -> FindingTally {
        if end_day < start_day {
            return FindingTally::default();
        }
        self.finding_tallies
            .range(start_day..=end_day)
            .fold(FindingTally::default(), |sum, (_, day)| sum.plus(*day))
    }
}

/// Per-service state for com-amazonaws-securityir-securityincidentresponse. A handler reaches it through [`service_state`].
#[derive(Debug, Default)]
pub struct ComAmazonawsSecurityirSecurityincidentresponseState {
    /// Every stored case, keyed by `caseId`. A `BTreeMap` so `ListCases` enumerates in
    /// a stable order and its `nextToken` resumes exactly where a page ended.
    pub cases: BTreeMap<String, Case>,
    /// Monotonic source of `caseId`s, rendered zero-padded to ten digits.
    pub next_case_id: u64,
    /// Every stored membership, keyed by `membershipId`, in the same stable order and
    /// for the same reason as [`cases`](Self::cases).
    pub memberships: BTreeMap<String, Membership>,
    /// Monotonic source of `membershipId`s.
    pub next_membership_id: u64,
    /// `clientToken` -> the id minted for it, so replaying an `@idempotencyToken`
    /// returns the first id instead of minting a second resource. Keys are namespaced
    /// by the minting operation (see [`idempotency_key`]) and the map is bounded by
    /// [`MAX_IDEMPOTENCY_ENTRIES`].
    pub idempotency: HashMap<String, String>,
    /// The order [`idempotency`](Self::idempotency)'s keys were recorded in, so the
    /// oldest is the one evicted when the map is full.
    pub idempotency_order: VecDeque<String>,
}

impl ComAmazonawsSecurityirSecurityincidentresponseState {
    /// Allocate the next `caseId`: ten digits, matching `CaseId`'s `^\d{10,32}` and the
    /// `case/[0-9]{10}` tail of `CaseArn`.
    pub fn allocate_case_id(&mut self) -> String {
        self.next_case_id = self.next_case_id.saturating_add(1);
        format!("{:010}", self.next_case_id)
    }

    /// Whether this store can hold another case, i.e. is below [`MAX_STORED_CASES`].
    pub fn accepts_another_case(&self) -> bool {
        self.cases.len() < MAX_STORED_CASES
    }

    /// Allocate the next `membershipId`: `m-` and ten digits, matching
    /// `MembershipId`'s `^m-[a-z0-9]{10,32}$` and the `membership/m-[a-z0-9]{10,32}`
    /// tail of `MembershipArn`.
    pub fn allocate_membership_id(&mut self) -> String {
        self.next_membership_id = self.next_membership_id.saturating_add(1);
        format!("m-{:010}", self.next_membership_id)
    }

    /// Whether this store can hold another membership, i.e. is below
    /// [`MAX_STORED_MEMBERSHIPS`].
    pub fn accepts_another_membership(&self) -> bool {
        self.memberships.len() < MAX_STORED_MEMBERSHIPS
    }

    /// Remember that `client_token`'s key minted `id`, evicting the oldest remembered
    /// token once [`MAX_IDEMPOTENCY_ENTRIES`] are held — so a caller cannot grow this
    /// map without limit by sending a fresh token every request.
    pub fn record_idempotency(&mut self, key: String, id: &str) {
        if self.idempotency.insert(key.clone(), id.to_string()).is_none() {
            self.idempotency_order.push_back(key);
        }
        while self.idempotency_order.len() > MAX_IDEMPOTENCY_ENTRIES {
            if let Some(oldest) = self.idempotency_order.pop_front() {
                self.idempotency.remove(&oldest);
            }
        }
    }
}

/// The idempotency-map key for `client_token` as used by `operation` on `scope`.
///
/// Namespaced by operation (and, for a per-case mint, by case) because two different
/// operations may legitimately be called with the same caller-supplied token.
pub fn idempotency_key(operation: &str, scope: &str, client_token: &str) -> String {
    format!("{operation}\u{1f}{scope}\u{1f}{client_token}")
}

/// The current wall-clock instant, as the modelled `Timestamp` type.
pub fn now() -> ::aws_smithy_types::DateTime {
    ::aws_smithy_types::DateTime::from(::std::time::SystemTime::now())
}

/// This service's ARN namespace (`awsService.arnNamespace`), the third segment of every
/// ARN it mints — the `^arn:aws:security-ir:...` both `CaseArn` and `MembershipArn`
/// require — and the `serviceCode` its quota refusals name.
pub const ARN_NAMESPACE: &str = "security-ir";

/// The region an emulated resource is created in when the request carries no usable
/// one. Every generated emulator defaults here.
pub const DEFAULT_REGION: &str = "us-east-1";

/// The region segment for an ARN this service mints: the request's own SigV4
/// credential-scope region, or [`DEFAULT_REGION`] when the request is unsigned or scoped
/// to something the `\w+?-\w+?-\d+` region segment of `CaseArn` and `MembershipArn`
/// cannot express.
///
/// Shared by every operation that mints an ARN, so no two of them read the request's
/// region differently.
pub fn request_region(ctx: &smithy_server_runtime::OperationContext<'_>) -> String {
    ::emulator_server::sigv4_credential_scope(&ctx.parts().headers)
        .map(|scope| scope.region)
        .filter(|region| is_arn_region(region))
        .unwrap_or_else(|| DEFAULT_REGION.to_string())
}

/// Whether `region` satisfies the `\w+?-\w+?-\d+` region segment both `CaseArn` and
/// `MembershipArn` declare: two word-character groups and a numeric group, separated by
/// hyphens.
fn is_arn_region(region: &str) -> bool {
    let mut segments = region.split('-');
    let (Some(area), Some(direction), Some(index), None) = (
        segments.next(),
        segments.next(),
        segments.next(),
        segments.next(),
    ) else {
        return false;
    };
    let word = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    word(area) && word(direction) && !index.is_empty() && index.bytes().all(|b| b.is_ascii_digit())
}

/// How many items a page may carry: the request's `maxResults`, or
/// [`DEFAULT_MAX_RESULTS`] when the request did not carry one — never more than
/// [`MAX_PAGE_SIZE`], whatever the request asks for. Shared by both paginated
/// operations, so the ceiling lives in exactly one place.
pub fn page_size(max_results: i32) -> usize {
    if max_results <= 0 {
        DEFAULT_MAX_RESULTS as usize
    } else {
        max_results.min(MAX_PAGE_SIZE) as usize
    }
}

/// One page of keys from a key-ordered map, plus the token that resumes after it.
///
/// Honours the `@paginated` contract shared by `ListCases` and `ListComments`: at most
/// `max_results` keys, starting at `start_at` when a token was supplied, and a
/// `next_token` that is the first key of the FOLLOWING page — absent on the last page.
///
/// `max_results` is capped at [`MAX_PAGE_SIZE`] here as well as by each caller, so no
/// number a request carries can size the allocation this makes.
pub fn page_keys<V>(
    map: &BTreeMap<String, V>,
    start_at: Option<&str>,
    max_results: usize,
) -> (Vec<String>, Option<String>) {
    let max_results = max_results.min(MAX_PAGE_SIZE as usize);
    let mut keys: Vec<String> = match start_at {
        Some(start) => map
            .range(start.to_owned()..)
            .map(|(key, _)| key.clone())
            .take(max_results + 1)
            .collect(),
        None => map.keys().take(max_results + 1).cloned().collect(),
    };
    let next_token = (keys.len() > max_results).then(|| keys[max_results].clone());
    keys.truncate(max_results);
    (keys, next_token)
}

/// This service's store in the shared engine: call it with a handler's `&*self.engine`.
///
/// Answer `None` with a modelled server error, never with a fresh engine.
pub fn service_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ComAmazonawsSecurityirSecurityincidentresponseState>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<ComAmazonawsSecurityirSecurityincidentresponseState>)
}

#[cfg(test)]
mod tests {
    //! The day-aligned window rule the finding metrics are projected through, at the
    //! level that owns it: which UTC day an instant falls in, and which days a window
    //! covers.

    use super::*;

    /// A membership carrying `tallies` and nothing else the window rule reads.
    fn membership_with(tallies: BTreeMap<i64, FindingTally>) -> Membership {
        Membership {
            membership_id: "m-0000000001".to_string(),
            membership_arn: ::engine::emulator_arn(
                ARN_NAMESPACE,
                DEFAULT_REGION,
                "membership/m-0000000001",
            ),
            membership_name: "A tallied membership".to_string(),
            account_id: ::engine::emulator_account_id().to_string(),
            region: Some(DEFAULT_REGION.to_string()),
            membership_status: MEMBERSHIP_STATUS_ACTIVE.to_string(),
            customer_type: CUSTOMER_TYPE_STANDALONE.to_string(),
            incident_response_team: Vec::new(),
            opt_in_features: None,
            cover_entire_organization: false,
            covered_accounts: vec![::engine::emulator_account_id().to_string()],
            activation_timestamp: ::aws_smithy_types::DateTime::from_secs(0),
            deactivation_timestamp: None,
            tags: BTreeMap::new(),
            finding_tallies: tallies,
        }
    }

    /// A tally whose every counter is a distinct multiple of `n`, so a sum that moves one
    /// counter into another's place is visible.
    fn tally(n: i64) -> FindingTally {
        FindingTally {
            ingested_security_hub: n,
            ingested_guard_duty: 2 * n,
            triaged: 3 * n,
            triaged_false_positive: 4 * n,
            triaged_in_progress: 5 * n,
            posture: 6 * n,
            total_investigated: 7 * n,
            investigated: 8 * n,
            investigated_false_positive: 9 * n,
            investigated_in_progress: 10 * n,
            escalated: 11 * n,
            escalated_false_positive: 12 * n,
            escalated_in_progress: 13 * n,
            true_positive: 14 * n,
        }
    }

    /// Every instant of one UTC day falls in the same day-aligned bucket, the next
    /// midnight falls in the next, and an instant before the epoch falls in the day that
    /// CONTAINS it rather than in the one after.
    #[test]
    fn a_timestamp_falls_in_the_utc_day_that_contains_it() {
        let day = 20_000_i64;
        let midnight = day * 86_400;
        let rows: &[(&str, i64, i64)] = &[
            ("midnight", midnight, day),
            ("one second past midnight", midnight + 1, day),
            ("midday", midnight + 43_200, day),
            ("the last second of the day", midnight + 86_399, day),
            ("the next midnight", midnight + 86_400, day + 1),
            ("one second before the epoch", -1, -1),
            ("the first second of the epoch day", 0, 0),
            ("a full day before the epoch", -86_400, -1),
            ("one second before that", -86_401, -2),
        ];

        for (case, secs, expected) in rows {
            let at = ::aws_smithy_types::DateTime::from_secs(*secs);
            let actual = utc_day(at);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected UTC day {expected}, got {actual}"
            );
        }
    }

    /// A window's metrics are the sum of the tallies of the days it covers, both bounds
    /// included — and zero for a window that covers no tallied day, the inverted window
    /// among them.
    #[test]
    fn a_window_sums_the_tallied_days_it_covers() {
        let day = 20_000_i64;
        let membership = membership_with(BTreeMap::from([
            (day - 1, tally(1)),
            (day, tally(10)),
            (day + 1, tally(100)),
        ]));

        // (case, start day, end day, the `n` whose tally the window owes)
        let rows: &[(&str, i64, i64, i64)] = &[
            ("one day, both bounds on it", day, day, 10),
            ("both tallied neighbours and the day between", day - 1, day + 1, 111),
            ("a bound on the first tallied day", day - 1, day, 11),
            ("a bound on the last tallied day", day, day + 1, 110),
            ("a window wider than every tallied day", day - 100, day + 100, 111),
            ("a window entirely after them", day + 2, day + 5, 0),
            ("a window entirely before them", day - 5, day - 2, 0),
            ("a window whose end precedes its start", day + 1, day - 1, 0),
        ];

        for (case, start, end, owed) in rows {
            let actual = membership.finding_metrics(*start, *end);
            let expected = tally(*owed);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// Summing is counter by counter and saturates rather than wrapping, so no stored
    /// tally can make a window's metrics wrap into a negative count.
    #[test]
    fn summing_tallies_is_per_counter_and_saturates() {
        let summed = tally(2).plus(tally(5));
        assert_eq!(
            summed,
            tally(7),
            "two tallies sum counter by counter, got {summed:?}"
        );

        let full = FindingTally {
            triaged: i64::MAX,
            ..FindingTally::default()
        };
        let saturated = full.plus(tally(1));
        assert_eq!(
            saturated.triaged,
            i64::MAX,
            "a counter at its maximum stays there, got {}",
            saturated.triaged
        );
        assert_eq!(
            saturated.posture, 6,
            "every other counter still sums, got {}",
            saturated.posture
        );
    }
}
