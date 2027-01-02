// SPDX-License-Identifier: CC0-1.0

//! How Config words three refusals whose text is part of the contract, each pinned over a
//! TABLE of inputs rather than over one recorded call:
//!
//! 1. the clause about a RESOURCE-KEY list past its declared maximum quotes the list the
//!    request carried element by element, each element as the modelled STRUCTURE it is —
//!    `<Shape>(<member>=<value>, …)` over the members the request set, the shape read off
//!    the model for that operation's own member, so the exception surface quotes
//!    `RemediationExceptionResourceKey(…)` — wherever that surface's key list travels, on its
//!    read, its write and its delete — and the execution-status surface `ResourceKey(…)`;
//! 2. a read that answers about a LIST of Config rule names refuses an unresolvable name
//!    with the plural, value-free sentence, while an operation that resolves ONE rule to
//!    act on names the name it carried;
//! 3. a value outside the value set of a list FILTER's `filterName` is refused with the
//!    position and the set alone, with nothing of the submitted text between `Value` and
//!    `at`;
//! 4. a value at a member carrying a Config RULE NAME is refused against the rule of the
//!    LAYER that judged it: the shape's own `@pattern`, advertised in the whole-value
//!    spelling AWS publishes for it, at the request boundary, and the character set Config's
//!    own validator applies to a value that pattern admits.
//!
//! Every case drives the emulator the way a client does — an `awsJson1_1` `POST /` through
//! the same `MultiServiceRouter` the production router builds — reusing the `Emulator`
//! harness `config_setup_and_rule_loop` defines and the `refusal` helper
//! `config_connectors` shares.

use serde_json::{json, Value};

use crate::config_connectors::refusal;
use crate::config_setup_and_rule_loop::{managed_rule, with_recorder_and_channel, Emulator};

/// The declared maximum of both resource-key lists this model carries
/// (`smithy_query(query="shape", shape="ResourceKeys,RemediationExceptionResourceKeys")`:
/// each is `@length` 1..100).
const MAX_RESOURCE_KEYS: usize = 100;

/// Resource types a key names, from `smithy_query(query="shape", shape="ResourceType")`.
const S3_BUCKET: &str = "AWS::S3::Bucket";
/// See [`S3_BUCKET`].
const SNS_TOPIC: &str = "AWS::SNS::Topic";
/// See [`S3_BUCKET`].
const EC2_VOLUME: &str = "AWS::EC2::Volume";

