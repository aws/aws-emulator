// SPDX-License-Identifier: CC0-1.0

//! A CloudFormation stack that declares WAF LOGGING as infrastructure deploys, and the logging
//! it declared is live in AWS WAF's own state.
//!
//! The rule under test: **a resource type CloudFormation publishes is a type a template may
//! declare — the stack is accepted, the resource is provisioned by the call the owning service
//! publishes for it, and deleting the stack takes it away again.** For
//! `AWS::WAFv2::LoggingConfiguration` that call is `PutLoggingConfiguration`, which "enables
//! the specified LoggingConfiguration, to start logging from a web ACL" and takes the
//! `LoggingConfiguration` the type's properties are, and the undoing call is
//! `DeleteLoggingConfiguration`, which "deletes the LoggingConfiguration from the specified web
//! ACL". The configuration is no entity of AWS WAF's own: that service mints no identifier for
//! one — every call about one addresses it by the `ResourceArn` of the web ACL it is in front
//! of — so the stack's `Ref` for the resource is that ARN.
//!
//! Several crates have to agree for that to hold (CloudFormation makes the calls, AWS WAF
//! stores the configuration and resolves every destination it names with the service that owns
//! it, and Amazon CloudWatch Logs is what holds the destination log group), so the suite lives
//! here: a crate-local test can only ever see one side of it.
//!
//! The rows differ along what the rule generalises over: the `Scope` the web ACL the
//! configuration logs for lives in (`REGIONAL` and `CLOUDFRONT`), and which of the
//! configuration's optional members the declaration states — the request components kept out of
//! the records, and the filter deciding which records are kept. Every expected value is
//! computed from what the row declares plus the identifiers the owning services minted, never
//! read back out of the answer being checked.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The CloudFormation awsQuery calls and the settle poll this crate writes ONCE, and the awsJson
// wire the CloudWatch Logs suites share: a suite that copies them drifts from the others, and
// every copy of an async call is another copy of its state machine in the router's one test
// binary.
use crate::cloudformation_completed_stack_output_values::{
    cloudformation, completed_stack, reported_failures, settled_status,
};
use crate::logs_and_cloudwatch_wire::{call, logs};
use crate::query_wire::outputs_of;

/// The media type an `awsJson1_1` protocol names, which both AWS WAF and CloudWatch Logs speak —
/// written once in the wire module those suites share rather than a second time here.
const AWS_JSON_1_1: &str = crate::logs_and_cloudwatch_wire::LOGS_CONTENT_TYPE;

/// WAF's signing name and the `X-Amz-Target` prefix its `awsJson1_1` operations are named
/// under, from that service's model (`sigv4Name: wafv2`, service shape `AWSWAF_20190729`).
pub(crate) const WAFV2_SIGNING_NAME: &str = "wafv2";
pub(crate) const WAFV2_TARGET_PREFIX: &str = "AWSWAF_20190729";

/// The code AWS WAF answers for a configuration it does not hold: "WAF couldn't perform the
/// operation because your resource doesn't exist" (`WAFNonexistentItemException`, a modelled
/// 400).
pub(crate) const NONEXISTENT_ITEM: &str = "WAFNonexistentItemException";

/// The prefix every logging destination's own name must carry: "the name that you give the
/// destination must start with `aws-waf-logs-`" (`PutLoggingConfiguration`'s own
/// documentation).
const DESTINATION_PREFIX: &str = "aws-waf-logs-";

/// The members AWS WAF fills in on a save, which a configuration therefore reads back with
/// whatever the declaration left out: "Default: `WAF_LOGS`" (`LoggingConfiguration$LogType`)
/// and "Default: `CUSTOMER`" (`LoggingConfiguration$LogScope`).
const DEFAULT_LOG_TYPE: &str = "WAF_LOGS";
const DEFAULT_LOG_SCOPE: &str = "CUSTOMER";

/// The logical ids every row's template declares its two resources under, and the outputs it
/// publishes.
const ACL: &str = "Acl";
const LOGGING: &str = "Logging";
const ACL_ARN_OUTPUT: &str = "AclArn";
const LOGGING_REF_OUTPUT: &str = "LoggingRef";

