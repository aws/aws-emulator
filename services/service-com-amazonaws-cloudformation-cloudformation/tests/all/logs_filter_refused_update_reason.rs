// SPDX-License-Identifier: CC0-1.0

//! What a resource of a type AMAZON CLOUDWATCH LOGS owns reports on its `UPDATE_FAILED` event,
//! end to end over the awsQuery wire with that service mounted beside CloudFormation on one
//! engine.
//!
//! RULE under test: **a provider written against the resource-provider plugin re-raises a
//! refusal of its REQUEST as that plugin's invalid-request exception on the UPDATE path exactly
//! as on the create path: the reason names the TYPE the handler manages ahead of the owning
//! service's own sentence and that service's SDK diagnostic of the refused call — the service as
//! its SDK names it, the HTTP status it answered and the id of the call — and the resource the
//! refused update could not change is still configured as it was before the update.**
//!
//! Why it matters: deploy tooling, CI log scrapers and consoles parse a failed resource's
//! `ResourceStatusReason` to attribute a stack failure to the downstream API call that caused
//! it — which resource class failed, which service refused it and with what status. A reason
//! carrying only the service's bare sentence names neither the class nor the call, so an update
//! that was refused cannot be traced back to the request that was refused; and a reason reported
//! for a change that was in fact applied would send that client looking for a drift that is not
//! there.
//!
//! The rows differ along what the rule generalises over: WHICH type of the owning service was
//! updated (a metric filter and a subscription filter, each naming its own type in the
//! exception), WHICH call of that service refused the new declaration (`PutMetricFilter` and
//! `PutSubscriptionFilter`), and WHICH sentence that service worded for it (a pattern it cannot
//! read, in either of the two spellings of that defect it has a message for). The recorded
//! instance that led here is the metric filter's unreadable-pattern row; the other two rows are
//! ones it did not cite.
//!
//! The POSITIVE CONTROL is inside every row: the stack is deployed with a declaration that
//! service ACCEPTS first, read back through that service's own wire, and read again after the
//! refused update — so the wording above is what a REFUSAL reports and the refusal leaves the
//! filter that was in force where it was.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{assert_sdk_diagnostic, failed_resource_reason, quoted_and_class};
use crate::logs_group_children_resources::logs;
use crate::stack_lifecycle::{
    acknowledging_iam, call, create_stack, member, router, settled_stack, xml_text, REGION,
};

/// The name Amazon CloudWatch Logs's SDK states for the service in the diagnostic it appends to
/// the exception it raises for a refused call.
const LOGS_SERVICE: &str = "CloudWatchLogs";

/// The HTTP status that service answers a refused request with, from the `httpError` its model
/// declares for `InvalidParameterException`
/// (`smithy_query(query="operation",operation="PutMetricFilter,PutSubscriptionFilter")`).
const REFUSED_REQUEST_STATUS: u16 = 400;

/// The `HandlerErrorCode` class a refused REQUEST is reported under, one of the model's own
/// `HandlerErrorCode` values.
const INVALID_REQUEST: &str = "InvalidRequest";

/// The statuses a refused update leaves behind: the stack rolls the update back, and the
/// resource whose new declaration was refused records its own failure.
const UPDATE_ROLLBACK_COMPLETE: &str = "UPDATE_ROLLBACK_COMPLETE";
const UPDATE_FAILED: &str = "UPDATE_FAILED";
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// The logical id of the filter every row updates, as the templates below declare it.
const FILTER: &str = "Filter";

/// The two filter types a stack declares on a log group, each with the call of the owning
/// service that configures it and the read that reports what is in force.
#[derive(Clone, Copy, Debug)]
enum Filter {
    Metric,
    Subscription,
}

impl Filter {
    /// The resource type the provider of this filter manages, which is the label its
    /// invalid-request exception carries.
    fn resource_type(self) -> &'static str {
        match self {
            Self::Metric => "AWS::Logs::MetricFilter",
            Self::Subscription => "AWS::Logs::SubscriptionFilter",
        }
    }

    /// The read that reports the filters that service holds on a group, and the member of its
    /// answer that carries them.
    fn describe(self) -> (&'static str, &'static str) {
        match self {
            Self::Metric => ("DescribeMetricFilters", "metricFilters"),
            Self::Subscription => ("DescribeSubscriptionFilters", "subscriptionFilters"),
        }
    }
}

/// The transformation a declared metric filter states, which is beside the point of every row:
/// what the rows are about is the refusal, not the metric.
fn transformations() -> Value {
    json!([{
        "MetricName": "Latency",
        "MetricNamespace": "Platform/Logs",
        "MetricValue": "1"
    }])
}

