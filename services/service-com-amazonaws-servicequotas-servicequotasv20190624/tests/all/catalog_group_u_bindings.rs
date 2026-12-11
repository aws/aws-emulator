// SPDX-License-Identifier: CC0-1.0

//! The default-quota rows of `acm`, `acm-pca`, `aco-automation`, `agent-registry` and
//! `amplify` whose published facts the recorded listings of those `ServiceCode`s state,
//! over the wire.
//!
//! THE RULE: for a `ServiceCode`, `ListAWSDefaultServiceQuotas` reports one row per quota
//! the service publishes, and the row served under a `QuotaCode` carries that quota's own
//! published `QuotaName`, `Value`, `Unit`, `Adjustable`, `GlobalQuota`, `Period`,
//! `UsageMetric` and `Description` — the `Description` AWS's COMPLETE text for that quota,
//! every sentence of it and every word cased as AWS cases it, never a leading-sentence
//! excerpt, a re-wording or an absent member. A service that publishes a sentence for every
//! row of its catalog therefore serves one on every row, and a class of rows (a per-API
//! rate, a size, a plane counted on its parent) carries ONE text form around each row's own
//! subject.
//!
//! The rows below span what the rule generalises over rather than one recorded response:
//! five service codes; per-API rate rows published over a one-second window and metered by
//! their own `AWS/Usage` call count, beside counts and sizes published over no window;
//! `None`, `Count/Second` and `Gigabytes` units; adjustable rows beside hard limits; limits
//! from 5 to 100,000,000; one-sentence texts beside two-sentence ones; a text whose
//! qualifier is cased one way in the row's name and another in its sentence; and two rows
//! whose own sentence no source available here states, which carry a wording of their class
//! and pin nothing about its text.
//!
//! SOURCE for every expectation: AWS's published Service Quotas data for each of the five
//! service codes (what `aws service-quotas list-aws-default-service-quotas --service-code
//! <code>` reports) and the recorded `ListAWSDefaultServiceQuotas` response of that code for
//! which `QuotaCode` publishes which quota and for the name, limit, unit, adjustability,
//! window, metric and text it states — which is where `src/state/quota_rows/<code>.rs` takes
//! each row from. `smithy_query(query="shape", shape="ServiceQuota")` for the modelled
//! members and for the `@length 0..350` bound asserted on every served sentence.
//!
//! The harness (`client`, `emulator`, `default_quotas_by_code`, `codes_publishing`,
//! `published_row`, `served_facts`, `call_count`) is the one `quota_workflow.rs` owns.

use serde_json::json;

use crate::quota_workflow::{
    call_count, capitalised, client, codes_publishing, default_quotas_by_code, emulator,
    pinned_sentence, published_row, served_facts, PublishedRow, ACM_USAGE_SERVICE,
    AGENT_REGISTRY_USAGE_SERVICE, DESCRIPTION_MAX_LENGTH,
};

