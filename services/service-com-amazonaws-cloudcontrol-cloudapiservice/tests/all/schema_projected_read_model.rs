// SPDX-License-Identifier: CC0-1.0

//! WHICH keys a resource model this API reports may carry at all.
//!
//! The rule every case here holds the emulator to: **a resource model Cloud Control API
//! reports is the resource TYPE's model — the properties its registry schema declares and no
//! others — so a field the owning service's own reader answers beside them, one the type's
//! schema declares no property for, is not projected into the model and is refused as a key
//! the type does not permit wherever a request names it.** A client diffs the model it reads
//! against its desired state, or round-trips it straight back into an update, so a key the
//! schema does not declare is drift that does not exist and a document a schema-validating
//! client rejects.
//!
//! The rows differ along what the rule generalises over: which owning service holds the
//! resource, which type it is of, and which of that type's properties the resource was created
//! with — the projection is of the type's schema, so no configuration may add a key to it. Each
//! type's property catalogue is stated in this suite, from the schema CloudFormation publishes,
//! rather than read from the code under test.
//!
//! `reported_resource_model` holds the neighbouring rule — that a model carries every property
//! the type's read handler reports, with its effective value — so what is asserted here is the
//! other bound on that same key set.

use serde_json::{json, Value};

use super::emulator::{code, message, Emulator};

/// The type whose resources live in the CloudWatch Logs service's own store, and whose reader
/// answers fields this type's schema declares no property for.
const LOG_GROUP: &str = "AWS::Logs::LogGroup";

/// The type whose resources live in the Systems Manager service's own store.
const PARAMETER: &str = "AWS::SSM::Parameter";

/// The type whose resources live in the Amazon Kinesis Data Streams service's own store.
const STREAM: &str = "AWS::Kinesis::Stream";

/// The type whose resources live in the AWS IoT service's own store.
const THING: &str = "AWS::IoT::Thing";

/// The error code the front door refuses a model the type's schema does not admit with.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The properties the `AWS::Logs::LogGroup` schema declares that a read of a group nothing
/// has been configured on reports.
///
/// Catalog source: the `properties` object of that type's resource provider schema, as
/// CloudFormation publishes it (`DescribeType`) — its identity, the class every group carries,
/// its two read-only ARN properties, and the four properties the type's read handler reports
/// whether or not anything set them. The rest of that object — `KmsKeyId`, `Tags` and
/// `RetentionInDays` ([`LOG_GROUP_PROPERTIES`]) — a group under none of them does not carry, so
/// they are absent from a plain group's model rather than from the schema.
const PLAIN_GROUP_PROPERTIES: &[&str] = &[
    "Arn",
    "BearerTokenAuthenticationEnabled",
    "DataProtectionPolicy",
    "DeletionProtectionEnabled",
    "FieldIndexPolicies",
    "LogGroupArn",
    "LogGroupClass",
    "LogGroupName",
];

/// A member `logs:DescribeLogGroups` answers for a group that this type's schema declares no
/// property of: how much the group holds, which that reader measures and no resource model of
/// the type carries.
const UNDECLARED_PROPERTY: &str = "StoredBytes";

/// That member, as the owning service's own reader spells it.
const UNDECLARED_READER_MEMBER: &str = "storedBytes";

/// The keys `model` carries, sorted, so a case can name them in its own assertion.
fn keys(model: &Value) -> Vec<String> {
    let mut keys: Vec<String> = model
        .as_object()
        .map(|model| model.keys().cloned().collect())
        .unwrap_or_default();
    keys.sort();
    keys
}

