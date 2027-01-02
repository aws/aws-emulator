// SPDX-License-Identifier: CC0-1.0

//! WHICH properties a resource model this service renders carries, and WHEN a mutating
//! request reports one.
//!
//! Two halves of one rule about rendering a resource's model:
//!
//! * **a model this service reports carries every property the resource type's READ handler
//!   reports — the value the owning service holds for it, and where that service holds
//!   nothing for one, the effective value it answers with anyway — rather than only the
//!   properties something set.** A client reads a property out of this model to feed it back
//!   as a patch base or to compare it against a template, so a property that is always part
//!   of the type's model must be present with its effective value rather than absent.
//! * **a request whose desired state this service COMPUTES from the resource as it is — an
//!   update, which applies the caller's patch document to the resource's current model —
//!   reports that model on the `ProgressEvent` the call is accepted with**, projected the way
//!   a read projects it and without the properties the type's schema declares read-only,
//!   which the owning service computes and no desired state carries.
//!
//! The rows differ along what the rules generalise over: which of the owning service's own
//! calls set the value a model reports (a document put on the resource, a switch turned on
//! it, nothing at all), and — for what an update reports — whether the type's resources live
//! in another service's store or in this one's, and whether the type's schema declares a
//! read-only property at all.

use serde_json::{json, Value};

use super::emulator::{descriptions, progress, properties_of, text, Emulator, STATUS_IN_PROGRESS};

/// A type whose resources live in the CloudWatch Logs service's own store, and whose schema
/// declares properties that service keeps as documents and switches of its own.
const LOG_GROUP: &str = "AWS::Logs::LogGroup";

/// A type whose resources live in the Systems Manager service's own store, and whose schema
/// declares one read-only property.
const PARAMETER: &str = "AWS::SSM::Parameter";

/// The control: a type no provider of another service stands behind, whose resources live in
/// this service's own store and whose schema declares no read-only property at all.
const TABLE: &str = "AWS::Timestream::Table";

/// The model a read must report for the log group `name` while nothing has been configured on
/// it: its identity, the class every group carries, the two read-only ARNs its schema declares,
/// and the properties the type's read handler reports whatever has been set — no data protection
/// policy, no field index policy, and both of the group's switches off.
fn plain_group_model(name: &str) -> Value {
    json!({
        "LogGroupName": name,
        "LogGroupClass": "STANDARD",
        "Arn": engine::emulator_arn(
            "logs",
            super::emulator::SIGNING_REGION,
            &format!("log-group:{name}:*"),
        ),
        "LogGroupArn": engine::emulator_arn(
            "logs",
            super::emulator::SIGNING_REGION,
            &format!("log-group:{name}"),
        ),
        "DataProtectionPolicy": {},
        "FieldIndexPolicies": [],
        "DeletionProtectionEnabled": false,
        "BearerTokenAuthenticationEnabled": false,
    })
}

/// A data protection policy document in the form `PutDataProtectionPolicy$policyDocument`
/// documents: the Audit block with its `FindingsDestination`, then the Deidentify block with
/// the empty `MaskConfig`, both listing the same managed `DataIdentifier`.
fn data_protection_document() -> Value {
    let identifiers = json!(["arn:aws:dataprotection::aws:data-identifier/EmailAddress"]);
    json!({
        "Name": "reported-model-policy",
        "Version": "2021-06-01",
        "Statement": [
            {
                "Sid": "audit-sensitive-data",
                "DataIdentifier": identifiers,
                "Operation": {"Audit": {"FindingsDestination": {}}},
            },
            {
                "Sid": "mask-sensitive-data",
                "DataIdentifier": identifiers,
                "Operation": {"Deidentify": {"MaskConfig": {}}},
            },
        ],
    })
}

/// A field index policy document, in the form `PutIndexPolicy$policyDocument` documents: the
/// fields the policy indexes.
fn field_index_document() -> Value {
    json!({ "Fields": ["requestId"] })
}

/// One row of the read table: the case, the group it is about, the owning service's own
/// calls that configure that group, and what those leave the model reporting beyond a plain
/// group's.
type ReadRow = (
    &'static str,
    &'static str,
    Vec<(&'static str, Value)>,
    Value,
);

/// One row of the update table: the case, the emulator the owning service is mounted on, the
/// type, the desired state it is created from, the patch, the model the accepting event must
/// report, and the read-only properties no desired state carries.
type UpdateRow = (
    &'static str,
    Emulator,
    &'static str,
    Value,
    Value,
    Value,
    &'static [&'static str],
);

/// `model` with every member of `overrides` written over it, so a row states only the
/// properties its own setup changed.
fn with_overrides(model: &Value, overrides: &Value) -> Value {
    let mut expected = model.clone();
    for (property, value) in overrides.as_object().cloned().unwrap_or_default() {
        expected[property] = value;
    }
    expected
}

