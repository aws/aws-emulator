// SPDX-License-Identifier: CC0-1.0

//! The commercial software licenses `GetLicenseRecommendations` reports are the ones running
//! on the account's OWN Amazon EC2 instances, read from Amazon EC2's inventory and the
//! CloudWatch Application Insights application that watches each licensed workload.
//!
//! The rule, over a set of licensed instances a suite records rather than over one fixed
//! inventory: a license row exists for an Amazon EC2 instance the account RUNS in the Region
//! the request addressed that an Application Insights component names under a tier of the
//! licensed product — and for nothing else — and every member of its recommendation is
//! derived from those two records: the instance type and its cores, the operating system and
//! the license the instance's hour includes from the Amazon EC2 record, and the finding from
//! what the application reports about the workload.
//!
//! The rows differ along what the rule generalises over: whether Amazon EC2 holds the instance
//! at all, whether it is running, which Region it is in, which tier the component names, the
//! instance type (and so the cores a per-core license is charged on), the billing platform of
//! the AMI (and so the license edition and model), and whether the application is monitoring.
//! Nothing here is specific to the inventory the harness starts every emulator with: a license
//! is asserted for an instance THIS suite put in the stores that own it.

use serde_json::{json, Value};

use crate::harness::{
    call, emulator_with_engine, instance_arn, make_analysis_due, opt_in, record_licensed_instances,
    seed_cloudwatch_series, summary_of, summary_set, AGENT_MEMORY_METRIC, AGENT_NAMESPACE,
    EC2_NAMESPACE, INSTANCE_DIMENSION, LicensedInstanceSpec, PERCENT_UNIT, TIER_DEFAULT,
    TIER_SQL_SERVER, TIER_SQL_SERVER_ALWAYSON, BILLING_SQL_SERVER_ENTERPRISE,
    BILLING_SQL_SERVER_STANDARD, BILLING_SQL_SERVER_WEB, BILLING_WINDOWS,
};

/// The zone of ANOTHER Region, for an instance Amazon EC2 holds outside the Region these
/// requests address.
const OTHER_REGION_ZONE: &str = "eu-west-2a";

/// How long before now the utilization of an instance is published, so it falls inside every
/// look-back period a preference can put in force.
const PUBLISHED_AT_SECS_AGO: f64 = 3_600.0;

/// Read every license recommendation of the account, asserting the call was served.
async fn licenses(router: &smithy_server_runtime::MultiServiceRouter) -> Vec<Value> {
    let (status, body) = call(router, "GetLicenseRecommendations", json!({})).await;
    assert_eq!(
        status, 200,
        "the account's licenses must be served, got {status}: {body}"
    );
    body["licenseRecommendations"]
        .as_array()
        .unwrap_or_else(|| panic!("licenseRecommendations must be a list, got {body}"))
        .clone()
}

/// The recommendation reported for one instance, or `None` when none is.
fn reported_for<'a>(reported: &'a [Value], instance_id: &str) -> Option<&'a Value> {
    let arn = instance_arn(instance_id);
    reported
        .iter()
        .find(|recommendation| recommendation["resourceArn"].as_str() == Some(arn.as_str()))
}

/// A string member of a reported object, and the empty string for one it does not carry.
fn text(value: &Value, member: &str) -> String {
    value[member].as_str().unwrap_or_default().to_string()
}

/// A number member, and `0` for one the protocol omitted because it equals the member's
/// modelled default.
fn number(value: &Value, member: &str) -> f64 {
    value[member].as_f64().unwrap_or(0.0)
}

/// The license configuration a recommendation reports.
fn configuration(recommendation: &Value) -> &Value {
    &recommendation["currentLicenseConfiguration"]
}

