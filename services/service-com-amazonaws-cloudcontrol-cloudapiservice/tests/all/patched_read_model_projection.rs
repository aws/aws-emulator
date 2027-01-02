// SPDX-License-Identifier: CC0-1.0

//! WHICH keys a resource model this API reports carries AFTER a patch has been applied to the
//! resource.
//!
//! The rule every case here holds the emulator to: **a resource model Cloud Control API reports
//! is the resource TYPE's model — the properties its registry schema declares and no others —
//! at every read of the resource's life, so a patch changes the VALUES a read reports and never
//! the key set, and the document a client reads back after an update is one the type's schema
//! admits as a desired state.** The documented workflow is to read a model, edit it and submit
//! it back, so a key the schema does not declare — a field of the owning service's own record
//! carried through the projection — breaks the round trip and shows as drift that does not
//! exist.
//!
//! The rows differ along what the rule generalises over: which owning service holds the
//! resource, which type it is of, which property the patch touches, and which patch operation
//! touches it — one that replaces a value the resource already had, one that adds a property it
//! did not carry, and one that takes a property away again.
//!
//! `schema_projected_read_model` holds the same rule for the read that FOLLOWS a create, and
//! `log_group_arn_spellings` the one about the two ARN spellings a log group's owning service
//! publishes; what is asserted here is that an update leaves both bounds where they were.

use std::collections::BTreeSet;

use serde_json::{json, Map, Value};

use super::emulator::{progress, text, Emulator, STATUS_SUCCESS};

/// The type whose resources live in the CloudWatch Logs service's own store, whose own reader
/// answers fields this type's schema declares no property for.
const LOG_GROUP: &str = "AWS::Logs::LogGroup";

/// The type whose resources live in the Systems Manager service's own store.
const PARAMETER: &str = "AWS::SSM::Parameter";

/// The type whose resources live in the Amazon Kinesis Data Streams service's own store.
const STREAM: &str = "AWS::Kinesis::Stream";

/// The schema property carrying a log group's ARN in the spelling that scopes the group's
/// events, one of the two spellings of it the type declares.
const ARN: &str = "Arn";

/// The schema property carrying the OTHER spelling, the one without that suffix.
const LOG_GROUP_ARN: &str = "LogGroupArn";

/// The suffix the `Arn` the schema declares carries, which the schema's OTHER spelling of it
/// does not.
const EVENT_SCOPE_SUFFIX: &str = ":*";

/// EVERY property the `AWS::Logs::LogGroup` schema declares.
///
/// Catalog source: the `properties` object of that type's resource provider schema, as
/// CloudFormation publishes it (`DescribeType`), together with the read-only property its
/// `readOnlyProperties` points at. Stated here rather than read from the code under test, so a
/// row fails when the projection and the code's own catalogue drift together.
const LOG_GROUP_PROPERTIES: &[&str] = &[
    "Arn",
    "BearerTokenAuthenticationEnabled",
    "DataProtectionPolicy",
    "DeletionProtectionEnabled",
    "FieldIndexPolicies",
    "KmsKeyId",
    "LogGroupArn",
    "LogGroupClass",
    "LogGroupName",
    "RetentionInDays",
    "Tags",
];

/// EVERY property the `AWS::SSM::Parameter` schema declares, with the read-only `Arn` its read
/// handler reports beside them (same catalog source as above).
const PARAMETER_PROPERTIES: &[&str] = &[
    "AllowedPattern",
    "Arn",
    "DataType",
    "Description",
    "Name",
    "Policies",
    "Tags",
    "Tier",
    "Type",
    "Value",
];

/// EVERY property the `AWS::Kinesis::Stream` schema declares, with the read-only `Arn` among
/// them (same catalog source as above).
const STREAM_PROPERTIES: &[&str] = &[
    "Arn",
    "Name",
    "RetentionPeriodHours",
    "ShardCount",
    "StreamEncryption",
    "StreamModeDetails",
    "Tags",
];

