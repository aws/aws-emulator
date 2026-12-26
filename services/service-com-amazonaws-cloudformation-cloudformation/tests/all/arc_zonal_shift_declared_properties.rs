// SPDX-License-Identifier: CC0-1.0

//! The property SET the two `AWS::ARCZonalShift::*` resource types have, held against a plan,
//! end to end over the awsQuery wire.
//!
//! RULE: a resource type's schema states the complete set of properties a declaration of it may
//! carry, so a declaration carrying a member that set does not state is one no handler of the
//! type could be given — a `CreateChangeSet` over such a template settles the change set
//! `FAILED` with `ExecutionStatus` `UNAVAILABLE` and records one `VALIDATION_ERROR` operation
//! event for the resource that declared it (`PROPERTY_VALIDATION`, `FAILED`,
//! `Unsupported property [<member>]`, at that member's own
//! `/Resources/<logical id>/Properties/<member>`), and nothing of the stack is planned for
//! execution. A declaration every member of which the schema states plans cleanly.
//!
//! Neither of these two types states a `Tags` property: a configuration Amazon Application
//! Recovery Controller holds ABOUT a resource it did not create, and an account-level setting,
//! are no taggable resources of that service. What each type DOES state is in
//! `state::provisioner::arc_zonal_shift`, which the pre-deployment stage reads
//! (`state::property_validation::declared_properties`), so the properties the type has and the
//! properties the deployment applies cannot drift.
//!
//! The rows differ along what the rule generalises over: WHICH of the two types the declaration
//! is of, and what KIND of member its schema does not state (the tags neither type publishes, a
//! property the OTHER type of the same service has, and the owning API's own spelling of a
//! property the type does have) — plus one control row per type, whose declaration carries every
//! member its schema states, the read-only ones among them.
//!
//! Nothing here waits out a span: the store's due transitions are pulled into the past and a
//! read materialises them.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::change_set_lifecycle::{create_change_set, settle_the_store};
use crate::harness::{call, member, router_with_engine, xml_blocks, xml_text};
use service_com_amazonaws_cloudformation_cloudformation::state::{
    change_set_status, execution_status,
    property_validation::{declared_properties::unsupported_property_reason, PROPERTY_VALIDATION},
};

/// The two resource types under test, spelled as AWS's own resource-type reference publishes
/// them.
const NOTIFICATION_STATUS: &str = "AWS::ARCZonalShift::AutoshiftObserverNotificationStatus";
const ZONAL_AUTOSHIFT_CONFIGURATION: &str = "AWS::ARCZonalShift::ZonalAutoshiftConfiguration";

/// The `EventType` a validation result is reported under, from the model's `EventType` enum
/// (`smithy_query(query="shape", shape="EventType")`).
const VALIDATION_ERROR: &str = "VALIDATION_ERROR";

/// The `ValidationStatus` a failed validation carries, and how its failure was handled.
const FAILED: &str = "FAILED";
const FAIL: &str = "FAIL";

/// The logical id every row declares its resource under, so the paths the rows expect are the
/// paths of that one element of the submitted template.
const LOGICAL_ID: &str = "Autoshift";

/// The managed resource the configurations below are about, in the ARN form
/// `ResourceIdentifier` documents ("the identifier is the Amazon Resource Name (ARN) for the
/// resource").
const MANAGED_RESOURCE: &str = "arn:aws:elasticloadbalancing:us-east-1:000000000000:loadbalancer/app/zonal-shift-alb/73e2d6bc24d8a067";

/// The CloudWatch alarm a practice run configuration ends a run on.
const OUTCOME_ALARM: &str = "arn:aws:cloudwatch:us-east-1:000000000000:alarm:practice-run-outcome";

