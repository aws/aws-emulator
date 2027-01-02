// SPDX-License-Identifier: CC0-1.0

//! The default-quota rows the recorded listings of `application-signals`, `chime` and
//! `quicksight` state under codes this catalog had left unpublished, and the sentences it
//! states under codes whose quota was already published here.
//!
//! THE RULE: `ListAWSDefaultServiceQuotas` reports, for a `ServiceCode`, ONE row per quota the
//! service publishes under that code, and the row served under a `QuotaCode` carries the
//! `QuotaName`, `Value`, `Unit`, `Adjustable`, `GlobalQuota`, `Period`, `UsageMetric` — every
//! dimension of the series included — and `Description` of the quota published UNDER THAT
//! CODE, verbatim: never a neighbouring quota's facts, never a re-wording of its text and
//! never no row at all, because a code that resolves to nothing makes a quota the service
//! publishes look nonexistent. No Smithy model carries the rows
//! (`smithy_query(query="operation", operation="ListAWSDefaultServiceQuotas")` gives
//! `ServiceQuotaListDefinition` of `ServiceQuota`, the shape only), so the published set and
//! its wording are recorded behaviour.
//!
//! The table spans what the rule generalises over rather than the one row each cause cited:
//! three service codes; per-API request RATES and a per-API BURST allowance beside counted
//! planes and a size MEASURED in gigabytes; `None` beside a `Gigabytes` unit; adjustable rows
//! beside hard limits; limits from 1 to 250; a one-second window beside rows published over no
//! window at all; rows metered by an `AWS/Usage` call count beside rows metered by nothing; and
//! sentences published with a closing stop, without one and with a TRAILING SPACE of the
//! service's own.
//!
//! SOURCE for every expectation: the recorded `ListAWSDefaultServiceQuotas` response of each of
//! those service codes, which states which quota a `QuotaCode` publishes and the members
//! published under it — the same evidence `src/state/quota_rows/application_signals.rs`,
//! `.../chime.rs` and `.../quicksight.rs` name beside each row they build. A member no source
//! available here states is a choice of this catalog rather than a published fact, so such a
//! row pins the members that ARE stated and only the modelled bounds of the rest.
//!
//! The harness (`client`, `emulator`, `default_quotas_by_code`, `published_row`,
//! `pinned_sentence`, `served_facts`, `call_count`) is the one `quota_workflow.rs` owns.

use serde_json::json;

use crate::quota_workflow::{
    call_count, client, default_quotas_by_code, emulator, pinned_sentence, published_row,
    served_facts, PublishedRow, DESCRIPTION_MAX_LENGTH,
};

/// The `ServiceCode`s this suite is about.
const SERVICE_CODES: &[&str] = &["application-signals", "chime", "quicksight"];

/// The modelled maximum of `ServiceQuota$Value` (`@range 0..10000000000`,
/// `smithy_query(query="shape", shape="ServiceQuota")`).
const VALUE_MAX: f64 = 10_000_000_000.0;

/// The `AWS/Usage` display name Amazon CloudWatch Application Signals' call counts are
/// published under, which is the `Service` dimension of every metered row of that catalog.
const APPLICATION_SIGNALS_USAGE: &str = "CloudWatch Application Signals";

/// One per-API request-rate row of Amazon CloudWatch Application Signals: the class is
/// published as `Rate of <Api> requests` over a one-second window, metered by that operation's
/// call count and worded with the one sentence the service publishes for the class.
fn application_signals_rate(
    quota_code: &'static str,
    quota_name: &'static str,
    api: &'static str,
    sentence: &'static str,
    value: f64,
) -> PublishedRow {
    published_row("application-signals", quota_code, quota_name, value)
        .describe(sentence)
        .period(1, "SECOND")
        .metered(call_count(APPLICATION_SIGNALS_USAGE, api))
}

