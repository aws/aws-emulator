// SPDX-License-Identifier: CC0-1.0

//! The default-quota rows of `acm`, `acm-pca`, `aco-automation` and `agent-registry` that
//! those catalogs publish for the operations their recorded listings name, over the wire.
//!
//! THE RULE: for a `ServiceCode`, `ListAWSDefaultServiceQuotas` reports ONE row per quota
//! the service publishes, and the row served under a `QuotaCode` carries that quota's own
//! published `QuotaName`, `Value`, `Unit`, `Adjustable`, `GlobalQuota`, `Period`,
//! `UsageMetric` and `Description`. A quota the service publishes that answers no code at
//! all makes a limit a client reads by `QuotaCode` look nonexistent, which is the fault
//! these rows close: a service that publishes one row per API operation publishes a row for
//! EVERY operation its catalog names, not only for some of them.
//!
//! The rows below span what the rule generalises over rather than one recorded response:
//! four service codes and four wordings of the per-operation rate class (`Rate of <api> API
//! requests`, `Rate of <api> requests`, `Throttle rate limit for <api>`, `<api> requests per
//! second`); `None` beside `Count/Second` units; rate rows published over a one-second
//! window beside a seven-figure COUNT published over no window at all; rows metered by their
//! own `AWS/Usage` call count beside rows metered by nothing; adjustable rows beside hard
//! limits; limits from 5 to 1 000 000; and a row whose own published sentence no source
//! available here states, which carries a wording of its class and pins nothing about its
//! text beyond the modelled bound.
//!
//! SOURCE for every expectation: AWS's published Service Quotas data for each of the four
//! service codes (what `aws service-quotas list-aws-default-service-quotas --service-code
//! <code>` reports) and the recorded `ListAWSDefaultServiceQuotas` response of that code for
//! which `QuotaCode` publishes which quota and for the name, limit, unit, adjustability,
//! window, metric and text it states — which is where `src/state/quota_rows/<code>.rs` takes
//! each row from. `smithy_query(query="shape", shape="ServiceQuota")` for the modelled
//! members and for the `@length 0..350` bound asserted on every served sentence.
//!
//! The harness (`client`, `emulator`, `default_quotas_by_code`, `codes_publishing`,
//! `published_row`, `pinned_sentence`, `served_facts`, `call_count`) is the one
//! `quota_workflow.rs` owns, so this suite keeps no second copy of it, and the wording of
//! each catalog's rate CLASS over its whole row set is pinned where that rule lives
//! (`published_row_class_wording.rs`) rather than a second time here.

use serde_json::json;

use crate::quota_workflow::{
    call_count, client, codes_publishing, default_quotas_by_code, emulator, pinned_sentence,
    published_row, served_facts, PublishedRow, ACM_USAGE_SERVICE, AGENT_REGISTRY_USAGE_SERVICE,
    DESCRIPTION_MAX_LENGTH,
};

/// The four catalogs this suite reads.
const SERVICE_CODES: &[&str] = &["acm", "acm-pca", "aco-automation", "agent-registry"];