/// The services this suite exercises, on ONE engine exactly as `core/router/src/lib.rs` mounts
/// them: CloudFormation makes the calls, AWS WAF holds the web ACL and the configuration, and
/// Amazon CloudWatch Logs holds the destination the configuration is resolved against.
///
/// Shared with the sibling suite that deploys the four WAFv2 ENTITY types
/// (`cloudformation_wafv2_stack_publishes_every_return_value`), so the router's one test binary
/// carries one copy of it.
pub(crate) fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The suite exercises the services, not SigV4: every call carries a credential scope so the
    // router can name the target service, and the signature itself is not under test.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_wafv2_awswaf_20190729::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(engine),
    );
    router
}

/// Call one WAFv2 operation over its `awsJson1_1` wire: its status and the body as answered.
pub(crate) async fn wafv2(
    router: &MultiServiceRouter,
    operation: &str,
    request: &Value,
) -> (u16, Value) {
    call(
        router,
        WAFV2_SIGNING_NAME,
        WAFV2_TARGET_PREFIX,
        AWS_JSON_1_1,
        operation,
        request,
    )
    .await
}

/// The error SHAPE an `awsJson1_1` answer names in its body's `__type`, without the namespace
/// that member may qualify it with.
pub(crate) fn error_shape(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .map(|named| named.rsplit('#').next().unwrap_or(named).to_string())
        .unwrap_or_default()
}

/// One row: a stack declaring a web ACL and the logging configuration in front of it.
struct Row {
    /// What the row is, named in every assertion.
    case: &'static str,
    /// The stack and the names the declaration gives the resources, so every expected value is
    /// computed from the declaration rather than read back out of the answer being checked.
    stack: &'static str,
    acl_name: &'static str,
    /// The namespace the web ACL lives in (`Scope`), which decides the ARN AWS WAF builds.
    scope: &'static str,
    /// The destination log group's name, which has to carry [`DESTINATION_PREFIX`].
    log_group: &'static str,
    /// The optional members the declaration states, each `None` where it states none.
    redacted_fields: Option<fn() -> Value>,
    logging_filter: Option<fn() -> Value>,
}

/// The rows: the two scopes a web ACL lives in, and the optional members of the configuration.
const ROWS: &[Row] = &[
    Row {
        case: "a REGIONAL web ACL logging with redacted fields and a filter",
        stack: "xsvc-wafv2-logging-regional",
        acl_name: "xsvc-wafv2-logging-regional-acl",
        scope: "REGIONAL",
        log_group: "aws-waf-logs-xsvc-regional",
        redacted_fields: Some(redacted_header_and_path),
        logging_filter: Some(kept_blocked_records),
    },
    Row {
        case: "a CLOUDFRONT web ACL logging with the destination alone",
        stack: "xsvc-wafv2-logging-cloudfront",
        acl_name: "xsvc-wafv2-logging-cloudfront-acl",
        scope: "CLOUDFRONT",
        log_group: "aws-waf-logs-xsvc-cloudfront",
        redacted_fields: None,
        logging_filter: None,
    },
    Row {
        case: "a REGIONAL web ACL logging with other components redacted and no filter",
        stack: "xsvc-wafv2-logging-redacted",
        acl_name: "xsvc-wafv2-logging-redacted-acl",
        scope: "REGIONAL",
        log_group: "aws-waf-logs-xsvc-redacted",
        redacted_fields: Some(redacted_method_and_query),
        logging_filter: None,
    },
];

/// Components a row keeps out of the records: "you can specify only the following fields for
/// redaction: `UriPath`, `QueryString`, `SingleHeader`, and `Method`"
/// (`LoggingConfiguration$RedactedFields`' own note) — each row naming a different pair of
/// them.
fn redacted_header_and_path() -> Value {
    json!([{ "UriPath": {} }, { "SingleHeader": { "Name": "authorization" } }])
}

fn redacted_method_and_query() -> Value {
    json!([{ "Method": {} }, { "QueryString": {} }])
}

/// The filter a row states: keep the records of requests a rule BLOCKED, drop the rest
/// (`LoggingFilter`, `Filter`, `ActionCondition`).
fn kept_blocked_records() -> Value {
    json!({
        "DefaultBehavior": "DROP",
        "Filters": [{
            "Behavior": "KEEP",
            "Requirement": "MEETS_ALL",
            "Conditions": [{ "ActionCondition": { "Action": "BLOCK" } }],
        }],
    })
}

