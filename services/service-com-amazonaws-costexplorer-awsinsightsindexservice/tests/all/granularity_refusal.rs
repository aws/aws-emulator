// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for how Cost Explorer words a request it refuses at its boundary —
//! before any handler runs — and for the two refusals its handlers share with it.
//!
//! The service answers one of two sentences for such a request: the generic constraint
//! report ("1 validation error detected: Value '<value>' at '<member>' failed to satisfy
//! constraint: …"), which is what nearly every member takes, or its own sentence for the few
//! members whose rule it explains in its own words. Each test below pins which of the two a
//! class of member takes, over a table of inputs spanning that class — including the two
//! members whose sentence follows the OPERATION rather than the member, and the one
//! enumerated type whose admissible set is the SERVICE's rather than the bundled model
//! snapshot's.
//!
//! Two of the tests are about the generic report's ORDER rather than its words: the order an
//! enumerated type's value set is listed in, and the order the clauses of one member are
//! stated in. Two more are about WHAT one clause quotes and WHICH operations word a request's
//! period themselves. The last six are the two positions a member carries an enumerated type
//! in — the member itself (the forecast `Metric`, on both sides: every value it admits
//! reaching the operation, every value outside it refused against the whole set, in the one
//! order the service lists that set, and the catalog this crate renders being that set) and an
//! element of a list the member holds (the Savings Plans `DataType`, whose set is stated
//! nested inside the aggregate wrapper and in that same order).
//!
//! The last section is the QUERY members — a filter's selectors and a sort definition's order
//! — which the service weighs with its own query rule instead of the modelled constraints on
//! the shapes behind them. Both directions of that rule are here: the sentence a filter or an
//! order the rule rejects earns, and the REPORT a filter it admits is answered with, since a
//! selector the shapes' constraints would reject is one the service answers rather than
//! refuses.
//!
//! Every test drives the service over its real wire protocol through the shared
//! [`crate::harness`].

use serde_json::{json, Value};
use service_common::validation_message::hashed_enum_order;
use service_com_amazonaws_costexplorer_awsinsightsindexservice::ops::types::{
    DIMENSION_VALUES, MATCH_OPTION_VALUES, SORT_ORDER_VALUES,
};
use service_com_amazonaws_costexplorer_awsinsightsindexservice::service::dimension_keys;
use service_com_amazonaws_costexplorer_awsinsightsindexservice::service::{
    missing_time_period_end_refusal, BILLING_VIEW_ARN_REFUSAL, EMPTY_TAG_KEY_REFUSAL,
    GRANULARITY_REFUSAL, GROUP_DEFINITION_TYPE_REFUSAL, MISSING_METRICS_REFUSAL,
    MISSING_TIME_PERIOD_REFUSAL, SORT_ORDER_REFUSAL, TAG_CHARACTER_SET_REFUSAL,
};
use service_com_amazonaws_costexplorer_awsinsightsindexservice::state::{
    empty_filter_key_refusal, invalid_report_cursor_refusal, invalid_time_period_date,
    BILLING_CURRENCY, ESTIMATED_FIGURES, INCURRED_AMOUNT, INVALID_NEXT_TOKEN_REFUSAL,
    INVALID_QUERY_REFUSAL, MAX_REPORTED_PERIODS_PER_PAGE, MIXED_USAGE_UNIT,
};

use crate::harness::{error_code, error_message, Emulator};

/// Every operation whose input carries a `Granularity` member, from the model
/// (`smithy_query(query="digest")` — the `Granularity` member of
/// `GetCostAndUsageRequest`, `GetCostAndUsageWithResourcesRequest`,
/// `GetApproximateUsageRecordsRequest`, `GetCostForecastRequest`,
/// `GetUsageForecastRequest`, `GetReservationCoverageRequest`,
/// `GetReservationUtilizationRequest`, `GetSavingsPlansCoverageRequest`,
/// `GetSavingsPlansUtilizationRequest`). It is required on the first five and optional on
/// the rest.
const OPERATIONS_WITH_GRANULARITY: &[&str] = &[
    "GetCostAndUsage",
    "GetCostAndUsageWithResources",
    "GetApproximateUsageRecords",
    "GetCostForecast",
    "GetUsageForecast",
    "GetReservationCoverage",
    "GetReservationUtilization",
    "GetSavingsPlansCoverage",
    "GetSavingsPlansUtilization",
];

/// The modelled `Granularity` value set (`smithy_query(query="shape",
/// shape="Granularity")`).
const GRANULARITY_ENUM: &[&str] = &["DAILY", "MONTHLY", "HOURLY"];

/// The modelled `LookbackPeriodInDays` value set (`smithy_query(query="shape",
/// shape="LookbackPeriodInDays")`).
const LOOKBACK_PERIOD_ENUM: &[&str] = &["SEVEN_DAYS", "THIRTY_DAYS", "SIXTY_DAYS"];

/// A valid `TimePeriod` — the one member every operation below either requires or
/// accepts, kept valid so the member under test is the only thing being tested.
fn time_period() -> Value {
    json!({"Start": "2024-01-01", "End": "2024-02-01"})
}

/// A request body for `operation` whose every member other than `Granularity` is valid,
/// with `Granularity` set when one is given.
fn request(operation: &str, granularity: Option<&str>) -> Value {
    let mut body = match operation {
        // `TimePeriod` and `Metrics` are the other required members.
        "GetCostAndUsage" => json!({
            "TimePeriod": time_period(),
            "Metrics": ["UnblendedCost"],
        }),
        // `Filter` is required here, and is an `Expression`.
        "GetCostAndUsageWithResources" => json!({
            "TimePeriod": time_period(),
            "Filter": {"Dimensions": {"Key": "SERVICE", "Values": ["Amazon Simple Storage Service"]}},
        }),
        // `ApproximationDimension` is required and targets its own enum
        // (SERVICE, RESOURCE); no `TimePeriod` member exists on this input.
        "GetApproximateUsageRecords" => json!({"ApproximationDimension": "SERVICE"}),
        // `Metric` is required and targets the `Metric` enum.
        "GetCostForecast" | "GetUsageForecast" => json!({
            "TimePeriod": time_period(),
            "Metric": "UNBLENDED_COST",
        }),
        // `TimePeriod` is the only other required member.
        "GetReservationCoverage"
        | "GetReservationUtilization"
        | "GetSavingsPlansCoverage"
        | "GetSavingsPlansUtilization" => json!({"TimePeriod": time_period()}),
        other => panic!("no request body is defined for {other}"),
    };
    if let Some(granularity) = granularity {
        body["Granularity"] = json!(granularity);
    }
    body
}

/// The generic constraint report the framework renders for one violation: the clause names
/// the rejected value, the member path, and the requirement the value failed.
fn one_violation_report(value: &str, path: &str, requirement: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{path}' failed to satisfy \
         constraint: {requirement}"
    )
}

/// The requirement clause an out-of-set enum value fails, with the value set listed in the
/// order the SERVICE lists it — which is not the model's declaration order.
fn enum_requirement(value_set: &[&str]) -> String {
    format!(
        "Member must satisfy enum value set: [{}]",
        value_set.join(", ")
    )
}

/// The operations that word the granularity rule in the SERVICE's own sentence, from their
/// recorded refusals: the report of cost and usage as such. Every other request carrying the
/// same member keeps the generic constraint report, which is what its own recorded refusals
/// show.
const GRANULARITY_STATED_BY: &[&str] = &["GetCostAndUsage"];

/// One clause of the generic constraint report: the rejected value, the member path and the
/// requirement that value failed.
fn clause(value: &str, path: &str, requirement: &str) -> String {
    format!("Value '{value}' at '{path}' failed to satisfy constraint: {requirement}")
}

/// The report the framework's envelope renders over `clauses`, in the order it is given them.
fn report(clauses: &[String]) -> String {
    let plural = if clauses.len() == 1 { "" } else { "s" };
    format!(
        "{} validation error{plural} detected: {}",
        clauses.len(),
        clauses.join("; ")
    )
}

/// RULE: a value outside the modelled `Granularity` enum is refused 400
/// `ValidationException` with the sentence its OPERATION states — the service's own fixed
/// sentence, which names neither the value nor a member path, where the operation words that
/// rule itself, and the GENERIC constraint report (the rejected value, the member path and
/// the enum's value set in the order the service reports that enum in) for every other
/// operation carrying the member.
///
/// The table spans the class twice over: along the operation (every input that carries a
/// `Granularity`, required or optional, on both sides of the rule) and along the rejected
/// value (a plausible period name, a wrong case, a near miss, the empty string, a padded
/// admissible value, a lower-cased one and a non-word).
#[tokio::test]
async fn an_unsupported_granularity_takes_the_sentence_its_operation_states() {
    let rejected = [
        ("a plausible period the service does not support", "WEEKLY"),
        ("another unsupported period", "ANNUAL"),
        ("an admissible value in the wrong case", "daily"),
        ("a near miss on an admissible value", "MONTHLYS"),
        ("the empty string", ""),
        ("an admissible value with surrounding whitespace", " HOURLY "),
        ("a non-word", "!"),
    ];
    // The order the service states the `Granularity` value set in, from its recorded
    // refusals; the SET is the modelled one, checked in the crate's own unit tests.
    let stated = enum_requirement(&["MONTHLY", "HOURLY", "DAILY"]);

    let emulator = Emulator::start();
    for operation in OPERATIONS_WITH_GRANULARITY {
        for (label, granularity) in &rejected {
            let (status, body) = emulator
                .call(operation, &request(operation, Some(granularity)))
                .await;
            let message = error_message(&body);
            assert_eq!(
                (status, error_code(&body).as_str()),
                (400, "ValidationException"),
                "case {label:?} ({operation} Granularity={granularity:?}): expected a 400 \
                 ValidationException, got {status}: {body}"
            );
            let expected = if GRANULARITY_STATED_BY.contains(operation) {
                GRANULARITY_REFUSAL.to_string()
            } else {
                one_violation_report(granularity, "granularity", &stated)
            };
            assert_eq!(
                message, expected,
                "case {label:?} ({operation} Granularity={granularity:?}): expected \
                 {expected:?}, got {message:?}"
            );
        }
    }
}

/// RULE (the other half): every value the modelled enum carries is admitted at the
/// boundary, for every operation taking the member — so is an absent `Granularity` on the
/// operations whose model leaves it optional. Whatever those requests are answered with,
/// it is never an enum-set refusal.
#[tokio::test]
async fn every_modelled_granularity_passes_the_boundary() {
    let emulator = Emulator::start();
    for operation in OPERATIONS_WITH_GRANULARITY {
        for granularity in GRANULARITY_ENUM {
            let (status, body) = emulator
                .call(operation, &request(operation, Some(granularity)))
                .await;
            let message = error_message(&body);
            assert!(
                !message.contains("enum value set") && message != GRANULARITY_REFUSAL,
                "case {operation:?} (Granularity={granularity:?}): a modelled granularity \
                 must not be refused by either sentence, got {status}: {body}"
            );
        }

        // `GetCostAndUsage`, `GetCostAndUsageWithResources`,
        // `GetApproximateUsageRecords`, `GetCostForecast` and `GetUsageForecast` require
        // the member, so an absent one is the framework's missing-member refusal there —
        // a different rule. Everywhere else absence is admissible.
        let required = matches!(
            *operation,
            "GetCostAndUsage"
                | "GetCostAndUsageWithResources"
                | "GetApproximateUsageRecords"
                | "GetCostForecast"
                | "GetUsageForecast"
        );
        if !required {
            let (status, body) = emulator.call(operation, &request(operation, None)).await;
            let message = error_message(&body);
            assert!(
                !message.contains("granularity"),
                "case {operation:?} (Granularity absent): an optional granularity must not \
                 be refused, got {status}: {body}"
            );
        }
    }
}

/// RULE: a request that selects no cost and usage metrics — the required metric list absent
/// — is refused 400 `ValidationException` with the service's own fixed sentence, which
/// names neither the member path nor anything else from the request.
///
/// The table spans the class along the rest of the request: the sentence is the same
/// whatever granularity and whatever period the request carries, and whether the member is
/// omitted or sent as null.
#[tokio::test]
async fn a_request_selecting_no_metrics_takes_the_services_own_sentence() {
    let cases = [
        (
            "the member omitted, on a daily report",
            json!({"TimePeriod": time_period(), "Granularity": "DAILY"}),
        ),
        (
            "the member omitted, on a monthly report of another period",
            json!({
                "TimePeriod": {"Start": "2023-07-01", "End": "2023-08-01"},
                "Granularity": "MONTHLY",
            }),
        ),
        (
            "the member omitted beside a group-by",
            json!({
                "TimePeriod": time_period(),
                "Granularity": "MONTHLY",
                "GroupBy": [{"Type": "DIMENSION", "Key": "SERVICE"}],
            }),
        ),
        (
            "the member omitted, on an hourly report",
            json!({"TimePeriod": time_period(), "Granularity": "HOURLY"}),
        ),
    ];

    let emulator = Emulator::start();
    for (label, body) in cases {
        let (status, answered) = emulator.call("GetCostAndUsage", &body).await;
        let message = error_message(&answered);
        assert_eq!(
            (status, error_code(&answered).as_str(), message.as_str()),
            (400, "ValidationException", MISSING_METRICS_REFUSAL),
            "case {label:?}: got {status}: {answered}"
        );
    }

    // The other half: a metric list that is present passes the boundary, so this sentence
    // belongs to its absence alone.
    let (_, answered) = emulator
        .call("GetCostAndUsage", &request("GetCostAndUsage", Some("DAILY")))
        .await;
    let message = error_message(&answered);
    assert_ne!(
        message, MISSING_METRICS_REFUSAL,
        "case \"a request that does select metrics\": got {answered}"
    );
}

/// RULE: a value outside the modelled `LookbackPeriodInDays` enum is refused 400
/// `ValidationException` with the service's own sentence, which names the member as the
/// model spells it and lists the values it supports.
///
/// The table spans the rejected value (a plausible period the enum does not carry, a
/// lower-cased admissible value, a near miss, the empty string) and, in the other
/// direction, every value the enum does carry.
#[tokio::test]
async fn an_unsupported_lookback_period_names_the_member_and_its_supported_values() {
    let expected = format!(
        "Invalid LookbackPeriodInDays. Supported value(s): {}",
        LOOKBACK_PERIOD_ENUM.join(", ")
    );
    let rejected = [
        ("a plausible period the enum does not carry", "NINETY_DAYS"),
        ("an admissible value in the wrong case", "seven_days"),
        ("a near miss on an admissible value", "THIRTY_DAY"),
        ("the empty string", ""),
    ];

    let emulator = Emulator::start();
    for (label, lookback) in rejected {
        let (status, body) = emulator
            .call(
                "GetReservationPurchaseRecommendation",
                &json!({"Service": "Amazon Elastic Compute Cloud - Compute",
                        "LookbackPeriodInDays": lookback}),
            )
            .await;
        let message = error_message(&body);
        assert_eq!(
            (status, error_code(&body).as_str(), message.as_str()),
            (400, "ValidationException", expected.as_str()),
            "case {label:?} (LookbackPeriodInDays={lookback:?}): got {status}: {body}"
        );
    }

    for lookback in LOOKBACK_PERIOD_ENUM {
        let (status, body) = emulator
            .call(
                "GetReservationPurchaseRecommendation",
                &json!({"Service": "Amazon Elastic Compute Cloud - Compute",
                        "LookbackPeriodInDays": lookback}),
            )
            .await;
        let message = error_message(&body);
        assert_ne!(
            message,
            expected.as_str(),
            "case {lookback:?}: a modelled lookback period must not be refused as \
             unsupported, got {status}: {body}"
        );
    }
}

