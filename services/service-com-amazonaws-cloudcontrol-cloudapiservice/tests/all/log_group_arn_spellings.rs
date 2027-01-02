// SPDX-License-Identifier: CC0-1.0

//! The two ARNs an `AWS::Logs::LogGroup`'s resource model carries, each under its own property.
//!
//! The rule every case here holds the emulator to: **a resource model this API reports carries
//! every property the resource type's registry schema declares, including each property that
//! schema lists under `readOnlyProperties` — the values the owning service computes — with the
//! value that service holds for it.** For a log group the schema declares a read-only property
//! for BOTH ARN spellings CloudWatch Logs publishes, and they are deliberately different values:
//! `Arn` is the spelling that scopes the group's events
//! (`logs:DescribeLogGroups$logGroups$arn`, "this version of the ARN includes a trailing :* after
//! the log group name") and `LogGroupArn` is the same ARN without that suffix
//! (`logs:DescribeLogGroups$logGroups$logGroupArn`, "this version of the ARN doesn't include a
//! trailing :* after the log group name"). A consumer that needs the unqualified form — a
//! resource policy, a subscription, any `logGroupIdentifier` of the owning service's own API —
//! reads it straight off the model and cannot derive it from the scoped one, so a model that
//! omits it reports a property the resource has as removed.
//!
//! The rows differ along what the rule generalises over: which surface created the group (this
//! API or the owning service's own write API), the shape of the group's name, the class it is
//! of, whether it carries a retention or a tag set, and whether the model was read back through
//! `GetResource` or through `ListResources`.
//!
//! `schema_projected_read_model` holds the other bound on the same key set — that nothing
//! BEYOND the schema's properties is projected — and `full_resource_model` the rule that a patch
//! may not name a read-only property at all.

use serde_json::{json, Map, Value};

use super::emulator::{
    code, descriptions, message, properties_of, text, Emulator, SIGNING_REGION,
};

/// The type whose schema declares a property for each of the two ARN spellings its owning
/// service publishes.
const LOG_GROUP: &str = "AWS::Logs::LogGroup";

/// The schema property carrying the spelling with the trailing `:*`.
const ARN: &str = "Arn";

/// The schema property carrying the spelling without it, which the owning service's own reader
/// answers beside the first.
const UNSCOPED_ARN_PROPERTY: &str = "LogGroupArn";

/// The suffix the scoped spelling carries and the unscoped one does not.
const EVENT_SCOPE_SUFFIX: &str = ":*";