/// The rows this suite pins: the quota each of these codes publishes.
fn rows() -> Vec<PublishedRow> {
    vec![
        // acm — the three rates of an ACME endpoint's EXTERNAL ACCOUNT BINDING operations,
        // each published over the one-second window its rate is measured on and metered by
        // its own call count, with the sentence this service words its per-API rate class
        // with.
        published_row(
            "acm",
            "L-2F0B3882",
            "Rate of GetAcmeExternalAccountBindingCredentials API requests",
            50.0,
        )
        .describe(
            "The maximum number of GetAcmeExternalAccountBindingCredentials API requests per \
             second.",
        )
        .period(1, "SECOND")
        .metered(call_count(
            ACM_USAGE_SERVICE,
            "GetAcmeExternalAccountBindingCredentials",
        )),
        published_row(
            "acm",
            "L-A25FF1B0",
            "Rate of DeleteAcmeExternalAccountBinding API requests",
            50.0,
        )
        .describe(
            "The maximum number of DeleteAcmeExternalAccountBinding API requests per second.",
        )
        .period(1, "SECOND")
        .metered(call_count(
            ACM_USAGE_SERVICE,
            "DeleteAcmeExternalAccountBinding",
        )),
        published_row(
            "acm",
            "L-C71B9553",
            "Rate of RevokeAcmeExternalAccountBinding API requests",
            50.0,
        )
        .describe(
            "The maximum number of RevokeAcmeExternalAccountBinding API requests per second.",
        )
        .period(1, "SECOND")
        .metered(call_count(
            ACM_USAGE_SERVICE,
            "RevokeAcmeExternalAccountBinding",
        )),
        // acm-pca — two rows of this service's own rate class, worded as requests performed
        // in an account in a Region each second, published as hard limits over the same
        // window and metered by nothing: the AUTHORITY read and the TAG removal.
        published_row(
            "acm-pca",
            "L-46ADAC63",
            "Rate of DescribeCertificateAuthority requests",
            20.0,
        )
        .fixed()
        .describe(
            "The maximum number of DescribeCertificateAuthority requests that can be performed \
             in an account in the current Region each second.",
        )
        .period(1, "SECOND"),
        published_row(
            "acm-pca",
            "L-0CD1C07A",
            "Rate of UntagCertificateAuthority requests",
            10.0,
        )
        .fixed()
        .describe(
            "The maximum number of UntagCertificateAuthority requests that can be performed in \
             an account in the current Region each second.",
        )
        .period(1, "SECOND"),
        // The private certificates one CA with COMPLETE CRLs enabled may issue: a count
        // rather than a rate, so no window and no usage series, and a row whose own published
        // sentence no source available here states — so it carries a wording of its own
        // class, a choice of this catalog rather than a published fact, and this suite pins
        // nothing about its text beyond the modelled bound.
        published_row(
            "acm-pca",
            "L-F99AB81B",
            "Number of private certificates for each CA using complete CRLs",
            1_000_000.0,
        )
        .fixed(),
        // aco-automation — four rows of this service's THROTTLE class, published as hard
        // limits over the one-second window with the sentence that class is worded with and
        // no usage series: the event rollback, the rule read, the account listing and the
        // account disassociation.
        published_row(
            "aco-automation",
            "L-2539D2A5",
            "Throttle rate limit for RollbackAutomationEvent",
            5.0,
        )
        .fixed()
        .describe(
            "Maximum number of RollbackAutomationEvent requests you can make per second per \
             account in the current region.",
        )
        .period(1, "SECOND"),
        published_row(
            "aco-automation",
            "L-841F2BE0",
            "Throttle rate limit for GetAutomationRule",
            5.0,
        )
        .fixed()
        .describe(
            "Maximum number of GetAutomationRule requests you can make per second per account \
             in the current region.",
        )
        .period(1, "SECOND"),
        published_row(
            "aco-automation",
            "L-20D1A064",
            "Throttle rate limit for ListAccounts",
            5.0,
        )
        .fixed()
        .describe(
            "Maximum number of ListAccounts requests you can make per second per account in the \
             current region.",
        )
        .period(1, "SECOND"),
        published_row(
            "aco-automation",
            "L-C54D2F14",
            "Throttle rate limit for DisassociateAccounts",
            5.0,
        )
        .fixed()
        .describe(
            "Maximum number of DisassociateAccounts requests you can make per second per \
             account in the current region.",
        )
        .period(1, "SECOND"),
        // agent-registry — three rows of this registry's per-API rate class, counted in
        // `Count/Second` over the one-second window, metered by their own call count and
        // described with the sentence naming the account and the Region the rate is counted
        // on: the record read, the approval submission and the registry creation.
        published_row(
            "agent-registry",
            "L-67DB47D8",
            "GetRegistryRecord requests per second",
            10.0,
        )
        .fixed()
        .unit("Count/Second")
        .describe(
            "The maximum number of GetRegistryRecord API requests per second per account per \
             Region",
        )
        .period(1, "SECOND")
        .metered(call_count(AGENT_REGISTRY_USAGE_SERVICE, "GetRegistryRecord")),
        published_row(
            "agent-registry",
            "L-6E19E834",
            "SubmitRegistryRecordForApproval requests per second",
            10.0,
        )
        .fixed()
        .unit("Count/Second")
        .describe(
            "The maximum number of SubmitRegistryRecordForApproval API requests per second per \
             account per Region",
        )
        .period(1, "SECOND")
        .metered(call_count(
            AGENT_REGISTRY_USAGE_SERVICE,
            "SubmitRegistryRecordForApproval",
        )),
        published_row(
            "agent-registry",
            "L-81AC7820",
            "CreateRegistry requests per second",
            5.0,
        )
        .fixed()
        .unit("Count/Second")
        .describe(
            "The maximum number of CreateRegistry API requests per second per account per Region",
        )
        .period(1, "SECOND")
        .metered(call_count(AGENT_REGISTRY_USAGE_SERVICE, "CreateRegistry")),
    ]
}