/// RULE: a resource tag key or value holding a character the tagging surface does not admit
/// is refused 400 `ValidationException` with the service's own sentence naming the
/// characters a tag may hold — the same sentence wherever the tag reached the service from,
/// because the rule belongs to the tag shapes rather than to one operation's member.
///
/// The table spans the member the tag arrived in (a key of the key list `UntagResource`
/// takes, the key and the value of a tag pair, and a tag on a create) and the offending
/// character (punctuation outside the set, a control character, and one outside the ASCII
/// range that is not a letter).
#[tokio::test]
async fn a_tag_outside_the_admissible_character_set_takes_the_tag_sentence() {
    // An ARN of the right shape for the tagging surface; no resource is created, because
    // the refusal under test happens before any handler resolves it.
    let arn = "arn:aws:ce::000000000000:anomalymonitor/11111111-2222-3333-4444-555555555555";
    let rejected = [
        ("punctuation outside the set", "probe#key"),
        ("a percent sign", "spend%"),
        ("a tab, which is not a space separator", "two\twords"),
        ("a currency sign", "cost€"),
    ];

    let emulator = Emulator::start();
    for (label, bad) in rejected {
        let cases = [
            (
                "UntagResource's key list",
                "UntagResource",
                json!({"ResourceArn": arn, "ResourceTagKeys": ["Team", bad]}),
            ),
            (
                "a tag pair's key",
                "TagResource",
                json!({"ResourceArn": arn, "ResourceTags": [{"Key": bad, "Value": "finance"}]}),
            ),
            (
                "a tag pair's value",
                "TagResource",
                json!({"ResourceArn": arn, "ResourceTags": [{"Key": "Team", "Value": bad}]}),
            ),
            (
                "a tag seeded by a create",
                "CreateAnomalyMonitor",
                json!({
                    "AnomalyMonitor": {"MonitorName": "probe", "MonitorType": "DIMENSIONAL",
                                       "MonitorDimension": "SERVICE"},
                    "ResourceTags": [{"Key": "Team", "Value": bad}],
                }),
            ),
        ];
        for (member, operation, body) in cases {
            let (status, answered) = emulator.call(operation, &body).await;
            let message = error_message(&answered);
            assert_eq!(
                (status, error_code(&answered).as_str(), message.as_str()),
                (400, "ValidationException", TAG_CHARACTER_SET_REFUSAL),
                "case {label:?} in {member:?} ({operation}): got {status}: {answered}"
            );
        }
    }

    // The other half: a tag holding only admissible characters — a letter outside ASCII, a
    // digit, a space and each special character the sentence names — passes the boundary,
    // so the sentence belongs to the character set and not to tagging as such.
    for admitted in ["Ünï_code", "cost center 42", "_.:/=+-@"] {
        let (status, answered) = emulator
            .call(
                "UntagResource",
                &json!({"ResourceArn": arn, "ResourceTagKeys": [admitted]}),
            )
            .await;
        let message = error_message(&answered);
        assert_ne!(
            message, TAG_CHARACTER_SET_REFUSAL,
            "case {admitted:?}: an admissible tag key must not be refused, got \
             {status}: {answered}"
        );
    }
}

/// RULE: a time-period member the service cannot read as a `yyyy-MM-dd` date is refused 400
/// `ValidationException` with the service's own sentence, which names the member's role in
/// the period and the date format it accepts — whether the value is rejected at the
/// boundary (it is not of that form) or by the read itself (it is of that form and names no
/// day on the calendar).
///
/// The table spans the member (a period's start and its end), the operation whose period it
/// is, and the form of the unreadable value (another date order, slashes, a month name, a
/// timestamp that is not the modelled date-time form).
#[tokio::test]
async fn an_unreadable_time_period_date_takes_the_services_own_sentence() {
    let unreadable = [
        ("a date written with slashes", "2019/01/01"),
        ("a day-first date", "01-01-2019"),
        ("a month name", "01-Jan-2019"),
        (
            "a timestamp that is not the modelled form",
            "2019-01-01 00:00:00",
        ),
    ];

    let emulator = Emulator::start();
    for (label, value) in unreadable {
        for operation in ["GetTags", "GetCostCategories", "GetCostAndUsage"] {
            for (role, period) in [
                ("Start", json!({"Start": value, "End": "2024-02-01"})),
                ("End", json!({"Start": "2024-01-01", "End": value})),
            ] {
                let mut body = json!({"TimePeriod": period});
                if operation == "GetCostAndUsage" {
                    body["Granularity"] = json!("MONTHLY");
                    body["Metrics"] = json!(["UnblendedCost"]);
                }
                let (status, answered) = emulator.call(operation, &body).await;
                let message = error_message(&answered);
                assert_eq!(
                    (status, error_code(&answered).as_str(), message.as_str()),
                    (
                        400,
                        "ValidationException",
                        invalid_time_period_date(role).as_str()
                    ),
                    "case {label:?} ({operation} {role}={value:?}): got {status}: {answered}"
                );
            }
        }
    }

    // A value the modelled pattern ADMITS and the calendar does not is the same refusal,
    // answered by the read rather than at the boundary — so the two cannot be told apart by
    // a caller. Asserted on a read that is implemented, which is where the calendar is
    // consulted.
    for (role, period) in [
        ("Start", json!({"Start": "2026-02-30", "End": "2026-03-01"})),
        ("End", json!({"Start": "2026-03-01", "End": "2026-04-31"})),
    ] {
        let (status, answered) = emulator
            .call("GetCostCategories", &json!({"TimePeriod": period}))
            .await;
        let message = error_message(&answered);
        assert_eq!(
            (status, error_code(&answered).as_str(), message.as_str()),
            (
                400,
                "ValidationException",
                invalid_time_period_date(role).as_str()
            ),
            "case \"a date no calendar has\" ({role}): got {status}: {answered}"
        );
    }

    // The other half: both forms `YearMonthDay` admits — a bare date and a date-time — are
    // read, so neither is refused as unreadable.
    for (label, period) in [
        ("two bare dates", json!({"Start": "2024-01-01", "End": "2024-02-01"})),
        (
            "two date-times",
            json!({"Start": "2024-01-01T00:00:00Z", "End": "2024-01-02T00:00:00Z"}),
        ),
    ] {
        let (status, answered) = emulator
            .call("GetCostCategories", &json!({"TimePeriod": period}))
            .await;
        let message = error_message(&answered);
        for role in ["Start", "End"] {
            assert_ne!(
                message,
                invalid_time_period_date(role),
                "case {label:?}: an admissible period must not be refused, got \
                 {status}: {answered}"
            );
        }
    }
}

/// RULE: a pagination cursor this service never issued is refused 400 with the sentence the
/// ANSWERING PLANE words that condition in — a cost and usage REPORT read (the kind that
/// cuts its own page, reporting it with `ReturnSize`/`TotalSize` beside the cursor member)
/// names the input member its cursor arrived in, while a REGISTRY read (the kind the model
/// marks `@paginated`) answers the service's token sentence, which names neither the member
/// nor the token.
///
/// The table spans the plane that answers, the reads within each plane, both member names
/// the model uses for a cursor, both the modelled `InvalidNextTokenException` and the
/// validation channel of a read that models no token failure, and the unreadable cursor
/// itself (not a cursor at all, and not even hex).
#[tokio::test]
async fn an_unissued_pagination_token_takes_the_answering_planes_sentence() {
    let reads = [
        (
            "a cost category report",
            "GetCostCategories",
            "NextPageToken",
            "InvalidNextTokenException",
            invalid_report_cursor_refusal("NextPageToken"),
        ),
        (
            "an anomaly monitor read",
            "GetAnomalyMonitors",
            "NextPageToken",
            "InvalidNextTokenException",
            INVALID_NEXT_TOKEN_REFUSAL.to_string(),
        ),
        (
            "an anomaly subscription read",
            "GetAnomalySubscriptions",
            "NextPageToken",
            "InvalidNextTokenException",
            INVALID_NEXT_TOKEN_REFUSAL.to_string(),
        ),
        (
            "a cost category list",
            "ListCostCategoryDefinitions",
            "NextToken",
            "ValidationException",
            INVALID_NEXT_TOKEN_REFUSAL.to_string(),
        ),
    ];

    let emulator = Emulator::start();
    for (label, operation, member, code, expected) in reads {
        for (form, token) in [
            ("a token that is not this service's cursor", "not-a-token"),
            ("a token that is not even hex", "zzzz"),
        ] {
            let mut body = json!({member: token});
            if operation == "GetCostCategories" {
                body["TimePeriod"] = time_period();
            }
            let (status, answered) = emulator.call(operation, &body).await;
            let message = error_message(&answered);
            assert_eq!(
                (status, error_code(&answered).as_str(), message.as_str()),
                (400, code, expected.as_str()),
                "case {label:?} ({form}, {member}={token:?}): expected 400 {code} \
                 {expected:?}, got {status}: {answered}"
            );
        }
    }
}

/// RULE: a request that names no time period — the whole member absent, or the period
/// present and missing one of its two ends — is refused 400 `ValidationException` with the
/// service's own sentence, which names the period (or the end) in the service's own words
/// rather than as a member path.
///
/// The table spans the operation whose period it is and which part is absent.
#[tokio::test]
async fn a_request_naming_no_time_period_takes_the_services_own_sentence() {
    let emulator = Emulator::start();
    for operation in ["GetTags", "GetCostCategories", "GetCostAndUsage"] {
        // Everything the operation requires other than the period, so the period is the
        // only thing under test.
        let rest = match operation {
            "GetCostAndUsage" => json!({"Granularity": "MONTHLY", "Metrics": ["UnblendedCost"]}),
            _ => json!({}),
        };
        let cases = [
            (
                "the whole period absent",
                json!({}),
                MISSING_TIME_PERIOD_REFUSAL.to_string(),
            ),
            (
                "the period present without its start",
                json!({"TimePeriod": {"End": "2024-02-01"}}),
                missing_time_period_end_refusal("Start"),
            ),
            (
                "the period present without its end",
                json!({"TimePeriod": {"Start": "2024-01-01"}}),
                missing_time_period_end_refusal("End"),
            ),
        ];
        for (label, period, expected) in cases {
            let mut body = rest.clone();
            if let Some(given) = period.get("TimePeriod") {
                body["TimePeriod"] = given.clone();
            }
            let (status, answered) = emulator.call(operation, &body).await;
            let message = error_message(&answered);
            assert_eq!(
                (status, error_code(&answered).as_str(), message.as_str()),
                (400, "ValidationException", expected.as_str()),
                "case {label:?} ({operation}): got {status}: {answered}"
            );
        }
    }
}

/// RULE: a group definition whose `Type` is outside the modelled `GroupDefinitionType` enum
/// is refused 400 `ValidationException` with the service's own fixed sentence, which names
/// neither the rejected type, nor the group's position in the request, nor the admissible
/// types.
///
/// The table spans the rejected type and the position of the offending group in the list,
/// and the other direction checks every modelled type is admitted.
#[tokio::test]
async fn a_group_definition_type_outside_the_enum_takes_the_services_own_sentence() {
    /// The modelled `GroupDefinitionType` value set (`smithy_query(query="shape",
    /// shape="GroupDefinitionType")`).
    const GROUP_DEFINITION_TYPE_ENUM: &[&str] =
        &["DIMENSION", "TAG", "COST_CATEGORY", "PRODUCT_ATTRIBUTE"];

    let emulator = Emulator::start();
    for (label, group_type) in [
        ("a type the enum does not carry", "NOT_A_GROUP_TYPE"),
        ("an admissible type in the wrong case", "dimension"),
        ("the empty string", ""),
    ] {
        for (position, groups) in [
            (
                "the first group",
                json!([{"Type": group_type, "Key": "SERVICE"}]),
            ),
            (
                "the second group",
                json!([
                    {"Type": "DIMENSION", "Key": "SERVICE"},
                    {"Type": group_type, "Key": "REGION"},
                ]),
            ),
        ] {
            let (status, answered) = emulator
                .call(
                    "GetCostAndUsage",
                    &json!({
                        "TimePeriod": time_period(),
                        "Granularity": "MONTHLY",
                        "Metrics": ["UnblendedCost"],
                        "GroupBy": groups,
                    }),
                )
                .await;
            let message = error_message(&answered);
            assert_eq!(
                (status, error_code(&answered).as_str(), message.as_str()),
                (400, "ValidationException", GROUP_DEFINITION_TYPE_REFUSAL),
                "case {label:?} ({position}, Type={group_type:?}): got {status}: {answered}"
            );
        }
    }

    for group_type in GROUP_DEFINITION_TYPE_ENUM {
        let (status, answered) = emulator
            .call(
                "GetCostAndUsage",
                &json!({
                    "TimePeriod": time_period(),
                    "Granularity": "MONTHLY",
                    "Metrics": ["UnblendedCost"],
                    "GroupBy": [{"Type": group_type, "Key": "SERVICE"}],
                }),
            )
            .await;
        let message = error_message(&answered);
        assert_ne!(
            message, GROUP_DEFINITION_TYPE_REFUSAL,
            "case {group_type:?}: a modelled group definition type must not be refused, got \
             {status}: {answered}"
        );
    }
}

/// RULE: the page size of the recommendation purchase request outside the range its modelled
/// shape declares is refused 400 `ValidationException` with that operation's own sentence,
/// which states the WHOLE inclusive range whichever bound the value fell outside.
///
/// The rows are one past each published bound of `RecommendationsPageSize` (range 0..6000)
/// and a value far outside it; each published bound itself must be admitted.
#[tokio::test]
async fn a_page_size_outside_the_published_range_states_the_whole_range() {
    let expected = "PageSize should be between 0 and 6000 inclusive";
    let emulator = Emulator::start();

    for (label, page_size) in [
        ("one below the lower bound", -1),
        ("one above the upper bound", 6001),
        ("far above the upper bound", 1_000_000),
    ] {
        let (status, answered) = emulator
            .call(
                "GetReservationPurchaseRecommendation",
                &json!({"Service": "Amazon Elastic Compute Cloud - Compute",
                        "PageSize": page_size}),
            )
            .await;
        let message = error_message(&answered);
        assert_eq!(
            (status, error_code(&answered).as_str(), message.as_str()),
            (400, "ValidationException", expected),
            "case {label:?} (PageSize={page_size}): got {status}: {answered}"
        );
    }

    for (label, page_size) in [("the lower bound", 0), ("the upper bound", 6000)] {
        let (status, answered) = emulator
            .call(
                "GetReservationPurchaseRecommendation",
                &json!({"Service": "Amazon Elastic Compute Cloud - Compute",
                        "PageSize": page_size}),
            )
            .await;
        let message = error_message(&answered);
        assert_ne!(
            message, expected,
            "case {label:?} (PageSize={page_size}): a published bound must be admitted, got \
             {status}: {answered}"
        );
    }
}

/// RULE: the whole-range page-size sentence belongs to the recommendation PURCHASE request;
/// every other request whose `PageSize` targets the SAME modelled shape at the same member
/// path — the Savings Plans purchase recommendation, the rightsizing recommendation, and the
/// request that LISTS recommendation generations — states its page size in the generic
/// constraint report, so the sentence follows the operation and not the member or its shape.
///
/// The table spans the operation (the one that states the sentence, and three that do not)
/// and, on the operations that do not, each bound of the same range and a value far outside
/// it.
#[tokio::test]
async fn the_page_size_sentence_follows_the_operation_that_states_it() {
    let stated = "PageSize should be between 0 and 6000 inclusive";
    let emulator = Emulator::start();

    let (status, answered) = emulator
        .call(
            "GetReservationPurchaseRecommendation",
            &json!({"Service": "Amazon Elastic Compute Cloud - Compute", "PageSize": 6001}),
        )
        .await;
    let message = error_message(&answered);
    assert_eq!(
        (status, error_code(&answered).as_str(), message.as_str()),
        (400, "ValidationException", stated),
        "case \"GetReservationPurchaseRecommendation\": got {status}: {answered}"
    );

    // The same member, one past the same bound, on the operations that do not state it.
    for (operation, body) in [
        (
            "GetSavingsPlansPurchaseRecommendation",
            json!({"SavingsPlansType": "COMPUTE_SP", "TermInYears": "ONE_YEAR",
                   "PaymentOption": "NO_UPFRONT", "LookbackPeriodInDays": "SEVEN_DAYS",
                   "PageSize": 6001}),
        ),
        (
            "GetRightsizingRecommendation",
            json!({"Service": "AmazonEC2", "PageSize": 6001}),
        ),
    ] {
        let (status, answered) = emulator.call(operation, &body).await;
        let message = error_message(&answered);
        assert_eq!(
            (status, error_code(&answered).as_str(), message.as_str()),
            (
                400,
                "ValidationException",
                one_violation_report(
                    "6001",
                    "pageSize",
                    "Member must have value less than or equal to 6000"
                )
                .as_str()
            ),
            "case {operation:?}: got {status}: {answered}"
        );
    }

    for (label, page_size, requirement) in [
        (
            "one above the upper bound",
            6001,
            "Member must have value less than or equal to 6000",
        ),
        (
            "far above the upper bound",
            1_000_000,
            "Member must have value less than or equal to 6000",
        ),
        (
            "one below the lower bound",
            -1,
            "Member must have value greater than or equal to 0",
        ),
    ] {
        let (status, answered) = emulator
            .call(
                "ListSavingsPlansPurchaseRecommendationGeneration",
                &json!({"PageSize": page_size}),
            )
            .await;
        let message = error_message(&answered);
        assert_eq!(
            (status, error_code(&answered).as_str(), message.as_str()),
            (
                400,
                "ValidationException",
                one_violation_report(&page_size.to_string(), "pageSize", requirement).as_str()
            ),
            "case {label:?} (PageSize={page_size}): got {status}: {answered}"
        );
    }

    // Each published bound is admitted on the listing request too, so the clauses above are
    // about the bound and not about the member.
    for (label, page_size) in [("the lower bound", 0), ("the upper bound", 6000)] {
        let (status, answered) = emulator
            .call(
                "ListSavingsPlansPurchaseRecommendationGeneration",
                &json!({"PageSize": page_size}),
            )
            .await;
        let message = error_message(&answered);
        assert!(
            !message.contains("at 'pageSize'") && message != stated,
            "case {label:?} (PageSize={page_size}): a published bound must be admitted, got \
             {status}: {answered}"
        );
    }
}