/// WHICH instances hold a license the analysis reports: the account's own running instances of
/// this Region that an Application Insights component names under a tier of the licensed
/// product, and no others.
#[tokio::test]
async fn only_the_accounts_own_watched_instances_hold_a_reported_license() {
    let (router, engine) = emulator_with_engine();

    // Each row: the case, the licensed instance as the stores that own it hold it, and whether
    // a license recommendation is reported for it.
    let rows: Vec<(&str, LicensedInstanceSpec, bool)> = vec![
        (
            "a running instance a SQL Server component watches",
            LicensedInstanceSpec::new(
                "i-0c0ffee000000001",
                "m5.2xlarge",
                BILLING_SQL_SERVER_ENTERPRISE,
                "suite-watched",
            ),
            true,
        ),
        (
            "an instance whose component nothing has configured for monitoring",
            LicensedInstanceSpec::new(
                "i-0c0ffee000000002",
                "m5.2xlarge",
                BILLING_SQL_SERVER_ENTERPRISE,
                "suite-unmonitored",
            )
            .unmonitored(),
            true,
        ),
        (
            "a resource the application watches that Amazon EC2 does not hold",
            LicensedInstanceSpec::new(
                "i-0c0ffee000000003",
                "m5.2xlarge",
                BILLING_SQL_SERVER_ENTERPRISE,
                "suite-absent",
            )
            .absent_from_ec2(),
            false,
        ),
        (
            "an instance that is not running",
            LicensedInstanceSpec::new(
                "i-0c0ffee000000004",
                "m5.2xlarge",
                BILLING_SQL_SERVER_ENTERPRISE,
                "suite-stopped",
            )
            .stopped(),
            false,
        ),
        (
            "an instance of another Region",
            LicensedInstanceSpec::new(
                "i-0c0ffee000000005",
                "m5.2xlarge",
                BILLING_SQL_SERVER_ENTERPRISE,
                "suite-other-region",
            )
            .in_zone(OTHER_REGION_ZONE),
            false,
        ),
        (
            "an instance whose component names no licensed product",
            LicensedInstanceSpec::new(
                "i-0c0ffee000000006",
                "m5.2xlarge",
                BILLING_SQL_SERVER_ENTERPRISE,
                "suite-other-tier",
            )
            .in_tier(TIER_DEFAULT),
            false,
        ),
    ];
    let specs: Vec<LicensedInstanceSpec> =
        rows.iter().map(|(_, spec, _)| spec.clone()).collect();
    record_licensed_instances(&engine, &specs);
    opt_in(&router).await;
    make_analysis_due(&engine);

    let reported = licenses(&router).await;
    for (case, spec, expected) in &rows {
        let actual = reported_for(&reported, &spec.instance_id).is_some();
        assert_eq!(
            actual, *expected,
            "case {case:?}: expected a license recommendation to be reported: {expected}, got \
             {actual} for {}",
            spec.instance_id
        );
    }
}

/// The license CONFIGURATION a recommendation reports is the two records derived: the instance
/// type and the cores Amazon EC2 holds for the instance, the operating system its AMI's
/// billing platform names, and the license edition and model that platform says its hour
/// includes.
#[tokio::test]
async fn the_license_configuration_is_the_instances_own_record_derived() {
    let (router, engine) = emulator_with_engine();

    // Each row: the case, the instance as the stores hold it, and the cores, operating system,
    // license edition and license model its configuration reports. The cores are the ones the
    // Amazon EC2 instance-type catalog publishes for the type (its vCPUs over its threads per
    // core), so the rows span sizes; the editions are the SQL Server rows of Amazon's own
    // billing-code table, including the `Web` edition `LicenseEdition` does not name and the
    // plain Windows hour that includes no such license at all.
    let rows: Vec<(&str, LicensedInstanceSpec, f64, &str, &str, &str)> = vec![
        (
            "an Enterprise hour on one core",
            LicensedInstanceSpec::new(
                "i-0c0ffee100000001",
                "m5.large",
                BILLING_SQL_SERVER_ENTERPRISE,
                "suite-configuration",
            ),
            1.0,
            "Windows",
            "Enterprise",
            "LicenseIncluded",
        ),
        (
            "a Standard hour on a larger type",
            LicensedInstanceSpec::new(
                "i-0c0ffee100000002",
                "r5.4xlarge",
                BILLING_SQL_SERVER_STANDARD,
                "suite-configuration",
            ),
            8.0,
            "Windows",
            "Standard",
            "LicenseIncluded",
        ),
        (
            "an edition the API does not name",
            LicensedInstanceSpec::new(
                "i-0c0ffee100000003",
                "c5.2xlarge",
                BILLING_SQL_SERVER_WEB,
                "suite-configuration",
            ),
            4.0,
            "Windows",
            "NoLicenseEditionFound",
            "LicenseIncluded",
        ),
        (
            "an hour that includes no license of this product",
            LicensedInstanceSpec::new(
                "i-0c0ffee100000004",
                "m5.xlarge",
                BILLING_WINDOWS,
                "suite-configuration",
            ),
            2.0,
            "Windows",
            "NoLicenseEditionFound",
            "BringYourOwnLicense",
        ),
    ];
    let specs: Vec<LicensedInstanceSpec> =
        rows.iter().map(|(_, spec, ..)| spec.clone()).collect();
    record_licensed_instances(&engine, &specs);
    opt_in(&router).await;
    make_analysis_due(&engine);

    let reported = licenses(&router).await;
    for (case, spec, cores, operating_system, edition, model) in &rows {
        let recommendation = reported_for(&reported, &spec.instance_id)
            .unwrap_or_else(|| panic!("case {case:?}: no license for {}", spec.instance_id));
        let configuration = configuration(recommendation);
        assert_eq!(
            text(configuration, "instanceType"),
            spec.instance_type,
            "case {case:?}: the configuration names the instance type Amazon EC2 holds, got \
             {configuration}"
        );
        assert_eq!(
            number(configuration, "numberOfCores"),
            *cores,
            "case {case:?}: expected the {cores} cores the instance type publishes, got \
             {configuration}"
        );
        assert_eq!(
            text(configuration, "operatingSystem"),
            *operating_system,
            "case {case:?}: expected the operating system {operating_system:?}, got \
             {configuration}"
        );
        assert_eq!(
            text(configuration, "licenseEdition"),
            *edition,
            "case {case:?}: expected the edition {edition:?} the hour licenses, got \
             {configuration}"
        );
        assert_eq!(
            text(configuration, "licenseModel"),
            *model,
            "case {case:?}: expected the license model {model:?}, got {configuration}"
        );
        assert_eq!(
            text(configuration, "licenseName"),
            "SQLServer",
            "case {case:?}: the licensed product is the one the component's tier names, got \
             {configuration}"
        );
    }
}