/// The rows this suite pins: the quota each of these codes publishes.
fn rows() -> Vec<PublishedRow> {
    vec![
        // acm — the ACCOUNT-reading rate of the service's per-API rate class, published
        // over the window the rate is measured on and metered by its own call count.
        published_row(
            "acm",
            "L-12943EEB",
            "Rate of DescribeAcmeAccount API requests",
            50.0,
        )
        .describe("The maximum number of DescribeAcmeAccount API requests per second.")
        .period(1, "SECOND")
        .metered(call_count(ACM_USAGE_SERVICE, "DescribeAcmeAccount")),
        // The two rows of the same class served by an ACME endpoint for a CERTIFICATE
        // AUTHORITY: the row's NAME states the CA kind in the case AWS publishes the name
        // in — lower case on the first, capitalised on the second — while the published
        // SENTENCE names that same kind capitalised on both.
        published_row(
            "acm",
            "L-67CE8F15",
            "Rate of ChangeAccountKey requests (public CA)",
            50.0,
        )
        .describe(
            "The maximum number of ChangeAccountKey requests per second to an ACME endpoint \
             (Public CA).",
        )
        .period(1, "SECOND")
        .metered(call_count(ACM_USAGE_SERVICE, "ChangeAccountKey")),
        published_row(
            "acm",
            "L-4C8B8B5F",
            "Rate of RevokeCertificate requests (Public CA)",
            50.0,
        )
        .describe(
            "The maximum number of RevokeCertificate requests per second to an ACME endpoint \
             (Public CA).",
        )
        .period(1, "SECOND")
        .metered(call_count(ACM_USAGE_SERVICE, "RevokeCertificate")),
        // acm-pca — the two rows of this service's rate class below are published over the
        // same window with no usage series at all: the ADJUSTABLE certificate read, at the
        // limit the recording states for it, and a fixed sibling of the class.
        published_row(
            "acm-pca",
            "L-1725E639",
            "Rate of GetCertificate requests",
            75.0,
        )
        .describe(
            "The maximum number of GetCertificate requests that can be performed in an account \
             in the current Region each second.",
        )
        .period(1, "SECOND"),
        published_row(
            "acm-pca",
            "L-6C533034",
            "Rate of GetCertificateAuthorityCertificate requests",
            20.0,
        )
        .fixed()
        .describe(
            "The maximum number of GetCertificateAuthorityCertificate requests that can be \
             performed in an account in the current Region each second.",
        )
        .period(1, "SECOND"),
        // The private CAs an ACCOUNT may hold: a count rather than a rate, so no window —
        // with the sentence the recording states for the code.
        published_row(
            "acm-pca",
            "L-799883CD",
            "Number of private certificate authorities",
            200.0,
        )
        .describe(
            "The maximum number of private certificate authorities (CAs) that can be created in \
             an account in the current Region.",
        ),
        // The private certificates ONE CA may issue, and the same plane counted for a CA
        // with COMPLETE CRLs enabled: two nine- and seven-figure counts whose names, limits
        // and adjustability the recording states while stating neither row's own sentence —
        // so each carries a wording of its own class, a choice of this catalog rather than a
        // published fact, and this suite pins nothing about their text.
        published_row(
            "acm-pca",
            "L-5D3ECC67",
            "Number of private certificates for each CA",
            100_000_000.0,
        )
        .fixed(),
        published_row(
            "acm-pca",
            "L-F99AB81B",
            "Number of private certificates for each CA using complete CRLs",
            1_000_000.0,
        )
        .fixed(),
        // aco-automation — the PREVIEW-reading throttle of this service's rate class, and
        // the one row of the catalog that is not a rate at all: the automation events one
        // account may have running at once, with the sentence naming the two statuses an
        // event in flight is in.
        published_row(
            "aco-automation",
            "L-9C9922D2",
            "Throttle rate limit for ListAutomationRulePreview",
            5.0,
        )
        .fixed()
        .describe(
            "Maximum number of ListAutomationRulePreview requests you can make per second per \
             account in the current region.",
        )
        .period(1, "SECOND"),
        published_row(
            "aco-automation",
            "L-E486B777",
            "Concurrently executing automation events per account",
            100.0,
        )
        .fixed()
        .describe(
            "Maximum number of automation events that can be InProgress or RollbackInProgress \
             status per account in the current region.",
        ),
        // agent-registry — the TAG-reading rate, counted in `Count/Second` over the
        // one-second window and metered by its own call count, with the class's sentence
        // naming the account and the Region the rate is counted on.
        published_row(
            "agent-registry",
            "L-8164FDE4",
            "ListTagsForResource requests per second",
            10.0,
        )
        .fixed()
        .unit("Count/Second")
        .describe(
            "The maximum number of ListTagsForResource API requests per second per account per \
             Region",
        )
        .period(1, "SECOND")
        .metered(call_count(
            AGENT_REGISTRY_USAGE_SERVICE,
            "ListTagsForResource",
        )),
        // amplify — the APP plane of the account and the hourly app-creation rate: the two
        // rows whose published text names the console the apps are created in, differing
        // only in the window each counts over.
        published_row("amplify", "L-1BED97F3", "Apps", 25.0).describe(
            "The maximum number of apps that you can create in AWS Amplify Console in this \
             account in the current Region.",
        ),
        published_row("amplify", "L-2FC3A2FA", "Maximum app creations per hour", 25.0)
            .fixed()
            .describe(
                "The maximum number of apps that you can create in AWS Amplify Console per hour \
                 in this account in the current Region.",
            ),
        // The jobs one account may run at once: the counted-plane class's text around the
        // row's own name read as the phrase it counts.
        published_row("amplify", "L-2A8ABB91", "Concurrent jobs", 5.0).describe(
            "The maximum number of concurrent jobs that you can create in this account in the \
             current Region.",
        ),
        // The SIZE class of the same catalog, in gigabytes and fixed: the app cache, the
        // environment cache and the build artifact, the last closing with the second
        // sentence AWS publishes after the size.
        published_row("amplify", "L-EC4C0FC7", "Cache artifact size", 5.0)
            .fixed()
            .unit("Gigabytes")
            .describe("The maximum size (in GB) of a cache artifact."),
        published_row("amplify", "L-A0FC4951", "Environment cache artifact size", 5.0)
            .fixed()
            .unit("Gigabytes")
            .describe("The maximum size (in GB) of the environment cache artifact."),
        published_row("amplify", "L-895E890C", "Build artifact size", 5.0)
            .fixed()
            .unit("Gigabytes")
            .describe(
                "The maximum size (in GB) of an app build artifact. A build artifact is deployed \
                 by AWS Amplify Console after a build.",
            ),
        // The request tokens ONE APP serves per second: a two-sentence text that states the
        // plane it counts and then what the tokens are spent on.
        published_row("amplify", "L-CE88B60E", "Request tokens per second", 20_000.0).describe(
            "The maximum number of request tokens per second for an app. Amplify Hosting \
             allocates tokens to requests based on the amount of resources (processing time and \
             data transfer) that they consume.",
        ),
    ]
}