/// One row of the projection table: the case, the emulator the owning service is mounted on,
/// the type, the desired state the resource is created from, and the properties that type's
/// schema declares.
struct Projected {
    /// What this row varies, named in every assertion it makes.
    case: &'static str,
    /// The emulator the owning service of the row's type is mounted on.
    emulator: Emulator,
    /// The type the resource is of.
    type_name: &'static str,
    /// The desired state the resource is created from.
    desired: Value,
    /// EVERY property the type's schema declares, stated here rather than read from the code
    /// under test, so a row fails when the projection and the declared set drift together.
    ///
    /// Catalog source for each: the `properties` object of that type's resource provider
    /// schema, as CloudFormation publishes it (`DescribeType`), together with the read-only
    /// property its `readOnlyProperties` points at.
    declared: &'static [&'static str],
}

/// `AWS::Logs::LogGroup`'s schema properties: the eight a plain group reports
/// ([`PLAIN_GROUP_PROPERTIES`]) and the three a group carries only where something set them.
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

/// `AWS::SSM::Parameter`'s schema properties, with the read-only `Arn` its read handler reports
/// beside them.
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

/// `AWS::Kinesis::Stream`'s schema properties, with the read-only `Arn` among them.
const STREAM_PROPERTIES: &[&str] = &[
    "Arn",
    "Name",
    "RetentionPeriodHours",
    "ShardCount",
    "StreamEncryption",
    "StreamModeDetails",
    "Tags",
];

/// `AWS::IoT::Thing`'s schema properties, with the read-only ARN and id AWS IoT assigns.
const THING_PROPERTIES: &[&str] = &["Arn", "AttributePayload", "Id", "ThingName"];

#[tokio::test]
async fn a_read_back_model_carries_only_properties_the_types_schema_declares() {
    let rows = vec![
        Projected {
            case: "a log group nothing beyond its identity was created with",
            emulator: Emulator::with_cloudwatch_logs(),
            type_name: LOG_GROUP,
            desired: json!({ "LogGroupName": "projected-plain" }),
            declared: LOG_GROUP_PROPERTIES,
        },
        Projected {
            case: "a log group created with a retention, a class and a tag set",
            emulator: Emulator::with_cloudwatch_logs(),
            type_name: LOG_GROUP,
            desired: json!({
                "LogGroupName": "projected-configured",
                "LogGroupClass": "INFREQUENT_ACCESS",
                "RetentionInDays": 7,
                "Tags": [{ "Key": "team", "Value": "platform" }],
            }),
            declared: LOG_GROUP_PROPERTIES,
        },
        Projected {
            case: "a parameter of another owning service",
            emulator: Emulator::with_ssm(),
            type_name: PARAMETER,
            desired: json!({
                "Name": "/projected/parameter",
                "Type": "String",
                "Value": "v1",
                "Description": "the projection row",
            }),
            declared: PARAMETER_PROPERTIES,
        },
        Projected {
            case: "a data stream of another owning service",
            emulator: Emulator::with_kinesis(),
            type_name: STREAM,
            desired: json!({ "Name": "projected-stream", "ShardCount": 1 }),
            declared: STREAM_PROPERTIES,
        },
        Projected {
            case: "a thing of another owning service, carrying a structured property",
            emulator: Emulator::with_iot(),
            type_name: THING,
            desired: json!({
                "ThingName": "projected-thing",
                "AttributePayload": { "Attributes": { "site": "berlin" } },
            }),
            declared: THING_PROPERTIES,
        },
    ];

    for Projected { case, emulator, type_name, desired, declared } in &rows {
        let identifier = emulator.provision(type_name, desired).await;
        let model = emulator.properties(type_name, &identifier).await;
        let reported = keys(&model);
        assert!(
            !reported.is_empty(),
            "case {case:?}: expected the type's model, got {model:?}"
        );
        for property in &reported {
            assert!(
                declared.contains(&property.as_str()),
                "case {case:?}: {property:?} is no property of {type_name}, the model reported \
                 {reported:?} against the schema's {declared:?}"
            );
        }
        // And the catalogue the FRONT DOOR judges a submitted model's shape against states that
        // same set, so a key the projection and that catalogue agreed on — a field of the owning
        // service's record carried into both — cannot pass this suite.
        let mut catalogued = service_com_amazonaws_cloudcontrol_cloudapiservice::state::native::declared_properties(
            type_name,
        )
        .to_vec();
        catalogued.sort_unstable();
        let mut schema = declared.to_vec();
        schema.sort_unstable();
        assert_eq!(
            catalogued, schema,
            "case {case:?}: expected the declared set to be the schema's {schema:?}, got \
             {catalogued:?}"
        );
    }
}