/// The template one row deploys: the group, whatever the filter needs to be configured at all,
/// and the one filter on it with `pattern` declared.
///
/// The group is declared in the template so the filter is put on a group this deployment really
/// made, and the filter's own name is stated so the read-back addresses the same filter before
/// and after the refused update. A SUBSCRIPTION filter's delivery is validated when it is
/// configured — CloudWatch Logs assumes the role the put names and test-delivers to the
/// destination — so the stream it delivers to and the role it delivers under are declared beside
/// it and really created.
fn template(filter: Filter, group: &str, filter_name: &str, pattern: &str) -> String {
    let mut resources = json!({
        "Group": {
            "Type": "AWS::Logs::LogGroup",
            "Properties": {"LogGroupName": group}
        }
    });
    let mut properties = json!({
        "FilterName": filter_name,
        "LogGroupName": {"Ref": "Group"},
        "FilterPattern": pattern
    });
    match filter {
        Filter::Metric => {
            properties["MetricTransformations"] = transformations();
        }
        Filter::Subscription => {
            properties["DestinationArn"] = json!({"Fn::GetAtt": ["DestStream", "Arn"]});
            properties["RoleArn"] = json!({"Fn::GetAtt": ["CWLRole", "Arn"]});
            resources["DestStream"] = json!({
                "Type": "AWS::Kinesis::Stream",
                "Properties": {"Name": format!("{group}-dest"), "ShardCount": 1}
            });
            resources["CWLRole"] = json!({
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "RoleName": format!("{group}-role"),
                    "AssumeRolePolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": {"Service": "logs.amazonaws.com"},
                            "Action": "sts:AssumeRole"
                        }]
                    },
                    "Policies": [{
                        "PolicyName": "deliver",
                        "PolicyDocument": {
                            "Version": "2012-10-17",
                            "Statement": [{
                                "Effect": "Allow",
                                "Action": ["kinesis:PutRecord", "kinesis:PutRecords"],
                                "Resource": {"Fn::GetAtt": ["DestStream", "Arn"]}
                            }]
                        }
                    }]
                }
            });
        }
    }
    resources["Filter"] = json!({
        "Type": filter.resource_type(),
        "Properties": properties
    });
    json!({"Resources": resources}).to_string()
}

/// One row: the filter a stack deploys with a pattern that service accepts, and the pattern the
/// update declares that it refuses.
struct Row {
    case: &'static str,
    filter: Filter,
    stack: &'static str,
    group: &'static str,
    filter_name: &'static str,
    /// The pattern the create declares, which that service accepts and holds.
    accepted: &'static str,
    /// The pattern the update declares, which that service refuses.
    refused: &'static str,
    /// A fragment of the owning service's own sentence the reported message must carry.
    sentence: &'static str,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            // The recorded shape of the defect: a metric filter updated to a pattern whose
            // conditions that service cannot read.
            case: "a metric filter updated to a pattern that service cannot read",
            filter: Filter::Metric,
            stack: "logs-update-reason-bad-pattern",
            group: "logs-update-reason-bad-pattern-group",
            filter_name: "logs-update-reason-bad-pattern-filter",
            accepted: "{ $.latency > 0 }",
            refused: "{ $.latency = }",
            sentence: "Invalid metric filter pattern",
        },
        Row {
            // The other spelling of an unreadable pattern, which that service has a message of
            // its own for: a bracketed form that never closes.
            case: "a metric filter updated to a pattern that never closes the form it opened",
            filter: Filter::Metric,
            stack: "logs-update-reason-unclosed-pattern",
            group: "logs-update-reason-unclosed-pattern-group",
            filter_name: "logs-update-reason-unclosed-pattern-filter",
            accepted: "{ $.latency > 0 }",
            refused: "{ $.latency > 0",
            sentence: "If a filter pattern starts with '{' it must end with '}'",
        },
        Row {
            // The other TYPE, refused by the other call: the exception names the type THIS
            // provider manages, and that service words a log-event filter pattern's refusal
            // with its own sentence for it.
            case: "a subscription filter updated to a pattern that service cannot read",
            filter: Filter::Subscription,
            stack: "logs-update-reason-bad-subscription",
            group: "logs-update-reason-bad-subscription-group",
            filter_name: "logs-update-reason-bad-subscription-filter",
            accepted: "{ $.level = \"ERROR\" }",
            refused: "{ $.level = }",
            sentence: "Invalid filter pattern",
        },
    ]
}