/// The five catalogs this suite reads.
const SERVICE_CODES: &[&str] = &["acm", "acm-pca", "aco-automation", "agent-registry", "amplify"];

/// RULE: a code a service publishes resolves to a row carrying THAT quota's published
/// facts and AWS's complete text for it, through the listing and through the single
/// default read alike, and the quota is published under that one code only.
#[tokio::test]
async fn a_published_code_reports_its_own_quotas_facts_and_whole_text() {
    let engine = emulator();

    // Two Regions, because the catalog is published per Region while the facts pinned here
    // are the service's rather than one Region's.
    for region in ["us-west-2", "eu-central-1"] {
        let caller = client(&engine, region);
        for service_code in SERVICE_CODES {
            let catalog = default_quotas_by_code(&caller, service_code).await;
            for row in rows().iter().filter(|row| &row.service_code == service_code) {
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
                    "case {case} in ListAWSDefaultServiceQuotas: expected {wanted}, got {listed}"
                );
                assert_eq!(
                    listed["QuotaArn"],
                    json!(format!(
                        "arn:aws:servicequotas:{region}::{service_code}/{}",
                        row.quota_code
                    )),
                    "case {case}: an AWS-default quota's ARN names the Region, the service code \
                     and the quota code, got {listed}"
                );
                match pinned_sentence(row) {
                    Some(sentence) => assert_eq!(
                        listed["Description"],
                        json!(sentence),
                        "case {case}: expected AWS's complete published text {sentence:?}, got \
                         {listed}"
                    ),
                    // No source available here states this row's own text, so the row
                    // carries a wording of its own class — a choice of this catalog rather
                    // than a published fact — and only the modelled bound is asserted.
                    None => {
                        let served = listed["Description"].as_str().unwrap_or_default();
                        assert!(
                            (1..=DESCRIPTION_MAX_LENGTH).contains(&served.chars().count()),
                            "case {case}: a quota the service describes publishes a sentence \
                             within the modelled bound, got {listed}"
                        );
                    }
                }

                let carriers = codes_publishing(&catalog, row.quota_name);
                assert_eq!(
                    carriers,
                    vec![&row.quota_code.to_string()],
                    "case {case}: a quota is published under one code only, got {carriers:?}"
                );

                let single = caller
                    .ok(
                        "GetAWSDefaultServiceQuota",
                        json!({"ServiceCode": service_code, "QuotaCode": row.quota_code}),
                    )
                    .await["Quota"]
                    .clone();
                assert_eq!(
                    &single, listed,
                    "case {case}: the single default read returns the record the listing carries, \
                     got {single}"
                );
            }
        }
    }
}

/// RULE: a client that read a code out of the default catalog resolves the value in force
/// under the same key, and `Adjustable` governs whether an increase may be asked for it at
/// all — the client-visible consequence of the member.
#[tokio::test]
async fn the_applied_read_and_an_increase_follow_the_published_row() {
    let engine = emulator();
    let caller = client(&engine, "ap-northeast-1");

    for row in rows() {
        let case = format!("{}/{}", row.service_code, row.quota_code);
        let pair = json!({"ServiceCode": row.service_code, "QuotaCode": row.quota_code});

        let applied = caller.ok("GetServiceQuota", pair.clone()).await["Quota"].clone();
        assert_eq!(
            (
                applied["QuotaCode"].clone(),
                applied["QuotaName"].clone(),
                applied["Value"].clone()
            ),
            (
                json!(row.quota_code),
                json!(row.quota_name),
                json!(row.value)
            ),
            "case {case}: the applied read resolves the same quota at its published default, got \
             {applied}"
        );

        let increase = json!({
            "ServiceCode": row.service_code,
            "QuotaCode": row.quota_code,
            // Above the published default, so the only refusal under test is the
            // adjustability one.
            "DesiredValue": row.value * 2.0,
        });
        if row.adjustable {
            let recorded = caller.ok("RequestServiceQuotaIncrease", increase).await
                ["RequestedQuota"]
                .clone();
            assert_eq!(
                (
                    recorded["QuotaCode"].clone(),
                    recorded["DesiredValue"].clone()
                ),
                (json!(row.quota_code), json!(row.value * 2.0)),
                "case {case}: an adjustable quota records the increase for its own code, got \
                 {recorded}"
            );
        } else {
            let (status, error) = caller.refused("RequestServiceQuotaIncrease", increase).await;
            assert_eq!(
                (status, error.as_str()),
                (400, "IllegalArgumentException"),
                "case {case}: a quota published as a hard limit refuses an increase"
            );
        }
    }
}