/// The optional members this row declares.
fn declared_options(row: &Row) -> (Option<Value>, Option<Value>) {
    (
        row.redacted_fields.map(|declared| declared()),
        row.logging_filter.map(|declared| declared()),
    )
}

/// The template the row deploys: the web ACL, and the logging configuration pointed at it by
/// the ARN AWS WAF minted for it (`Fn::GetAtt <Acl>.Arn`) — a value no naming rule could have
/// computed, so the configuration can only be put once the web ACL exists.
fn template(row: &Row, destination: &str) -> String {
    let (redacted, filter) = declared_options(row);
    let mut properties = json!({
        "ResourceArn": { "Fn::GetAtt": [ACL, "Arn"] },
        "LogDestinationConfigs": [destination],
    });
    if let Some(redacted) = redacted {
        properties["RedactedFields"] = redacted;
    }
    if let Some(filter) = filter {
        properties["LoggingFilter"] = filter;
    }
    let template = json!({
        "Resources": {
            ACL: {
                "Type": "AWS::WAFv2::WebACL",
                "Properties": {
                    "Name": row.acl_name,
                    "Scope": row.scope,
                    "DefaultAction": { "Allow": {} },
                    "VisibilityConfig": {
                        "SampledRequestsEnabled": false,
                        "CloudWatchMetricsEnabled": false,
                        "MetricName": row.acl_name,
                    },
                },
            },
            LOGGING: {
                "Type": "AWS::WAFv2::LoggingConfiguration",
                "Properties": properties,
            },
        },
        "Outputs": {
            ACL_ARN_OUTPUT: { "Value": { "Fn::GetAtt": [ACL, "Arn"] } },
            LOGGING_REF_OUTPUT: { "Value": { "Ref": LOGGING } },
        },
    });
    template.to_string()
}

/// Every row: the stack is ACCEPTED and reaches `CREATE_COMPLETE`, AWS WAF reports the
/// configuration the template declared for the stack's web ACL, the stack's `Ref` for the
/// resource is the web ACL it logs for, and deleting the stack takes the configuration away.
#[tokio::test]
async fn a_stack_declared_logging_configuration_is_put_and_then_removed() {
    for row in ROWS {
        let case = row.case;
        let router = emulator();

        // The destination exists before the stack does, and its ARN is the one CloudWatch Logs
        // itself reports for the group — never one written here.
        logs(
            &router,
            case,
            "CreateLogGroup",
            &json!({ "logGroupName": row.log_group }),
        )
        .await;
        let described = logs(
            &router,
            case,
            "DescribeLogGroups",
            &json!({ "logGroupNamePrefix": row.log_group }),
        )
        .await;
        let destination = described["logGroups"][0]["arn"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?}: DescribeLogGroups reported no ARN: {described}")
            })
            .to_string();
        assert!(
            described["logGroups"][0]["logGroupName"] == json!(row.log_group)
                && row.log_group.starts_with(DESTINATION_PREFIX),
            "case {case:?}: expected the destination group to be the declared \
             {DESTINATION_PREFIX}… group, got {described}"
        );

        // The stack CloudFormation refused outright before this type was a type it publishes.
        let deployed = completed_stack(
            &router,
            case,
            row.stack,
            &template(row, &destination),
            &[],
        )
        .await;
        let outputs = outputs_of(&deployed);
        let acl_arn = outputs
            .get(ACL_ARN_OUTPUT)
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: the stack published no web ACL ARN: {outputs:?}"));

        // What identifies the configuration is the web ACL it is in front of, so that ARN is
        // what the resource's `Ref` returns.
        assert_eq!(
            outputs.get(LOGGING_REF_OUTPUT).map(String::as_str),
            Some(acl_arn.as_str()),
            "case {case:?}: expected Ref {LOGGING} to be the web ACL it logs for ({acl_arn:?}), \
             got {outputs:?}"
        );

        // AWS WAF holds exactly the configuration the template declared, with the members that
        // service fills in on a save.
        let (status, answered) = wafv2(
            &router,
            "GetLoggingConfiguration",
            &json!({ "ResourceArn": acl_arn }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetLoggingConfiguration for the deployed web ACL to answer \
             200, got {status} with {answered}"
        );
        let held = answered
            .get("LoggingConfiguration")
            .cloned()
            .unwrap_or(Value::Null);
        assert_eq!(
            held.get("ResourceArn").and_then(Value::as_str),
            Some(acl_arn.as_str()),
            "case {case:?}: expected the configuration to be in front of {acl_arn:?}, got {held}"
        );
        assert_eq!(
            held.get("LogDestinationConfigs").cloned(),
            Some(json!([destination])),
            "case {case:?}: expected the declared destination, got {held}"
        );
        let (redacted, filter) = declared_options(row);
        assert_eq!(
            held.get("RedactedFields").cloned(),
            redacted,
            "case {case:?}: expected the declared redacted fields, got {held}"
        );
        assert_eq!(
            held.get("LoggingFilter").cloned(),
            filter,
            "case {case:?}: expected the declared logging filter, got {held}"
        );
        assert_eq!(
            (
                held.get("LogType").and_then(Value::as_str),
                held.get("LogScope").and_then(Value::as_str),
                held.get("ManagedByFirewallManager").and_then(Value::as_bool),
            ),
            (
                Some(DEFAULT_LOG_TYPE),
                Some(DEFAULT_LOG_SCOPE),
                Some(false)
            ),
            "case {case:?}: expected the members WAF fills in on a save, got {held}"
        );

        // Deleting the stack deletes the configuration: a web ACL with none in front of it is
        // the resource AWS WAF reports does not exist.
        let deleted = cloudformation(&router, "DeleteStack", &[("StackName", row.stack)]).await;
        assert_eq!(
            deleted.status,
            200,
            "case {case:?}: expected HTTP 200 from DeleteStack, got {} with {:?}",
            deleted.status,
            deleted.text()
        );
        let (settled, body) = settled_status(&router, row.stack).await;
        assert!(
            settled.is_empty() || settled == "DELETE_COMPLETE",
            "case {case:?}: expected the stack to settle at DELETE_COMPLETE, got {settled:?} \
             with {body}"
        );
        let (status, answered) = wafv2(
            &router,
            "GetLoggingConfiguration",
            &json!({ "ResourceArn": acl_arn }),
        )
        .await;
        assert_eq!(
            (status, error_shape(&answered).as_str()),
            (400, NONEXISTENT_ITEM),
            "case {case:?}: expected the deleted stack to leave no logging configuration, got \
             {status} with {answered}"
        );
    }
}