/// RULE: a quota one of these services publishes answers its OWN code, carrying that
/// quota's published facts and text — through the listing and through the single default
/// read alike — and it is published under that one code only.
#[tokio::test]
async fn every_published_operation_of_these_catalogs_answers_its_own_code() {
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
                    Some(sentence) => {
                        assert_eq!(
                            listed["Description"],
                            json!(sentence),
                            "case {case}: expected the text published under this code \
                             {sentence:?}, got {listed}"
                        );
                        assert!(
                            sentence.chars().count() <= DESCRIPTION_MAX_LENGTH,
                            "case {case}: a published text fits the modelled bound, got {} \
                             characters",
                            sentence.chars().count()
                        );
                    }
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

/// RULE: a code read out of the default catalog is the key the value in force resolves
/// under, and `Adjustable` governs whether an increase may be asked for it at all — the
/// client-visible consequence of the member.
#[tokio::test]
async fn the_applied_read_and_an_increase_follow_the_published_row() {
    let engine = emulator();
    let caller = client(&engine, "ap-northeast-1");

    for row in rows() {
        let case = format!("{}/{}", row.service_code, row.quota_code);
        let pair = json!({"ServiceCode": row.service_code, "QuotaCode": row.quota_code});

        let applied = caller.ok("GetServiceQuota", pair).await["Quota"].clone();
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

/// RULE for the third option a sentence has: a row whose own published text no source states
/// carries the sentence of its own CLASS as the service words that class — never a wording
/// chosen for that one row — so the two rows of `acm-pca`'s per-CA private-certificate plane
/// open on the one phrase that plane is counted by, and the one counted for a CA with
/// complete CRLs enabled closes on the clause this service publishes for that configuration
/// (the sourced text of `L-DFF54388`, the revoked-certificate plane of such a CA).
#[tokio::test]
async fn an_unsourced_sentence_is_the_class_form_the_service_words_it_in() {
    let engine = emulator();
    let caller = client(&engine, "us-east-1");
    let catalog = default_quotas_by_code(&caller, "acm-pca").await;

    // The phrase both rows of the plane are counted by, read off the sourced sibling's own
    // name rather than written out: a plane counted on each CA.
    let plane = "private certificates that can be issued by each CA";
    let complete_crl_clause =
        "This quota applies only to certificates issued when the CA had complete CRLs enabled.";
    for code in ["L-5D3ECC67", "L-F99AB81B"] {
        let quota = catalog
            .get(code)
            .unwrap_or_else(|| panic!("case acm-pca/{code}: expected the row of this code"));
        let sentence = quota["Description"].as_str().unwrap_or_default();
        assert!(
            sentence.starts_with(&format!("The maximum number of {plane}.")),
            "case acm-pca/{code}: a row of this plane opens on the class's phrase, got {quota}"
        );
        assert!(
            (1..=DESCRIPTION_MAX_LENGTH).contains(&sentence.chars().count()),
            "case acm-pca/{code}: a published sentence fits the modelled bound, got {} \
             characters",
            sentence.chars().count()
        );
    }
    let complete_crls = catalog["L-F99AB81B"]["Description"]
        .as_str()
        .unwrap_or_default();
    assert!(
        complete_crls.ends_with(complete_crl_clause),
        "case acm-pca/L-F99AB81B: the complete-CRL plane closes on the clause this service \
         publishes for that CA configuration, got {complete_crls:?}"
    );
    let revoked = catalog["L-DFF54388"]["Description"]
        .as_str()
        .unwrap_or_default();
    assert!(
        revoked.ends_with(complete_crl_clause),
        "case acm-pca/L-DFF54388: the clause above is the one this service publishes for that \
         configuration, got {revoked:?}"
    );
}

/// RULE over the WHOLE catalog of each of these services rather than the pinned rows: every
/// row the catalog publishes is reachable UNDER ITS OWN CODE — the single default read
/// returns the record the listing carries, the applied read resolves the same quota at the
/// same default, the ARN names that code, and no two rows of one catalog publish the same
/// quota — so a code a client reads out of the listing is a usable key rather than a label.
#[tokio::test]
async fn every_row_of_these_catalogs_is_reachable_under_its_own_code() {
    let engine = emulator();
    let region = "eu-west-1";
    let caller = client(&engine, region);

    for service_code in SERVICE_CODES {
        let catalog = default_quotas_by_code(&caller, service_code).await;
        let mut names: Vec<&str> = Vec::new();
        for (code, quota) in &catalog {
            let case = format!("{service_code}/{code}");
            assert_eq!(
                quota["QuotaArn"],
                json!(format!(
                    "arn:aws:servicequotas:{region}::{service_code}/{code}"
                )),
                "case {case}: a row's ARN names the Region, the service code and its own quota \
                 code, got {quota}"
            );

            let pair = json!({"ServiceCode": service_code, "QuotaCode": code});
            let single = caller
                .ok("GetAWSDefaultServiceQuota", pair.clone())
                .await["Quota"]
                .clone();
            assert_eq!(
                &single, quota,
                "case {case}: the single default read returns the record the listing carries, \
                 got {single}"
            );

            let applied = caller.ok("GetServiceQuota", pair).await["Quota"].clone();
            assert_eq!(
                (
                    applied["QuotaCode"].clone(),
                    applied["QuotaName"].clone(),
                    applied["Value"].clone()
                ),
                (
                    quota["QuotaCode"].clone(),
                    quota["QuotaName"].clone(),
                    quota["Value"].clone()
                ),
                "case {case}: the applied read resolves the same quota at its published default, \
                 got {applied}"
            );
            names.push(quota["QuotaName"].as_str().unwrap_or_default());
        }

        let published = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(
            names.len(),
            published,
            "case {service_code}: a quota is published under one code only, got {published} rows \
             naming {} quotas",
            names.len()
        );
        assert!(
            published >= 10,
            "case {service_code}: expected the whole published catalog of this service, got \
             {published} rows"
        );
    }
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
    let mut names: Vec<&str> = table.iter().map(|row| row.quota_name).collect();
    names.sort_unstable();
    names.dedup();

    assert_eq!(
        services.len(),
        SERVICE_CODES.len(),
        "expected a pinned row from each covered catalog, got {services:?}"
    );
    assert_eq!(
        names.len(),
        table.len(),
        "expected each pinned row to name its own quota, got {names:?}"
    );
    assert!(
        units.len() == 2
            && table.iter().any(|row| row.adjustable)
            && table.iter().any(|row| !row.adjustable)
            && table.iter().any(|row| row.period == Some((1, "SECOND")))
            && table.iter().any(|row| row.period.is_none())
            && table.iter().any(|row| row.metric.is_some())
            && table.iter().any(|row| row.metric.is_none())
            && table.iter().any(|row| pinned_sentence(row).is_some())
            && table.iter().any(|row| pinned_sentence(row).is_none())
            && table.iter().any(|row| row.value <= 5.0)
            && table.iter().any(|row| row.value >= 1_000_000.0),
        "expected the table to span the published row classes, got {} units over {} rows",
        units.len(),
        table.len()
    );
}
