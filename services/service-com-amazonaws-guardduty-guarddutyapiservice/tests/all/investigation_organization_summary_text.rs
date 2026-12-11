// SPDX-License-Identifier: CC0-1.0

//! What the TEXT summary of an ORGANIZATION-wide investigation states, end to end over
//! the wire (the harness lives in the `detector_lifecycle` suite).
//!
//! The rule under test, asserted over a TABLE of investigations rather than over one
//! recorded call: `Summary` carries "a summary of the investigation results as text …
//! When you set `SummaryFormat` to `STRUCTURED`, the summary is returned in
//! `SummaryData` instead"
//! (`smithy_query(query="doc",shape="Investigation",member="Summary")`), so the two
//! members are ONE summary in two formats and every value the structured summary of an
//! investigation reports is STATED in the text summary of that same investigation.
//!
//! The `investigation_summary_formats` suite owns that agreement for the members an
//! account-wide and a finding-scoped pass carry. This suite owns the ones only an
//! organization-wide pass has — "the accounts in the organization that have findings,
//! with the number of findings in each"
//! (`smithy_query(query="doc",shape="OrganizationAnalysis",member="AccountBreakdown")`),
//! "the number of accounts that have findings"
//! (`smithy_query(query="doc",shape="OrganizationFindingsSummary",member="AffectedAccountCount")`)
//! and the organization's own account count — plus "the category of the recommendation"
//! (`smithy_query(query="doc",shape="Recommendation",member="Category")`), which every
//! account-wide and organization-wide pass carries. A pass that covered a single account
//! has none of the organization members, and its text states nothing about an
//! organization's accounts.
//!
//! The rows differ along what the rule generalises over: how many member accounts the
//! administrator's detector held when the pass ran (which is the organization the pass
//! read), and how much evidence it analysed (none, one finding, several over several
//! resource types).

use std::time::Duration;

use serde_json::{json, Value};

use crate::detector_lifecycle::{call, investigation_detector, new_router, Router};
use crate::investigation_summary_report::opens_markup;
use crate::member_association::create_members;
use service_com_amazonaws_guardduty_guarddutyapiservice::state::{
    INVESTIGATION_RUNNING, INVESTIGATION_TYPE_ACCOUNT, INVESTIGATION_TYPE_ORGANIZATION,
};

/// The modelled maximum of `InvestigationSummaryText`, the shape
/// `Investigation$Summary` targets (`len 0..262144`,
/// `smithy_query(shape="InvestigationSummaryText")`).
const SUMMARY_TEXT_MAX: usize = 262_144;

/// How long a poll may wait for the clock to end an analysis before the test gives up.
/// Generous on purpose: the loop ends on the CONDITION it looks for, never on a duration,
/// so a loaded host takes more attempts rather than a different outcome.
const ENDED_DEADLINE: Duration = Duration::from_secs(30);

/// How long the poll pauses between two reads.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The prompt every row initiates its investigation with: a request about the subject as
/// a whole, which is what makes the pass account-wide or organization-wide rather than
/// scoped to one named finding.
const PROMPT: &str = "Investigate the threat posture of my organization";

/// One row: what it exercises, how many member accounts the administrator records before
/// the investigation runs, and the sample finding types the detector is given.
struct Row {
    case: &'static str,
    member_accounts: usize,
    finding_types: &'static [&'static str],
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one member account, no findings",
            member_accounts: 1,
            finding_types: &[],
        },
        Row {
            case: "one member account, one finding",
            member_accounts: 1,
            finding_types: &["Recon:EC2/Portscan"],
        },
        Row {
            case: "three member accounts, three findings over three resource types",
            member_accounts: 3,
            finding_types: &[
                "AttackSequence:IAM/CompromisedCredentials",
                "Policy:S3/BucketAnonymousAccessGranted",
                "Impact:EC2/PortSweep",
            ],
        },
    ]
}

/// A 12-digit member account id, in a namespace clear of the administrator's own.
fn member_account(index: usize) -> String {
    format!("8{index:011}")
}