/// The retentions a log group may be put under, read from the catalogue the OWNING service
/// publishes rather than restated here, so a row cannot disagree with that API about what a
/// retention may be: the lowest entry and one from the middle of the set.
fn published_retentions() -> (i64, i64) {
    let published =
        ::service_com_amazonaws_cloudwatchlogs_logs_20140328::state::RETENTION_IN_DAYS_VALUES;
    (
        i64::from(published[0]),
        i64::from(published[published.len() / 2]),
    )
}

/// The keys `model` carries, sorted, so a case can name them in its own assertion.
fn keys(model: &Value) -> Vec<String> {
    let mut keys: Vec<String> = model
        .as_object()
        .map(|model| model.keys().cloned().collect())
        .unwrap_or_default();
    keys.sort();
    keys
}

/// One row of the patch table: how the resource came to exist, what the patch does to it, and
/// what a read must then report.
struct Patched {
    /// What this row varies, named in every assertion it makes.
    case: &'static str,
    /// The emulator the owning service of the row's type is mounted on.
    emulator: Emulator,
    /// The type the resource is of.
    type_name: &'static str,
    /// The desired state the resource is created from.
    desired: Value,
    /// The patch document the update carries.
    patch: Value,
    /// What a read must report for each property the patch touches: the value it now carries,
    /// or `None` for a property the patch took away.
    settled: Vec<(&'static str, Option<Value>)>,
    /// EVERY property the type's schema declares.
    declared: &'static [&'static str],
}