/// RULE: a `BillingViewArn` that is not an ARN of the billing view kind is refused 400
/// `ValidationException` with the service's own fixed sentence, which states what kind of
/// ARN the member takes and carries neither the rejected ARN nor the pattern it failed.
///
/// The table spans the operation the member belongs to and the form of the rejected value
/// (not an ARN at all, an ARN of another service's resource, and one naming a billing view
/// without an account id); an ARN of the right kind is admitted.
#[tokio::test]
async fn a_billing_view_arn_of_the_wrong_kind_takes_the_services_own_sentence() {
    let rejected = [
        ("a value that is not an ARN", "not-a-billing-view-arn"),
        (
            "an ARN of another service's resource",
            "arn:aws:ce::000000000000:anomalymonitor/11111111-2222-3333-4444-555555555555",
        ),
        (
            "a billing view ARN with no account id",
            "arn:aws:billing:::billingview/primary",
        ),
    ];

    let emulator = Emulator::start();
    for operation in ["GetTags", "GetCostCategories", "GetCostAndUsage"] {
        for (label, arn) in rejected {
            let mut body = json!({"TimePeriod": time_period(), "BillingViewArn": arn});
            if operation == "GetCostAndUsage" {
                body["Granularity"] = json!("MONTHLY");
                body["Metrics"] = json!(["UnblendedCost"]);
            }
            let (status, answered) = emulator.call(operation, &body).await;
            let message = error_message(&answered);
            assert_eq!(
                (status, error_code(&answered).as_str(), message.as_str()),
                (400, "ValidationException", BILLING_VIEW_ARN_REFUSAL),
                "case {label:?} ({operation} BillingViewArn={arn:?}): got {status}: {answered}"
            );
        }
    }

    let (status, answered) = emulator
        .call(
            "GetCostCategories",
            &json!({
                "TimePeriod": time_period(),
                "BillingViewArn": "arn:aws:billing::000000000000:billingview/primary",
            }),
        )
        .await;
    let message = error_message(&answered);
    assert_ne!(
        message, BILLING_VIEW_ARN_REFUSAL,
        "case \"an ARN of the billing view kind\": it must be admitted, got {status}: {answered}"
    );
}

/// A request for `operation` whose every member other than the enumerated one under test is
/// valid, with that member set to `value`.
///
/// One body per operation the enum table below names, carrying the members that operation
/// requires (`smithy_query(query="operation", operation="<the operation>")`).
fn enum_request(operation: &str, value: &str) -> Value {
    match operation {
        // The analysis type sits two structures deep, beside the Savings Plans the analysis
        // covers and the period it is asked over, both required.
        "StartCommitmentPurchaseAnalysis" => json!({
            "CommitmentPurchaseAnalysisConfiguration": {
                "SavingsPlansPurchaseAnalysisConfiguration": {
                    "AnalysisType": value,
                    "SavingsPlansToAdd": [{
                        "SavingsPlansType": "COMPUTE_SP",
                        "TermInYears": "ONE_YEAR",
                        "PaymentOption": "ALL_UPFRONT",
                        "SavingsPlansCommitment": 1.0,
                    }],
                    "LookBackTimePeriod": time_period(),
                },
            },
        }),
        "ProvideAnomalyFeedback" => json!({
            "AnomalyId": "11111111-2222-3333-4444-555555555555",
            "Feedback": value,
        }),
        "GetApproximateUsageRecords" => json!({
            "Granularity": "DAILY",
            "ApproximationDimension": value,
        }),
        "GetSavingsPlansPurchaseRecommendation" => json!({
            "SavingsPlansType": value,
            "TermInYears": "ONE_YEAR",
            "PaymentOption": "ALL_UPFRONT",
            "LookbackPeriodInDays": "THIRTY_DAYS",
        }),
        "GetRightsizingRecommendation" => json!({
            "Service": "AmazonEC2",
            "Configuration": {"RecommendationTarget": value, "BenefitsConsidered": true},
        }),
        other => panic!("no request body is defined for {other}"),
    }
}

/// One row of the enum-order table below: the operation addressed, the rejected value, the
/// member's validation path, the type's values in the order the SERVICE lists them, and the
/// values in the order the MODEL declares them.
type EnumOrderCase = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
    &'static [&'static str],
);

/// RULE: a value outside an enumerated type is refused 400 `ValidationException` with the
/// generic constraint report, whose value set lists that type's values in the order the
/// SERVICE lists them — which is not the order the model declares.
///
/// One row per enumerated type ([`EnumOrderCase`]), read off the model
/// (`smithy_query(query="shape", shape="<the type>")`). The rows span the value count (two,
/// three and four), the depth of the member (top level, inside one structure, inside two),
/// and the form of the rejected value (an unmodelled name, an admissible value in the wrong
/// case, the empty string, a padded admissible value).
#[tokio::test]
async fn an_enum_value_set_is_listed_in_the_order_the_service_lists_it() {
    let cases: [EnumOrderCase; 5] = [
        (
            "StartCommitmentPurchaseAnalysis",
            "NOT_AN_ANALYSIS_TYPE",
            "commitmentPurchaseAnalysisConfiguration.savingsPlansPurchaseAnalysisConfiguration\
             .analysisType",
            &["CUSTOM_COMMITMENT", "TARGET_AVERAGE_COVERAGE", "MAX_SAVINGS"],
            &["MAX_SAVINGS", "CUSTOM_COMMITMENT", "TARGET_AVERAGE_COVERAGE"],
        ),
        (
            "ProvideAnomalyFeedback",
            "MAYBE",
            "feedback",
            &["NO", "YES", "PLANNED_ACTIVITY"],
            &["YES", "NO", "PLANNED_ACTIVITY"],
        ),
        (
            "GetApproximateUsageRecords",
            "service",
            "approximationDimension",
            &["RESOURCE", "SERVICE"],
            &["SERVICE", "RESOURCE"],
        ),
        (
            "GetSavingsPlansPurchaseRecommendation",
            "",
            "savingsPlansType",
            &[
                "DATABASE_SP",
                "SAGEMAKER_SP",
                "COMPUTE_SP",
                "EC2_INSTANCE_SP",
            ],
            &[
                "COMPUTE_SP",
                "EC2_INSTANCE_SP",
                "SAGEMAKER_SP",
                "DATABASE_SP",
            ],
        ),
        (
            "GetRightsizingRecommendation",
            " CROSS_INSTANCE_FAMILY ",
            "configuration.recommendationTarget",
            &["CROSS_INSTANCE_FAMILY", "SAME_INSTANCE_FAMILY"],
            &["SAME_INSTANCE_FAMILY", "CROSS_INSTANCE_FAMILY"],
        ),
    ];

    let emulator = Emulator::start();
    for (operation, rejected, path, listed, modelled) in cases {
        let (status, answered) = emulator
            .call(operation, &enum_request(operation, rejected))
            .await;
        let message = error_message(&answered);
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (400, "ValidationException"),
            "case {operation:?} ({path}={rejected:?}): expected a 400 ValidationException, got \
             {status}: {answered}"
        );
        assert_eq!(
            message,
            one_violation_report(rejected, path, &enum_requirement(listed)),
            "case {operation:?} ({path}={rejected:?}): expected the value set listed as the \
             service lists it, got {message:?}"
        );

        // The other half: every value the model declares passes the boundary, so the clause
        // above belongs to a value outside the type and not to the member.
        for admitted in modelled {
            let (status, answered) = emulator
                .call(operation, &enum_request(operation, admitted))
                .await;
            let message = error_message(&answered);
            assert!(
                !message.contains("enum value set"),
                "case {operation:?} ({path}={admitted:?}): a modelled value must not fail the \
                 enum-set validator, got {status}: {answered}"
            );
        }
    }
}

/// RULE: where one member's value broke SEVERAL of that member's requirements, the report
/// states the EXPRESSION that value had to match before the bounds on it — the expression is
/// the shape of the value and every bound is a measure of it.
///
/// One row per member and per bound it broke beside its expression: a length floor and a
/// length ceiling, on two shapes that declare both an expression and a length
/// (`smithy_query(query="shape", shape="ZonedDateTime")` and `shape="RecommendationDetailId"`,
/// whose expressions and bounds the comments below carry).
#[tokio::test]
async fn a_members_expression_is_stated_before_the_bounds_on_it() {
    /// The `@pattern` of `ZonedDateTime` (`smithy_query(query="shape",
    /// shape="ZonedDateTime")`, which also declares `@length(min: 20, max: 25)`).
    const ZONED_DATE_TIME_PATTERN: &str = r"^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(([+-]\d\d:\d\d)|Z)$";

    /// The `@pattern` of `RecommendationDetailId` (`smithy_query(query="shape",
    /// shape="RecommendationDetailId")`, which also declares `@length(min: 36, max: 36)`).
    const RECOMMENDATION_DETAIL_ID_PATTERN: &str =
        r"^[\S\s]{8}-[\S\s]{4}-[\S\s]{4}-[\S\s]{4}-[\S\s]{12}$";

    let cases = [
        (
            "a date under the timestamp's length floor",
            "ListCostCategoryDefinitions",
            "EffectiveOn",
            "effectiveOn",
            "2026-01-01",
            ZONED_DATE_TIME_PATTERN,
            "Member must have length greater than or equal to 20",
        ),
        (
            "a sub-second timestamp over its length ceiling",
            "ListCostCategoryDefinitions",
            "EffectiveOn",
            "effectiveOn",
            "2026-01-01T00:00:00.000000+00:00",
            ZONED_DATE_TIME_PATTERN,
            "Member must have length less than or equal to 25",
        ),
        (
            "an id under its fixed length",
            "GetSavingsPlanPurchaseRecommendationDetails",
            "RecommendationDetailId",
            "recommendationDetailId",
            "0f0f0f0f-0f0f",
            RECOMMENDATION_DETAIL_ID_PATTERN,
            "Member must have length greater than or equal to 36",
        ),
        (
            "an id over its fixed length",
            "GetSavingsPlanPurchaseRecommendationDetails",
            "RecommendationDetailId",
            "recommendationDetailId",
            "0f0f0f0f-0f0f-0f0f-0f0f-0f0f0f0f0f0f0000",
            RECOMMENDATION_DETAIL_ID_PATTERN,
            "Member must have length less than or equal to 36",
        ),
    ];

    let emulator = Emulator::start();
    for (label, operation, member, path, rejected, pattern, bound) in cases {
        let (status, answered) = emulator
            .call(operation, &json!({member: rejected}))
            .await;
        let message = error_message(&answered);
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (400, "ValidationException"),
            "case {label:?} ({operation} {member}={rejected:?}): expected a 400 \
             ValidationException, got {status}: {answered}"
        );
        assert_eq!(
            message,
            report(&[
                clause(
                    rejected,
                    path,
                    &format!("Member must satisfy regular expression pattern: {pattern}")
                ),
                clause(rejected, path, bound),
            ]),
            "case {label:?} ({operation} {member}={rejected:?}): expected the expression before \
             the bound, got {message:?}"
        );
    }
}

/// RULE: the sentence that names an enum member and lists the values it supports belongs to
/// the OPERATION that weighs its own members — another operation binding a member of the same
/// enum shape under the same name is refused for it by the front door's generic constraint
/// report, whose clause lists the value set in the order the front door lists it.
///
/// The table spans the enum member (three of the recommendation purchase request's own, one
/// of them nested) on an operation that does NOT state them, and the other direction checks
/// two of them on the operation that does.
#[tokio::test]
async fn an_operations_own_sentence_does_not_reach_another_operations_member() {
    let front_door = [
        (
            "a lookback period outside the enum, on the Savings Plans recommendation",
            json!({
                "SavingsPlansType": "COMPUTE_SP",
                "TermInYears": "ONE_YEAR",
                "PaymentOption": "ALL_UPFRONT",
                "LookbackPeriodInDays": "NINETY_DAYS",
            }),
            "NINETY_DAYS",
            "lookbackPeriodInDays",
            enum_requirement(&["SEVEN_DAYS", "SIXTY_DAYS", "THIRTY_DAYS"]),
        ),
        (
            "a term in years outside the enum, on the Savings Plans recommendation",
            json!({
                "SavingsPlansType": "COMPUTE_SP",
                "TermInYears": "FOUR_YEARS",
                "PaymentOption": "ALL_UPFRONT",
                "LookbackPeriodInDays": "THIRTY_DAYS",
            }),
            "FOUR_YEARS",
            "termInYears",
            enum_requirement(&["THREE_YEARS", "ONE_YEAR"]),
        ),
        (
            "an account scope outside the enum, on the Savings Plans recommendation",
            json!({
                "SavingsPlansType": "COMPUTE_SP",
                "TermInYears": "ONE_YEAR",
                "PaymentOption": "ALL_UPFRONT",
                "LookbackPeriodInDays": "THIRTY_DAYS",
                "AccountScope": "ORGANIZATION",
            }),
            "ORGANIZATION",
            "accountScope",
            enum_requirement(&["PAYER", "LINKED"]),
        ),
    ];

    let emulator = Emulator::start();
    for (label, body, rejected, path, requirement) in front_door {
        let (status, answered) = emulator
            .call("GetSavingsPlansPurchaseRecommendation", &body)
            .await;
        let message = error_message(&answered);
        assert_eq!(
            (status, error_code(&answered).as_str(), message.as_str()),
            (
                400,
                "ValidationException",
                one_violation_report(rejected, path, &requirement).as_str()
            ),
            "case {label:?}: expected the generic constraint report, got {status}: {answered}"
        );
    }

    // The other half: the operation whose own layer weighs those members still words them
    // itself, so the rule is about which operation was addressed and not about the member.
    for (label, body, expected) in [
        (
            "a lookback period outside the enum",
            json!({
                "Service": "Amazon Elastic Compute Cloud - Compute",
                "LookbackPeriodInDays": "NINETY_DAYS",
            }),
            "Invalid LookbackPeriodInDays. Supported value(s): SEVEN_DAYS, THIRTY_DAYS, SIXTY_DAYS",
        ),
        (
            "a term in years outside the enum",
            json!({
                "Service": "Amazon Elastic Compute Cloud - Compute",
                "TermInYears": "FOUR_YEARS",
            }),
            "Invalid TermInYears. Supported value(s): ONE_YEAR, THREE_YEARS",
        ),
    ] {
        let (status, answered) = emulator
            .call("GetReservationPurchaseRecommendation", &body)
            .await;
        let message = error_message(&answered);
        assert_eq!(
            (status, error_code(&answered).as_str(), message.as_str()),
            (400, "ValidationException", expected),
            "case {label:?} (GetReservationPurchaseRecommendation): expected that operation's \
             own sentence, got {status}: {answered}"
        );
    }
}

/// The constraint set the `AnalysisId` element shape declares, in the order a clause states
/// them (`smithy_query(query="shape", shape="AnalysisIds")`: the member targets `AnalysisId`,
/// `@length(36, 36)` and that `@pattern`).
const ANALYSIS_ID_ELEMENT_SET: &str = "Member must have length less than or equal to 36, \
     Member must have length greater than or equal to 36, Member must satisfy regular \
     expression pattern: ^[\\S\\s]{8}-[\\S\\s]{4}-[\\S\\s]{4}-[\\S\\s]{4}-[\\S\\s]{12}$";

/// The constraint set the `RecommendationId` element shape declares (`smithy_query(
/// query="shape", shape="RecommendationIdList")`) — the same bounds and expression on another
/// list, which is why the sets read alike.
const RECOMMENDATION_ID_ELEMENT_SET: &str = ANALYSIS_ID_ELEMENT_SET;

/// The constraint set the `ResourceTagKey` element shape declares that this service STATES
/// (`smithy_query(query="shape", shape="ResourceTagKeyList")`: `@length(1, 128)` and the
/// tagging `@pattern`) — a member the report did not cite, with bounds of its own.
///
/// The two length clauses alone: the tagging `@pattern` is the constraint this service answers
/// with its own sentence ("Tags can only contain letters, numbers, …") rather than as a
/// requirement, so it is no more a clause nested inside this member's set than it is a clause
/// at a reported member.
const RESOURCE_TAG_KEY_ELEMENT_SET: &str = "Member must have length less than or equal to 128, \
     Member must have length greater than or equal to 1";

/// An id of the modelled 36-character form, so a list may hold an element that satisfies
/// every constraint beside one that does not.
const WELL_FORMED_ID: &str = "11111111-2222-3333-4444-555555555555";

/// The same id one character short: 35 characters, so it fails the element shape's `@length`
/// floor and its `@pattern` at once.
const TOO_SHORT_ID: &str = "11111111-2222-3333-4444-55555555555";

/// An ARN of the right shape for the tagging surface. No resource is created: every refusal
/// below happens before any handler resolves one.
const TAGGING_ARN: &str =
    "arn:aws:ce::000000000000:anomalymonitor/11111111-2222-3333-4444-555555555555";

/// The clause a constraint broken by a list's ELEMENTS earns: one error, stated at the list
/// MEMBER, quoting the list the request carried and nesting the element shape's whole set.
fn element_set_report(elements: &[String], member: &str, element_set: &str) -> String {
    format!(
        "1 validation error detected: Value '[{}]' at '{member}' failed to satisfy constraint: \
         Member must satisfy constraint: [{element_set}]",
        elements.join(", ")
    )
}

