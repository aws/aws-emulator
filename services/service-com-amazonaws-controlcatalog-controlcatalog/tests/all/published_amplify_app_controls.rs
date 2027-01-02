// SPDX-License-Identifier: CC0-1.0

//! A control the catalog publishes over an AWS Config managed rule is resolvable BY that
//! rule.
//!
//! The rule under test: **the Control Catalog publishes one control per surface check it
//! governs with, under the identity the publication assigns that control, and a listing
//! narrowed to an implementation identifier answers with exactly the control published over
//! that check — never with an empty page**. `ListControls` "[r]eturns a paginated list of all
//! available controls in the Control Catalog library" and its `Filter` only "narrows the
//! results to controls with specific implementation types or identifiers", while
//! `MaxResults`/`NextToken` only page what is published; `ControlSummary$Arn`, `Name` and
//! `Description` are `@required`, `Aliases` carries "alternative identifiers for the control
//! … human-readable designators" and `CreateTime` "notes the time when the control was
//! released (start of its life)"
//! (`smithy_query(query="operation", operation="ListControls,GetControl",
//! model_path="services/service-com-amazonaws-controlcatalog-controlcatalog/smithy-model/com-amazonaws-controlcatalog-controlcatalog.json")`).
//! A client resolving a managed rule identifier to the control that governs it reads that
//! filtered page, so an empty page tells it the catalog publishes no such control.
//!
//! Two assertions, one general and one by record:
//!
//! * over the WHOLE served catalog — not a written list — every control an AWS Config
//!   managed rule implements is selected by a filter naming its own rule, selected by the
//!   implementation-type filter, and read back by `GetControl` under the ARN the page
//!   carried, with one record throughout;
//! * a table of the controls the catalog publishes over the AWS Amplify managed rules,
//!   each read through its rule filter at every page size and through the unfiltered
//!   library, pinning the published ARN, designators, text, behavior, severity, parameter
//!   requirement, governed resources and release instant. The rows differ in the rule they
//!   are published over, the designator the catalog publishes them under, the subject of
//!   the published paragraph and the instant the catalog dates their release at.
//!
//! The session, the signed POST, the ARN form, the page sizes and the paginated walk come
//! from the sibling `controlcatalog_published_asset_library` suite rather than a second copy
//! of them.

use std::collections::BTreeMap;

use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use crate::control_catalog::strings;
use crate::controlcatalog_published_asset_library::{
    catalog_arn, emulator, listed_by_arn, member, post_ok, PAGE_SIZES,
};

/// The AWS Config implementation type, as the catalog spells it.
const CONFIG_RULE: &str = "AWS::Config::ConfigRule";

/// One control the catalog publishes over an AWS Config managed rule.
///
/// Source: the Control Catalog's own published control list, as a recorded `ListControls`
/// response narrowed to the rule carries it — the ARN
/// `arn:{PARTITION}:controlcatalog:::control/{identifier}` the control is named by, the
/// designators it is published under, the display name and console description published for
/// it, its published behavior, severity and parameter requirement, the resource types it
/// governs and the instant it records as the control's release time.
struct PublishedControl {
    /// The managed rule identifier that implements it: what `Implementation.Identifier`
    /// reports and what an `Implementations.Identifiers` filter names.
    rule: &'static str,
    /// The opaque identifier the control's published ARN carries.
    identifier: &'static str,
    /// The designators the catalog publishes the control under (`Aliases`).
    designators: &'static [&'static str],
    name: &'static str,
    description: &'static str,
    severity: &'static str,
    parameter_requirement_summary: &'static str,
    governed_resources: &'static [&'static str],
    /// The instant the catalog publishes as the control's release time, in seconds since
    /// the Unix epoch.
    release_time: f64,
}