#[tokio::test]
async fn a_read_after_a_patch_reports_only_properties_the_types_schema_declares() {
    let (lowest, middle) = published_retentions();
    let rows = vec![
        Patched {
            case: "a retention replaced on a log group that was created under one",
            emulator: Emulator::with_cloudwatch_logs(),
            type_name: LOG_GROUP,
            desired: json!({ "LogGroupName": "patched-retention", "RetentionInDays": lowest }),
            patch: json!([{ "op": "replace", "path": "/RetentionInDays", "value": middle }]),
            settled: vec![("RetentionInDays", Some(json!(middle)))],
            declared: LOG_GROUP_PROPERTIES,
        },
        Patched {
            case: "a retention added to a log group that carried none",
            emulator: Emulator::with_cloudwatch_logs(),
            type_name: LOG_GROUP,
            desired: json!({ "LogGroupName": "/aws-emulator/patched/added" }),
            patch: json!([{ "op": "add", "path": "/RetentionInDays", "value": lowest }]),
            settled: vec![("RetentionInDays", Some(json!(lowest)))],
            declared: LOG_GROUP_PROPERTIES,
        },
        Patched {
            case: "a retention taken away from a log group that was under one",
            emulator: Emulator::with_cloudwatch_logs(),
            type_name: LOG_GROUP,
            desired: json!({ "LogGroupName": "patched.dropped", "RetentionInDays": middle }),
            patch: json!([{ "op": "remove", "path": "/RetentionInDays" }]),
            settled: vec![("RetentionInDays", None)],
            declared: LOG_GROUP_PROPERTIES,
        },
        Patched {
            case: "a tag set added to a log group beside the retention it keeps",
            emulator: Emulator::with_cloudwatch_logs(),
            type_name: LOG_GROUP,
            desired: json!({ "LogGroupName": "patched-tagged", "RetentionInDays": lowest }),
            patch: json!([{
                "op": "add",
                "path": "/Tags",
                "value": [{ "Key": "team", "Value": "platform" }],
            }]),
            settled: vec![
                ("Tags", Some(json!([{ "Key": "team", "Value": "platform" }]))),
                ("RetentionInDays", Some(json!(lowest))),
            ],
            declared: LOG_GROUP_PROPERTIES,
        },
        Patched {
            case: "the value of a parameter of another owning service, replaced",
            emulator: Emulator::with_ssm(),
            type_name: PARAMETER,
            desired: json!({ "Name": "/patched/value", "Type": "String", "Value": "before" }),
            patch: json!([{ "op": "replace", "path": "/Value", "value": "after" }]),
            settled: vec![("Value", Some(json!("after")))],
            declared: PARAMETER_PROPERTIES,
        },
        Patched {
            case: "a tag set added to a parameter that carried none",
            emulator: Emulator::with_ssm(),
            type_name: PARAMETER,
            desired: json!({ "Name": "/patched/tagged", "Type": "String", "Value": "v1" }),
            // A parameter's tags are carried as the OBJECT its schema declares, where a log
            // group's are a list of pairs — so the rows span both forms the property takes.
            patch: json!([{ "op": "add", "path": "/Tags", "value": { "team": "orders" } }]),
            settled: vec![("Tags", Some(json!({ "team": "orders" })))],
            declared: PARAMETER_PROPERTIES,
        },
        Patched {
            case: "a tag set added to a data stream of a third owning service",
            emulator: Emulator::with_kinesis(),
            type_name: STREAM,
            desired: json!({ "Name": "patched-stream", "ShardCount": 1 }),
            patch: json!([{
                "op": "add",
                "path": "/Tags",
                "value": [{ "Key": "owner", "Value": "platform" }],
            }]),
            settled: vec![("Tags", Some(json!([{ "Key": "owner", "Value": "platform" }])))],
            declared: STREAM_PROPERTIES,
        },
    ];

    // The rows are independent of one another, so every create is STARTED before any of them is
    // waited for, and the same for every patch: one transition span covers them all.
    let mut creating = Vec::new();
    for row in &rows {
        let accepted = row
            .emulator
            .create_ok(row.type_name, &row.desired, None)
            .await;
        creating.push(text(&accepted, "RequestToken"));
    }
    let mut identifiers = Vec::new();
    for (row, token) in rows.iter().zip(&creating) {
        identifiers.push(text(&row.emulator.settled(token).await, "Identifier"));
    }

    let mut before = Vec::new();
    let mut patching = Vec::new();
    for (row, identifier) in rows.iter().zip(&identifiers) {
        before.push(row.emulator.properties(row.type_name, identifier).await);
        let (status, body) = row
            .emulator
            .update(row.type_name, identifier, &row.patch, None)
            .await;
        assert_eq!(
            status, 200,
            "case {:?}: expected HTTP 200 from UpdateResource, got {status} with body {body:?}",
            row.case
        );
        patching.push(text(&progress(&body), "RequestToken"));
    }

    for (index, row) in rows.iter().enumerate() {
        let (case, emulator, type_name) = (row.case, &row.emulator, row.type_name);
        let (settled, declared) = (&row.settled, row.declared);
        emulator.settled(&patching[index]).await;
        let before = &before[index];
        let after = emulator.properties(type_name, &identifiers[index]).await;

        // The patch really was applied, so what follows is asserted of a post-patch read rather
        // than of a model nothing touched.
        for (property, value) in settled {
            assert_eq!(
                after.get(*property),
                value.as_ref(),
                "case {case:?}: expected the patch to leave {property} as {value:?}, got {after:?}"
            );
        }

        // Every key of that model is a property the type's schema declares...
        let reported = keys(&after);
        assert!(
            !reported.is_empty(),
            "case {case:?}: expected the type's model, got {after:?}"
        );
        for property in &reported {
            assert!(
                declared.contains(&property.as_str()),
                "case {case:?}: {property:?} is no property of {type_name}, the model reported \
                 {reported:?} against the schema's {declared:?}"
            );
        }

        // ...and the key SET is the one the read reported before, moved only by the properties
        // the patch set or took away: an update changes values, never which keys the projection
        // carries.
        let mut expected: BTreeSet<String> = keys(before).into_iter().collect();
        for (property, value) in settled {
            if value.is_some() {
                expected.insert((*property).to_string());
            } else {
                expected.remove(*property);
            }
        }
        let expected: Vec<String> = expected.into_iter().collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the key set {expected:?} the patch leaves, got {reported:?} \
             from {after:?}"
        );
    }
}