/// The rows pinned member for member: one per member class a published row can get wrong.
fn rows() -> Vec<PublishedRow> {
    vec![
        // application-signals — three per-API rates of the discovery and SLO planes, each
        // published over the one-second window with its own operation's call count and the
        // sentence this service words the class with. The figures are each code's own: ten
        // requests a second for the grouping-configuration write, five for the SLO read.
        application_signals_rate(
            "L-B7AF0347",
            "Rate of DeleteGroupingConfiguration requests",
            "DeleteGroupingConfiguration",
            "The maximum number of DeleteGroupingConfiguration requests you can make per second \
             in this Region.",
            10.0,
        ),
        application_signals_rate(
            "L-692A17A9",
            "Rate of GetServiceLevelObjective requests",
            "GetServiceLevelObjective",
            "The maximum number of GetServiceLevelObjective requests you can make per second in \
             this Region.",
            5.0,
        ),
        // chime — the VOICE CONNECTORS of the Region: a counted, raisable plane whose published
        // name ends in a space of the service's own and whose sentence carries no closing stop.
        published_row(
            "chime",
            "L-8EE806B4",
            "Amazon Chime SDK SIP trunking and voice - Voice Connectors ",
            3.0,
        )
        .describe("The maximum number of Voice Connectors you can have in the current AWS Region"),
        // The `BatchCreateAttendees` BURST allowance of the meetings plane: published under the
        // plane-prefixed name of the burst class, as a hard limit, at twenty additional
        // requests, and with neither a window nor a usage series — which is how this service
        // publishes that class.
        published_row(
            "chime",
            "L-98193B78",
            "Amazon Chime SDK meetings - BatchCreateAttendees API burst rate in requests per \
             second",
            20.0,
        )
        .fixed(),
        // The three chime rows whose quota this catalog already published and whose SENTENCE
        // the recording states under the code: the `ListTagsForResource` rate — which this
        // service words as the requests one BURST may carry rather than as a steady rate — the
        // provisioned phone numbers, worded without a closing stop, and the concurrent
        // meetings, worded as the ACTIVE meetings the account may create.
        published_row(
            "chime",
            "L-E79A53C7",
            "Amazon Chime SDK meetings - ListTagsForResource API rate in requests per second",
            20.0,
        )
        .fixed()
        .describe(
            "The maximum number of ListTagsForResource requests that you can send in one burst \
             in this account in the current Region.",
        ),
        published_row(
            "chime",
            "L-32405DBA",
            "Amazon Chime SDK SIP trunking and voice - provisioned phone numbers",
            5.0,
        )
        .describe("The maximum number of provisioned phone numbers you can have in this account"),
        published_row(
            "chime",
            "L-9F286451",
            "Amazon Chime SDK meetings - Concurrent meeting quota",
            250.0,
        )
        .describe("The maximum number of active Amazon Chime SDK meetings that you can create."),
        // quicksight — the SIZE of all files uploaded to one space: a hard limit MEASURED in
        // gigabytes rather than counted, so the row carries that unit and a sentence that names
        // it.
        published_row(
            "quicksight",
            "L-4A8A5E70",
            "Maximum total size of uploaded files per space",
            1.0,
        )
        .unit("Gigabytes")
        .fixed()
        .describe("The maximum size in gigabytes (GBs) of all files uploaded to a space."),
        // The CONCURRENT EXECUTIONS one Amazon Quick Automate trigger may run, at the limit the
        // recording states for the plane.
        published_row(
            "quicksight",
            "L-027ECCA8",
            "Amazon Quick Automate Maximum Concurrent Executions per Trigger",
            20.0,
        )
        .fixed(),
        // The three quicksight rows whose quota this catalog already published and whose
        // SENTENCE the recording states under the code: the in-folder conversation retention,
        // the triggers of one automation — worded with a lower-case `automation` — and the
        // concurrent active sessions of one user.
        published_row(
            "quicksight",
            "L-CD5C557E",
            "In-folder conversation history retention in days",
            750.0,
        )
        .fixed()
        .describe("The number of days conversation history in a folder is retained before deletion."),
        published_row(
            "quicksight",
            "L-BFCA054D",
            "Amazon Quick Automate Maximum Triggers per Automation",
            30.0,
        )
        .fixed()
        .describe("Maximum number of triggers allowed per automation in Amazon Quick Automate"),
        published_row(
            "quicksight",
            "L-FF353768",
            "Maximum active sessions per user",
            3.0,
        )
        .fixed()
        .describe("The maximum number of concurrent active sessions a user can have."),
    ]
}