/// The logical id of the SECOND web ACL, the one that consumes the logging configuration's
/// boolean attribute, and the outputs the stack of that half publishes.
const ECHO: &str = "Echo";
const ECHO_ID_OUTPUT: &str = "EchoId";
const MANAGED_OUTPUT: &str = "Managed";

/// The template of the consuming half: a web ACL, the logging configuration in front of it, and
/// a SECOND web ACL both of whose `VisibilityConfig` booleans are
/// `Fn::GetAtt <Logging>.ManagedByFirewallManager`.
fn consuming_template(acl_name: &str, echo_name: &str, destination: &str) -> String {
    let managed = json!({ "Fn::GetAtt": [LOGGING, "ManagedByFirewallManager"] });
    json!({
        "Resources": {
            ACL: {
                "Type": "AWS::WAFv2::WebACL",
                "Properties": {
                    "Name": acl_name,
                    "Scope": "REGIONAL",
                    "DefaultAction": { "Allow": {} },
                    "VisibilityConfig": {
                        "SampledRequestsEnabled": false,
                        "CloudWatchMetricsEnabled": false,
                        "MetricName": acl_name,
                    },
                },
            },
            LOGGING: {
                "Type": "AWS::WAFv2::LoggingConfiguration",
                "Properties": {
                    "ResourceArn": { "Fn::GetAtt": [ACL, "Arn"] },
                    "LogDestinationConfigs": [destination],
                },
            },
            ECHO: {
                "Type": "AWS::WAFv2::WebACL",
                "Properties": {
                    "Name": echo_name,
                    "Scope": "REGIONAL",
                    "DefaultAction": { "Allow": {} },
                    "VisibilityConfig": {
                        "SampledRequestsEnabled": managed,
                        "CloudWatchMetricsEnabled": managed,
                        "MetricName": echo_name,
                    },
                },
            },
        },
        "Outputs": {
            ACL_ARN_OUTPUT: { "Value": { "Fn::GetAtt": [ACL, "Arn"] } },
            ECHO_ID_OUTPUT: { "Value": { "Fn::GetAtt": [ECHO, "Id"] } },
            MANAGED_OUTPUT: { "Value": managed },
        },
    })
    .to_string()
}