#[tokio::test]
async fn the_model_a_patched_log_group_reports_is_a_desired_state_the_schema_admits() {
    let emulator = Emulator::with_cloudwatch_logs();
    let (lowest, middle) = published_retentions();
    let name = "round-tripped-group";
    let identifier = emulator
        .provision(
            LOG_GROUP,
            &json!({ "LogGroupName": name, "RetentionInDays": lowest }),
        )
        .await;
    emulator
        .update_and_settle(
            LOG_GROUP,
            &identifier,
            &json!([{ "op": "replace", "path": "/RetentionInDays", "value": middle }]),
        )
        .await;
    let model = emulator.properties(LOG_GROUP, &identifier).await;

    // The owning service's own reader answers a SECOND spelling of the group's ARN beside the
    // scoped one, and the type's schema declares a property for each: the post-patch model
    // carries both, under their own keys and with the reader's own values.
    let entry = described(&emulator, name).await;
    let unscoped = entry["logGroupArn"].as_str().unwrap_or_default().to_string();
    assert!(
        !unscoped.is_empty() && !unscoped.ends_with(EVENT_SCOPE_SUFFIX),
        "the owning service's reader must answer the unscoped spelling for this case to \
         discriminate, got {entry:?}"
    );
    assert_eq!(
        model[ARN].as_str(),
        entry["arn"].as_str(),
        "expected {ARN} to be the scoped spelling the owning service's reader answers, got \
         {model:?} against {entry:?}"
    );
    assert_eq!(
        model[LOG_GROUP_ARN].as_str(),
        Some(unscoped.as_str()),
        "expected {LOG_GROUP_ARN} to be the unscoped spelling the owning service's reader \
         answers, got {model:?} against {entry:?}"
    );

    // The documented round trip: that model, under a fresh identity and without the read-only
    // properties no desired state may set, is a desired state this API accepts — which it is
    // only if every key it carries is one the type's schema declares.
    let copy_name = "round-tripped-group-copy";
    let mut desired: Map<String, Value> = model
        .as_object()
        .cloned()
        .unwrap_or_else(|| panic!("a resource model is an object, got {model:?}"));
    desired.remove(ARN);
    desired.remove(LOG_GROUP_ARN);
    desired.insert("LogGroupName".to_string(), json!(copy_name));
    let (status, body) = emulator
        .create(LOG_GROUP, &Value::Object(desired), None)
        .await;
    assert_eq!(
        status, 200,
        "the model a read reports must round-trip into a create, got {status} with body {body:?}"
    );
    let accepted = emulator
        .terminal(&text(&progress(&body), "RequestToken"))
        .await;
    assert_eq!(
        text(&accepted, "OperationStatus"),
        STATUS_SUCCESS,
        "the model a read reports must round-trip into a create, got {accepted:?}"
    );

    // And the resource it created reads back as the same model, under its own identity and its
    // own ARNs — all three the owning service's to compute, none of them this suite's to spell.
    let copy = emulator.properties(LOG_GROUP, copy_name).await;
    let mut expected = model.clone();
    expected["LogGroupName"] = json!(copy_name);
    let copy_entry = described(&emulator, copy_name).await;
    expected[ARN] = copy_entry["arn"].clone();
    expected[LOG_GROUP_ARN] = copy_entry["logGroupArn"].clone();
    assert_eq!(
        copy, expected,
        "expected the round-tripped group to carry the model it was created from, got {copy:?} \
         against {expected:?}"
    );
}

/// The entry the OWNING service's own reader answers for the log group called `name`.
async fn described(emulator: &Emulator, name: &str) -> Value {
    let described = emulator
        .logs_ok("DescribeLogGroups", json!({ "logGroupNamePrefix": name }))
        .await;
    described["logGroups"]
        .as_array()
        .and_then(|groups| {
            groups
                .iter()
                .find(|group| group["logGroupName"].as_str() == Some(name))
                .cloned()
        })
        .unwrap_or_else(|| {
            panic!("the owning service's reader must report {name:?}, it answered {described:?}")
        })
}