/// Record `accounts` member accounts on `detector_id`, so the pass reads an organization
/// rather than a single account.
async fn record_members(router: &Router, detector_id: &str, accounts: usize, case: &str) {
    if accounts == 0 {
        return;
    }
    let ids: Vec<String> = (1..=accounts).map(member_account).collect();
    let emails: Vec<String> = (1..=accounts)
        .map(|index| format!("member{index}@example.com"))
        .collect();
    let details: Vec<(&str, &str)> = ids
        .iter()
        .zip(emails.iter())
        .map(|(id, email)| (id.as_str(), email.as_str()))
        .collect();
    let (status, body) = create_members(router, detector_id, &details).await;
    assert_eq!(
        status, 200,
        "case {case:?}: create-members expected 200, got {status} {body:?}"
    );
}

/// Generate one sample finding per entry of `types`; an empty list generates none,
/// because `CreateSampleFindings` reads an empty `findingTypes` as "every supported type".
async fn create_samples(router: &Router, detector_id: &str, types: &[&str], case: &str) {
    if types.is_empty() {
        return;
    }
    let (status, body) = call(
        router,
        "POST",
        &format!("/detector/{detector_id}/findings/create"),
        Some(json!({"findingTypes": types})),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: create-sample-findings expected 200, got {status} {body:?}"
    );
}

/// Initiate one investigation and return its id.
async fn initiate(router: &Router, detector_id: &str, case: &str) -> String {
    let (status, body) = call(
        router,
        "POST",
        &format!("/detector/{detector_id}/investigation"),
        Some(json!({"triggerPrompt": PROMPT})),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: create-investigation expected 200, got {status} {body:?}"
    );
    body["investigationId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected an investigationId, got {body:?}"))
        .to_string()
}