/// Every control the catalog publishes over an AWS Amplify managed rule.
const PUBLISHED_AMPLIFY_CONTROLS: &[PublishedControl] = &[
    PublishedControl {
        rule: "AMPLIFY_APP_DESCRIPTION",
        identifier: "pl1lpcd204c8np1bsci4l62w",
        designators: &["CONFIG.AMPLIFY.DT.1"],
        name: "Checks if AWS Amplify apps have a description",
        description: "Checks if AWS Amplify apps have a description. The rule is \
                      NON_COMPLIANT if configuration.Description does not exist or is an \
                      empty string.",
        severity: "LOW",
        parameter_requirement_summary: "NONE",
        governed_resources: &["AWS::Amplify::App"],
        release_time: 1_735_516_800.0,
    },
    PublishedControl {
        rule: "AMPLIFY_APP_BUILD_SPEC_CONFIGURED",
        identifier: "brk4o5s7o1kzh5lagir4189ov",
        designators: &["CONFIG.AMPLIFY.DT.8"],
        name: "Checks if AWS Amplify apps have a build specification configured",
        description: "Checks if AWS Amplify apps have a build specification configured. The \
                      rule is NON_COMPLIANT if configuration.BuildSpec does not exist.",
        severity: "LOW",
        parameter_requirement_summary: "NONE",
        governed_resources: &["AWS::Amplify::App"],
        release_time: 1_779_840_000.0,
    },
    PublishedControl {
        rule: "AMPLIFY_APP_BRANCH_AUTO_DELETION_ENABLED",
        identifier: "euxuvowxng7e4is06zzg6avbj",
        designators: &["CONFIG.AMPLIFY.DT.3"],
        name: "Checks if AWS Amplify apps automatically disconnect a branch in Amplify \
               Hosting when you delete a branch from your Git repository",
        description: "Checks if AWS Amplify apps automatically disconnect a branch in \
                      Amplify Hosting when you delete a branch from your Git repository. \
                      The rule is NON_COMPLIANT if configuration.EnableBranchAutoDeletion \
                      is false.",
        severity: "LOW",
        parameter_requirement_summary: "NONE",
        governed_resources: &["AWS::Amplify::App"],
        release_time: 1_735_516_800.0,
    },
];