/// RULE: a constraint broken by an ELEMENT of a list member is refused 400
/// `ValidationException` with ONE validation error stated at the LIST MEMBER — no element
/// position and no `member` step — whose requirement is the whole constraint set the element
/// shape declares nested inside the aggregate wrapper, and whose value is the list the
/// request carried, rendered as a list.
///
/// The table spans the list member (three of them, over three operations, two element shapes
/// and one member the report did not cite), how many elements break a constraint (one, two),
/// how many constraints one element breaks (a length floor and a pattern at once, a ceiling
/// alone), and where the offending element sits among valid ones (alone, after one, before
/// one).
#[tokio::test]
async fn an_element_constraint_is_stated_once_at_the_list_member() {
    /// One row: the request, the list member the clause is stated at, the elements that
    /// member carried and the constraint set its element shape declares.
    struct Case {
        label: &'static str,
        operation: &'static str,
        body: Value,
        member: &'static str,
        elements: Vec<String>,
        element_set: &'static str,
    }

    let over_long_key = "k".repeat(129);
    let cases = [
        Case {
            label: "one id short of the modelled length",
            operation: "ListCommitmentPurchaseAnalyses",
            body: json!({"PageSize": 10, "AnalysisIds": [TOO_SHORT_ID]}),
            member: "analysisIds",
            elements: vec![TOO_SHORT_ID.to_string()],
            element_set: ANALYSIS_ID_ELEMENT_SET,
        },
        Case {
            label: "two ids short of the modelled length",
            operation: "ListCommitmentPurchaseAnalyses",
            body: json!({"PageSize": 10, "AnalysisIds": [TOO_SHORT_ID, TOO_SHORT_ID]}),
            member: "analysisIds",
            elements: vec![TOO_SHORT_ID.to_string(), TOO_SHORT_ID.to_string()],
            element_set: ANALYSIS_ID_ELEMENT_SET,
        },
        Case {
            label: "a well-formed id followed by a short one",
            operation: "ListCommitmentPurchaseAnalyses",
            body: json!({"PageSize": 10, "AnalysisIds": [WELL_FORMED_ID, TOO_SHORT_ID]}),
            member: "analysisIds",
            elements: vec![WELL_FORMED_ID.to_string(), TOO_SHORT_ID.to_string()],
            element_set: ANALYSIS_ID_ELEMENT_SET,
        },
        Case {
            label: "a short id followed by a well-formed one",
            operation: "ListCommitmentPurchaseAnalyses",
            body: json!({"PageSize": 10, "AnalysisIds": [TOO_SHORT_ID, WELL_FORMED_ID]}),
            member: "analysisIds",
            elements: vec![TOO_SHORT_ID.to_string(), WELL_FORMED_ID.to_string()],
            element_set: ANALYSIS_ID_ELEMENT_SET,
        },
        Case {
            label: "a recommendation id short of the modelled length",
            operation: "ListSavingsPlansPurchaseRecommendationGeneration",
            body: json!({"RecommendationIds": [TOO_SHORT_ID]}),
            member: "recommendationIds",
            elements: vec![TOO_SHORT_ID.to_string()],
            element_set: RECOMMENDATION_ID_ELEMENT_SET,
        },
        Case {
            label: "a recommendation id beside a well-formed one",
            operation: "ListSavingsPlansPurchaseRecommendationGeneration",
            body: json!({"RecommendationIds": [WELL_FORMED_ID, TOO_SHORT_ID]}),
            member: "recommendationIds",
            elements: vec![WELL_FORMED_ID.to_string(), TOO_SHORT_ID.to_string()],
            element_set: RECOMMENDATION_ID_ELEMENT_SET,
        },
        Case {
            label: "a tag key past the element ceiling",
            operation: "UntagResource",
            body: json!({"ResourceArn": TAGGING_ARN, "ResourceTagKeys": ["Team", over_long_key]}),
            member: "resourceTagKeys",
            elements: vec!["Team".to_string(), "k".repeat(129)],
            element_set: RESOURCE_TAG_KEY_ELEMENT_SET,
        },
    ];

    let emulator = Emulator::start();
    for case in &cases {
        let (status, answered) = emulator.call(case.operation, &case.body).await;
        let message = error_message(&answered);
        let label = case.label;
        let operation = case.operation;
        assert_eq!(
            (status, error_code(&answered).as_str(), message.as_str()),
            (
                400,
                "ValidationException",
                element_set_report(&case.elements, case.member, case.element_set).as_str()
            ),
            "case {label:?} ({operation}): got {status}: {answered}"
        );
    }

    // The other direction: a list whose every element satisfies the element shape is not
    // refused for its elements at all.
    for (operation, body) in [
        (
            "ListCommitmentPurchaseAnalyses",
            json!({"PageSize": 10, "AnalysisIds": [WELL_FORMED_ID, WELL_FORMED_ID]}),
        ),
        (
            "ListSavingsPlansPurchaseRecommendationGeneration",
            json!({"RecommendationIds": [WELL_FORMED_ID]}),
        ),
    ] {
        let (status, answered) = emulator.call(operation, &body).await;
        let message = error_message(&answered);
        assert!(
            !message.contains("failed to satisfy constraint"),
            "case \"a list of well-formed ids\" ({operation}): it must be admitted, got \
             {status}: {answered}"
        );
    }
}

/// RULE: a clause about a LIST member itself — its own `@length` — states the list the
/// request carried, rendered as a list, rather than a count of the elements it held.
///
/// The table spans the bound broken (the floor, by the empty list the report cites; the
/// ceiling, by a list one element past it) and the list's size, with each published bound
/// itself admitted.
#[tokio::test]
async fn a_list_members_own_length_clause_quotes_the_list() {
    /// `CostAllocationTagKeyList`'s modelled bounds (`smithy_query(query="shape",
    /// shape="CostAllocationTagKeyList")`: `@length(1, 100)`).
    const TAG_KEYS_FLOOR: usize = 1;
    const TAG_KEYS_CEILING: usize = 100;

    let keys: Vec<String> = (0..=TAG_KEYS_CEILING)
        .map(|position| format!("key-{position}"))
        .collect();
    let past_the_ceiling: Vec<&str> = keys.iter().map(String::as_str).collect();
    let cases = [
        (
            "the empty list",
            Vec::new(),
            format!("Member must have length greater than or equal to {TAG_KEYS_FLOOR}"),
        ),
        (
            "one element past the ceiling",
            past_the_ceiling.clone(),
            format!("Member must have length less than or equal to {TAG_KEYS_CEILING}"),
        ),
    ];

    let emulator = Emulator::start();
    for (label, submitted, requirement) in cases {
        let (status, answered) = emulator
            .call("ListCostAllocationTags", &json!({"TagKeys": submitted}))
            .await;
        let message = error_message(&answered);
        let expected = format!(
            "1 validation error detected: Value '[{}]' at 'tagKeys' failed to satisfy \
             constraint: {requirement}",
            submitted.join(", ")
        );
        assert_eq!(
            (status, error_code(&answered).as_str(), message.as_str()),
            (400, "ValidationException", expected.as_str()),
            "case {label:?}: got {status}: {answered}"
        );
        assert!(
            !message.contains(" items"),
            "case {label:?}: a clause states the list, never the walk's count of it, got \
             {message:?}"
        );
    }

    // Each published bound itself is admitted, so the clauses above are about the bound and
    // not about the member.
    for (label, size) in [("the floor", TAG_KEYS_FLOOR), ("the ceiling", TAG_KEYS_CEILING)] {
        let submitted: Vec<&str> = past_the_ceiling[..size].to_vec();
        let (status, answered) = emulator
            .call("ListCostAllocationTags", &json!({"TagKeys": submitted}))
            .await;
        let message = error_message(&answered);
        assert!(
            !message.contains("at 'tagKeys'"),
            "case {label:?}: a list of {size} keys is within the published bounds and must \
             be admitted, got {status}: {answered}"
        );
    }
}

/// RULE: a constraint broken INSIDE a structure element of a list keeps its own full member
/// path and its own clause — the aggregate clause above is about a list of SCALARS, whose
/// elements are what the element shape's constraint set describes.
#[tokio::test]
async fn a_member_inside_a_structure_element_keeps_its_own_path() {
    let cases = [
        (
            "a tag pair's key below its floor",
            json!({"ResourceArn": TAGGING_ARN, "ResourceTags": [{"Key": "", "Value": "finance"}]}),
            "1 validation error detected: Value '' at 'resourceTags.1.member.key' failed to \
             satisfy constraint: Member must have length greater than or equal to 1",
        ),
        (
            "the key of the second tag pair",
            json!({"ResourceArn": TAGGING_ARN, "ResourceTags": [
                {"Key": "Team", "Value": "finance"},
                {"Key": "", "Value": "spend"},
            ]}),
            "1 validation error detected: Value '' at 'resourceTags.2.member.key' failed to \
             satisfy constraint: Member must have length greater than or equal to 1",
        ),
    ];

    let emulator = Emulator::start();
    for (label, body, expected) in cases {
        let (status, answered) = emulator.call("TagResource", &body).await;
        let message = error_message(&answered);
        assert_eq!(
            (status, error_code(&answered).as_str(), message.as_str()),
            (400, "ValidationException", expected),
            "case {label:?}: got {status}: {answered}"
        );
    }
}

/// A request carrying `key` as a dimension key, for each member position a key can arrive
/// at: the operation to call, the member path a clause about it is stated at, and the body.
///
/// The positions span the surface rather than one operation: a filter's own `Dimensions`,
/// the same filter nested inside an `And` (an expression nests, so a key can sit at any
/// depth), the dimension a request names in its own right, and the specification an anomaly
/// monitor watches — which is an `Expression` too, on an operation that is implemented and
/// so goes on to serve the request.
fn dimension_key_positions(key: &str) -> Vec<(&'static str, &'static str, Value)> {
    vec![
        (
            "GetCostAndUsageWithResources",
            "filter.dimensions.key",
            json!({
                "TimePeriod": time_period(),
                "Granularity": "DAILY",
                "Filter": {"Dimensions": {"Key": key, "Values": ["i-0123456789abcdef0"]}},
            }),
        ),
        (
            "GetCostAndUsage",
            "filter.dimensions.key",
            json!({
                "TimePeriod": time_period(),
                "Granularity": "MONTHLY",
                "Metrics": ["UnblendedCost"],
                "Filter": {"Dimensions": {"Key": key, "Values": ["Amazon Elastic Compute Cloud"]}},
            }),
        ),
        (
            "GetCostAndUsage",
            "filter.and.2.member.dimensions.key",
            json!({
                "TimePeriod": time_period(),
                "Granularity": "MONTHLY",
                "Metrics": ["UnblendedCost"],
                "Filter": {"And": [
                    {"Dimensions": {"Key": "SERVICE", "Values": ["Amazon Simple Storage Service"]}},
                    {"Dimensions": {"Key": key, "Values": ["us-east-1"]}},
                ]},
            }),
        ),
        (
            "GetDimensionValues",
            "dimension",
            json!({"TimePeriod": time_period(), "Dimension": key}),
        ),
        (
            "GetTags",
            "filter.dimensions.key",
            json!({
                "TimePeriod": time_period(),
                "Filter": {"Dimensions": {"Key": key, "Values": ["Amazon Route 53"]}},
            }),
        ),
        (
            "CreateAnomalyMonitor",
            "anomalyMonitor.monitorSpecification.dimensions.key",
            json!({"AnomalyMonitor": {
                "MonitorName": "probe",
                "MonitorType": "CUSTOM",
                "MonitorSpecification": {"Dimensions": {"Key": key, "Values": ["123456789012"]}},
            }}),
        ),
    ]
}

/// The `Dimension` values this service admits beyond the ones the bundled model snapshot
/// declares: the set it is judged against
/// (`service::dimension_keys::ADMITTED_VALUES`) less the snapshot's enum
/// (`smithy_query(query="shape", shape="Dimension")`, generated as
/// `ops::types::DIMENSION_VALUES`).
fn values_the_snapshot_lags() -> Vec<&'static str> {
    dimension_keys::ADMITTED_VALUES
        .iter()
        .copied()
        .filter(|admitted| !DIMENSION_VALUES.contains(admitted))
        .collect()
}

/// RULE: a dimension key is admitted against the value set the SERVICE accepts — which is
/// wider than the bundled model snapshot's declaration — and a key outside that set is
/// refused 400 `ValidationException` with the generic constraint report listing that SAME
/// set, at the position the key arrived at.
///
/// The table spans the member position a key can arrive at ([`dimension_key_positions`]) and
/// the rejected value (a plausible-looking key, an admissible value in the wrong case, a
/// near miss, the empty string).
#[tokio::test]
async fn a_dimension_key_outside_the_admitted_set_is_refused_over_that_whole_set() {
    let rejected = [
        ("a plausible key the service does not take", "NOT_A_DIMENSION"),
        ("an admissible value in the wrong case", "service"),
        ("a near miss on an admissible value", "LINKED_ACCOUNTS"),
        ("the empty string", ""),
    ];
    // The admitted set as a refusal LISTS it: the one shared derivation this service hands
    // every enumerated value set through.
    let stated = enum_requirement(&hashed_enum_order(dimension_keys::ADMITTED_VALUES));

    let emulator = Emulator::start();
    for (label, key) in rejected {
        for (operation, path, body) in dimension_key_positions(key) {
            let (status, answered) = emulator.call(operation, &body).await;
            let message = error_message(&answered);
            assert_eq!(
                (status, error_code(&answered).as_str(), message.as_str()),
                (
                    400,
                    "ValidationException",
                    one_violation_report(key, path, &stated).as_str()
                ),
                "case {label:?} ({operation} at {path}, Key={key:?}): got {status}: {answered}"
            );
            // The set a clause advertises is the set the request was judged against, so
            // every value this service admits appears in it.
            for admitted in dimension_keys::ADMITTED_VALUES {
                assert!(
                    message.contains(admitted),
                    "case {label:?} ({operation} at {path}): the advertised set omits \
                     {admitted}, got {message:?}"
                );
            }
        }
    }
}

/// RULE (the other half): every value the service admits passes the boundary at every one of
/// those positions — including the eight the bundled snapshot does not declare, which is the
/// difference this rule is about.
#[tokio::test]
async fn every_admitted_dimension_key_passes_the_boundary() {
    let lagged = values_the_snapshot_lags();
    assert_eq!(
        lagged.len(),
        8,
        "case the values the snapshot lags: expected eight, got {lagged:?}"
    );

    let emulator = Emulator::start();
    for key in dimension_keys::ADMITTED_VALUES {
        for (operation, path, body) in dimension_key_positions(key) {
            let (status, answered) = emulator.call(operation, &body).await;
            let message = error_message(&answered);
            assert!(
                !message.contains("enum value set") && !message.contains(path),
                "case {key:?} ({operation} at {path}): an admitted dimension key must not be \
                 refused, got {status}: {answered}"
            );
        }
    }
}

// ---------------------------------------------------------------------------------------
// WHAT a constraint clause quotes, and WHICH operations word a request's period themselves.
// ---------------------------------------------------------------------------------------

/// The expression Cost Explorer publishes for the shape every member naming one of its own
/// resources targets (a `CostCategoryArn`, a `ResourceArn`): the modelled ARN expression
/// (`smithy_query(query="shape", shape="Arn")`) narrowed to this service's own namespace and
/// without the `^`…`$` pair a whole-value expression is wrapped in. Written out rather than
/// read off the crate, so the text is pinned.
const PUBLISHED_ARN_EXPRESSION: &str =
    r"arn:aws[-a-z0-9]*:(ce):[-a-z0-9]*:[0-9]{12}:[-a-zA-Z0-9/:_]+";

/// The expression Cost Explorer publishes for the date shape both ends of a period target
/// (`smithy_query(query="shape", shape="YearMonthDay")`): the modelled expression without
/// that pair.
const PUBLISHED_DATE_EXPRESSION: &str = r"(\d{4}-\d{2}-\d{2})(T\d{2}:\d{2}:\d{2}Z)?";

/// The expression it publishes for the timestamp shape (`smithy_query(query="shape",
/// shape="ZonedDateTime")`), which is the model's own text, pair included.
const PUBLISHED_TIMESTAMP_EXPRESSION: &str = r"^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(([+-]\d\d:\d\d)|Z)$";

/// The expression it publishes for the recommendation detail id (`smithy_query(query="shape",
/// shape="RecommendationDetailId")`), the model's own text as well.
const PUBLISHED_DETAIL_ID_EXPRESSION: &str =
    r"^[\S\s]{8}-[\S\s]{4}-[\S\s]{4}-[\S\s]{4}-[\S\s]{12}$";

/// The requirement clause a value outside an expression fails, quoting that expression.
fn pattern_requirement(expression: &str) -> String {
    format!("Member must satisfy regular expression pattern: {expression}")
}