/// One row of the table: how the group came to exist and what it is.
struct Group {
    /// What this row varies, named in every assertion it makes.
    case: &'static str,
    /// The group's name, which is the type's primary identifier.
    name: &'static str,
    /// The properties beyond the identity the group is created with.
    properties: Vec<(&'static str, Value)>,
    /// Whether the OWNING service's own write API created the group, rather than this one.
    created_natively: bool,
}

/// The desired state `properties` with the group's name added, as a create carries it.
fn desired_state(name: &str, properties: &[(&'static str, Value)]) -> Value {
    let mut model = Map::new();
    model.insert("LogGroupName".to_string(), json!(name));
    for (property, value) in properties {
        model.insert((*property).to_string(), value.clone());
    }
    Value::Object(model)
}

/// The group named `name`, created through whichever surface the row names, answering the
/// identifier this API resolves it by.
async fn provisioned(emulator: &Emulator, row: &Group) -> String {
    if row.created_natively {
        let mut request = Map::new();
        request.insert("logGroupName".to_string(), json!(row.name));
        for (property, value) in &row.properties {
            // The owning service's own members for the same properties, spelled as its model
            // spells them.
            let member = match *property {
                "LogGroupClass" => "logGroupClass",
                "RetentionInDays" => "retentionInDays",
                "Tags" => "tags",
                other => panic!("case {:?}: {other} has no owning-API member here", row.case),
            };
            let value = if *property == "Tags" {
                // That API takes a tag MAP where a resource model carries a list of pairs.
                Value::Object(
                    value
                        .as_array()
                        .cloned()
                        .unwrap_or_default()
                        .iter()
                        .map(|entry| (text(entry, "Key"), json!(text(entry, "Value"))))
                        .collect(),
                )
            } else {
                value.clone()
            };
            request.insert(member.to_string(), value);
        }
        emulator
            .logs_ok("CreateLogGroup", Value::Object(request))
            .await;
        return row.name.to_string();
    }
    emulator
        .provision(LOG_GROUP, &desired_state(row.name, &row.properties))
        .await
}

/// The entry the owning service's own reader answers for the group named `name`.
async fn described(emulator: &Emulator, case: &str, name: &str) -> Value {
    let described = emulator
        .logs_ok("DescribeLogGroups", json!({ "logGroupNamePrefix": name }))
        .await;
    described["logGroups"]
        .as_array()
        .and_then(|groups| groups.first().cloned())
        .unwrap_or_else(|| {
            panic!("case {case:?}: the owning service's reader must report {name:?}, it answered {described:?}")
        })
}

/// Hold `model` to both declared spellings, against the `entry` the owning service's reader
/// answered: each property carries that reader's own value for it, the scoped one ends in the
/// event scope, the unscoped one does not, and the two differ by exactly that suffix.
fn assert_both_spellings(case: &str, model: &Value, entry: &Value) {
    let scoped = model[ARN].as_str().unwrap_or_default().to_string();
    let unscoped = model[UNSCOPED_ARN_PROPERTY]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert_eq!(
        model[ARN].as_str(),
        entry["arn"].as_str(),
        "case {case:?}: expected {ARN} to be the scoped spelling the owning service's reader \
         answers, got {model:?} against {entry:?}"
    );
    assert_eq!(
        model[UNSCOPED_ARN_PROPERTY].as_str(),
        entry["logGroupArn"].as_str(),
        "case {case:?}: expected {UNSCOPED_ARN_PROPERTY} to be the unscoped spelling the owning \
         service's reader answers, got {model:?} against {entry:?}"
    );
    assert!(
        scoped.ends_with(EVENT_SCOPE_SUFFIX),
        "case {case:?}: expected {ARN} to carry the event scope {EVENT_SCOPE_SUFFIX:?}, got \
         {scoped:?}"
    );
    assert!(
        !unscoped.is_empty() && !unscoped.ends_with(EVENT_SCOPE_SUFFIX),
        "case {case:?}: expected {UNSCOPED_ARN_PROPERTY} to carry no event scope, got \
         {unscoped:?}"
    );
    assert_eq!(
        scoped.strip_suffix(EVENT_SCOPE_SUFFIX),
        Some(unscoped.as_str()),
        "case {case:?}: expected the two spellings to differ by {EVENT_SCOPE_SUFFIX:?} alone, got \
         {scoped:?} and {unscoped:?}"
    );
    for (property, reported) in [(ARN, &scoped), (UNSCOPED_ARN_PROPERTY, &unscoped)] {
        assert!(
            reported.starts_with(&format!("arn:aws:logs:{SIGNING_REGION}:")),
            "case {case:?}: expected {property} in the Region the call was signed for, got \
             {reported:?}"
        );
    }
}

#[tokio::test]
async fn a_read_model_carries_both_arn_spellings_the_schema_declares() {
    let emulator = Emulator::with_cloudwatch_logs();
    let rows = [
        Group {
            case: "a group this API created with nothing beyond its identity",
            name: "arn-spellings-plain",
            properties: Vec::new(),
            created_natively: false,
        },
        Group {
            case: "a name carrying the path separators a group name may carry",
            name: "/aws-emulator/arn-spellings/nested",
            properties: Vec::new(),
            created_natively: false,
        },
        Group {
            case: "a class other than the default one, and a retention",
            name: "arn-spellings-infrequent",
            properties: vec![
                ("LogGroupClass", json!("INFREQUENT_ACCESS")),
                ("RetentionInDays", json!(7)),
            ],
            created_natively: false,
        },
        Group {
            case: "a tag set, which the model carries beside the ARNs",
            name: "arn.spellings-tagged",
            properties: vec![("Tags", json!([{ "Key": "team", "Value": "platform" }]))],
            created_natively: false,
        },
        Group {
            case: "a group the OWNING service's own write API created",
            name: "/aws-emulator/arn-spellings/native",
            properties: vec![("RetentionInDays", json!(1))],
            created_natively: true,
        },
    ];

    for row in &rows {
        let case = row.case;
        let identifier = provisioned(&emulator, row).await;
        let entry = described(&emulator, case, row.name).await;

        let model = emulator.properties(LOG_GROUP, &identifier).await;
        assert_both_spellings(case, &model, &entry);

        // The listing projects the resource the same way, so the model is the resource's
        // rather than one call's.
        let listed = emulator.list(LOG_GROUP, None, None).await;
        let found = descriptions(&listed)
            .into_iter()
            .find(|description| text(description, "Identifier") == identifier)
            .unwrap_or_else(|| panic!("case {case:?}: the listing must report the group"));
        assert_both_spellings(case, &properties_of(&found), &entry);
    }
}

#[tokio::test]
async fn each_reported_spelling_is_stable_and_is_the_one_the_owning_surfaces_take() {
    let emulator = Emulator::with_cloudwatch_logs();
    let tags = json!([{ "Key": "team", "Value": "platform" }]);
    let identifier = emulator
        .provision(
            LOG_GROUP,
            &desired_state("arn-spellings-consumed", &[("Tags", tags.clone())]),
        )
        .await;
    let model = emulator.properties(LOG_GROUP, &identifier).await;
    let scoped = model[ARN].as_str().unwrap_or_default().to_string();
    let unscoped = model[UNSCOPED_ARN_PROPERTY]
        .as_str()
        .unwrap_or_default()
        .to_string();

    // The unscoped spelling the model reports is the value the owning service's tagging surface
    // takes, and the scoped one is no value that surface accepts — which is why a consumer
    // cannot work around a missing `LogGroupArn` by reusing `Arn`.
    let listed = emulator
        .logs_ok("ListTagsForResource", json!({ "resourceArn": &unscoped }))
        .await;
    assert_eq!(
        listed["tags"],
        json!({ "team": "platform" }),
        "expected the tag set of the group {UNSCOPED_ARN_PROPERTY} names, got {listed:?}"
    );
    let (status, body) = emulator
        .logs("ListTagsForResource", json!({ "resourceArn": &scoped }))
        .await;
    assert_eq!(
        status, 400,
        "the scoped spelling is no value that surface takes, got {status} with {body:?}"
    );

    // A switch turned through the ARN the model reported is the one this API's read then
    // reports, and both ARN properties still carry the values they did.
    emulator
        .logs_ok(
            "PutLogGroupDeletionProtection",
            json!({ "logGroupIdentifier": &unscoped, "deletionProtectionEnabled": true }),
        )
        .await;
    let after = emulator.properties(LOG_GROUP, &identifier).await;
    assert_eq!(
        after["DeletionProtectionEnabled"],
        json!(true),
        "expected the switch turned through the ARN the model reported, got {after:?}"
    );
    assert_eq!(
        (after[ARN].as_str(), after[UNSCOPED_ARN_PROPERTY].as_str()),
        (Some(scoped.as_str()), Some(unscoped.as_str())),
        "a read-only property is stable across reads, got {after:?}"
    );
}

#[tokio::test]
async fn a_patch_may_not_name_either_declared_spelling() {
    let emulator = Emulator::with_cloudwatch_logs();
    let identifier = emulator
        .provision(LOG_GROUP, &desired_state("arn-spellings-patched", &[]))
        .await;
    let before = emulator.properties(LOG_GROUP, &identifier).await;

    // (case, the patch, the pointers the refusal lists — as the schema's `readOnlyProperties`
    // spells them)
    let rows: [(&str, Value, &str); 3] = [
        (
            "the scoped spelling",
            json!([{ "op": "replace", "path": "/Arn", "value": "arn:aws:logs:::bogus:*" }]),
            "/properties/Arn",
        ),
        (
            "the unscoped spelling",
            json!([{ "op": "replace", "path": "/LogGroupArn", "value": "arn:aws:logs:::bogus" }]),
            "/properties/LogGroupArn",
        ),
        (
            "both at once, listed as the schema declares them",
            json!([
                { "op": "replace", "path": "/LogGroupArn", "value": "arn:aws:logs:::bogus" },
                { "op": "replace", "path": "/Arn", "value": "arn:aws:logs:::bogus:*" },
            ]),
            "/properties/Arn, /properties/LogGroupArn",
        ),
    ];

    for (case, patch, pointers) in &rows {
        let (status, body) = emulator.update(LOG_GROUP, &identifier, patch, None).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body:?}"
        );
        assert_eq!(
            code(&body),
            "ValidationException",
            "case {case:?}: unexpected error code in {body:?}"
        );
        assert_eq!(
            message(&body),
            format!("Invalid patch update: readOnlyProperties [{pointers}] cannot be updated"),
            "case {case:?}: unexpected wording"
        );
        let after = emulator.properties(LOG_GROUP, &identifier).await;
        assert_eq!(
            after, before,
            "case {case:?}: expected the refused patch to leave the model alone, got {after:?}"
        );
    }
}