/// RULE, over the WHOLE catalog rather than the pinned rows: AWS Amplify publishes a
/// description for every quota of its catalog, so every row of it serves one, within the
/// modelled length.
#[tokio::test]
async fn every_amplify_row_publishes_a_description() {
    let engine = emulator();
    let caller = client(&engine, "us-east-1");

    let catalog = default_quotas_by_code(&caller, "amplify").await;
    assert!(
        catalog.len() >= 12,
        "case amplify: expected the whole published catalog, got {} rows",
        catalog.len()
    );
    for (code, quota) in &catalog {
        let sentence = quota["Description"].as_str().unwrap_or_else(|| {
            panic!("case amplify/{code}: every row of this catalog publishes a text, got {quota}")
        });
        assert!(
            !sentence.is_empty() && sentence.len() <= DESCRIPTION_MAX_LENGTH,
            "case amplify/{code}: a published text is non-empty and within the modelled length, \
             got {sentence:?}"
        );
    }
}

/// RULE, over a CLASS rather than one row: a class of rows carries one text form around
/// each row's own subject — Amplify's size rows all state the gigabytes of the artifact
/// they size, and ACM's ACME-endpoint rate rows all name the certificate authority
/// CAPITALISED whichever case the row's own name states it in.
#[tokio::test]
async fn a_class_of_rows_carries_one_text_form() {
    let engine = emulator();
    let caller = client(&engine, "eu-west-1");

    let mut sizes = 0_usize;
    for (code, quota) in &default_quotas_by_code(&caller, "amplify").await {
        if quota["Unit"] != json!("Gigabytes") {
            continue;
        }
        let sentence = quota["Description"].as_str().unwrap_or_default();
        assert!(
            sentence.starts_with("The maximum size (in GB) of ") && sentence.ends_with('.'),
            "case amplify/{code}: a size row states the gigabytes of what it sizes, got {quota}"
        );
        sizes += 1;
    }
    assert!(
        sizes >= 4,
        "case amplify: expected every size row of the class, got {sizes}"
    );

    let mut authority_rates = 0_usize;
    for (code, quota) in &default_quotas_by_code(&caller, "acm").await {
        let name = quota["QuotaName"].as_str().unwrap_or_default();
        let Some(qualifier) = name
            .split_once(" requests (")
            .and_then(|(_, tail)| tail.strip_suffix(')'))
        else {
            continue;
        };
        let capitalised_authority = capitalised(qualifier);
        let sentence = quota["Description"].as_str().unwrap_or_default();
        assert!(
            sentence.ends_with(&format!(
                "to an ACME endpoint ({capitalised_authority})."
            )),
            "case acm/{code}: an ACME-endpoint rate names its certificate authority \
             {capitalised_authority:?}, got {quota}"
        );
        authority_rates += 1;
    }
    assert!(
        authority_rates >= 2,
        "case acm: expected every ACME-endpoint rate row of the class, got {authority_rates}"
    );
}

/// The pinned table spans the classes the rule generalises over, so a row cannot quietly
/// drop out of it.
#[test]
fn the_pinned_table_spans_the_class() {
    let table = rows();
    let mut services: Vec<&str> = table.iter().map(|row| row.service_code).collect();
    services.sort_unstable();
    services.dedup();
    let mut units: Vec<&str> = table.iter().map(|row| row.unit).collect();
    units.sort_unstable();
    units.dedup();

    assert_eq!(
        services.len(),
        SERVICE_CODES.len(),
        "expected a pinned row from each covered catalog, got {services:?}"
    );
    assert!(
        units.len() >= 3
            && table.iter().any(|row| row.adjustable)
            && table.iter().any(|row| !row.adjustable)
            && table
                .iter()
                .any(|row| pinned_sentence(row).is_some_and(|text| text.contains(". ")))
            && table.iter().any(|row| pinned_sentence(row).is_none())
            && table.iter().any(|row| row.period == Some((1, "SECOND")))
            && table.iter().any(|row| row.period.is_none())
            && table.iter().any(|row| row.metric.is_some())
            && table.iter().any(|row| row.metric.is_none())
            && table.iter().any(|row| row.value <= 5.0)
            && table.iter().any(|row| row.value >= 1_000_000.0),
        "expected the table to span the published row classes, got {} units over {} rows",
        units.len(),
        table.len()
    );
}