/// RULE: the expression a `@pattern` clause quotes is the one the SERVICE publishes for the
/// shape the value was checked against — for an ARN of one of its own resources, the modelled
/// expression narrowed to its namespace and unwrapped; for a period's date, the modelled
/// expression unwrapped; and for every other shape the model's own text, pair included.
///
/// The table spans the shapes (this service's ARN, the period date, the timestamp, the
/// recommendation id), the operations the member is reached through, the member paths
/// (top-level and nested in a period or an anomaly interval), and the form of the rejected
/// value (no ARN at all, a truncated ARN, a date in another order, a month name, a slashed
/// date, text where a timestamp belongs, an id of the right length and the wrong shape).
#[tokio::test]
async fn a_constraint_clause_quotes_the_expression_the_service_publishes() {
    // (case, operation, body, member path, published expression) — each body breaks exactly
    // one constraint, so the report names one validation error.
    let cases: [(&str, &str, Value, &str, &str); 10] = [
        (
            "a cost category ARN that is no ARN",
            "DescribeCostCategoryDefinition",
            json!({"CostCategoryArn": "costcategory-not-an-arn-value"}),
            "costCategoryArn",
            PUBLISHED_ARN_EXPRESSION,
        ),
        (
            "a cost category ARN missing its resource segment",
            "ListCostCategoryResourceAssociations",
            json!({"CostCategoryArn": "arn:aws:ce:us-east-1:000000000000"}),
            "costCategoryArn",
            PUBLISHED_ARN_EXPRESSION,
        ),
        (
            "a cost category ARN on the delete",
            "DeleteCostCategoryDefinition",
            json!({"CostCategoryArn": "costcategory-not-an-arn-value"}),
            "costCategoryArn",
            PUBLISHED_ARN_EXPRESSION,
        ),
        (
            "the ARN of a resource being read for its tags",
            "ListTagsForResource",
            json!({"ResourceArn": "not-an-arn-but-long-enough-value"}),
            "resourceArn",
            PUBLISHED_ARN_EXPRESSION,
        ),
        (
            "the ARN of a resource being tagged",
            "TagResource",
            json!({"ResourceArn": "not-an-arn-but-long-enough-value", "ResourceTags": []}),
            "resourceArn",
            PUBLISHED_ARN_EXPRESSION,
        ),
        (
            "the first date an anomaly was observed",
            "GetAnomalies",
            json!({"DateInterval": {"StartDate": "first-of-the-month"}}),
            "dateInterval.startDate",
            PUBLISHED_DATE_EXPRESSION,
        ),
        (
            "the last date an anomaly was observed",
            "GetAnomalies",
            json!({"DateInterval": {"StartDate": "2026-01-01", "EndDate": "01/02/2026"}}),
            "dateInterval.endDate",
            PUBLISHED_DATE_EXPRESSION,
        ),
        (
            "the start of a savings plans utilization period",
            "GetSavingsPlansUtilizationDetails",
            json!({"TimePeriod": {"Start": "2019/01/01", "End": "2026-02-01"}}),
            "timePeriod.start",
            PUBLISHED_DATE_EXPRESSION,
        ),
        (
            "the end of a usage forecast period",
            "GetUsageForecast",
            json!({
                "TimePeriod": {"Start": "2026-01-01", "End": "Jan-2026"},
                "Granularity": "MONTHLY",
                "Metric": "USAGE_QUANTITY",
            }),
            "timePeriod.end",
            PUBLISHED_DATE_EXPRESSION,
        ),
        (
            "a recommendation detail id of the right length and the wrong shape",
            "GetSavingsPlanPurchaseRecommendationDetails",
            json!({"RecommendationDetailId": "0123456789abcdef0123456789abcdef0123"}),
            "recommendationDetailId",
            PUBLISHED_DETAIL_ID_EXPRESSION,
        ),
    ];

    let emulator = Emulator::start();
    for (case, operation, body, path, expression) in cases {
        let value = submitted_value(&body, path);
        let (status, answered) = emulator.call(operation, &body).await;
        let message = error_message(&answered);
        assert_eq!(
            (status, error_code(&answered).as_str(), message.as_str()),
            (
                400,
                "ValidationException",
                one_violation_report(&value, path, &pattern_requirement(expression)).as_str()
            ),
            "case {case:?} ({operation} {path}={value:?}): expected the clause to quote \
             {expression:?}, got {status}: {answered}"
        );
    }

    // The timestamp shape is reached through an OPTIONAL member, so its row carries the
    // operation's other members as well; asserted the same way.
    let (status, answered) = emulator
        .call(
            "ListCostCategoryDefinitions",
            &json!({"EffectiveOn": "not-a-zoned-date-time"}),
        )
        .await;
    assert_eq!(
        (
            status,
            error_code(&answered).as_str(),
            error_message(&answered).as_str()
        ),
        (
            400,
            "ValidationException",
            one_violation_report(
                "not-a-zoned-date-time",
                "effectiveOn",
                &pattern_requirement(PUBLISHED_TIMESTAMP_EXPRESSION)
            )
            .as_str()
        ),
        "case \"a timestamp that is not one\" (ListCostCategoryDefinitions effectiveOn): \
         expected the model's own expression, pair included, got {status}: {answered}"
    );

    // The other half: a value the modelled expression ADMITS is not refused against it — the
    // published expression is what a clause QUOTES, never a second check at the boundary. Such
    // a value is answered by the READ that follows instead, which for an ARN of this service's
    // namespace naming nothing is this service's `ResourceNotFoundException`
    // (`crate::resource_tagging`, `crate::cost_category_definitions` pin that answer).
    let absent = format!(
        "arn:aws:ce::{}:costcategory/00000000-0000-8000-8000-000000000000",
        engine::emulator_account_id()
    );
    for (case, operation, body) in [
        (
            "an ARN of this service naming no cost category",
            "DescribeCostCategoryDefinition",
            json!({"CostCategoryArn": absent}),
        ),
        (
            "an ARN of this service naming no tagged resource",
            "ListTagsForResource",
            json!({"ResourceArn": absent}),
        ),
    ] {
        let (status, answered) = emulator.call(operation, &body).await;
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (400, "ResourceNotFoundException"),
            "case {case:?} ({operation}): a value the modelled expression admits is answered by \
             the read, not refused against an expression, got {status}: {answered}"
        );
        assert!(
            !error_message(&answered).contains("regular expression pattern"),
            "case {case:?} ({operation}): the read's own refusal states no expression, \
             got {status}: {answered}"
        );
    }
}

/// The value the request carried at `path`, as a clause echoes it: the dotted member path
/// walked over the JSON body, whose keys are the model's own PascalCase spellings.
fn submitted_value(body: &Value, path: &str) -> String {
    let mut at = body;
    for segment in path.split('.') {
        let member = pascal(segment);
        at = at
            .get(&member)
            .unwrap_or_else(|| panic!("the body carries {member} of {path}"));
    }
    at.as_str()
        .unwrap_or_else(|| panic!("the member at {path} is a string"))
        .to_string()
}

/// The operations whose own sentences word a request's time period, from their recorded
/// refusals: the reads that query the cost and usage index over a billing period. Every other
/// report carrying the same `DateInterval` member keeps the generic constraint report, which
/// is what its own recorded refusals show.
const OPERATIONS_WORDING_THEIR_PERIOD: &[&str] = &[
    "GetCostAndUsage",
    "GetCostAndUsageWithResources",
    "GetCostCategories",
    "GetDimensionValues",
    "GetTags",
];
/// The reports that keep the generic constraint report for the same member paths.
const OPERATIONS_KEEPING_THE_PERIOD_REPORT: &[&str] = &[
    "GetUsageForecast",
    "GetSavingsPlansUtilizationDetails",
    "GetCostForecast",
    "GetSavingsPlansUtilization",
    "GetReservationUtilization",
];

/// A request body for `operation` whose every member other than `TimePeriod` is valid, with
/// the period set to `period` when one is given.
fn period_request(operation: &str, period: Option<Value>) -> Value {
    let mut body = match operation {
        "GetCostAndUsage" => json!({"Granularity": "MONTHLY", "Metrics": ["UnblendedCost"]}),
        // `Filter` is required here, and is an `Expression`.
        "GetCostAndUsageWithResources" => json!({
            "Granularity": "MONTHLY",
            "Filter": {"Dimensions": {"Key": "SERVICE", "Values": ["Amazon Simple Storage Service"]}},
        }),
        // `Dimension` is required and targets its own enum.
        "GetDimensionValues" => json!({"Dimension": "SERVICE"}),
        "GetCostForecast" | "GetUsageForecast" => {
            json!({"Granularity": "MONTHLY", "Metric": "USAGE_QUANTITY"})
        }
        "GetCostCategories"
        | "GetTags"
        | "GetSavingsPlansUtilizationDetails"
        | "GetSavingsPlansUtilization"
        | "GetReservationUtilization" => json!({}),
        other => panic!("no request body is defined for {other}"),
    };
    if let Some(period) = period {
        body["TimePeriod"] = period;
    }
    body
}

/// RULE: WHICH refusals of a request's time period are worded in the service's own sentences —
/// the period absent, one of its two ends absent, an end that is not a date — follows the
/// OPERATION the request named and not the member, since every one of these reports binds the
/// same `DateInterval` shape under the same member path: the reads that query the index over a
/// billing period state them, and every other report keeps the front door's generic constraint
/// report naming the member path and the requirement the value failed.
///
/// The table spans both sides of that division (five reports on the keeping side, five on the
/// stating side), which part of the period is at fault, and the form of an end that is no date.
#[tokio::test]
async fn a_time_period_refusal_follows_the_operation_that_words_it() {
    // (case, the period the request carries, the member the report names, the requirement the
    // keeping side states, the sentence the stating side answers)
    let faults: [(&str, Option<Value>, &str, String, String); 5] = [
        (
            "the whole period absent",
            None,
            "timePeriod",
            "Member must not be null".to_string(),
            MISSING_TIME_PERIOD_REFUSAL.to_string(),
        ),
        (
            "the period present without its start",
            Some(json!({"End": "2026-02-01"})),
            "timePeriod.start",
            "Member must not be null".to_string(),
            missing_time_period_end_refusal("Start"),
        ),
        (
            "the period present without its end",
            Some(json!({"Start": "2026-01-01"})),
            "timePeriod.end",
            "Member must not be null".to_string(),
            missing_time_period_end_refusal("End"),
        ),
        (
            "a start written with slashes",
            Some(json!({"Start": "2019/01/01", "End": "2026-02-01"})),
            "timePeriod.start",
            pattern_requirement(PUBLISHED_DATE_EXPRESSION),
            invalid_time_period_date("Start"),
        ),
        (
            "an end naming its month",
            Some(json!({"Start": "2026-01-01", "End": "Jan-2026"})),
            "timePeriod.end",
            pattern_requirement(PUBLISHED_DATE_EXPRESSION),
            invalid_time_period_date("End"),
        ),
    ];

    let emulator = Emulator::start();
    for operation in OPERATIONS_KEEPING_THE_PERIOD_REPORT {
        for (case, period, path, requirement, _) in &faults {
            let body = period_request(operation, period.clone());
            let value = period
                .as_ref()
                .and_then(|_| path.rsplit('.').next())
                .and_then(|end| body["TimePeriod"].get(pascal(end)))
                .and_then(Value::as_str)
                .map_or_else(|| "null".to_string(), |sent| format!("'{sent}'"));
            let (status, answered) = emulator.call(operation, &body).await;
            let message = error_message(&answered);
            assert_eq!(
                (status, error_code(&answered).as_str(), message.as_str()),
                (
                    400,
                    "ValidationException",
                    format!(
                        "1 validation error detected: Value {value} at '{path}' failed to \
                         satisfy constraint: {requirement}"
                    )
                    .as_str()
                ),
                "case {case:?} ({operation}): expected the generic constraint report, \
                 got {status}: {answered}"
            );
        }
    }

    // The other side of the division: the index reads word the same faults themselves, in
    // sentences that carry neither a member path nor any constraint vocabulary.
    for operation in OPERATIONS_WORDING_THEIR_PERIOD {
        for (case, period, path, _, sentence) in &faults {
            let body = period_request(operation, period.clone());
            let (status, answered) = emulator.call(operation, &body).await;
            let message = error_message(&answered);
            assert_eq!(
                (status, error_code(&answered).as_str(), message.as_str()),
                (400, "ValidationException", sentence.as_str()),
                "case {case:?} ({operation}): expected the service's own sentence, \
                 got {status}: {answered}"
            );
            assert!(
                !message.contains(path) && !message.contains("failed to satisfy constraint"),
                "case {case:?} ({operation}): a service sentence names no member path and no \
                 constraint, got {status}: {answered}"
            );
        }
    }
}

/// A member name as the wire spells it, from the lowerCamel segment a validation path carries.
fn pascal(segment: &str) -> String {
    let mut characters = segment.chars();
    characters
        .next()
        .map(|first| first.to_uppercase().chain(characters).collect())
        .unwrap_or_default()
}

//
// The rule is this service's alone — a modelled enum member admits on the wire exactly the
// value set its enum shape declares — so it belongs in this crate rather than in the target
// that links every service crate, whose compiled code has to stay inside the link budget.
// ---------------------------------------------------------------------------------------

/// Every operation whose input carries a `Metric` member, from the model
/// (`smithy_query(query="digest")`: the `Metric` member of `GetCostForecastRequest` and of
/// `GetUsageForecastRequest`, required on both). The `Metrics` members of `GetCostAndUsage`
/// and its siblings are deliberately absent: they target a list of plain strings, not this
/// enum, so no enum value set is checked for them.
const OPERATIONS_WITH_METRIC: &[&str] = &["GetCostForecast", "GetUsageForecast"];

/// The `Metric` value set the wire admits, in the order the MODEL plus this crate's overlay
/// declare it (`smithy_query(query="shape", shape="Metric")` for the first thirteen, and
/// `smithy-model/LOCAL-ADDITIONS.md` for the last four, which the live service accepts and
/// the published snapshot does not declare).
const METRIC_ENUM: &[&str] = &[
    "BLENDED_COST",
    "UNBLENDED_COST",
    "AMORTIZED_COST",
    "NET_UNBLENDED_COST",
    "NET_AMORTIZED_COST",
    "USAGE_QUANTITY",
    "NORMALIZED_USAGE_AMOUNT",
    "LIST_COST",
    "CONTRACTED_COST",
    "BILLED_COST",
    "PUBLIC_EQUIVALENT_BILLED_COST",
    "PUBLIC_ON_DEMAND_COST",
    "ESTIMATED_CONTRACTED_COST",
    "ESTIMATED_SAVINGS_AMOUNT",
    "PUBLIC_EQUIVALENT_EFFECTIVE_COST",
    "EFFECTIVE_COST",
    "RECOMMENDED_COMMITMENT_AMOUNT",
];

/// The same set in the order the SERVICE lists it, from the recorded refusals of a metric
/// outside it — neither the declaration order above nor lexicographic.
const METRIC_LISTED: &[&str] = &[
    "ESTIMATED_SAVINGS_AMOUNT",
    "PUBLIC_EQUIVALENT_EFFECTIVE_COST",
    "EFFECTIVE_COST",
    "BILLED_COST",
    "PUBLIC_EQUIVALENT_BILLED_COST",
    "USAGE_QUANTITY",
    "LIST_COST",
    "UNBLENDED_COST",
    "PUBLIC_ON_DEMAND_COST",
    "NET_UNBLENDED_COST",
    "AMORTIZED_COST",
    "ESTIMATED_CONTRACTED_COST",
    "NET_AMORTIZED_COST",
    "CONTRACTED_COST",
    "BLENDED_COST",
    "RECOMMENDED_COMMITMENT_AMOUNT",
    "NORMALIZED_USAGE_AMOUNT",
];

/// How the boundary constraint report names the member under test. A refusal OF this member
/// carries it; a refusal of anything else, and an answer that is no refusal at all, does not.
const METRIC_MEMBER_CLAUSE: &str = "at 'metric'";

/// A request for `operation` whose every member other than `Metric` is valid, so the metric is
/// the only thing under test. Both inputs require `TimePeriod`, `Granularity` and `Metric`.
fn metric_request(operation: &str, metric: &str) -> Value {
    assert!(
        OPERATIONS_WITH_METRIC.contains(&operation),
        "no request body is defined for {operation}"
    );
    json!({
        "TimePeriod": {"Start": "2026-01-01", "End": "2026-02-01"},
        "Granularity": "MONTHLY",
        "Metric": metric,
    })
}

/// RULE (one half): every value the `Metric` enum admits ([`METRIC_ENUM`], the snapshot's
/// thirteen and the four this crate's overlay adds) is admitted at the boundary and reaches
/// the operation, for every operation that takes the member. The answer the handler then
/// gives is that operation's own business — what is asserted here is that the value was not
/// refused AS A METRIC, so a value the member admits can never be reported as outside its
/// value set.
#[tokio::test]
async fn every_modelled_metric_reaches_the_operation() {
    let emulator = Emulator::start();
    for operation in OPERATIONS_WITH_METRIC {
        for metric in METRIC_ENUM {
            let (status, answered) = emulator.call(operation, &metric_request(operation, metric)).await;
            let code = error_code(&answered);
            let message = error_message(&answered);
            assert_ne!(
                (status, code.as_str()),
                (400, "ValidationException"),
                "case {operation:?} (Metric={metric:?}): a request whose every member is \
                 modelled must not be refused as invalid input, got {status} {code}: {message:?}"
            );
            assert!(
                !message.contains("enum value set"),
                "case {operation:?} (Metric={metric:?}): a modelled metric must not fail the \
                 enum-set validator, got {status} {code}: {message:?}"
            );
            assert!(
                !message.contains(METRIC_MEMBER_CLAUSE),
                "case {operation:?} (Metric={metric:?}): a modelled metric must not be refused \
                 as a constraint violation on the member, got {status} {code}: {message:?}"
            );
        }
    }
}