/// RULE: the row published under a code carries every member of the quota the service publishes
/// UNDER THAT CODE — the same facts read through the listing and through the single
/// `GetAWSDefaultServiceQuota` read alike, and in more than one Region, because a published
/// catalog is the service's rather than one Region's view of it.
#[tokio::test]
async fn a_sourced_code_publishes_its_own_quota_member_for_member() {
    let engine = emulator();
    let pinned = rows();

    for region in ["us-west-2", "eu-central-1"] {
        let caller = client(&engine, region);
        for service_code in SERVICE_CODES {
            let catalog = default_quotas_by_code(&caller, service_code).await;
            for row in pinned.iter().filter(|row| &row.service_code == service_code) {
                let case = format!("{region} {service_code}/{}", row.quota_code);
                let listed = catalog.get(row.quota_code).unwrap_or_else(|| {
                    panic!(
                        "case {case}: a code this service publishes resolves to a row, got none \
                         among {:?}",
                        catalog.keys().collect::<Vec<_>>()
                    )
                });
                let wanted = row.expected_facts();
                assert_eq!(
                    served_facts(listed),
                    wanted,
                    "case {case}: expected {wanted}, got {listed}"
                );
                // A row whose own sentence a source states pins it verbatim; one whose
                // sentence is this catalog's choice of its class's pins only the modelled
                // bound, because a wrong assertion would be worse than no assertion.
                let sentence = pinned_sentence(row);
                let served_sentence = listed["Description"].as_str().unwrap_or_default();
                match sentence {
                    Some(text) => assert_eq!(
                        served_sentence, text,
                        "case {case}: expected the text published under this code, got {listed}"
                    ),
                    None => assert!(
                        (1..=DESCRIPTION_MAX_LENGTH).contains(&served_sentence.chars().count()),
                        "case {case}: a row whose own sentence no source states still publishes \
                         one within the modelled bound, got {listed}"
                    ),
                }
                assert_eq!(
                    listed["QuotaArn"],
                    json!(format!(
                        "arn:aws:servicequotas:{region}::{service_code}/{}",
                        row.quota_code
                    )),
                    "case {case}: a default quota's ARN names the Region, the service code and \
                     the quota code, got {listed}"
                );

                let pair = json!({"ServiceCode": service_code, "QuotaCode": row.quota_code});
                let single = caller
                    .ok("GetAWSDefaultServiceQuota", pair.clone())
                    .await["Quota"]
                    .clone();
                assert_eq!(
                    &single, listed,
                    "case {case}: the single default read returns the record the listing \
                     carries, got {single}"
                );
                let applied = caller.ok("GetServiceQuota", pair).await["Quota"].clone();
                assert_eq!(
                    (
                        applied["QuotaName"].clone(),
                        applied["Value"].clone(),
                        applied["Description"].clone(),
                    ),
                    (
                        json!(row.quota_name),
                        json!(row.value),
                        listed["Description"].clone(),
                    ),
                    "case {case}: the applied read resolves the same quota at its default, got \
                     {applied}"
                );
            }
        }
    }
}

/// RULE, for a code whose quota a source NAMES but whose own limit it does not: the row still
/// answers that quota — the code resolves, carries the name the source states and publishes a
/// limit and a sentence within their modelled bounds — because a code that resolves to nothing
/// makes a quota the service publishes look nonexistent. The limit and the wording such a row
/// carries are this catalog's own choice of its class's, so nothing is asserted about their
/// content.
#[tokio::test]
async fn a_code_whose_limit_no_source_states_still_answers_its_own_quota() {
    let engine = emulator();
    let caller = client(&engine, "us-east-1");

    // The REFERENCE DOCUMENTS one chat agent may carry: the recorded listing names the plane
    // under this code and states no figure of its own for it.
    let (service_code, quota_code) = ("quicksight", "L-226BD4AC");
    let quota_name = "Maximum number of reference documents per chat agent";
    let catalog = default_quotas_by_code(&caller, service_code).await;
    let served = catalog.get(quota_code).unwrap_or_else(|| {
        panic!(
            "case {service_code}/{quota_code}: a code this service publishes resolves to a row, \
             got none among {:?}",
            catalog.keys().collect::<Vec<_>>()
        )
    });
    assert_eq!(
        (
            served["QuotaName"].clone(),
            served["Unit"].clone(),
            served["GlobalQuota"].clone(),
        ),
        (json!(quota_name), json!("None"), json!(false)),
        "case {service_code}/{quota_code}: expected the members the source states, got {served}"
    );
    let sentence = served["Description"].as_str().unwrap_or_default();
    let value = served["Value"].as_f64().unwrap_or(-1.0);
    assert!(
        (1..=DESCRIPTION_MAX_LENGTH).contains(&sentence.chars().count())
            && value > 0.0
            && value <= VALUE_MAX,
        "case {service_code}/{quota_code}: a row whose own figure no source states still \
         publishes it within its modelled bounds, got {served}"
    );
}

/// RULE, over the WHOLE of each of these three catalogs rather than the pinned rows: a code
/// publishes ONE quota and a quota is published under ONE code, so no two rows of a catalog
/// share a name and every row carries a non-empty sentence within the modelled bound — a
/// catalog a client indexes by code or by name resolves either way.
#[tokio::test]
async fn a_catalog_publishes_one_row_per_quota() {
    let engine = emulator();
    let caller = client(&engine, "ap-southeast-2");

    for service_code in SERVICE_CODES {
        let catalog = default_quotas_by_code(&caller, service_code).await;
        let mut names: std::collections::BTreeMap<String, String> =
            std::collections::BTreeMap::new();
        for (code, row) in &catalog {
            let case = format!("{service_code}/{code}");
            let name = row["QuotaName"].as_str().unwrap_or_default().to_string();
            assert!(
                !name.is_empty(),
                "case {case}: every published row names its quota, got {row}"
            );
            if let Some(first) = names.insert(name.clone(), code.clone()) {
                panic!(
                    "case {case}: a quota is published under one code, got {name:?} under \
                     {first} as well"
                );
            }
            let sentence = row["Description"].as_str().unwrap_or_default();
            assert!(
                (1..=DESCRIPTION_MAX_LENGTH).contains(&sentence.chars().count()),
                "case {case}: every published row carries a sentence within the modelled bound, \
                 got {sentence:?}"
            );
        }
    }
}
