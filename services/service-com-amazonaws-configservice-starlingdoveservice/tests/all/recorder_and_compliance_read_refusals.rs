// SPDX-License-Identifier: CC0-1.0

//! What the recorder, aggregator and compliance READS answer a request they cannot
//! serve — and which recorders an unnamed recorder read is about.
//!
//! Every case drives the emulator the way a client does — an `awsJson1_1` `POST /`
//! through the same `MultiServiceRouter` the emulator binary mounts — and reads the
//! status, the error code and the `message` out of the modelled error body.
//!
//! The rules pinned here, each over a TABLE of inputs rather than one recorded call:
//!
//! 1. A recorder read answers about at most ONE recorder, so a request naming several is
//!    refused with one fixed sentence that echoes neither the member nor the count ("When
//!    making a request to this operation, you can only specify one configuration
//!    recorder", `smithy_query(query="doc", shape="DescribeConfigurationRecorders")` and
//!    the same sentence on the status read).
//! 2. A recorder read that ADDRESSES no recorder is about the account's CUSTOMER MANAGED
//!    recorders ("If a configuration recorder is not specified, this operation returns
//!    details for the customer managed configuration recorder configured for the account,
//!    if applicable"), so a service-linked recorder is reported only to a request that
//!    names it — by the service it is linked to, by its ARN or by its name.
//! 3. A refusal that answers about a LIST agrees in number with the names the request
//!    carried: one name is told THE aggregator does not exist, several that at least one
//!    of them does not.
//! 4. A resource is identified by its type AND its id, so an id sent without a type is
//!    refused with the sentence that states which member was left null.
//! 5. A compliance read admits only the `ComplianceType` values it REPORTS — the verdicts
//!    its result type carries, minus `INSUFFICIENT_DATA`, which no filter may name — and
//!    refuses any other with one frame around that operation's own allowed list.
//!
//! The sentences are spelled out in this suite rather than read from the crate's own
//! constants, so these cases PIN the text instead of restating whatever the code says.

use serde_json::{json, Value};
use service_com_amazonaws_configservice_starlingdoveservice::state::SERVICE_LINKED_PRINCIPALS;

use crate::config_setup_and_rule_loop::{managed_rule, recorder_request, Emulator, ROLE_ARN};
use crate::external_evaluation::put_process_check_rule;

/// The two configuration recorder reads: both take the same `ConfigurationRecorderNames`
/// list and both answer about one recorder, so both state the same rules.
const RECORDER_READS: [&str; 2] = [
    "DescribeConfigurationRecorders",
    "DescribeConfigurationRecorderStatus",
];

/// The sentence a recorder read refuses a request naming more than one recorder with.
const ONE_NAME_ONLY: &str = "Only one recorder name may be specified.";

/// The sentence a request naming ONE absent aggregator is refused with.
const NO_SUCH_AGGREGATOR: &str = "The configuration aggregator does not exist. Check the \
                                  configuration aggregator name and try again.";

/// The sentence a request naming SEVERAL aggregators, at least one of them absent, is
/// refused with: the same statement made of the names, in the plural.
const NO_SUCH_AGGREGATORS: &str = "At least one of the configuration aggregators does not \
                                   exist. Check the configuration aggregator names and \
                                   try again.";

/// The sentence a compliance report refuses a resource id sent without a resource type
/// with.
const RESOURCE_TYPE_REQUIRED: &str = "ResourceType should not be null when resourceId is \
                                      provided.";

/// Every published `ComplianceType` value, from
/// `smithy_query(query="shape", shape="ComplianceType")`: `COMPLIANT`, `NON_COMPLIANT`,
/// `NOT_APPLICABLE`, `INSUFFICIENT_DATA`.
const COMPLIANT: &str = "COMPLIANT";
/// See [`COMPLIANT`].
const NON_COMPLIANT: &str = "NON_COMPLIANT";
/// See [`COMPLIANT`].
const NOT_APPLICABLE: &str = "NOT_APPLICABLE";
/// See [`COMPLIANT`].
const INSUFFICIENT_DATA: &str = "INSUFFICIENT_DATA";

/// The account-level resource type Config evaluates the account itself as
/// (`ExternalEvaluation$ComplianceResourceType`: "Config accepts `AWS::::Account`
/// resource type").
const ACCOUNT_TYPE: &str = "AWS::::Account";