#[tokio::test]
async fn a_read_reports_every_property_the_types_read_handler_reports() {
    let emulator = Emulator::with_cloudwatch_logs();
    // (case, the group, the owning service's calls that configure it, what that leaves the
    // model reporting beyond a plain group's)
    let rows: Vec<ReadRow> = vec![
        (
            "a group nothing has been configured on",
            "unconfigured-group",
            Vec::new(),
            json!({}),
        ),
        (
            "a group whose deletion protection the owning service turned on",
            "protected-group",
            vec![(
                "PutLogGroupDeletionProtection",
                json!({
                    "logGroupIdentifier": "protected-group",
                    "deletionProtectionEnabled": true,
                }),
            )],
            json!({ "DeletionProtectionEnabled": true }),
        ),
        (
            "a group whose bearer token authentication the owning service enabled",
            "bearer-group",
            vec![(
                "PutBearerTokenAuthentication",
                json!({
                    "logGroupIdentifier": "bearer-group",
                    "bearerTokenAuthenticationEnabled": true,
                }),
            )],
            json!({ "BearerTokenAuthenticationEnabled": true }),
        ),
        (
            "a group the owning service holds a data protection policy for",
            "audited-group",
            vec![(
                "PutDataProtectionPolicy",
                json!({
                    "logGroupIdentifier": "audited-group",
                    "policyDocument": data_protection_document().to_string(),
                }),
            )],
            json!({ "DataProtectionPolicy": data_protection_document() }),
        ),
        (
            "a group the owning service holds a field index policy for",
            "indexed-group",
            vec![(
                "PutIndexPolicy",
                json!({
                    "logGroupIdentifier": "indexed-group",
                    "policyDocument": field_index_document().to_string(),
                }),
            )],
            json!({ "FieldIndexPolicies": [field_index_document()] }),
        ),
    ];

    for (case, name, configuration, overrides) in rows {
        let identifier = emulator
            .provision(LOG_GROUP, &json!({ "LogGroupName": name }))
            .await;
        for (operation, body) in configuration {
            emulator.logs_ok(operation, body).await;
        }
        let expected = with_overrides(&plain_group_model(name), &overrides);
        let reported = emulator.properties(LOG_GROUP, &identifier).await;
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the type's whole model, {expected:?}, got {reported:?}"
        );

        // The listing reports the same projection, which is what makes it the model of the
        // resource rather than of one call.
        let listed = emulator.list(LOG_GROUP, None, None).await;
        let found = descriptions(&listed)
            .into_iter()
            .find(|description| text(description, "Identifier") == identifier)
            .unwrap_or_else(|| panic!("case {case:?}: the listing must report the group"));
        let enumerated = properties_of(&found);
        assert_eq!(
            enumerated, expected,
            "case {case:?}: expected the listing to report {expected:?}, got {enumerated:?}"
        );
    }
}

#[tokio::test]
async fn an_update_reports_the_model_it_submits_on_the_event_that_accepts_it() {
    // (case, the emulator the owning service is mounted on, type name, desired state, the
    // patch, the model the accepting event must report, the read-only properties no desired
    // state carries)
    let rows: Vec<UpdateRow> = vec![
        (
            "a log group patched in the owning service's store",
            Emulator::with_cloudwatch_logs(),
            LOG_GROUP,
            json!({ "LogGroupName": "submitted-group", "RetentionInDays": 7 }),
            json!([{ "op": "replace", "path": "/RetentionInDays", "value": 90 }]),
            json!({
                "LogGroupName": "submitted-group",
                "LogGroupClass": "STANDARD",
                "RetentionInDays": 90,
                "DataProtectionPolicy": {},
                "FieldIndexPolicies": [],
                "DeletionProtectionEnabled": false,
                "BearerTokenAuthenticationEnabled": false,
            }),
            &["Arn", "LogGroupArn"],
        ),
        (
            "a parameter patched in the owning service's store",
            Emulator::with_ssm(),
            PARAMETER,
            json!({ "Name": "/submitted/parameter", "Type": "String", "Value": "v1" }),
            json!([{ "op": "replace", "path": "/Value", "value": "v2" }]),
            json!({
                "Name": "/submitted/parameter",
                "Type": "String",
                "Value": "v2",
                "DataType": "text",
            }),
            &["Arn"],
        ),
        (
            "a type whose schema declares no read-only property, served from this store",
            Emulator::new(),
            TABLE,
            json!({ "TableName": "submitted-table", "Tags": [] }),
            json!([{
                "op": "replace",
                "path": "/Tags",
                "value": [{ "Key": "team", "Value": "web" }],
            }]),
            json!({
                "TableName": "submitted-table",
                "Tags": [{ "Key": "team", "Value": "web" }],
            }),
            &[],
        ),
    ];

    for (case, emulator, type_name, desired, patch, expected, read_only) in rows {
        let identifier = emulator.provision(type_name, &desired).await;
        let (status, body) = emulator.update(type_name, &identifier, &patch, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with body {body:?}"
        );
        let accepted = progress(&body);
        // The event the CALL answers with, before the work it owes has fallen due: the model
        // is reported there, not only once the request has completed.
        assert_eq!(
            text(&accepted, "OperationStatus"),
            STATUS_IN_PROGRESS,
            "case {case:?}: expected the accepting event, got {accepted:?}"
        );
        let reported = text(&accepted, "ResourceModel");
        let submitted: Value = serde_json::from_str(&reported).unwrap_or_else(|_| {
            panic!("case {case:?}: expected a resource model, got {accepted:?}")
        });
        assert_eq!(
            submitted, expected,
            "case {case:?}: expected the submitted model {expected:?}, got {submitted:?}"
        );

        // A read of the resource once the work has been applied reports that same model, with
        // the read-only properties the owning service computes beside it.
        emulator.settled(&text(&accepted, "RequestToken")).await;
        let settled = emulator.properties(type_name, &identifier).await;
        for property in read_only {
            assert!(
                submitted.get(*property).is_none(),
                "case {case:?}: no desired state carries {property}, got {submitted:?}"
            );
            assert!(
                settled.get(*property).is_some(),
                "case {case:?}: a read must report {property}, got {settled:?}"
            );
        }
        let read_back = with_overrides(
            &expected,
            &Value::Object(
                read_only
                    .iter()
                    .filter_map(|property| {
                        settled
                            .get(*property)
                            .map(|value| ((*property).to_string(), value.clone()))
                    })
                    .collect(),
            ),
        );
        assert_eq!(
            settled, read_back,
            "case {case:?}: expected the read to report {read_back:?}, got {settled:?}"
        );
    }
}