/// The FINDING follows what the metric source reports: the license is classified against the
/// feature set the application observed in use, and a source that is not reporting classifies
/// the license `InsufficientMetrics` whatever its edition.
#[tokio::test]
async fn the_finding_follows_the_metric_source_and_the_observed_feature_set() {
    let (router, engine) = emulator_with_engine();

    // Each row: the case, the instance, and the finding, the reason code and the edition its
    // one recommendation option would move the license to (none where it has no option).
    let rows: Vec<(&str, LicensedInstanceSpec, &str, &str, Option<&str>)> = vec![
        (
            "an Enterprise license whose workload stays inside Standard",
            LicensedInstanceSpec::new(
                "i-0c0ffee200000001",
                "m5.2xlarge",
                BILLING_SQL_SERVER_ENTERPRISE,
                "suite-finding",
            ),
            "NotOptimized",
            "LicenseOverprovisioned",
            Some("Standard"),
        ),
        (
            "an Enterprise license whose availability-group features are in use",
            LicensedInstanceSpec::new(
                "i-0c0ffee200000002",
                "m5.2xlarge",
                BILLING_SQL_SERVER_ENTERPRISE,
                "suite-finding-alwayson",
            )
            .in_tier(TIER_SQL_SERVER_ALWAYSON),
            "Optimized",
            "Optimized",
            None,
        ),
        (
            "a Standard license running a plain database server",
            LicensedInstanceSpec::new(
                "i-0c0ffee200000003",
                "m5.2xlarge",
                BILLING_SQL_SERVER_STANDARD,
                "suite-finding-standard",
            )
            .in_tier(TIER_SQL_SERVER),
            "Optimized",
            "Optimized",
            None,
        ),
        (
            "an application nothing has configured for monitoring",
            LicensedInstanceSpec::new(
                "i-0c0ffee200000004",
                "m5.2xlarge",
                BILLING_SQL_SERVER_ENTERPRISE,
                "suite-finding-unmonitored",
            )
            .unmonitored(),
            "InsufficientMetrics",
            "InvalidCloudWatchApplicationInsightsSetup",
            None,
        ),
        (
            "an application answering with an issue of its own",
            LicensedInstanceSpec::new(
                "i-0c0ffee200000005",
                "m5.2xlarge",
                BILLING_SQL_SERVER_ENTERPRISE,
                "suite-finding-failing",
            )
            .with_remarks("The workload could not be read."),
            "InsufficientMetrics",
            "CloudWatchApplicationInsightsError",
            None,
        ),
    ];
    let specs: Vec<LicensedInstanceSpec> =
        rows.iter().map(|(_, spec, ..)| spec.clone()).collect();
    record_licensed_instances(&engine, &specs);
    opt_in(&router).await;
    make_analysis_due(&engine);

    let reported = licenses(&router).await;
    for (case, spec, finding, reason_code, recommended) in &rows {
        let recommendation = reported_for(&reported, &spec.instance_id)
            .unwrap_or_else(|| panic!("case {case:?}: no license for {}", spec.instance_id));
        assert_eq!(
            text(recommendation, "finding"),
            *finding,
            "case {case:?}: expected the finding {finding:?}, got {recommendation}"
        );
        let codes: Vec<String> = recommendation["findingReasonCodes"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|code| code.as_str().unwrap_or_default().to_string())
            .collect();
        assert_eq!(
            codes,
            vec![(*reason_code).to_string()],
            "case {case:?}: expected the reason code {reason_code:?}, got {recommendation}"
        );
        let options = recommendation["licenseRecommendationOptions"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let reported_option = options
            .first()
            .map(|option| text(option, "licenseEdition"))
            .filter(|edition| !edition.is_empty());
        assert_eq!(
            reported_option.as_deref(),
            *recommended,
            "case {case:?}: expected the option {recommended:?}, got {options:?}"
        );
        // A license the analysis would downgrade saves the difference between the two
        // editions' prices, and the saving is a share of what the license costs today.
        if recommended.is_some() {
            let opportunity = &options[0]["savingsOpportunity"];
            let percentage = number(opportunity, "savingsOpportunityPercentage");
            let value = number(&opportunity["estimatedMonthlySavings"], "value");
            assert!(
                value > 0.0 && (0.0..=100.0).contains(&percentage) && percentage > 0.0,
                "case {case:?}: a downgrade of a license AWS bills for saves money, got \
                 {opportunity}"
            );
        }
    }
}

/// The two Amazon EC2 surfaces of this service describe the SAME instances: an instance the
/// account runs that holds a license is reported by the license reader and by the instance
/// reader under one ARN, and the account's license summary counts exactly the licenses the
/// license reader reports.
#[tokio::test]
async fn a_licensed_instance_is_the_same_instance_the_ec2_reader_reports() {
    let (router, engine) = emulator_with_engine();

    let instance_id = "i-0c0ffee300000001";
    record_licensed_instances(
        &engine,
        &[LicensedInstanceSpec::new(
            instance_id,
            "m5.2xlarge",
            BILLING_SQL_SERVER_ENTERPRISE,
            "suite-cross-surface",
        )],
    );
    // The utilization Amazon EC2 publishes about the instance, which is what the instance
    // analysis sizes it against: the license analysis needs none of it, and the instance
    // analysis needs nothing the license analysis reads.
    let now = ::service_com_amazonaws_cloudwatch_graniteserviceversion20100801::state::now_secs();
    for (namespace, metric_name, values) in [
        (EC2_NAMESPACE, "CPUUtilization", [22.5, 12.0]),
        (AGENT_NAMESPACE, AGENT_MEMORY_METRIC, [31.0, 20.0]),
    ] {
        seed_cloudwatch_series(
            &engine,
            namespace,
            metric_name,
            &[(INSTANCE_DIMENSION, instance_id)],
            Some(PERCENT_UNIT),
            now - PUBLISHED_AT_SECS_AGO,
            &values,
        );
    }
    opt_in(&router).await;
    make_analysis_due(&engine);

    let arn = instance_arn(instance_id);
    let reported = licenses(&router).await;
    assert!(
        reported_for(&reported, instance_id).is_some(),
        "the licensed instance must hold a license recommendation, got {reported:?}"
    );

    let (status, body) = call(&router, "GetEC2InstanceRecommendations", json!({})).await;
    assert_eq!(
        status, 200,
        "the account's instance recommendations must be served, got {status}: {body}"
    );
    let instance_arns: Vec<String> = body["instanceRecommendations"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|recommendation| text(recommendation, "instanceArn"))
        .collect();
    assert!(
        instance_arns.contains(&arn),
        "the instance a license is reported for is one the instance reader reports too, \
         expected {arn:?} among {instance_arns:?}"
    );

    // The summary of the account's licenses counts exactly what the license reader reports.
    let summaries = summary_set(&router, "licensed instances", json!({})).await;
    let licenses_summary = summary_of("licensed instances", &summaries, "License");
    let counted: f64 = licenses_summary["summaries"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|summary| number(summary, "value"))
        .sum();
    assert_eq!(
        counted,
        reported.len() as f64,
        "the license summary counts the licenses the reader reports, got {licenses_summary}"
    );
}