#[tokio::test]
async fn a_field_the_owning_services_reader_answers_is_no_property_of_the_type() {
    let emulator = Emulator::with_cloudwatch_logs();
    let name = "projected-reader-fields";
    let identifier = emulator
        .provision(LOG_GROUP, &json!({ "LogGroupName": name }))
        .await;

    // The owning service's own reader DOES answer the field, so the rule is about the
    // projection rather than about a value nothing holds.
    let described = emulator
        .logs_ok("DescribeLogGroups", json!({ "logGroupNamePrefix": name }))
        .await;
    let entry = described["logGroups"][0].clone();
    assert!(
        entry[UNDECLARED_READER_MEMBER].as_i64().is_some(),
        "the owning service's reader must answer the field this type declares no property \
         for, got {described:?}"
    );

    // The resource model carries exactly the schema's properties and nothing beyond them —
    // which includes BOTH ARN spellings that reader answers, each the property of that name.
    let model = emulator.properties(LOG_GROUP, &identifier).await;
    let reported = keys(&model);
    let expected: Vec<String> = PLAIN_GROUP_PROPERTIES
        .iter()
        .map(|property| (*property).to_string())
        .collect();
    assert_eq!(
        reported, expected,
        "expected exactly the schema's properties {expected:?}, got {reported:?}"
    );
    assert_eq!(
        model["Arn"].as_str(),
        entry["arn"].as_str(),
        "the read-only ARN the schema declares must be the one the owning service's reader \
         answers, got {model:?} against {entry:?}"
    );
    assert_eq!(
        model["LogGroupArn"].as_str(),
        entry["logGroupArn"].as_str(),
        "the OTHER ARN spelling that reader answers is a property of the type too, so the model \
         carries it, got {model:?} against {entry:?}"
    );

    // And a request that NAMES the undeclared field is refused as a key the type does not
    // permit, on both planes that submit a resource model: the desired state of a create and
    // the model a patch leaves behind.
    let extraneous =
        format!("Model validation failed (#: extraneous key [{UNDECLARED_PROPERTY}] is not permitted)");
    let measured = entry[UNDECLARED_READER_MEMBER].clone();
    let answers = [
        (
            "a desired state naming it",
            emulator
                .create(
                    LOG_GROUP,
                    &json!({
                        "LogGroupName": "projected-field-refused",
                        UNDECLARED_PROPERTY: measured.clone(),
                    }),
                    None,
                )
                .await,
        ),
        (
            "a patch adding it",
            emulator
                .update(
                    LOG_GROUP,
                    &identifier,
                    &json!([{
                        "op": "add",
                        "path": format!("/{UNDECLARED_PROPERTY}"),
                        "value": measured.clone(),
                    }]),
                    None,
                )
                .await,
        ),
    ];
    for (case, (status, body)) in &answers {
        assert_eq!(
            *status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body:?}"
        );
        assert!(
            code(body).contains(VALIDATION_EXCEPTION),
            "case {case:?}: expected {VALIDATION_EXCEPTION}, got {:?}",
            code(body)
        );
        assert_eq!(
            message(body),
            extraneous,
            "case {case:?}: expected {extraneous:?}, got {:?}",
            message(body)
        );
    }

    // The refusals changed nothing: the group still reads back as the model it had.
    let after = emulator.properties(LOG_GROUP, &identifier).await;
    assert_eq!(
        after, model,
        "a refused request must leave the resource as it was, expected {model:?}, got {after:?}"
    );
}