/// RULE: `Fn::GetAtt` reads the value of an attribute off a resource of the template with the
/// TYPE the publishing type declares for that attribute — so an attribute the type publishes as
/// a BOOLEAN reaches a boolean property of a dependent resource as a boolean, which the owning
/// service's own request validator takes, rather than as the text a resource's record holds it
/// as. The same attribute read into a stack OUTPUT is reported as text, an output value being a
/// string.
///
/// The case: `AWS::WAFv2::LoggingConfiguration` publishes `ManagedByFirewallManager`
/// ("indicates whether the logging configuration was created by Firewall Manager"), fed into
/// BOTH booleans of a second web ACL's `VisibilityConfig` and into an output of the same stack.
/// What the attribute reads as is AWS WAF's to report, never a value computed here, so the
/// assertion compares the web ACL's two booleans against what `GetLoggingConfiguration`
/// answers.
#[tokio::test]
async fn a_published_boolean_attribute_reaches_a_boolean_property_of_a_dependent_resource() {
    let case = "a second web ACL whose visibility booleans are the configuration's \
                ManagedByFirewallManager";
    let stack = "xsvc-wafv2-logging-consumed";
    let acl_name = "xsvc-wafv2-logging-consumed-acl";
    let echo_name = "xsvc-wafv2-logging-consumed-echo";
    let log_group = "aws-waf-logs-xsvc-consumed";
    let router = emulator();

    logs(
        &router,
        case,
        "CreateLogGroup",
        &json!({ "logGroupName": log_group }),
    )
    .await;
    let described = logs(
        &router,
        case,
        "DescribeLogGroups",
        &json!({ "logGroupNamePrefix": log_group }),
    )
    .await;
    let destination = described["logGroups"][0]["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: DescribeLogGroups reported no ARN: {described}"))
        .to_string();

    let deployed = completed_stack(
        &router,
        case,
        stack,
        &consuming_template(acl_name, echo_name, &destination),
        &[],
    )
    .await;
    let outputs = outputs_of(&deployed);
    let acl_arn = outputs
        .get(ACL_ARN_OUTPUT)
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: no web ACL ARN published: {outputs:?}"));
    let echo_id = outputs
        .get(ECHO_ID_OUTPUT)
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: no {ECHO} id published: {outputs:?}"));

    // What the attribute really is, as the service that holds the configuration reports it.
    let (status, answered) = wafv2(
        &router,
        "GetLoggingConfiguration",
        &json!({ "ResourceArn": acl_arn }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected GetLoggingConfiguration to answer 200, got {status} with \
         {answered}"
    );
    let managed = answered["LoggingConfiguration"]["ManagedByFirewallManager"].clone();
    assert!(
        managed.is_boolean(),
        "case {case:?}: expected AWS WAF to report the attribute as a boolean, got {managed}"
    );

    // ...and what the dependent web ACL was created with, which is that same boolean.
    let (status, answered) = wafv2(
        &router,
        "GetWebACL",
        &json!({ "Name": echo_name, "Scope": "REGIONAL", "Id": echo_id }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected GetWebACL for the dependent web ACL to answer 200, got {status} \
         with {answered}"
    );
    let visibility = answered["WebACL"]["VisibilityConfig"].clone();
    assert_eq!(
        (
            visibility.get("CloudWatchMetricsEnabled").cloned(),
            visibility.get("SampledRequestsEnabled").cloned(),
        ),
        (Some(managed.clone()), Some(managed.clone())),
        "case {case:?}: expected both visibility booleans to be the configuration's \
         {managed}, got {visibility}"
    );

    // The same attribute read into an OUTPUT is reported as text: an `OutputValue` is a string.
    assert_eq!(
        outputs.get(MANAGED_OUTPUT).map(String::as_str),
        Some(managed.to_string().as_str()),
        "case {case:?}: expected the output to carry the attribute as text, got {outputs:?}"
    );
}

/// One stack declaring the configuration's READ-ONLY property, and the value it states for it.
struct DeclaredReadOnly {
    case: &'static str,
    stack: &'static str,
    acl_name: &'static str,
    log_group: &'static str,
    /// The value the declaration states for `ManagedByFirewallManager`, as JSON text.
    stated: &'static str,
}

/// The rows: the classification is the TYPE's, so every value a declaration can state for the
/// property is refused the same way — `true`, `false`, and a value that is not a boolean at
/// all.
const DECLARED_READ_ONLY: &[DeclaredReadOnly] = &[
    DeclaredReadOnly {
        case: "a configuration declaring ManagedByFirewallManager true",
        stack: "xsvc-wafv2-logging-managed-true",
        acl_name: "xsvc-wafv2-logging-managed-true-acl",
        log_group: "aws-waf-logs-xsvc-managed-true",
        stated: "true",
    },
    DeclaredReadOnly {
        case: "a configuration declaring ManagedByFirewallManager false",
        stack: "xsvc-wafv2-logging-managed-false",
        acl_name: "xsvc-wafv2-logging-managed-false-acl",
        log_group: "aws-waf-logs-xsvc-managed-false",
        stated: "false",
    },
    DeclaredReadOnly {
        case: "a configuration declaring ManagedByFirewallManager as something else",
        stack: "xsvc-wafv2-logging-managed-text",
        acl_name: "xsvc-wafv2-logging-managed-text-acl",
        log_group: "aws-waf-logs-xsvc-managed-text",
        stated: "\"CUSTOMER\"",
    },
];

/// RULE: a property a resource type's schema marks READ-ONLY is no input to any call the type
/// makes, and the handler of a type that VALIDATES the model it was handed for one refuses the
/// declaration in its own sentence — which CloudFormation quotes in the envelope every handler
/// refusal is quoted in, under the class a refused REQUEST falls in.
///
/// The rows span the values a declaration can state for the property, the classification being
/// the type's rather than the value's: the two booleans and a value that is not one.
#[tokio::test]
async fn a_declared_read_only_property_of_the_configuration_is_refused_as_read_only() {
    for row in DECLARED_READ_ONLY {
        let case = row.case;
        let router = emulator();
        logs(
            &router,
            case,
            "CreateLogGroup",
            &json!({ "logGroupName": row.log_group }),
        )
        .await;
        let described = logs(
            &router,
            case,
            "DescribeLogGroups",
            &json!({ "logGroupNamePrefix": row.log_group }),
        )
        .await;
        let destination = described["logGroups"][0]["arn"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?}: DescribeLogGroups reported no ARN: {described}")
            })
            .to_string();
        let stated: Value =
            serde_json::from_str(row.stated).expect("the row's declared value parses");
        let template = json!({
            "Resources": {
                ACL: {
                    "Type": "AWS::WAFv2::WebACL",
                    "Properties": {
                        "Name": row.acl_name,
                        "Scope": "REGIONAL",
                        "DefaultAction": { "Allow": {} },
                        "VisibilityConfig": {
                            "SampledRequestsEnabled": false,
                            "CloudWatchMetricsEnabled": false,
                            "MetricName": row.acl_name,
                        },
                    },
                },
                LOGGING: {
                    "Type": "AWS::WAFv2::LoggingConfiguration",
                    "Properties": {
                        "ResourceArn": { "Fn::GetAtt": [ACL, "Arn"] },
                        "LogDestinationConfigs": [destination],
                        "ManagedByFirewallManager": stated,
                    },
                },
            },
        })
        .to_string();

        let created = cloudformation(
            &router,
            "CreateStack",
            &[("StackName", row.stack), ("TemplateBody", &template)],
        )
        .await;
        assert_eq!(
            created.status,
            200,
            "case {case:?}: expected HTTP 200 from CreateStack, got {} with {:?}",
            created.status,
            created.text()
        );
        let (settled, body) = settled_status(&router, row.stack).await;
        assert_eq!(
            settled, "ROLLBACK_COMPLETE",
            "case {case:?}: expected the declaration to be refused and rolled back, got \
             {settled:?} with {body}"
        );
        let failures = reported_failures(&router, row.stack).await;
        let refused = failures
            .iter()
            .find(|failure| failure.starts_with(&format!("{LOGGING} CREATE_FAILED")))
            .unwrap_or_else(|| {
                panic!("case {case:?}: no {LOGGING} CREATE_FAILED event: {failures:?}")
            });
        assert!(
            refused
                .contains("\"ManagedByFirewallManager is a Read-Only property\"")
                && refused.ends_with("HandlerErrorCode: InvalidRequest)"),
            "case {case:?}: expected the handler's own read-only sentence under the \
             invalid-request class, got {refused:?}"
        );
    }
}