/// The request body that narrows `ListControls` to one implementation identifier.
fn identifier_filter(rule: &str) -> String {
    format!(r#"{{"Filter":{{"Implementations":{{"Identifiers":["{rule}"]}}}}}}"#)
}

/// The request body that narrows `ListControls` to one implementation type.
fn type_filter(implementation_type: &str) -> String {
    format!(r#"{{"Filter":{{"Implementations":{{"Types":["{implementation_type}"]}}}}}}"#)
}

/// Walk `/list-controls` to its end and return every control it served, keyed by `Arn`.
async fn controls(
    router: &MultiServiceRouter,
    page_size: Option<u32>,
    body: &str,
    case: &str,
) -> BTreeMap<String, Value> {
    listed_by_arn(router, "/list-controls", "Controls", page_size, body, case).await
}

/// The whole-second instant a served control carries as its `CreateTime`.
fn create_time(case: &str, control: &Value) -> f64 {
    control
        .get("CreateTime")
        .and_then(Value::as_f64)
        .unwrap_or_else(|| panic!("case {case}: CreateTime must be a timestamp, got {control}"))
}

/// Every control an AWS Config managed rule implements is reachable by that rule, by the
/// implementation type, and by `GetControl` on the ARN the page carried — with one record
/// throughout.
///
/// Read over the whole served catalog rather than a written list, so a control added to the
/// published table without a resolvable identity, or one the rule filter cannot select,
/// fails here.
#[tokio::test]
async fn every_config_rule_control_is_resolvable_by_its_rule_and_by_get_control() {
    let router = emulator();
    let library = controls(&router, None, "{}", "library").await;
    assert!(
        !library.is_empty(),
        "case library: ListControls must publish the catalog's controls"
    );
    let by_type = controls(&router, None, &type_filter(CONFIG_RULE), "type filter").await;

    let mut checked = 0usize;
    for (arn, control) in &library {
        let case = format!("control {arn}");
        if control["Implementation"]["Type"].as_str() != Some(CONFIG_RULE) {
            continue;
        }
        let rule = member(control, &["Implementation", "Identifier"], &case);
        checked += 1;

        assert_eq!(
            by_type.get(arn),
            Some(control),
            "case {case}: the {CONFIG_RULE} filter must select the one record the library \
             publishes for this control"
        );

        let selected = controls(&router, None, &identifier_filter(rule), &case).await;
        // One managed rule can back more than one published control — the catalog
        // publishes a control per governance capability, not per rule — so the filter
        // selects every control over that rule and nothing else.
        let over_this_rule: Vec<&String> = library
            .iter()
            .filter(|(_, entry)| entry["Implementation"]["Identifier"].as_str() == Some(rule))
            .map(|(entry_arn, _)| entry_arn)
            .collect();
        assert_eq!(
            selected.keys().collect::<Vec<_>>(),
            over_this_rule,
            "case {case}: expected the controls the catalog publishes over {rule}, got {:?}",
            selected.keys()
        );
        assert_eq!(
            selected.get(arn),
            Some(control),
            "case {case}: the filtered and the unfiltered listing must report one record"
        );

        let read_back = post_ok(
            &router,
            "/get-control",
            &format!(r#"{{"ControlArn":"{arn}"}}"#),
            &case,
        )
        .await;
        for path in ["Arn", "Name", "Description", "Severity", "CreateTime"] {
            assert_eq!(
                read_back[path], control[path],
                "case {case}: GetControl and ListControls must report one {path}"
            );
        }
    }

    assert!(
        checked > 0,
        "case library: the catalog must publish controls an AWS Config managed rule \
         implements for the rule to be tested"
    );
}

/// Every control the catalog publishes over an AWS Amplify managed rule is served under the
/// catalog's own identity for it, through the filter that names its rule at every page size
/// and through the unfiltered library.
#[tokio::test]
async fn the_published_amplify_controls_are_served_under_their_published_identity() {
    let router = emulator();

    for page_size in PAGE_SIZES {
        let case = format!("library maxResults={page_size:?}");
        let library = controls(&router, page_size, "{}", &case).await;

        for row in PUBLISHED_AMPLIFY_CONTROLS {
            let arn = catalog_arn("control", row.identifier);
            let case = format!("{} maxResults={page_size:?}", row.rule);
            let selected = controls(&router, page_size, &identifier_filter(row.rule), &case).await;
            let control = selected.get(&arn).unwrap_or_else(|| {
                panic!(
                    "case {case}: expected the published control {arn}, got {:?}",
                    selected.keys()
                )
            });
            assert_eq!(
                selected.len(),
                1,
                "case {case}: expected the one control the catalog publishes over this \
                 rule, got {:?}",
                selected.keys()
            );

            assert_eq!(
                member(control, &["Implementation", "Identifier"], &case),
                row.rule,
                "case {case}: expected the implementing rule {}, got {:?}",
                row.rule,
                control["Implementation"]
            );
            assert_eq!(
                member(control, &["Implementation", "Type"], &case),
                CONFIG_RULE,
                "case {case}: expected the implementing surface {CONFIG_RULE}, got {:?}",
                control["Implementation"]
            );
            assert_eq!(
                strings(control, "Aliases"),
                row.designators,
                "case {case}: expected the published designators {:?}, got {:?}",
                row.designators,
                strings(control, "Aliases")
            );
            assert_eq!(
                member(control, &["Name"], &case),
                row.name,
                "case {case}: expected the published name {:?}, got {:?}",
                row.name,
                control["Name"]
            );
            assert_eq!(
                member(control, &["Description"], &case),
                row.description,
                "case {case}: expected the published description {:?}, got {:?}",
                row.description,
                control["Description"]
            );
            assert_eq!(
                member(control, &["Behavior"], &case),
                "DETECTIVE",
                "case {case}: expected the behavior the catalog publishes for a control \
                 over a Config managed rule, got {:?}",
                control["Behavior"]
            );
            assert_eq!(
                member(control, &["Severity"], &case),
                row.severity,
                "case {case}: expected the published severity {}, got {:?}",
                row.severity,
                control["Severity"]
            );
            assert_eq!(
                member(control, &["ParameterRequirementSummary"], &case),
                row.parameter_requirement_summary,
                "case {case}: expected ParameterRequirementSummary {}, got {:?}",
                row.parameter_requirement_summary,
                control["ParameterRequirementSummary"]
            );
            assert_eq!(
                strings(control, "GovernedResources"),
                row.governed_resources,
                "case {case}: expected the governed resource types {:?}, got {:?}",
                row.governed_resources,
                strings(control, "GovernedResources")
            );
            assert_eq!(
                strings(control, "GovernedProviders"),
                ["AWS"],
                "case {case}: expected the governing provider AWS, got {:?}",
                strings(control, "GovernedProviders")
            );
            assert_eq!(
                create_time(&case, control),
                row.release_time,
                "case {case}: expected the published release instant {}, got {:?}",
                row.release_time,
                control["CreateTime"]
            );

            assert_eq!(
                library.get(&arn),
                Some(control),
                "case {case}: the unfiltered library must publish the same record"
            );
        }
    }

    // The rows span what the rule generalises over, so nothing above is read off one
    // published control.
    let rules: Vec<&str> = PUBLISHED_AMPLIFY_CONTROLS.iter().map(|row| row.rule).collect();
    let instants: Vec<f64> = PUBLISHED_AMPLIFY_CONTROLS
        .iter()
        .map(|row| row.release_time)
        .collect();
    let distinct_instants: std::collections::BTreeSet<u64> =
        instants.iter().map(|instant| instant.to_bits()).collect();
    assert!(
        rules.len() >= 2 && distinct_instants.len() >= 2,
        "case table: the rows must span several published rules and release instants, saw \
         {rules:?} at {instants:?}"
    );
}