/// One row of the resource-key table: the operation, the member names its element shape
/// declares as the request spells them, the element class a clause prints, how many keys
/// the request carries and what they name.
struct KeyListCase {
    name: &'static str,
    operation: &'static str,
    /// The element shape's own name, read off the model
    /// (`smithy_query(query="operation",
    /// operation="DeleteRemediationExceptions,DescribeRemediationExceptions,\
    /// DescribeRemediationExecutionStatus,PutRemediationExceptions,\
    /// StartRemediationExecution")`).
    class: &'static str,
    /// The member names the request spells the key with — `ResourceType`/`ResourceId` on
    /// `RemediationExceptionResourceKey` and `resourceType`/`resourceId` on `ResourceKey`
    /// (`smithy_query(query="shape",
    /// shape="RemediationExceptionResourceKey,ResourceKey")`).
    declared: [&'static str; 2],
    submitted: usize,
    resource_type: &'static str,
}

/// `count` keys naming `resource_type`, spelled with the member names `declared` gives.
fn keys(declared: [&str; 2], resource_type: &str, count: usize) -> (Vec<String>, Value) {
    let [type_member, id_member] = declared;
    let ids: Vec<String> = (0..count).map(|index| format!("res-{index:04}")).collect();
    let keys = ids
        .iter()
        .map(|resource_id| {
            json!({ type_member: resource_type, id_member: resource_id })
        })
        .collect::<Vec<Value>>();
    (ids, Value::Array(keys))
}

#[tokio::test]
async fn a_resource_key_list_clause_quotes_each_key_as_the_structure_it_is() {
    // Rows differ along what the rule generalises over: which operation the list sits on
    // (and so which element shape a clause names and how the request spells its members),
    // how far past the maximum the list runs, and which resource type the keys name.
    let cases = [
        KeyListCase {
            name: "the exception read, one key past the maximum",
            operation: "DescribeRemediationExceptions",
            class: "RemediationExceptionResourceKey",
            declared: ["ResourceType", "ResourceId"],
            submitted: MAX_RESOURCE_KEYS + 1,
            resource_type: S3_BUCKET,
        },
        KeyListCase {
            name: "the exception read, well past the maximum",
            operation: "DescribeRemediationExceptions",
            class: "RemediationExceptionResourceKey",
            declared: ["ResourceType", "ResourceId"],
            submitted: MAX_RESOURCE_KEYS + 23,
            resource_type: EC2_VOLUME,
        },
        KeyListCase {
            name: "the execution-status read, one key past the maximum",
            operation: "DescribeRemediationExecutionStatus",
            class: "ResourceKey",
            declared: ["resourceType", "resourceId"],
            submitted: MAX_RESOURCE_KEYS + 1,
            resource_type: S3_BUCKET,
        },
        KeyListCase {
            name: "the execution-status read, well past the maximum",
            operation: "DescribeRemediationExecutionStatus",
            class: "ResourceKey",
            declared: ["resourceType", "resourceId"],
            submitted: MAX_RESOURCE_KEYS + 37,
            resource_type: SNS_TOPIC,
        },
        // The surface the rule was already read off, so the table states it once rather
        // than per operation.
        KeyListCase {
            name: "the remediation start, one key past the maximum",
            operation: "StartRemediationExecution",
            class: "ResourceKey",
            declared: ["resourceType", "resourceId"],
            submitted: MAX_RESOURCE_KEYS + 1,
            resource_type: S3_BUCKET,
        },
        // The exception surface's WRITE and DELETE state the same clause as its read: the
        // rendering is a property of the member's element shape, not of whether the call
        // reads or writes.
        KeyListCase {
            name: "the exception write, one key past the maximum",
            operation: "PutRemediationExceptions",
            class: "RemediationExceptionResourceKey",
            declared: ["ResourceType", "ResourceId"],
            submitted: MAX_RESOURCE_KEYS + 1,
            resource_type: S3_BUCKET,
        },
        KeyListCase {
            name: "the exception delete, well past the maximum",
            operation: "DeleteRemediationExceptions",
            class: "RemediationExceptionResourceKey",
            declared: ["ResourceType", "ResourceId"],
            submitted: MAX_RESOURCE_KEYS + 11,
            resource_type: EC2_VOLUME,
        },
    ];

    let emulator = Emulator::new();
    for case in &cases {
        let name = case.name;
        let (ids, submitted) = keys(case.declared, case.resource_type, case.submitted);
        let (status, code, message) = refusal(
            &emulator,
            case.operation,
            &json!({ "ConfigRuleName": "remediated-rule", "ResourceKeys": submitted }),
        )
        .await;
        assert_eq!(
            (status, code.as_str()),
            (400, "ValidationException"),
            "case {name:?}: a list past its declared maximum is refused, got {status} {code} \
             with {message:?}"
        );

        let [type_member, id_member] = case.declared;
        let printed: Vec<String> = ids
            .iter()
            .map(|resource_id| {
                format!(
                    "{}({}={}, {}={})",
                    case.class,
                    // The clause spells a member the way every clause of this service
                    // spells one, whatever casing the model declares it in.
                    lower_camel(type_member),
                    case.resource_type,
                    lower_camel(id_member),
                    resource_id,
                )
            })
            .collect();
        let expected = format!(
            "1 validation error detected: Value '[{}]' at 'resourceKeys' failed to satisfy \
             constraint: Member must have length less than or equal to {MAX_RESOURCE_KEYS}",
            printed.join(", "),
        );
        assert_eq!(
            message, expected,
            "case {name:?}: expected each submitted key quoted as the structure it is, got \
             {message:?}"
        );
        // The walk's own summary of the list's size is text no service emits.
        assert!(
            !message.contains(" items"),
            "case {name:?}: the clause states the list and not its size, got {message:?}"
        );
        // The object identity the protocol boundary prints for such an element is not what
        // this surface states.
        assert!(
            !message.contains("com.amazonaws"),
            "case {name:?}: expected the keys themselves rather than internal shape \
             identifiers, got {message:?}"
        );
    }

    // The control: a list AT the declared maximum is not refused for its length, so the
    // rows above are refused for how many keys they carried. The read then fails on what
    // the rule holds rather than on the list, which is a different error class.
    let (_, at_the_maximum) = keys(["ResourceType", "ResourceId"], S3_BUCKET, MAX_RESOURCE_KEYS);
    let (status, code, message) = refusal(
        &emulator,
        "DescribeRemediationExceptions",
        &json!({ "ConfigRuleName": "remediated-rule", "ResourceKeys": at_the_maximum }),
    )
    .await;
    assert_eq!(
        (status, code.as_str()),
        (400, "InvalidParameterValueException"),
        "case \"a batch at the declared maximum\": expected the read's own refusal rather \
         than a length clause, got {status} {code} with {message:?}"
    );
}

/// `member` as a clause spells a member name: its first character in lower case.
fn lower_camel(member: &str) -> String {
    let mut characters = member.chars();
    match characters.next() {
        Some(first) => first.to_lowercase().chain(characters).collect(),
        None => String::new(),
    }
}

#[tokio::test]
async fn a_rule_name_is_refused_against_the_rule_the_layer_that_judged_it_applies() {
    // The shape's own `@pattern`, as the request boundary advertises it: the whole-value
    // expression AWS publishes for a member carrying a Config rule name, where the model
    // carries it reduced to the fragment a value has to contain
    // (`smithy_query(query="shape", shape="ConfigRuleName")`: `@pattern` `\S`).
    let published = r".*\S.*";
    // The character set Config's OWN validator applies to a value that pattern ADMITS.
    let character_set = "[A-Za-z0-9_-]+";

    // Every operation that names ONE rule by a `ConfigRuleName` member and whose refusal
    // this suite can read back the same way, with the OTHER members its input requires beside
    // the name. Which expression the request boundary quotes for a value the shape's own
    // `@pattern` rejects is a property of the OPERATION: the remediation surface quotes the
    // published whole-value pattern, while every operation outside that surface quotes the
    // character set it also enforces — so the rows span both groups, including a by-name
    // reader the recorded refusals did not cite.
    let aggregated = json!({"ConfigurationAggregatorName": "org-wide", "AccountId":
                            engine::emulator_account_id(), "AwsRegion": "us-east-1"});
    let operations: [(&str, &str, Value); 5] = [
        ("DescribeRemediationExceptions", published, json!({})),
        ("DescribeRemediationExecutionStatus", published, json!({})),
        ("DeleteConfigRule", character_set, json!({})),
        ("GetCustomRulePolicy", character_set, json!({})),
        (
            "GetAggregateComplianceDetailsByConfigRule",
            character_set,
            aggregated,
        ),
    ];

    /// One request of `operation` carrying `value` at its rule-name member, beside the other
    /// members its input requires.
    fn naming(value: &str, others: &Value) -> Value {
        let mut body = others.clone();
        body["ConfigRuleName"] = json!(value);
        body
    }

    // Rows differ along HOW the value misses each rule: whitespace only (one space, several,
    // a tab, mixed whitespace) breaks the shape's own pattern, while a value carrying a
    // non-whitespace character satisfies it and is then judged against the character set —
    // an interior space, surrounding padding, a dot, a slash.
    let against_the_pattern = [" ", "   ", "\t", " \t ", "\n "];
    let against_the_character_set = ["my rule", " rule", "rule ", "no.dots", "rule/one"];

    let emulator = Emulator::new();
    for (operation, boundary_expression, others) in &operations {
        let operation = *operation;
        for value in against_the_pattern {
            let (status, code, message) =
                refusal(&emulator, operation, &naming(value, others)).await;
            let expected = format!(
                "1 validation error detected: Value '{value}' at 'configRuleName' failed to \
                 satisfy constraint: Member must satisfy regular expression pattern: \
                 {boundary_expression}"
            );
            assert_eq!(
                (status, code.as_str(), message.as_str()),
                (400, "ValidationException", expected.as_str()),
                "case {operation} carrying {value:?}: expected the expression that operation \
                 quotes, got {status} {code} with {message:?}"
            );
        }
        for value in against_the_character_set {
            let (status, code, message) =
                refusal(&emulator, operation, &naming(value, others)).await;
            let expected = format!(
                "1 validation error detected: Value '{value}' at 'configRuleName' failed to \
                 satisfy constraint: Member must satisfy regular expression pattern: \
                 {character_set}"
            );
            assert_eq!(
                (status, code.as_str(), message.as_str()),
                (400, "ValidationException", expected.as_str()),
                "case {operation} carrying {value:?}: expected the character set, got {status} \
                 {code} with {message:?}"
            );
        }
    }

    // The ELEMENT set of a list of those names nests the expression THAT OPERATION quotes:
    // `DescribeConfigRules` sits outside the remediation surface, so the set it nests is the
    // character set, exactly as a clause about a scalar name of the same operation would be.
    let (status, code, message) = refusal(
        &emulator,
        "DescribeConfigRules",
        &json!({ "ConfigRuleNames": [" "] }),
    )
    .await;
    // The set closes with the requirement that an element be present, as every element set
    // this service states does.
    let nested =
        format!("Member must satisfy regular expression pattern: {character_set}, Member must not be null]");
    assert_eq!(
        (status, code.as_str()),
        (400, "ValidationException"),
        "case \"an element of a list of rule names\": expected a 400 ValidationException, got \
         {status} {code} with {message:?}"
    );
    assert!(
        message.contains(&nested),
        "case \"an element of a list of rule names\": expected the element set to nest \
         {nested:?}, got {message:?}"
    );
}

#[tokio::test]
async fn an_absent_rule_named_in_a_list_is_refused_about_the_list() {
    /// The sentence a read about a LIST of rule names answers, written out here rather than
    /// read from the crate's own constant so this suite PINS it.
    const PLURAL: &str = "One or more ConfigRules provided in the request are invalid. Please \
                          check the configRule names.";

    // Rows differ along the name the list carries and along how the list is made up: a
    // name nothing holds, one differing from a held rule only in case, a one-character
    // name, an absent name sent ALONE and one sent beside a name the account holds — so the
    // sentence is pinned as the answer about the list rather than about one entry of it.
    let held = "held-rule";
    let lists: [(&str, Value); 5] = [
        ("a name nothing holds", json!(["absent-rule"])),
        ("a held name in another case", json!(["Held-Rule"])),
        ("a one-character name", json!(["r"])),
        (
            "an absent name after a held one",
            json!([held, "absent-rule"]),
        ),
        (
            "an absent name before a held one",
            json!(["absent-rule", held]),
        ),
    ];

    for (case, names) in &lists {
        let emulator = Emulator::new();
        with_recorder_and_channel(&emulator).await;
        emulator.ok("PutConfigRule", &managed_rule(held)).await;

        // Every read whose input takes `ConfigRuleNames`
        // (`smithy_query(query="operation", operation="DescribeConfigRuleEvaluationStatus,\
        // DescribeConfigRules,DescribeComplianceByConfigRule")`: each declares the member
        // against `ConfigRuleNames`, `@length` 0..25).
        for operation in [
            "DescribeConfigRuleEvaluationStatus",
            "DescribeConfigRules",
            "DescribeComplianceByConfigRule",
        ] {
            let (status, code, message) = refusal(
                &emulator,
                operation,
                &json!({ "ConfigRuleNames": names }),
            )
            .await;
            assert_eq!(
                (status, code.as_str(), message.as_str()),
                (400, "NoSuchConfigRuleException", PLURAL),
                "case {case:?} at {operation}: expected the list-wide sentence, got {status} \
                 {code} with {message:?}"
            );
        }

        // The other half of the rule: an operation that resolves ONE rule to act on names
        // the name it carried, so the sentence above is about the LIST member and not about
        // the error class.
        let (status, code, message) = refusal(
            &emulator,
            "DeleteConfigRule",
            &json!({ "ConfigRuleName": "absent-rule" }),
        )
        .await;
        let singular = "The ConfigRule 'absent-rule' provided in the request is invalid. \
                        Please check the configRule name.";
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (400, "NoSuchConfigRuleException", singular),
            "case {case:?}: expected the single-rule sentence, got {status} {code} with \
             {message:?}"
        );

        // The control: the same read naming only rules the account holds is served, so the
        // refusals above are about the absent name.
        emulator
            .ok(
                "DescribeConfigRuleEvaluationStatus",
                &json!({ "ConfigRuleNames": [held] }),
            )
            .await;
    }
}