/// One row: a declaration of one of the two types, and the member its schema states no property
/// for — `None` for a declaration every member of which the schema states.
struct Row {
    case: &'static str,
    stack: &'static str,
    resource_type: &'static str,
    properties: Value,
    unsupported: Option<&'static str>,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a zonal autoshift configuration carrying the tags its type publishes no \
                   property for",
            stack: "arc-declared-configuration-tags",
            resource_type: ZONAL_AUTOSHIFT_CONFIGURATION,
            properties: json!({
                "ResourceIdentifier": MANAGED_RESOURCE,
                "PracticeRunConfiguration": {
                    "OutcomeAlarms": [{"Type": "CLOUDWATCH", "AlarmIdentifier": OUTCOME_ALARM}],
                },
                "Tags": [{"Key": "team", "Value": "payments"}],
            }),
            unsupported: Some("Tags"),
        },
        Row {
            case: "a zonal autoshift configuration carrying the status property the account's \
                   setting has",
            stack: "arc-declared-configuration-status",
            resource_type: ZONAL_AUTOSHIFT_CONFIGURATION,
            properties: json!({
                "ResourceIdentifier": MANAGED_RESOURCE,
                "Status": "ENABLED",
            }),
            unsupported: Some("Status"),
        },
        Row {
            case: "a zonal autoshift configuration carrying the owning API's spelling of the \
                   identifier",
            stack: "arc-declared-configuration-api-member",
            resource_type: ZONAL_AUTOSHIFT_CONFIGURATION,
            properties: json!({
                "ResourceIdentifier": MANAGED_RESOURCE,
                "resourceIdentifier": MANAGED_RESOURCE,
            }),
            unsupported: Some("resourceIdentifier"),
        },
        Row {
            case: "the account's notification setting carrying the tags its type publishes no \
                   property for",
            stack: "arc-declared-notification-tags",
            resource_type: NOTIFICATION_STATUS,
            properties: json!({
                "Status": "ENABLED",
                "Tags": [{"Key": "team", "Value": "payments"}],
            }),
            unsupported: Some("Tags"),
        },
        Row {
            case: "the account's notification setting carrying the status property a \
                   configuration has",
            stack: "arc-declared-notification-foreign-member",
            resource_type: NOTIFICATION_STATUS,
            properties: json!({
                "Status": "ENABLED",
                "ZonalAutoshiftStatus": "ENABLED",
            }),
            unsupported: Some("ZonalAutoshiftStatus"),
        },
        Row {
            case: "a zonal autoshift configuration carrying every member its schema states",
            stack: "arc-declared-configuration-control",
            resource_type: ZONAL_AUTOSHIFT_CONFIGURATION,
            properties: json!({
                "ResourceIdentifier": MANAGED_RESOURCE,
                "ZonalAutoshiftStatus": "ENABLED",
                "PracticeRunConfiguration": {
                    "OutcomeAlarms": [{"Type": "CLOUDWATCH", "AlarmIdentifier": OUTCOME_ALARM}],
                    "BlockedWindows": ["Mon:18:30-Mon:19:30"],
                    "BlockedDates": ["2026-12-25"],
                },
            }),
            unsupported: None,
        },
        Row {
            case: "the account's notification setting carrying its status and the read-only \
                   members its schema states",
            stack: "arc-declared-notification-control",
            resource_type: NOTIFICATION_STATUS,
            properties: json!({
                "Status": "ENABLED",
                "AccountId": "000000000000",
                "Region": "us-east-1",
            }),
            unsupported: None,
        },
    ]
}

/// The template one row submits: its resource under [`LOGICAL_ID`], with the row's properties.
fn template(row: &Row) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {LOGICAL_ID: {"Type": row.resource_type, "Properties": row.properties}},
    })
    .to_string()
}

/// Every validation result one operation recorded, as the fields a client reads them by.
async fn validation_results(
    case: &str,
    router: &MultiServiceRouter,
    stack: &str,
    change_set: &str,
) -> Vec<Vec<String>> {
    let (code, body) = call(
        router,
        "DescribeEvents",
        &[
            member("StackName", stack),
            member("ChangeSetName", change_set),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: the operation's events must be readable, got {code} {body}"
    );
    xml_blocks(&body, "member")
        .iter()
        .filter(|event| xml_text(event, "ValidationName").is_some())
        .map(|event| {
            [
                "EventType",
                "ValidationName",
                "ValidationStatus",
                "ValidationFailureMode",
                "LogicalResourceId",
                "ValidationStatusReason",
                "ValidationPath",
            ]
            .iter()
            .map(|field| xml_text(event, field).unwrap_or_default())
            .collect()
        })
        .collect()
}

/// Every row: a plan over a declaration carrying a member its type's schema states no property
/// for settles `FAILED`/`UNAVAILABLE` with that member reported at its own path, and the
/// declarations whose members the schema all states plan cleanly.
#[tokio::test]
async fn a_member_neither_arc_zonal_shift_type_states_fails_the_change_set() {
    let (router, engine) = router_with_engine();
    for row in rows() {
        let case = row.case;
        let change_set = format!("cs-{}", row.stack);
        let (code, body) = create_change_set(
            &router,
            row.stack,
            &change_set,
            &[
                member("ChangeSetType", "CREATE"),
                member("TemplateBody", &template(&row)),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: the change set is created and then validated, got {code} {body}"
        );
        settle_the_store(&router, &engine).await;

        let (code, described) = call(
            &router,
            "DescribeChangeSet",
            &[
                member("StackName", row.stack),
                member("ChangeSetName", &change_set),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: DescribeChangeSet answered {code} with {described}"
        );
        let settled = (
            xml_text(&described, "Status").unwrap_or_default(),
            xml_text(&described, "ExecutionStatus").unwrap_or_default(),
        );
        let expected = match row.unsupported {
            Some(_) => (
                change_set_status::FAILED.to_string(),
                execution_status::UNAVAILABLE.to_string(),
            ),
            None => (
                change_set_status::CREATE_COMPLETE.to_string(),
                execution_status::AVAILABLE.to_string(),
            ),
        };
        assert_eq!(
            settled, expected,
            "case {case:?}: expected the change set to settle {expected:?}, got {settled:?} \
             ({described})"
        );

        let reported = validation_results(case, &router, row.stack, &change_set).await;
        let wanted: Vec<Vec<String>> = row
            .unsupported
            .map(|property| {
                vec![vec![
                    VALIDATION_ERROR.to_string(),
                    PROPERTY_VALIDATION.to_string(),
                    FAILED.to_string(),
                    FAIL.to_string(),
                    LOGICAL_ID.to_string(),
                    unsupported_property_reason(property),
                    format!("/Resources/{LOGICAL_ID}/Properties/{property}"),
                ]]
            })
            .unwrap_or_default();
        assert_eq!(
            reported, wanted,
            "case {case:?}: expected the validation results {wanted:?}, got {reported:?}"
        );
    }
}