/// RULE (the other half): a value outside the admitted set is refused 400
/// `ValidationException`, and the report names the member it refused, echoes the value it
/// refused and states the whole admitted value set — so a client is told every metric the
/// member really admits.
#[tokio::test]
async fn a_metric_outside_the_modelled_set_is_refused_against_that_set() {
    let rejected = [
        ("a near miss on an admissible value", "UNBLENDED_COSTS"),
        ("an admissible value in the wrong case", "unblended_cost"),
        ("the empty string", ""),
        ("an admissible value with surrounding whitespace", " LIST_COST "),
        ("a value belonging to a different enum", "SAVINGS_PLANS"),
        // The spelling `GetCostAndUsage$Metrics` takes, which is a list of plain strings
        // rather than this enum: it is not a `Metric` value and is refused as such.
        ("a mixed-case metric name", "UnblendedCost"),
        ("a non-word", "!"),
    ];

    let emulator = Emulator::start();
    for operation in OPERATIONS_WITH_METRIC {
        for (label, metric) in &rejected {
            let (status, answered) = emulator.call(operation, &metric_request(operation, metric)).await;
            let message = error_message(&answered);
            assert_eq!(
                (status, error_code(&answered).as_str()),
                (400, "ValidationException"),
                "case {label:?} ({operation} Metric={metric:?}): expected a 400 \
                 ValidationException, got {status}: {answered}"
            );
            assert!(
                message.contains(METRIC_MEMBER_CLAUSE),
                "case {label:?} ({operation} Metric={metric:?}): the report must name the \
                 member it refused, got {message:?}"
            );
            assert!(
                metric.is_empty() || message.contains(metric),
                "case {label:?} ({operation} Metric={metric:?}): the report must echo the \
                 refused value, got {message:?}"
            );
            for admissible in METRIC_ENUM {
                assert!(
                    message.contains(admissible),
                    "case {label:?} ({operation} Metric={metric:?}): the report must state the \
                     whole admitted value set, and it does not name {admissible:?}: {message:?}"
                );
            }
        }
    }
}

/// The catalog the service crate renders of the `Metric` set carries exactly the admitted
/// value set — the same set the wire admits above, so the two readings of that set cannot
/// drift apart.
///
/// Nothing in the service crate reads `METRIC_VALUES` yet (the operations taking the member
/// are still scaffolded), so this is its only consumer: without it, a later model update could
/// rewrite that catalog with no test noticing. [`METRIC_ENUM`] is therefore to be re-derived
/// from `smithy_query(query="shape", shape="Metric")` plus the overlay's own entries
/// (`smithy-model/LOCAL-ADDITIONS.md`) whenever either changes, and never copied out of
/// `shared_types.rs` — copying the generated catalog into the expectation is what would make
/// this pin unable to fail.
#[test]
fn the_rendered_metric_catalog_is_the_modelled_value_set() {
    let mut rendered =
        service_com_amazonaws_costexplorer_awsinsightsindexservice::ops::types::METRIC_VALUES
            .to_vec();
    rendered.sort_unstable();
    let mut modelled = METRIC_ENUM.to_vec();
    modelled.sort_unstable();
    assert_eq!(
        rendered, modelled,
        "case \"the rendered Metric catalog\": expected the admitted value set {modelled:?}, \
         got {rendered:?}"
    );
}

//
// How a value set is LISTED, on both the positions a member can carry an enumerated type in:
// the member itself, and an element of a collection the member holds. The order belongs to
// the type and is computed from its values, so one type reads alike in either position.
// ---------------------------------------------------------------------------------------

/// RULE: the value set a refusal lists for an enumerated type is stated in the order the
/// service lists that type, whole and in that one order, whichever metric is refused and
/// whichever operation carried it.
///
/// The table spans the rejected value (a near miss, a wrong case, the empty string, a padded
/// admissible value, a value of another enum, a non-word) and the operation (both inputs that
/// carry the member). [`METRIC_LISTED`] is the recorded order, and the set it lists is checked
/// to be exactly [`METRIC_ENUM`] so a row of this table can never pin an order OF ANOTHER SET.
#[tokio::test]
async fn the_metric_value_set_is_listed_whole_in_the_order_the_service_lists_it() {
    let mut listed = METRIC_LISTED.to_vec();
    listed.sort_unstable();
    let mut admitted = METRIC_ENUM.to_vec();
    admitted.sort_unstable();
    assert_eq!(
        listed, admitted,
        "case \"the listed Metric set\": the listed order must hold exactly the admitted \
         values {admitted:?}, got {listed:?}"
    );

    let rejected = [
        ("a near miss on an admissible value", "EFFECTIVE_COSTS"),
        ("an admissible value in the wrong case", "effective_cost"),
        ("the empty string", ""),
        (
            "an admissible value with surrounding whitespace",
            " ESTIMATED_SAVINGS_AMOUNT ",
        ),
        ("a value belonging to a different enum", "ATTRIBUTES"),
        ("a non-word", "?"),
    ];

    let emulator = Emulator::start();
    for operation in OPERATIONS_WITH_METRIC {
        for (label, metric) in &rejected {
            let (status, answered) = emulator
                .call(operation, &metric_request(operation, metric))
                .await;
            let message = error_message(&answered);
            assert_eq!(
                (status, error_code(&answered).as_str()),
                (400, "ValidationException"),
                "case {label:?} ({operation} Metric={metric:?}): expected a 400 \
                 ValidationException, got {status}: {answered}"
            );
            assert_eq!(
                message,
                one_violation_report(metric, "metric", &enum_requirement(METRIC_LISTED)),
                "case {label:?} ({operation} Metric={metric:?}): expected the value set listed \
                 as the service lists it, got {message:?}"
            );
        }
    }
}

/// The operation whose input carries a top-level LIST of an enumerated type, from the model
/// (`smithy_query(query="shape", shape="GetSavingsPlansUtilizationDetailsRequest")`: its
/// `DataType` member targets `SavingsPlansDataTypes`, a list of `SavingsPlansDataType`).
const OPERATION_WITH_AN_ENUM_LIST: &str = "GetSavingsPlansUtilizationDetails";

/// The modelled `SavingsPlansDataType` value set, in the model's own order
/// (`smithy_query(query="shape", shape="SavingsPlansDataType")`).
const SAVINGS_PLANS_DATA_TYPE_ENUM: &[&str] =
    &["ATTRIBUTES", "UTILIZATION", "AMORTIZED_COMMITMENT", "SAVINGS"];

/// The same set in the order the SERVICE lists it, from the recorded refusal of a data type
/// outside it.
const SAVINGS_PLANS_DATA_TYPE_LISTED: &[&str] =
    &["UTILIZATION", "ATTRIBUTES", "SAVINGS", "AMORTIZED_COMMITMENT"];

/// A request for [`OPERATION_WITH_AN_ENUM_LIST`] carrying `data_type` as its list, every
/// other member valid: `TimePeriod` is the only one the input requires.
fn data_type_request(data_type: &[&str]) -> Value {
    json!({
        "TimePeriod": {"Start": "2026-01-01", "End": "2026-02-01"},
        "DataType": data_type,
    })
}

/// The requirement a clause states at a COLLECTION member for a constraint its ELEMENTS
/// broke: the element shape's whole declared set, nested inside the aggregate wrapper.
fn element_enum_requirement(value_set: &[&str]) -> String {
    format!(
        "Member must satisfy constraint: [{}]",
        enum_requirement(value_set)
    )
}

/// RULE: a constraint broken by an ELEMENT of a list is stated once at the list member,
/// quoting the whole list the caller submitted, with the element type's whole value set nested
/// inside the aggregate wrapper AND listed in the same order the service lists that type
/// anywhere else — the element set is read off the model, whose declaration order it is not.
///
/// The table spans the submitted list: one unknown member, an admissible value in the wrong
/// case, two unknown members, an unknown member after an admissible one, an unknown member
/// before one, the empty string and a padded admissible value — every one of them ONE
/// validation error about the one member.
#[tokio::test]
async fn an_element_enum_value_set_is_listed_in_the_order_the_service_lists_it() {
    let rejected: [(&str, &[&str]); 7] = [
        ("one member outside the type", &["NOT_A_DATA_TYPE"]),
        ("an admissible value in the wrong case", &["utilization"]),
        (
            "two members outside the type",
            &["NOT_A_DATA_TYPE", "NOR_IS_THIS_ONE"],
        ),
        (
            "a member outside the type after an admissible one",
            &["ATTRIBUTES", "NOT_A_DATA_TYPE"],
        ),
        (
            "a member outside the type before an admissible one",
            &["NOT_A_DATA_TYPE", "SAVINGS"],
        ),
        ("the empty string", &[""]),
        (
            "an admissible value with surrounding whitespace",
            &[" SAVINGS "],
        ),
    ];

    let emulator = Emulator::start();
    for (label, data_type) in rejected {
        let (status, answered) = emulator
            .call(OPERATION_WITH_AN_ENUM_LIST, &data_type_request(data_type))
            .await;
        let message = error_message(&answered);
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (400, "ValidationException"),
            "case {label:?} (DataType={data_type:?}): expected a 400 ValidationException, got \
             {status}: {answered}"
        );
        assert_eq!(
            message,
            one_violation_report(
                &format!("[{}]", data_type.join(", ")),
                "dataType",
                &element_enum_requirement(SAVINGS_PLANS_DATA_TYPE_LISTED)
            ),
            "case {label:?} (DataType={data_type:?}): expected the element set listed as the \
             service lists that type, got {message:?}"
        );
    }
}

/// RULE (the other half): every value the element type declares is admitted in that list, one
/// at a time and all at once, so the clause above belongs to a value outside the type rather
/// than to the member.
#[tokio::test]
async fn every_modelled_data_type_passes_the_boundary() {
    let emulator = Emulator::start();
    for data_type in SAVINGS_PLANS_DATA_TYPE_ENUM {
        let (status, answered) = emulator
            .call(
                OPERATION_WITH_AN_ENUM_LIST,
                &data_type_request(std::slice::from_ref(data_type)),
            )
            .await;
        let message = error_message(&answered);
        assert!(
            !message.contains("enum value set") && !message.contains("at 'dataType'"),
            "case {data_type:?}: a modelled data type must not be refused, got {status}: \
             {answered}"
        );
    }

    let (status, answered) = emulator
        .call(
            OPERATION_WITH_AN_ENUM_LIST,
            &data_type_request(SAVINGS_PLANS_DATA_TYPE_ENUM),
        )
        .await;
    let message = error_message(&answered);
    assert!(
        !message.contains("enum value set") && !message.contains("at 'dataType'"),
        "case \"every modelled data type at once\": the whole set must be admitted, got \
         {status}: {answered}"
    );
}

// ---------------------------------------------------------------------------
// A constraint broken by an element of a NESTED collection
// ---------------------------------------------------------------------------

/// The `MatchOption` value set as a clause LISTS it, read from the recorded refusal of an
/// unmodelled match option: the order the front door walks its table of the admissible values,
/// which is not the order `smithy_query(query="shape", shape="MatchOption")` declares them in.
const MATCH_OPTION_LISTED: &[&str] = &[
    "CASE_INSENSITIVE",
    "CASE_SENSITIVE",
    "ENDS_WITH",
    "GREATER_THAN_OR_EQUAL",
    "STARTS_WITH",
    "ABSENT",
    "CONTAINS",
    "EQUALS",
];

/// The constraint set the `Value` element shape of every filter `Values` list declares, as a
/// clause nests it (`smithy_query(query="shape", shape="Values")`: the member declares
/// `@length(0, 1024)` and `@pattern ^[\S\s]*$`, published without the pair the model wraps it
/// in).
///
/// EVERY constraint the element shape declares, in the order AWS's element clauses state them
/// — the ceiling, the floor, then the expression — because a refusal carries only the
/// constraints that failed while the clause states the whole set.
const FILTER_VALUE_ELEMENT_SET: &str = "Member must have length less than or equal to 1024, \
     Member must have length greater than or equal to 0, Member must satisfy regular \
     expression pattern: [\\S\\s]*";

/// An ARN of the right shape for a monitor reference. No monitor is created: every refusal
/// below happens before any handler resolves one.
const MONITOR_REFERENCE_ARN: &str =
    "arn:aws:ce::000000000000:anomalymonitor/22222222-3333-4444-5555-666666666666";

/// A `CreateAnomalySubscription` body whose `ThresholdExpression` is `expression`, every
/// other member of the subscription valid: the four the shape requires.
fn threshold_subscription(expression: Value) -> Value {
    json!({"AnomalySubscription": {
        "SubscriptionName": "element-clause-probe",
        "MonitorArnList": [MONITOR_REFERENCE_ARN],
        "Subscribers": [{"Address": "ops@example.com", "Type": "EMAIL"}],
        "Frequency": "DAILY",
        "ThresholdExpression": expression,
    }})
}

/// A `CreateAnomalyMonitor` body for a customer managed monitor whose `MonitorSpecification`
/// is `specification`, every other member valid: the two the shape requires.
fn custom_monitor(specification: Value) -> Value {
    json!({"AnomalyMonitor": {
        "MonitorName": "element-clause-probe",
        "MonitorType": "CUSTOM",
        "MonitorSpecification": specification,
    }})
}

/// RULE: a constraint broken by a scalar ELEMENT of a LIST member is stated ONCE at the LIST
/// member — no element position and no `member` step — quoting the whole list the request
/// carried and nesting EVERY constraint the element shape declares, at whatever DEPTH of the
/// request that list sits.
///
/// The depth is the point: the clause a list nested inside a structure earns is the clause a
/// top-level list earns, because the rule is about the member's TYPE and not about where the
/// member sits. The table spans what the rule generalises over — the operation, the structure
/// the list is declared by (each of the four filter selectors), the nesting the request reaches
/// it through (a selector of its own, one under an `And`, one under a `Not`), the kind of
/// constraint broken (an enumerated value set, a length ceiling) and the number and position of
/// the offending elements.
#[tokio::test]
async fn an_element_constraint_of_a_nested_collection_is_stated_at_its_own_collection() {
    /// One row: the request, the list member the clause is stated at, the elements that member
    /// carried and the constraint set its element shape declares.
    struct Case {
        label: &'static str,
        operation: &'static str,
        body: Value,
        member: &'static str,
        elements: Vec<String>,
        element_set: String,
    }

    let match_option_set = enum_requirement(MATCH_OPTION_LISTED);
    let over_long_value = "v".repeat(1025);
    let cases = [
        Case {
            label: "an unmodelled match option on a threshold's product attributes",
            operation: "CreateAnomalySubscription",
            body: threshold_subscription(json!({
                "ProductAttributes": {"Key": "model", "MatchOptions": ["GREATER_THAN"]}
            })),
            member: "anomalySubscription.thresholdExpression.productAttributes.matchOptions",
            elements: vec!["GREATER_THAN".to_string()],
            element_set: match_option_set.clone(),
        },
        Case {
            label: "an unmodelled match option on a threshold's dimensions",
            operation: "CreateAnomalySubscription",
            body: threshold_subscription(json!({
                "Dimensions": {
                    "Key": "ANOMALY_TOTAL_IMPACT_ABSOLUTE",
                    "MatchOptions": ["GREATER_THAN_OR_EQUAL", "GREATER_THAN"],
                    "Values": ["100"],
                }
            })),
            member: "anomalySubscription.thresholdExpression.dimensions.matchOptions",
            elements: vec![
                "GREATER_THAN_OR_EQUAL".to_string(),
                "GREATER_THAN".to_string(),
            ],
            element_set: match_option_set.clone(),
        },
        Case {
            label: "an unmodelled match option on cost categories under an And",
            operation: "CreateAnomalySubscription",
            body: threshold_subscription(json!({
                "And": [{"CostCategories": {"Key": "team", "MatchOptions": ["LIKE", "EQUALS"]}}]
            })),
            member: "anomalySubscription.thresholdExpression.and.1.member.costCategories.\
                     matchOptions",
            elements: vec!["LIKE".to_string(), "EQUALS".to_string()],
            element_set: match_option_set.clone(),
        },
        Case {
            label: "an unmodelled match option on tags under a Not",
            operation: "CreateAnomalySubscription",
            body: threshold_subscription(json!({
                "Not": {"Tags": {"Key": "team", "MatchOptions": ["ABSENT", "ANYTHING"]}}
            })),
            member: "anomalySubscription.thresholdExpression.not.tags.matchOptions",
            elements: vec!["ABSENT".to_string(), "ANYTHING".to_string()],
            element_set: match_option_set.clone(),
        },
        Case {
            label: "a tag value past the element ceiling in a monitor specification",
            operation: "CreateAnomalyMonitor",
            body: custom_monitor(json!({
                "Tags": {"Key": "team", "Values": [over_long_value.clone()]}
            })),
            member: "anomalyMonitor.monitorSpecification.tags.values",
            elements: vec![over_long_value.clone()],
            element_set: FILTER_VALUE_ELEMENT_SET.to_string(),
        },
        Case {
            label: "a well-formed value followed by one past the ceiling",
            operation: "CreateAnomalyMonitor",
            body: custom_monitor(json!({
                "CostCategories": {
                    "Key": "team",
                    "Values": ["finance", over_long_value.clone()],
                }
            })),
            member: "anomalyMonitor.monitorSpecification.costCategories.values",
            elements: vec!["finance".to_string(), over_long_value.clone()],
            element_set: FILTER_VALUE_ELEMENT_SET.to_string(),
        },
        Case {
            label: "an unmodelled match option in a monitor specification",
            operation: "CreateAnomalyMonitor",
            body: custom_monitor(json!({
                "Tags": {"Key": "team", "MatchOptions": ["MATCHES"]}
            })),
            member: "anomalyMonitor.monitorSpecification.tags.matchOptions",
            elements: vec!["MATCHES".to_string()],
            element_set: match_option_set.clone(),
        },
    ];

    let emulator = Emulator::start();
    for case in &cases {
        let (status, answered) = emulator.call(case.operation, &case.body).await;
        let message = error_message(&answered);
        let label = case.label;
        let operation = case.operation;
        assert_eq!(
            (status, error_code(&answered).as_str(), message.as_str()),
            (
                400,
                "ValidationException",
                element_set_report(&case.elements, case.member, &case.element_set).as_str()
            ),
            "case {label:?} ({operation}): got {status}: {answered}"
        );
    }
}