/// The sentence Config refuses a compliance type an operation does not allow with: one
/// frame whose only variable part is that operation's own allowed list.
fn type_not_allowed(allowed: &[&str]) -> String {
    format!(
        "The provided compliance type is not allowed. The valid values allowed are: [{}]. \
         Provide a valid compliance type.",
        allowed.join(", ")
    )
}

/// The `message` an error body carries, under either spelling the wire may use.
fn error_message(body: &Value) -> String {
    for key in ["message", "Message"] {
        if let Some(message) = body.get(key).and_then(Value::as_str) {
            return message.to_string();
        }
    }
    format!("<no message in {body}>")
}

/// Call `operation`, require HTTP 400 with `expected_code`, and answer the message the
/// refusal carried.
async fn refusal(
    emulator: &Emulator,
    case: &str,
    operation: &str,
    body: &Value,
    expected_code: &str,
) -> String {
    let (status, parsed) = emulator.call(operation, body).await;
    let code = parsed
        .get("__type")
        .and_then(Value::as_str)
        .map(|wire| wire.rsplit('#').next().unwrap_or(wire).to_string())
        .unwrap_or_else(|| format!("<no __type in {parsed}>"));
    assert_eq!(
        (status, code.as_str()),
        (400, expected_code),
        "case {case:?}: expected 400 {expected_code} from {operation}, got {status} \
         {code:?} with body {parsed}"
    );
    error_message(&parsed)
}