/// Read one investigation, with `query` appended to the request.
async fn investigation(
    router: &Router,
    detector_id: &str,
    id: &str,
    query: &str,
    case: &str,
) -> Value {
    let (status, body) = call(
        router,
        "GET",
        &format!("/detector/{detector_id}/investigation/{id}{query}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: get-investigation{query} expected 200, got {status} {body:?}"
    );
    body["investigation"].clone()
}

/// Read until the pass has ended, or until [`ENDED_DEADLINE`] has passed.
async fn ended(router: &Router, detector_id: &str, id: &str, case: &str) {
    let deadline = std::time::Instant::now() + ENDED_DEADLINE;
    loop {
        let got = investigation(router, detector_id, id, "", case).await;
        if got["status"] != json!(INVESTIGATION_RUNNING) {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: the analysis never ended within {ENDED_DEADLINE:?}, last read {got}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// `count` with the noun that agrees with it — how every count in the text summary is
/// worded.
fn counted(count: i64, singular: &str, plural: &str) -> String {
    match count {
        1 => format!("1 {singular}"),
        count => format!("{count} {plural}"),
    }
}

/// Assert that `text` states `wanted`.
fn states(text: &str, wanted: &str, case: &str, what: &str) {
    assert!(
        text.contains(wanted),
        "case {case:?}: the text summary is the structured summary as text, so it must state the \
         {what} {wanted:?}, got {text:?}"
    );
}

/// The text summary and the structured summary of one freshly ended investigation, in
/// that order.
async fn summaries(
    router: &Router,
    detector_id: &str,
    id: &str,
    case: &str,
) -> (String, Value) {
    let text = investigation(router, detector_id, id, "", case).await["summary"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let data = investigation(
        router,
        detector_id,
        id,
        "?summaryFormat=STRUCTURED",
        case,
    )
    .await["summaryData"]
        .clone();
    (text, data)
}

#[tokio::test]
async fn an_organization_wide_report_states_the_accounts_its_findings_came_from() {
    for Row {
        case,
        member_accounts,
        finding_types,
    } in rows()
    {
        // A store per row, so one row's organization and findings cannot explain
        // another's report.
        let router = new_router();
        let detector_id = investigation_detector(&router).await;
        record_members(&router, &detector_id, member_accounts, case).await;
        create_samples(&router, &detector_id, finding_types, case).await;

        let id = initiate(&router, &detector_id, case).await;
        ended(&router, &detector_id, &id, case).await;
        let (text, data) = summaries(&router, &detector_id, &id, case).await;

        // The row really exercised an organization-wide pass: a detector that
        // administers member accounts has an organization to assess.
        let scope = investigation(
            &router,
            &detector_id,
            &id,
            "?summaryFormat=STRUCTURED",
            case,
        )
        .await["scope"]
            .clone();
        assert_eq!(
            scope["investigationType"],
            json!(INVESTIGATION_TYPE_ORGANIZATION),
            "case {case:?}: expected an organization-wide pass, got the scope {scope}"
        );

        // Text, within the modelled length and carrying no markup.
        assert!(
            !text.is_empty() && text.chars().count() <= SUMMARY_TEXT_MAX,
            "case {case:?}: expected a summary within the modelled {SUMMARY_TEXT_MAX} characters, \
             got {} characters",
            text.chars().count()
        );
        for line in text.lines() {
            assert!(
                !opens_markup(line),
                "case {case:?}: the summary is served as text, so no line of it may open markup, \
                 got the line {line:?} in {text:?}"
            );
        }

        let organization = data["organizationAnalysis"].clone();
        let findings_summary = organization["findingsSummary"].clone();

        // The organization the pass read: the administrator's own account beside the
        // member accounts it administered when the pass ran.
        let total_accounts = findings_summary["totalAccountCount"]
            .as_i64()
            .unwrap_or_default();
        assert_eq!(
            total_accounts,
            i64::try_from(member_accounts).unwrap_or_default() + 1,
            "case {case:?}: expected the organization's own account count, got {findings_summary}"
        );
        states(
            &text,
            &format!(
                "{} of the organization",
                counted(total_accounts, "account", "accounts")
            ),
            case,
            "organization account count",
        );

        // The accounts that hold the analysed findings, with the count of each, and how
        // many accounts those are.
        let breakdown = organization["accountBreakdown"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let affected = findings_summary["affectedAccountCount"]
            .as_i64()
            .unwrap_or_default();
        assert_eq!(
            affected,
            i64::try_from(breakdown.len()).unwrap_or_default(),
            "case {case:?}: expected the affected-account count to be the accounts the breakdown \
             names, got {affected} over {breakdown:?}"
        );
        for account in &breakdown {
            let account_id = account["accountId"].as_str().unwrap_or_default();
            let found = account["findingCount"].as_i64().unwrap_or_default();
            states(
                &text,
                &format!("{account_id} ({})", counted(found, "finding", "findings")),
                case,
                "account of the organization holding analysed findings",
            );
        }
        match breakdown.is_empty() {
            true => states(&text, "None of the", case, "absence of an affected account"),
            false => states(
                &text,
                &format!(
                    "{affected} of the {}",
                    counted(total_accounts, "account", "accounts")
                ),
                case,
                "affected-account count",
            ),
        }

        // Every recommended action, including the category it falls under.
        for recommendation in data["recommendations"]
            .as_array()
            .cloned()
            .unwrap_or_default()
        {
            for member in ["title", "rationale", "priority", "category"] {
                states(
                    &text,
                    recommendation[member].as_str().unwrap_or_default(),
                    case,
                    &format!("recommendation {member}"),
                );
            }
        }
    }
}

/// A pass that covered ONE account carries no organization analysis, so its text states
/// nothing about an organization's accounts: the organization members are reported only
/// by the pass that read an organization.
#[tokio::test]
async fn an_account_wide_report_states_nothing_about_an_organization() {
    for (case, finding_types) in [
        ("no member accounts, no findings", &[] as &[&str]),
        ("no member accounts, one finding", &["Recon:EC2/Portscan"]),
    ] {
        let router = new_router();
        let detector_id = investigation_detector(&router).await;
        create_samples(&router, &detector_id, finding_types, case).await;

        let id = initiate(&router, &detector_id, case).await;
        ended(&router, &detector_id, &id, case).await;
        let (text, data) = summaries(&router, &detector_id, &id, case).await;

        assert!(
            data["organizationAnalysis"].is_null(),
            "case {case:?}: a pass over one account carries no organization analysis, got {data}"
        );
        let scope = investigation(
            &router,
            &detector_id,
            &id,
            "?summaryFormat=STRUCTURED",
            case,
        )
        .await["scope"]
            .clone();
        assert_eq!(
            scope["investigationType"],
            json!(INVESTIGATION_TYPE_ACCOUNT),
            "case {case:?}: expected an account-wide pass, got the scope {scope}"
        );
        assert!(
            !text.contains("of the organization"),
            "case {case:?}: a pass over one account states nothing about an organization's \
             accounts, got {text:?}"
        );
    }
}