// ---------------------------------------------------------------------------
// A collection member's own length bound
// ---------------------------------------------------------------------------

/// The elements the largest collection of this model admits (`smithy_query(query="shape",
/// shape="ProductAttributeValueList")`: a list of `Value` with `@length(1, 6000)`).
const MAX_PRODUCT_ATTRIBUTE_VALUES: usize = 6_000;

/// A `CreateAnomalySubscription` body whose threshold filters on product attribute values
/// `<prefix><position>`, `count` of them.
fn threshold_on_product_attribute_values(prefix: &str, count: usize) -> (Value, Vec<String>) {
    let values: Vec<String> = (0..count).map(|at| format!("{prefix}{at}")).collect();
    let body = threshold_subscription(json!({
        "ProductAttributes": {"Key": "model", "Values": values.clone()}
    }));
    (body, values)
}

/// RULE: the clause a collection member's OWN `@length` earns quotes the collection the
/// request carried — its elements in position order, comma-separated, in brackets — however
/// many elements the collection the model declares admits, rather than the element count the
/// framework summarises such a value as.
///
/// The table spans what the rule generalises over: how far past the declared maximum the list
/// is (one element, several) and how long each element is (a short one, a longer one), so the
/// rendering a clause quotes runs past both the element count and the byte ceiling a walk
/// keeps a rendering under by default.
#[tokio::test]
async fn a_collection_past_its_own_maximum_is_refused_quoting_what_was_sent() {
    let emulator = Emulator::start();
    let member = "anomalySubscription.thresholdExpression.productAttributes.values";
    let requirement =
        format!("Member must have length less than or equal to {MAX_PRODUCT_ATTRIBUTE_VALUES}");
    for (label, prefix, count) in [
        (
            "one element past the maximum",
            "m",
            MAX_PRODUCT_ATTRIBUTE_VALUES + 1,
        ),
        (
            "several elements past the maximum",
            "m",
            MAX_PRODUCT_ATTRIBUTE_VALUES + 9,
        ),
        (
            "a longer element, one past the maximum",
            "a-model-of-some-provider-",
            MAX_PRODUCT_ATTRIBUTE_VALUES + 1,
        ),
    ] {
        let (body, values) = threshold_on_product_attribute_values(prefix, count);
        let (status, answered) = emulator.call("CreateAnomalySubscription", &body).await;
        let message = error_message(&answered);
        let expected = one_violation_report(
            &format!("[{}]", values.join(", ")),
            member,
            &requirement,
        );
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (400, "ValidationException"),
            "case {label:?}: got {status}: {}",
            &message[..message.len().min(200)]
        );
        assert!(
            message == expected,
            "case {label:?}: expected the {} byte report quoting all {count} elements, got a {} \
             byte message starting {}",
            expected.len(),
            message.len(),
            &message[..message.len().min(200)]
        );
    }

    // The other direction: a list AT its declared maximum is not refused at that member, so the
    // clauses above belong to the length the request carried rather than to the member.
    let (body, _) = threshold_on_product_attribute_values("m", MAX_PRODUCT_ATTRIBUTE_VALUES);
    let (status, answered) = emulator.call("CreateAnomalySubscription", &body).await;
    let message = error_message(&answered);
    assert!(
        !message.contains(member),
        "case \"a list at its maximum\": a list the model admits must not be refused, got \
         {status} with a message starting {}",
        &message[..message.len().min(200)]
    );
}

/// RULE (the other direction): a list whose every element satisfies its element shape is NOT
/// refused at that member, so the clauses above belong to the elements rather than to the
/// member.
#[tokio::test]
async fn a_nested_collection_of_admissible_elements_is_not_refused() {
    let emulator = Emulator::start();
    for option in MATCH_OPTION_VALUES {
        let body = custom_monitor(json!({
            "Tags": {"Key": "team", "MatchOptions": [option], "Values": ["finance"]}
        }));
        let (status, answered) = emulator.call("CreateAnomalyMonitor", &body).await;
        let message = error_message(&answered);
        assert!(
            !message.contains("matchOptions") && !message.contains("tags.values"),
            "case {option:?}: a modelled match option must not be refused, got {status}: \
             {answered}"
        );
    }

    // The longest and the shortest value the element shape admits, and the whole value set at
    // once: each is within the element bounds, so none of them is refused at the list.
    let longest = "v".repeat(1024);
    for (label, values) in [
        ("the empty value", vec![String::new()]),
        ("the longest value the element admits", vec![longest]),
        (
            "several admissible values",
            vec!["finance".to_string(), "ops".to_string()],
        ),
    ] {
        let body = custom_monitor(json!({"Tags": {"Key": "team", "Values": values}}));
        let (status, answered) = emulator.call("CreateAnomalyMonitor", &body).await;
        let message = error_message(&answered);
        assert!(
            !message.contains("tags.values"),
            "case {label:?}: an admissible value list must not be refused, got {status}: \
             {answered}"
        );
    }
}

// ---------------------------------------------------------------------------
// The modelled expression the boundary declares and cannot compile
// ---------------------------------------------------------------------------

/// The class Cost Explorer PUBLISHES for `CostCategoryName` and `CostCategoryValue`, the two
/// shapes a cost category's own labels target, as a clause quotes it: the shape's declared
/// `@pattern` (`smithy_query(query="shape", shape="CostCategoryName")`) with `:` inside its
/// character class, which is the class the service enforces and reports.
const COST_CATEGORY_LABEL_PATTERN: &str = r"^(?! )[\p{L}\p{N}\p{Z}-_:]*(?<! )$";

/// A `CreateCostCategoryDefinition` body named `label`, every other member valid: the two the
/// input requires beside the name.
fn definition_named(label: &str) -> Value {
    json!({
        "Name": label,
        "RuleVersion": "CostCategoryExpression.v1",
        "Rules": [{"Value": "finance", "Rule": {
            "Dimensions": {"Key": "LINKED_ACCOUNT", "Values": ["000000000000"]}
        }}],
    })
}

/// A `CreateAnomalySubscription` body whose threshold selects on a cost category keyed `label`.
fn threshold_on_a_cost_category(label: &str) -> Value {
    threshold_subscription(json!({"CostCategories": {"Key": label}}))
}

/// The same, with that selector nested one `And` step down — an `Expression` nests, so the
/// member is reached at any depth.
fn threshold_on_a_nested_cost_category(label: &str) -> Value {
    threshold_subscription(json!({"And": [{"CostCategories": {"Key": label}}]}))
}