#[tokio::test]
async fn a_filter_name_outside_its_value_set_is_refused_without_the_value() {
    // Rows span the two list filters this model declares and the ways a value leaves their
    // sets: the published value in another case, a value of the other filter's set, a value
    // of no set at all, and the empty value. Each set is the model's own
    // (`smithy_query(query="shape",
    // shape="ConfigurationRecorderFilterName,ConnectorFilterName")`:
    // `[recordingScope]` and `[provider]`).
    let surfaces: [(&str, &str, &str, &str); 2] = [
        (
            "the configuration-recorder filter",
            "ListConfigurationRecorders",
            "recordingScope",
            "INTERNAL",
        ),
        (
            "the connector filter",
            "ListConnectors",
            "provider",
            "AZURE",
        ),
    ];
    let submitted: [(&str, &str); 4] = [
        ("the published value in another case", "RecordingScope"),
        ("the other filter's value", "provider_or_scope"),
        ("a value of no set at all", "not-a-filter-name"),
        ("the empty value", ""),
    ];

    let emulator = Emulator::new();
    for (surface, operation, admitted, filter_value) in surfaces {
        // The value member differs per filter (`filterValue` on the recorder filter,
        // `filterValues` on the connector filter), so each row sends the one its own shape
        // declares.
        let value_member = if operation == "ListConfigurationRecorders" {
            "filterValue"
        } else {
            "filterValues"
        };
        for (case, filter_name) in submitted {
            let case = format!("{surface}, {case}");
            let (status, code, message) = refusal(
                &emulator,
                operation,
                &json!({
                    "Filters": [{
                        "filterName": filter_name,
                        value_member: [filter_value],
                    }],
                }),
            )
            .await;
            let expected = format!(
                "1 validation error detected: Value at 'filters.1.member.filterName' failed \
                 to satisfy constraint: Member must satisfy enum value set: [{admitted}]"
            );
            assert_eq!(
                (status, code.as_str(), message.as_str()),
                (400, "ValidationException", expected.as_str()),
                "case {case:?}: expected the position and the set alone, got {status} {code} \
                 with {message:?}"
            );
            // The submitted text never became a value of that type, so nothing of it is
            // echoed back — not even for a value that differs from the published one only
            // in case.
            if !filter_name.is_empty() {
                assert!(
                    !message.contains(filter_name),
                    "case {case:?}: expected no echo of the submitted value, got {message:?}"
                );
            }
        }

        // The control: the value the set admits is served, so the refusals above are about
        // the value outside the set.
        emulator
            .ok(
                operation,
                &json!({
                    "Filters": [{ "filterName": admitted, value_member: [filter_value] }],
                }),
            )
            .await;
    }
}