/// `UpdateStack` with a template body, asserted to be ACCEPTED: the verdict on the new
/// declaration is reached on the stack's own timeline, so a refused update is answered 200 all
/// the same.
/// The IAM resource a subscription filter's delivery role is declared as is acknowledged, so a
/// row that declares one is accepted whichever of the two capabilities it requires.
async fn update_stack(router: &MultiServiceRouter, case: &str, stack: &str, body: &str) {
    let members = acknowledging_iam(&[member("StackName", stack), member("TemplateBody", body)]);
    let (http_status, answered) = call(router, "UpdateStack", &members).await;
    assert_eq!(
        http_status, 200,
        "case {case:?}: expected UpdateStack to be accepted, got {http_status} {answered}"
    );
}

/// The `filterPattern` Amazon CloudWatch Logs itself reports for `filter_name` on `group`, read
/// over that service's own wire — the one reading of what is really in force, so the control
/// before the update and the check after it ask the same question.
async fn held_pattern(router: &MultiServiceRouter, case: &str, row: &Row) -> Option<String> {
    let (operation, listed) = row.filter.describe();
    let (status, answered) = logs(
        router,
        operation,
        &json!({"logGroupName": row.group, "filterNamePrefix": row.filter_name}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: {operation} must answer 200, got {status} {answered}"
    );
    answered
        .get(listed)
        .and_then(Value::as_array)
        .and_then(|filters| {
            filters
                .iter()
                .find(|filter| {
                    filter.get("filterName").and_then(Value::as_str) == Some(row.filter_name)
                })
                .and_then(|filter| filter.get("filterPattern").and_then(Value::as_str))
                .map(ToString::to_string)
        })
}

/// Hold the quoted message of a refused REQUEST to the exception the type's provider raises: the
/// plugin's own wording naming `resource_type`, then the owning service's sentence, then that
/// service's SDK diagnostic of the call — the last of which is read through the harness's own
/// reader of that shape, so this suite and every other suite over a refused resource read it the
/// same way.
fn assert_wrapped(case: &str, quoted: &str, resource_type: &str, sentence: &str) {
    let opener = format!("Invalid request provided: {resource_type}. ");
    let exception = quoted.strip_prefix(&opener).unwrap_or_else(|| {
        panic!("case {case:?}: expected the message to open with {opener:?}, got {quoted:?}")
    });
    assert!(
        exception.contains(sentence),
        "case {case:?}: expected the service's own sentence carrying {sentence:?}, got \
         {exception:?}"
    );
    assert_sdk_diagnostic(case, exception, LOGS_SERVICE, REFUSED_REQUEST_STATUS);
}

#[tokio::test]
async fn a_refused_update_of_a_logs_filter_reports_the_exception_its_provider_raised() {
    for row in rows() {
        let case = row.case;
        let router = router();

        // The control: the declaration that service accepts is really put on the group.
        let deployed = template(row.filter, row.group, row.filter_name, row.accepted);
        let (status, created) =
            create_stack(&router, row.stack, &deployed, &acknowledging_iam(&[])).await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateStack must answer 200, got {status} {created}"
        );
        let body = settled_stack(&router, case, row.stack).await;
        assert_eq!(
            xml_text(&body, "StackStatus").as_deref(),
            Some(CREATE_COMPLETE),
            "case {case:?}: expected the accepted declaration to complete, got {body}"
        );
        let in_force = held_pattern(&router, case, &row).await;
        assert_eq!(
            in_force.as_deref(),
            Some(row.accepted),
            "case {case:?}: expected the declared pattern to be in force on the group, got \
             {in_force:?}"
        );

        // The update that service refuses: the stack rolls it back...
        let broken = template(row.filter, row.group, row.filter_name, row.refused);
        update_stack(&router, case, row.stack, &broken).await;
        let body = settled_stack(&router, case, row.stack).await;
        assert_eq!(
            xml_text(&body, "StackStatus").as_deref(),
            Some(UPDATE_ROLLBACK_COMPLETE),
            "case {case:?}: expected the refused update to be rolled back, got {body}"
        );

        // ...and the filter's own event reports the exception its provider raised.
        let reason = failed_resource_reason(case, &router, REGION, row.stack, FILTER, UPDATE_FAILED)
            .await;
        let (quoted, class) = quoted_and_class(case, &reason);
        assert_eq!(
            class, INVALID_REQUEST,
            "case {case:?}: expected the {INVALID_REQUEST} class, got {class:?} in {reason:?}"
        );
        assert_wrapped(case, &quoted, row.filter.resource_type(), row.sentence);

        // The refusal changed nothing: the filter that was in force still is.
        let still = held_pattern(&router, case, &row).await;
        assert_eq!(
            still.as_deref(),
            Some(row.accepted),
            "case {case:?}: expected the refused update to leave the pattern in force where it \
             was, got {still:?}"
        );
    }
}