/// The recorders an unnamed `DescribeConfigurationRecorders` reports.
async fn unnamed_recorders(emulator: &Emulator) -> Vec<Value> {
    let described = emulator
        .ok("DescribeConfigurationRecorders", &json!({}))
        .await;
    described["ConfigurationRecorders"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The statuses an unnamed `DescribeConfigurationRecorderStatus` reports.
async fn unnamed_statuses(emulator: &Emulator) -> Vec<Value> {
    let described = emulator
        .ok("DescribeConfigurationRecorderStatus", &json!({}))
        .await;
    described["ConfigurationRecordersStatus"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// Create the account's own configuration recorder, named `name`.
async fn put_customer_managed(emulator: &Emulator, name: &str) {
    emulator
        .ok(
            "PutConfigurationRecorder",
            &recorder_request(json!({ "name": name, "roleARN": ROLE_ARN })),
        )
        .await;
}

/// Create the service-linked recorder of `service_principal` and answer its
/// `(name, arn)` — the way the service it is linked to creates one, which is the only
/// caller that operation admits ("This operation can only be called by the Amazon Web
/// Services service linked to the configuration recorder").
async fn put_service_linked(emulator: &Emulator, service_principal: &str) -> (String, String) {
    let created = emulator
        .ok_as_service(
            service_principal,
            "PutServiceLinkedConfigurationRecorder",
            &json!({ "ServicePrincipal": service_principal }),
        )
        .await;
    let text = |member: &str| {
        created[member]
            .as_str()
            .unwrap_or_else(|| panic!("the create must answer a {member}, got {created}"))
            .to_string()
    };
    (text("Name"), text("Arn"))
}

#[tokio::test]
async fn a_recorder_read_naming_more_than_one_recorder_states_the_one_recorder_rule() {
    // Rows differ along WHAT the names are and how many there are: two that both exist,
    // one that exists beside one that does not, two that neither exist, the same name
    // twice, and three names — the refusal is about the COUNT, so none of these reaches a
    // lookup.
    let cases: [(&str, Value); 5] = [
        ("two recorders that exist", json!(["default", "second"])),
        ("an existing name beside an absent one", json!(["default", "absent"])),
        ("two names that name nothing", json!(["absent-one", "absent-two"])),
        ("the same name twice", json!(["default", "default"])),
        (
            "three names",
            json!(["default", "second", "third-recorder"]),
        ),
    ];

    for operation in RECORDER_READS {
        for (case, names) in &cases {
            let case = format!("{operation}: {case}");
            let case = case.as_str();
            let emulator = Emulator::new();
            put_customer_managed(&emulator, "default").await;

            let message = refusal(
                &emulator,
                case,
                operation,
                &json!({ "ConfigurationRecorderNames": names }),
                "ValidationException",
            )
            .await;
            assert_eq!(
                message, ONE_NAME_ONLY,
                "case {case:?}: expected {ONE_NAME_ONLY:?}, got {message:?}"
            );
            // The sentence is request-independent: it names neither the member the names
            // arrived in nor how many of them there were.
            for leaked in ["ConfigurationRecorderNames", "2", "3", "absent"] {
                assert!(
                    !message.contains(leaked),
                    "case {case:?}: the sentence must not carry {leaked:?}, got {message:?}"
                );
            }
        }

        // ONE name is served, so the refusal is about the count and nothing else.
        let emulator = Emulator::new();
        put_customer_managed(&emulator, "default").await;
        emulator
            .ok(operation, &json!({ "ConfigurationRecorderNames": ["default"] }))
            .await;
    }
}

#[tokio::test]
async fn an_unnamed_recorder_read_reports_the_customer_managed_recorder_alone() {
    // Rows differ along the service the recorder is linked to: every service Config links
    // a configuration recorder to (`state::SERVICE_LINKED_PRINCIPALS`), because the rule
    // is about a recorder being service-linked and not about which service owns it.
    for service_principal in SERVICE_LINKED_PRINCIPALS {
        let case = format!("a recorder linked to {service_principal}");
        let case = case.as_str();
        let emulator = Emulator::new();
        let (linked_name, linked_arn) = put_service_linked(&emulator, service_principal).await;

        // With only the service-linked recorder in the account, the unnamed reads report
        // nothing at all: the account has no customer managed recorder yet.
        for (read, reported) in [
            ("DescribeConfigurationRecorders", unnamed_recorders(&emulator).await),
            (
                "DescribeConfigurationRecorderStatus",
                unnamed_statuses(&emulator).await,
            ),
        ] {
            assert_eq!(
                reported,
                Vec::<Value>::new(),
                "case {case:?}: {read} with no names must report no service-linked \
                 recorder, got {reported:?}"
            );
        }

        put_customer_managed(&emulator, "default").await;

        // Now the unnamed reads report the account's own recorder, and only it.
        let recorders = unnamed_recorders(&emulator).await;
        let names: Vec<&str> = recorders
            .iter()
            .map(|recorder| recorder["name"].as_str().unwrap_or_default())
            .collect();
        assert_eq!(
            names,
            vec!["default"],
            "case {case:?}: the unnamed describe reports the customer managed recorder \
             alone, got {recorders:?}"
        );
        let statuses = unnamed_statuses(&emulator).await;
        let status_names: Vec<&str> = statuses
            .iter()
            .map(|status| status["name"].as_str().unwrap_or_default())
            .collect();
        assert_eq!(
            status_names,
            vec!["default"],
            "case {case:?}: the unnamed status read reports the customer managed recorder \
             alone, got {statuses:?}"
        );

        // The service-linked recorder is reported to every request that NAMES it, and the
        // entry it comes back in carries the service it is linked to. The rows are the
        // three ways one names it.
        let selectors: [(&str, Value); 3] = [
            (
                "by the service it is linked to",
                json!({ "ServicePrincipal": service_principal }),
            ),
            ("by its ARN", json!({ "Arn": linked_arn })),
            (
                "by its name",
                json!({ "ConfigurationRecorderNames": [linked_name] }),
            ),
        ];
        for (selector, request) in selectors {
            let described = emulator
                .ok("DescribeConfigurationRecorders", &request)
                .await;
            let reported = described["ConfigurationRecorders"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            assert_eq!(
                reported.len(),
                1,
                "case {case:?} ({selector}): expected the service-linked recorder, \
                 got {described}"
            );
            assert_eq!(
                reported[0]["name"], json!(linked_name),
                "case {case:?} ({selector}): expected {linked_name:?}, got {described}"
            );
            assert_eq!(
                reported[0]["servicePrincipal"], json!(service_principal),
                "case {case:?} ({selector}): the entry carries the service it is linked \
                 to, got {described}"
            );

            let status = emulator
                .ok("DescribeConfigurationRecorderStatus", &request)
                .await;
            let statuses = status["ConfigurationRecordersStatus"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            assert_eq!(
                statuses.len(),
                1,
                "case {case:?} ({selector}): expected the service-linked recorder's \
                 status, got {status}"
            );
            assert_eq!(
                statuses[0]["name"], json!(linked_name),
                "case {case:?} ({selector}): expected {linked_name:?}, got {status}"
            );
        }
    }
}

#[tokio::test]
async fn an_aggregator_refusal_agrees_in_number_with_the_names_the_request_carried() {
    let emulator = Emulator::new();
    emulator
        .ok(
            "PutConfigurationAggregator",
            &json!({
                "ConfigurationAggregatorName": "present",
                "AccountAggregationSources": [
                    { "AccountIds": ["111122223333"], "AllAwsRegions": true },
                ],
            }),
        )
        .await;

    // Rows differ along how many names the request carried and where the absent ones sit:
    // one name, an existing name before an absent one, an absent one before an existing
    // one, two absent ones, and three names of which the last is absent.
    let cases: [(&str, Value, &str); 5] = [
        ("one absent name", json!(["absent"]), NO_SUCH_AGGREGATOR),
        (
            "an existing name before an absent one",
            json!(["present", "absent"]),
            NO_SUCH_AGGREGATORS,
        ),
        (
            "an absent name before an existing one",
            json!(["absent", "present"]),
            NO_SUCH_AGGREGATORS,
        ),
        (
            "two absent names",
            json!(["absent-one", "absent-two"]),
            NO_SUCH_AGGREGATORS,
        ),
        (
            "three names, the last absent",
            json!(["present", "present", "absent"]),
            NO_SUCH_AGGREGATORS,
        ),
    ];

    for (case, names, expected) in cases {
        let message = refusal(
            &emulator,
            case,
            "DescribeConfigurationAggregators",
            &json!({ "ConfigurationAggregatorNames": names.clone() }),
            "NoSuchConfigurationAggregatorException",
        )
        .await;
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        // The sentence echoes none of the names the request carried.
        for name in names.as_array().cloned().unwrap_or_default() {
            let name = name.as_str().unwrap_or_default();
            assert!(
                !message.contains(name),
                "case {case:?}: the sentence must not echo {name:?}, got {message:?}"
            );
        }
    }

    // Naming only aggregators this account holds is served, so the refusals are about the
    // names that resolve to nothing.
    emulator
        .ok(
            "DescribeConfigurationAggregators",
            &json!({ "ConfigurationAggregatorNames": ["present"] }),
        )
        .await;
}

#[tokio::test]
async fn a_resource_id_sent_without_a_resource_type_names_the_member_left_null() {
    let emulator = Emulator::new();

    // Rows differ along the id the request carried: the account id, a volume id, a bucket
    // name and the empty value — the sentence is the same for all of them and quotes none
    // of them.
    for (case, resource_id) in [
        ("the account id", "000000000000"),
        ("a volume id", "vol-0123456789abcdef0"),
        ("a bucket name", "config-bucket"),
    ] {
        let message = refusal(
            &emulator,
            case,
            "DescribeComplianceByResource",
            &json!({ "ResourceId": resource_id }),
            "InvalidParameterValueException",
        )
        .await;
        assert_eq!(
            message, RESOURCE_TYPE_REQUIRED,
            "case {case:?}: expected {RESOURCE_TYPE_REQUIRED:?}, got {message:?}"
        );
        assert!(
            !message.contains(resource_id),
            "case {case:?}: the sentence must not echo {resource_id:?}, got {message:?}"
        );
    }

    // The id WITH its type is served, so the refusal is about the missing type alone.
    emulator
        .ok(
            "DescribeComplianceByResource",
            &json!({ "ResourceType": ACCOUNT_TYPE, "ResourceId": "000000000000" }),
        )
        .await;
}

#[tokio::test]
async fn a_compliance_read_refuses_a_compliance_type_it_does_not_report() {
    let emulator = Emulator::new();
    crate::config_setup_and_rule_loop::with_recorder_and_channel(&emulator).await;
    emulator.ok("PutConfigRule", &managed_rule("rule-one")).await;

    // The compliance SUMMARY reads report the `Compliance` data type, which carries no
    // `NOT_APPLICABLE` value at all ("Config does not support the NOT_APPLICABLE value for
    // the Compliance data type", `smithy_query(query="doc", shape="Compliance",
    // member="ComplianceType")`); the evaluation-RESULTS reads report per-resource
    // verdicts, which do carry it. Neither admits `INSUFFICIENT_DATA`, which "cannot be
    // used as a ComplianceType for filtering results"
    // (`GetComplianceDetailsByResourceRequest$ComplianceTypes`).
    let summary_allowed = [COMPLIANT, NON_COMPLIANT];
    let results_allowed = [NOT_APPLICABLE, COMPLIANT, NON_COMPLIANT];

    // (the operation, the rest of its request, the values it allows) — every read whose
    // input carries `ComplianceTypes`.
    let reads: [(&str, Value, &[&str]); 4] = [
        (
            "DescribeComplianceByConfigRule",
            json!({}),
            summary_allowed.as_slice(),
        ),
        (
            "DescribeComplianceByResource",
            json!({}),
            summary_allowed.as_slice(),
        ),
        (
            "GetComplianceDetailsByConfigRule",
            json!({ "ConfigRuleName": "rule-one" }),
            results_allowed.as_slice(),
        ),
        (
            "GetComplianceDetailsByResource",
            json!({ "ResourceType": ACCOUNT_TYPE, "ResourceId": "000000000000" }),
            results_allowed.as_slice(),
        ),
    ];

    for (operation, base, allowed) in reads {
        let expected = type_not_allowed(allowed);
        // Rows differ along WHICH published value outside the allowed set the filter
        // named and where in the list it sits: alone, after a value the read does admit,
        // and before one.
        let refused: Vec<String> = [COMPLIANT, NON_COMPLIANT, NOT_APPLICABLE, INSUFFICIENT_DATA]
            .into_iter()
            .filter(|published| !allowed.contains(published))
            .map(str::to_string)
            .collect();
        assert!(
            !refused.is_empty(),
            "{operation}: the published type carries a value this read does not allow"
        );

        for value in &refused {
            for (position, filter) in [
                ("alone", vec![value.clone()]),
                ("after an allowed value", vec![allowed[0].to_string(), value.clone()]),
                ("before an allowed value", vec![value.clone(), allowed[0].to_string()]),
            ] {
                let case = format!("{operation}: {value} {position}");
                let case = case.as_str();
                let mut request = base.clone();
                request["ComplianceTypes"] = json!(filter);
                let message = refusal(
                    &emulator,
                    case,
                    operation,
                    &request,
                    "InvalidParameterValueException",
                )
                .await;
                assert_eq!(
                    message, expected,
                    "case {case:?}: expected {expected:?}, got {message:?}"
                );
                // The frame lists what the read allows and echoes neither the rejected
                // value nor the member it arrived in.
                assert!(
                    !message.contains("ComplianceTypes") && !message.contains(value.as_str()),
                    "case {case:?}: the sentence must quote neither the member nor the \
                     value, got {message:?}"
                );
            }
        }

        // Every value the read DOES allow is served, each on its own and all of them at
        // once, so the refusal is about the value and not about filtering.
        for filter in allowed
            .iter()
            .map(|value| vec![*value])
            .chain(std::iter::once(allowed.to_vec()))
        {
            let mut request = base.clone();
            request["ComplianceTypes"] = json!(filter);
            emulator.ok(operation, &request).await;
        }
    }
}

#[tokio::test]
async fn a_delivered_verdict_outside_the_allowed_set_is_refused_with_the_same_frame() {
    // The same rule governs a verdict a caller DELIVERS: `INSUFFICIENT_DATA` is what
    // Config derives for a rule it could not evaluate, never a value a deliverer sends
    // (`ExternalEvaluation$ComplianceType`: "The valid values are COMPLIANT,
    // NON_COMPLIANT, and NOT_APPLICABLE"), so it is refused with the one frame around
    // this operation's own allowed list.
    let allowed = [NOT_APPLICABLE, COMPLIANT, NON_COMPLIANT];
    let expected = type_not_allowed(&allowed);
    let account = emulator_server::emulator_account_id().to_string();
    let rule = "process-check";

    let delivered = |compliance_type: &str| {
        json!({
            "ConfigRuleName": rule,
            "ExternalEvaluation": {
                "ComplianceResourceType": ACCOUNT_TYPE,
                "ComplianceResourceId": account,
                "ComplianceType": compliance_type,
                "OrderingTimestamp": 1_700_000_000,
            },
        })
    };

    let emulator = Emulator::new();
    crate::config_setup_and_rule_loop::with_recorder_and_channel(&emulator).await;
    put_process_check_rule(&emulator, rule).await;

    let message = refusal(
        &emulator,
        "a delivered INSUFFICIENT_DATA",
        "PutExternalEvaluation",
        &delivered(INSUFFICIENT_DATA),
        "InvalidParameterValueException",
    )
    .await;
    assert_eq!(
        message, expected,
        "case \"a delivered INSUFFICIENT_DATA\": expected {expected:?}, got {message:?}"
    );
    assert!(
        !message.contains(INSUFFICIENT_DATA) && !message.contains("ComplianceType\""),
        "case \"a delivered INSUFFICIENT_DATA\": the sentence must quote neither the \
         member nor the value, got {message:?}"
    );

    // Every value a delivery MAY carry is accepted, so the refusal is about the value
    // and nothing else.
    for compliance_type in allowed {
        emulator
            .ok("PutExternalEvaluation", &delivered(compliance_type))
            .await;
    }
}