/// RULE: a member whose modelled `@pattern` the boundary's engine cannot compile is still held
/// to the class the service PUBLISHES for that member's shape — refused 400
/// `ValidationException` with the constraint report naming the member, the value and that same
/// published class — at whatever depth of the request the member sits, rather than being
/// admitted into a handler and answered there.
///
/// The table spans the positions the rule generalises over (a member of an operation's own
/// input, the same shape reached inside a filter expression's `CostCategories`, and one nested
/// under an `And`) and the ways the expression is broken (a leading space, a trailing space,
/// and a character the class does not admit), beside the other direction: a label whose
/// punctuation the published class does name, which no operation refuses.
#[tokio::test]
async fn a_label_is_held_to_the_expression_the_boundary_cannot_compile() {
    /// One position a cost category label arrives at: the operation that carries it, the member
    /// path a clause about it is stated at, and a request carrying `label` there.
    struct Position {
        label: &'static str,
        operation: &'static str,
        member: &'static str,
        body: fn(&str) -> Value,
    }

    let positions = [
        Position {
            label: "the name a definition is created with",
            operation: "CreateCostCategoryDefinition",
            member: "name",
            body: definition_named,
        },
        Position {
            label: "a cost category key inside a filter expression",
            operation: "CreateAnomalySubscription",
            member: "anomalySubscription.thresholdExpression.costCategories.key",
            body: threshold_on_a_cost_category,
        },
        Position {
            label: "a cost category key nested under an And",
            operation: "CreateAnomalySubscription",
            member: "anomalySubscription.thresholdExpression.and.1.member.costCategories.key",
            body: threshold_on_a_nested_cost_category,
        },
    ];
    // Each way the expression is broken: the look-ahead, the look-behind, and the class — the
    // last with a character from either side of the punctuation the class admits.
    let refused = [" finance", "finance ", "probe!key", "probe@key"];

    let emulator = Emulator::start();
    for position in &positions {
        let Position {
            label,
            operation,
            member,
            body,
        } = position;
        for value in refused {
            let (status, answered) = emulator.call(operation, &body(value)).await;
            let message = error_message(&answered);
            assert_eq!(
                (status, error_code(&answered).as_str(), message.as_str()),
                (
                    400,
                    "ValidationException",
                    one_violation_report(
                        value,
                        member,
                        &format!(
                            "Member must satisfy regular expression pattern: \
                             {COST_CATEGORY_LABEL_PATTERN}"
                        )
                    )
                    .as_str()
                ),
                "case {label:?} with {value:?}: got {status}: {answered}"
            );
        }
    }

    // The other direction: a label the expression admits is not refused at that member, so the
    // clauses above belong to the value rather than to the member. The characters are the ones
    // the class the service publishes admits beside its letters, numbers and separators — the
    // `:` among them, which the checked-in shape's own class does not name.
    for (label, value) in [
        ("a plain label", "finance"),
        ("a label with each punctuation character the class names", "Team-1_x:9"),
        ("a label whose only punctuation is the colon", "team:finance"),
    ] {
        for (operation, body) in [
            ("CreateCostCategoryDefinition", definition_named as fn(&str) -> Value),
            ("CreateAnomalySubscription", threshold_on_a_cost_category),
        ] {
            let (status, answered) = emulator.call(operation, &body(value)).await;
            let message = error_message(&answered);
            assert!(
                !message.contains("regular expression pattern"),
                "case {label:?} ({value:?}) at {operation}: an admitted label must not be \
                 refused, got {status}: {answered}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// The untagging surface's own sentence
// ---------------------------------------------------------------------------

/// RULE: a tag key the untagging surface is handed with no characters at all is refused in the
/// service's OWN words, which name the member class and the value it rejects and quote no
/// constraint — while a key that breaks a length BOUND keeps the generic constraint report
/// stated at the key list.
///
/// The table spans the position of the empty key in the list and the number of keys beside it,
/// and the other direction (a key at the floor itself, which is admitted).
#[tokio::test]
async fn an_empty_untag_key_is_refused_in_the_services_own_words() {
    let cases = [
        ("the only key", vec![""]),
        ("the first of two keys", vec!["", "Team"]),
        ("the last of two keys", vec!["Team", ""]),
        ("two empty keys", vec!["", ""]),
    ];

    let emulator = Emulator::start();
    for (label, keys) in cases {
        let (status, answered) = emulator
            .call(
                "UntagResource",
                &json!({"ResourceArn": TAGGING_ARN, "ResourceTagKeys": keys}),
            )
            .await;
        let message = error_message(&answered);
        assert_eq!(
            (status, error_code(&answered).as_str(), message.as_str()),
            (400, "ValidationException", EMPTY_TAG_KEY_REFUSAL),
            "case {label:?}: got {status}: {answered}"
        );
    }

    // A key of exactly the floor is admitted, so the sentence above is about the empty value
    // rather than about the member.
    let (status, answered) = emulator
        .call(
            "UntagResource",
            &json!({"ResourceArn": TAGGING_ARN, "ResourceTagKeys": ["T"]}),
        )
        .await;
    let message = error_message(&answered);
    assert!(
        message != EMPTY_TAG_KEY_REFUSAL,
        "case \"a key of exactly the floor\": a one-character key is not empty, got {status}: \
         {answered}"
    );
}

// ---------------------------------------------------------------------------
// The query members: a filter's selectors and a sort definition's order
// ---------------------------------------------------------------------------

/// A `GetCostAndUsage` body over [`time_period`], selecting one cost metric at a month's
/// granularity, with `filter` as its `Filter` when one is given.
///
/// Those three are the members the input requires (`smithy_query(query="operation",
/// operation="GetCostAndUsage")`), kept valid so the filter is the only thing under test.
fn cost_and_usage_request(filter: Option<Value>) -> Value {
    let mut body = json!({
        "TimePeriod": time_period(),
        "Granularity": "MONTHLY",
        "Metrics": [COST_METRIC],
    });
    if let Some(filter) = filter {
        body["Filter"] = filter;
    }
    body
}

/// The metric the reports below select, in the spelling the member's own documentation
/// publishes (`smithy_query(query="doc", shape="GetCostAndUsageRequest", member="Metrics")`).
const COST_METRIC: &str = "UnblendedCost";

/// The one period [`time_period`]'s window is cut into at a month's granularity, reported
/// with the cost this emulator has recorded over it.
fn zero_cost_month() -> Value {
    json!([{
        "TimePeriod": {"Start": "2024-01-01", "End": "2024-02-01"},
        "Total": {COST_METRIC: {"Amount": INCURRED_AMOUNT, "Unit": BILLING_CURRENCY}},
        "Groups": [],
        "Estimated": ESTIMATED_FIGURES,
    }])
}

/// A `CostCategories` selector on `key`, matching one value.
fn cost_category_filter(key: &str) -> Value {
    json!({"CostCategories": {"Key": key, "Values": ["finance"]}})
}

/// RULE: a cost category filter key is a SELECTOR of cost rather than the name of a cost
/// category this account defines, so the bounds the cost category NAME shape declares are
/// not applied to it: a key no cost category matches is answered with the report for the
/// window — every period reporting the cost accrued in it, which is none — instead of being
/// refused.
///
/// The table spans what the rule generalises over: the length of the key (one character, the
/// longest the name shape admits, one past that bound, far past it), its characters, and the
/// depth of the selector in the expression (a filter's own, one under an `And`, one under a
/// `Not`) — the nesting included because an `Expression` nests, so a key arrives at any
/// depth.
#[tokio::test]
async fn a_cost_category_filter_key_outside_the_name_bounds_is_served_rather_than_refused() {
    let at_the_ceiling = "k".repeat(50);
    let past_the_ceiling = "k".repeat(51);
    let far_past_the_ceiling = "k".repeat(200);
    let cases = [
        ("a single character", cost_category_filter("f")),
        (
            "the longest key the name shape admits",
            cost_category_filter(&at_the_ceiling),
        ),
        (
            "one character past that bound",
            cost_category_filter(&past_the_ceiling),
        ),
        (
            "far past that bound",
            cost_category_filter(&far_past_the_ceiling),
        ),
        (
            "a key of letters, digits and separators",
            cost_category_filter("Team spend-1_x"),
        ),
        (
            "a key past the bound under an And",
            json!({"And": [cost_category_filter(&past_the_ceiling)]}),
        ),
        (
            "a key past the bound under a Not",
            json!({"Not": cost_category_filter(&past_the_ceiling)}),
        ),
        (
            "a key past the bound beside a dimension the service admits",
            json!({"And": [
                cost_category_filter(&past_the_ceiling),
                {"Dimensions": {"Key": "SERVICE", "Values": ["AmazonEC2"]}},
            ]}),
        ),
    ];

    let emulator = Emulator::start();
    for (case, filter) in cases {
        let (status, answered) = emulator
            .call("GetCostAndUsage", &cost_and_usage_request(Some(filter)))
            .await;
        assert_eq!(
            (status, &answered["ResultsByTime"]),
            (200, &zero_cost_month()),
            "case {case:?}: expected the report for the window, got {status}: {answered}"
        );
        assert_eq!(
            answered["DimensionValueAttributes"],
            json!([]),
            "case {case:?}: expected no dimension value attributes, got {answered}"
        );
    }
}

/// RULE: a report answers over the periods its granularity cuts its window into — one period
/// per month, day or hour the window covers — each period stating the cost accrued in it for
/// every metric the request selected, and no period reaching past the window.
///
/// The table spans the three widths the modelled `Granularity` set declares, a window of one
/// period and of several, and the metrics selected (one, several, and one whose amount is
/// usage rather than money, which is reported in a different unit).
#[tokio::test]
async fn a_report_answers_over_the_periods_its_granularity_names() {
    /// One row: the granularity, the window, the metrics selected, and the periods the
    /// report must answer over as `(start, end)`.
    struct Case {
        label: &'static str,
        granularity: &'static str,
        period: Value,
        metrics: Vec<&'static str>,
        periods: Vec<(&'static str, &'static str)>,
    }

    let cases = [
        Case {
            label: "one month",
            granularity: "MONTHLY",
            period: json!({"Start": "2024-01-01", "End": "2024-02-01"}),
            metrics: vec![COST_METRIC],
            periods: vec![("2024-01-01", "2024-02-01")],
        },
        Case {
            label: "three months, several metrics",
            granularity: "MONTHLY",
            period: json!({"Start": "2024-01-01", "End": "2024-04-01"}),
            metrics: vec![COST_METRIC, "BlendedCost", "UsageQuantity"],
            periods: vec![
                ("2024-01-01", "2024-02-01"),
                ("2024-02-01", "2024-03-01"),
                ("2024-03-01", "2024-04-01"),
            ],
        },
        Case {
            label: "days, over a leap day",
            granularity: "DAILY",
            period: json!({"Start": "2024-02-28", "End": "2024-03-01"}),
            metrics: vec![COST_METRIC],
            periods: vec![("2024-02-28", "2024-02-29"), ("2024-02-29", "2024-03-01")],
        },
        Case {
            label: "hours",
            granularity: "HOURLY",
            period: json!({"Start": "2024-01-01T00:00:00Z", "End": "2024-01-01T02:00:00Z"}),
            metrics: vec![COST_METRIC],
            periods: vec![
                ("2024-01-01T00:00:00Z", "2024-01-01T01:00:00Z"),
                ("2024-01-01T01:00:00Z", "2024-01-01T02:00:00Z"),
            ],
        },
    ];

    let emulator = Emulator::start();
    for case in &cases {
        let body = json!({
            "TimePeriod": case.period,
            "Granularity": case.granularity,
            "Metrics": case.metrics,
        });
        let answered = emulator.ok("GetCostAndUsage", &body).await;
        let label = case.label;
        let expected: Vec<Value> = case
            .periods
            .iter()
            .map(|(start, end)| {
                let total: serde_json::Map<String, Value> = case
                    .metrics
                    .iter()
                    .map(|metric| {
                        let unit = if *metric == "UsageQuantity" {
                            MIXED_USAGE_UNIT
                        } else {
                            BILLING_CURRENCY
                        };
                        (
                            (*metric).to_string(),
                            json!({"Amount": INCURRED_AMOUNT, "Unit": unit}),
                        )
                    })
                    .collect();
                json!({
                    "TimePeriod": {"Start": start, "End": end},
                    "Total": total,
                    "Groups": [],
                    "Estimated": ESTIMATED_FIGURES,
                })
            })
            .collect();
        assert_eq!(
            answered["ResultsByTime"],
            json!(expected),
            "case {label:?}: expected a period per {} of the window, got {answered}",
            case.granularity
        );
    }
}

/// RULE: a filter selector whose key is an empty string beside a non-empty value list is
/// refused 400 `ValidationException` with Cost Explorer's own sentence for that selector —
/// which names neither the values, nor the member path, nor the operation — while an empty
/// key with no values beside it is a filter the service admits.
///
/// The table spans what the rule generalises over: the selector whose key is empty
/// (`CostCategories` and `Tags`, the two whose key is free text), the number of values beside
/// it, the depth of the selector in the expression, and the operation the filter arrived at.
#[tokio::test]
async fn an_empty_filter_key_beside_values_takes_the_services_own_sentence() {
    let cases = [
        (
            "a cost category selector",
            "GetCostAndUsage",
            json!({"CostCategories": {"Key": "", "Values": ["finance"]}}),
            "CostCategories",
        ),
        (
            "a cost category selector with several values",
            "GetCostAndUsage",
            json!({"CostCategories": {"Key": "", "Values": ["finance", "ops"]}}),
            "CostCategories",
        ),
        (
            "a tag selector",
            "GetCostAndUsage",
            json!({"Tags": {"Key": "", "Values": ["team"]}}),
            "Tags",
        ),
        (
            "a selector under an And",
            "GetCostAndUsage",
            json!({"And": [{"CostCategories": {"Key": "", "Values": ["finance"]}}]}),
            "CostCategories",
        ),
        (
            "a selector under a Not",
            "GetCostAndUsage",
            json!({"Not": {"Tags": {"Key": "", "Values": ["team"]}}}),
            "Tags",
        ),
        (
            "the same filter at the cost category read",
            "GetCostCategories",
            json!({"CostCategories": {"Key": "", "Values": ["finance"]}}),
            "CostCategories",
        ),
    ];

    let emulator = Emulator::start();
    for (case, operation, filter, selector) in cases {
        let body = match operation {
            "GetCostCategories" => json!({"TimePeriod": time_period(), "Filter": filter}),
            _ => cost_and_usage_request(Some(filter)),
        };
        let (status, answered) = emulator.call(operation, &body).await;
        assert_eq!(
            (
                status,
                error_code(&answered).as_str(),
                error_message(&answered).as_str()
            ),
            (
                400,
                "ValidationException",
                empty_filter_key_refusal(selector).as_str()
            ),
            "case {case:?} ({operation}): got {status}: {answered}"
        );
    }

    // The other direction: an empty key with nothing to match against it is the filter the
    // selector's own documentation admits, so it is served rather than refused.
    for (case, filter) in [
        ("an empty cost category key alone", json!({"CostCategories": {"Key": ""}})),
        (
            "an empty cost category key with an empty value list",
            json!({"CostCategories": {"Key": "", "Values": []}}),
        ),
        ("an empty tag key alone", json!({"Tags": {"Key": ""}})),
    ] {
        let (status, answered) = emulator
            .call("GetCostAndUsage", &cost_and_usage_request(Some(filter)))
            .await;
        assert_eq!(
            (status, &answered["ResultsByTime"]),
            (200, &zero_cost_month()),
            "case {case:?}: expected the report for the window, got {status}: {answered}"
        );
    }
}

/// RULE: a report answers the breakdown the request asked for as its own
/// `GroupDefinitions` — "the groups that are specified by the Filter or GroupBy parameters in
/// the request" — and a period in which no cost was accrued includes no group, whether or not
/// a breakdown was asked for.
///
/// The table spans the breakdown asked for: none, one group definition, and two (the most
/// the member's own documentation admits, "up to two different groups"), by a dimension and by
/// a cost category.
#[tokio::test]
async fn a_report_answers_the_breakdown_the_request_asked_for() {
    let cases = [
        ("no breakdown at all", Value::Null),
        (
            "one group definition",
            json!([{"Type": "DIMENSION", "Key": "SERVICE"}]),
        ),
        (
            "two group definitions",
            json!([
                {"Type": "DIMENSION", "Key": "SERVICE"},
                {"Type": "COST_CATEGORY", "Key": "finance"},
            ]),
        ),
    ];

    let emulator = Emulator::start();
    for (case, group_by) in cases {
        let mut body = cost_and_usage_request(None);
        if !group_by.is_null() {
            body["GroupBy"] = group_by.clone();
        }
        let answered = emulator.ok("GetCostAndUsage", &body).await;
        assert_eq!(
            answered["GroupDefinitions"],
            group_by,
            "case {case:?}: expected the breakdown reported back, got {answered}"
        );
        let groups: Vec<Value> = answered["ResultsByTime"]
            .as_array()
            .expect("the report carries its periods")
            .iter()
            .map(|period| period["Groups"].clone())
            .collect();
        assert_eq!(
            groups,
            vec![json!([])],
            "case {case:?}: expected no group in a period with no cost accrued, got {answered}"
        );
    }
}

/// RULE: a window holding more periods than one page carries is answered one page at a time:
/// the page names the period the next one resumes at, and resuming there reports the rest of
/// the window, once each and no further than the window.
#[tokio::test]
async fn a_report_longer_than_one_page_resumes_where_the_page_ended() {
    let emulator = Emulator::start();
    // A window of more days than a page holds periods, asked at a day's granularity.
    let body = json!({
        "TimePeriod": {"Start": "2021-01-01", "End": "2024-01-01"},
        "Granularity": "DAILY",
        "Metrics": [COST_METRIC],
    });
    let first = emulator.ok("GetCostAndUsage", &body).await;
    let page = first["ResultsByTime"]
        .as_array()
        .expect("the report carries its periods")
        .clone();
    assert_eq!(
        page.len(),
        MAX_REPORTED_PERIODS_PER_PAGE,
        "case \"the first page\": expected a full page of periods, got {}",
        page.len()
    );
    let token = first["NextPageToken"]
        .as_str()
        .unwrap_or_else(|| panic!("case \"the first page\": expected a cursor, got {first}"))
        .to_string();
    let resumes_at = page
        .last()
        .and_then(|period| period["TimePeriod"]["End"].as_str())
        .expect("the last period of the page names its end")
        .to_string();

    let mut resumed = body.clone();
    resumed["NextPageToken"] = json!(token);
    let rest = emulator.ok("GetCostAndUsage", &resumed).await;
    let remaining = rest["ResultsByTime"]
        .as_array()
        .expect("the report carries its periods")
        .clone();
    assert_eq!(
        remaining
            .first()
            .and_then(|period| period["TimePeriod"]["Start"].as_str()),
        Some(resumes_at.as_str()),
        "case \"the next page\": expected it to open where the first page ended, got {rest}"
    );
    assert_eq!(
        remaining
            .last()
            .and_then(|period| period["TimePeriod"]["End"].as_str()),
        Some("2024-01-01"),
        "case \"the next page\": expected it to close at the window, got {rest}"
    );
    assert_eq!(
        rest["NextPageToken"],
        Value::Null,
        "case \"the next page\": expected no further cursor, got {rest}"
    );
}

/// The characters a value a filter matches on may hold before this service refuses the query
/// (`smithy_query(query="shape", shape="Value")`: `@length(0, 1024)`, the shape every filter
/// value of this model targets).
const LONGEST_FILTER_VALUE: usize = 1024;

/// RULE: a value a filter matches on, outside the bound the shape behind it declares, is
/// refused 400 `ValidationException` with Cost Explorer's invalid-query sentence — fixed text
/// naming neither the value, nor the member, nor the bound — because a `Filter` is a QUERY
/// and the service weighs a query with its own validation rather than with the modelled
/// constraint report. The same expression STORED as part of a resource keeps that report (see
/// [`an_element_constraint_of_a_nested_collection_is_stated_at_its_own_collection`], which
/// pins it for a monitor's specification).
///
/// The table spans the selector the value belongs to, the number of values beside the
/// offending one, and the depth of the selector in the expression; the other direction is the
/// longest value the shape admits, which is a query the service runs.
#[tokio::test]
async fn a_filter_value_past_its_bound_takes_the_services_invalid_query_sentence() {
    let past_the_bound = "k".repeat(LONGEST_FILTER_VALUE + 1);
    let cases = [
        (
            "a tag value",
            json!({"Tags": {"Key": "team", "Values": [past_the_bound]}}),
        ),
        (
            "a cost category value",
            json!({"CostCategories": {"Key": "finance", "Values": [past_the_bound]}}),
        ),
        (
            "a well-formed value followed by one past the bound",
            json!({"Tags": {"Key": "team", "Values": ["finance", past_the_bound]}}),
        ),
        (
            "a dimension value under an And",
            json!({"And": [{"Dimensions": {"Key": "SERVICE", "Values": [past_the_bound]}}]}),
        ),
    ];

    let emulator = Emulator::start();
    for (case, filter) in cases {
        let (status, answered) = emulator
            .call("GetCostAndUsage", &cost_and_usage_request(Some(filter)))
            .await;
        assert_eq!(
            (
                status,
                error_code(&answered).as_str(),
                error_message(&answered).as_str()
            ),
            (400, "ValidationException", INVALID_QUERY_REFUSAL),
            "case {case:?}: got {status}: {answered}"
        );
    }

    // The other direction: the longest value the shape admits is a query the service runs, so
    // the sentence above is about the bound and not about the member.
    let at_the_bound = "k".repeat(LONGEST_FILTER_VALUE);
    let filter = json!({"Tags": {"Key": "team", "Values": [at_the_bound]}});
    let (status, answered) = emulator
        .call("GetCostAndUsage", &cost_and_usage_request(Some(filter)))
        .await;
    assert_eq!(
        (status, &answered["ResultsByTime"]),
        (200, &zero_cost_month()),
        "case \"the longest value the shape admits\": expected the report for the window, got \
         {status}: {answered}"
    );
}

/// Every operation whose input carries a `SortBy`, with how that member is shaped, from the
/// model (`smithy_query(query="digest")`: a `SortDefinitions` LIST on the cost category, tag
/// and dimension value reads, and a single `SortDefinition` on the reservation and savings
/// plans reports).
const OPERATIONS_WITH_SORT_BY: &[(&str, bool)] = &[
    ("GetCostCategories", true),
    ("GetTags", true),
    ("GetDimensionValues", true),
    ("GetReservationCoverage", false),
    ("GetReservationUtilization", false),
    ("GetSavingsPlansCoverage", false),
    ("GetSavingsPlansUtilization", false),
];

/// A request for `operation` whose `SortBy` orders by one cost metric in the order `order`,
/// every other member valid.
fn sort_by_request(operation: &str, listed: bool, order: &str) -> Value {
    let definition = json!({"Key": "BlendedCost", "SortOrder": order});
    let mut body = match operation {
        // `Dimension` is required here beside the period; every other operation below
        // requires the period alone.
        "GetDimensionValues" => json!({"TimePeriod": time_period(), "Dimension": "SERVICE"}),
        _ => json!({"TimePeriod": time_period()}),
    };
    body["SortBy"] = if listed {
        json!([definition])
    } else {
        definition
    };
    body
}

/// RULE: a sort order outside the modelled `SortOrder` set is refused 400
/// `ValidationException` with Cost Explorer's own fixed sentence, which lists the two orders
/// it accepts and names neither the rejected value nor the position the order arrived at —
/// whichever operation the request addressed and however that operation's `SortBy` is shaped.
///
/// The table spans the operation and the shape of its member (a list of sort definitions and
/// a single one), the rejected value (an unmodelled order, an admissible one in the wrong
/// case, an abbreviation, the empty string) and the position of the offending definition in a
/// list; the other direction checks each modelled order, which earns no such sentence.
#[tokio::test]
async fn an_unsupported_sort_order_takes_the_services_own_sentence() {
    let emulator = Emulator::start();
    for (operation, listed) in OPERATIONS_WITH_SORT_BY {
        for order in ["UPWARD", "ascending", "ASC", ""] {
            let body = sort_by_request(operation, *listed, order);
            let (status, answered) = emulator.call(operation, &body).await;
            assert_eq!(
                (
                    status,
                    error_code(&answered).as_str(),
                    error_message(&answered).as_str()
                ),
                (400, "ValidationException", SORT_ORDER_REFUSAL),
                "case {order:?} ({operation}): got {status}: {answered}"
            );
        }
    }

    // A later definition of a list carries the order: the sentence is about the value and not
    // about the position, so it is the same wherever in the list the definition sat.
    let body = json!({
        "TimePeriod": time_period(),
        "SortBy": [
            {"Key": "BlendedCost", "SortOrder": "ASCENDING"},
            {"Key": "UnblendedCost", "SortOrder": "UPWARD"},
        ],
    });
    let (status, answered) = emulator.call("GetCostCategories", &body).await;
    assert_eq!(
        (
            status,
            error_code(&answered).as_str(),
            error_message(&answered).as_str()
        ),
        (400, "ValidationException", SORT_ORDER_REFUSAL),
        "case \"the second definition of a list\": got {status}: {answered}"
    );

    // The other direction: each order the modelled set carries is admitted at the boundary,
    // so whatever these requests are answered with, it is never the sorting-order sentence.
    for order in SORT_ORDER_VALUES {
        for (operation, listed) in OPERATIONS_WITH_SORT_BY {
            let body = sort_by_request(operation, *listed, order);
            let (status, answered) = emulator.call(operation, &body).await;
            assert!(
                error_message(&answered) != SORT_ORDER_REFUSAL,
                "case {order:?} ({operation}): a modelled order must not be refused, got \
                 {status}: {answered}"
            );
        }
    }
}


