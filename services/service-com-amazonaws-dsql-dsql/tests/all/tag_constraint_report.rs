// SPDX-License-Identifier: CC0-1.0

//! The refusal a caller-supplied tag earns when its TEXT leaves the constraints the
//! model declares for it, over the wire.
//!
//! RULE under test: a tag key or value outside the `@length` bounds its shape declares
//! is a boundary constraint violation, so every operation of this service that accepts
//! caller-supplied tag text refuses the WHOLE request with the modelled
//! `ValidationException` — HTTP 400, the wire code `ValidationException`,//! `reason` `fieldValidationFailed` and a `fieldList` naming the member — carrying the
//! bundled constraint report for the collection the text arrived in: `Value at
//! '<member>' failed to satisfy constraint: <frame>: [<every constraint that shape
//! declares>]`. The report names the MEMBER and the half of the entry that failed
//! (`Map keys` / `Map value` for a map, `Member` for a list element) and lists the
//! bounds and the pattern the shape declares, so a caller learns the whole rule from
//! the message; nothing of the refused request is echoed into it.
//!
//! Text carrying a character the shapes' `@pattern` excludes is the OTHER half of the
//! tag constraints: on the operations that carry tags in their own request BODY
//! (`CreateCluster`, `CreateStream`) it is the same member-level constraint failure and
//! earns the same bundled report, while the ARN-addressed tagging surface
//! (`/tags/{resourceArn}`) answers it with that frontend's own code and one fixed
//! sentence. The `reserved_tag_keys` suite owns that rule and spans the characters the
//! pattern excludes; the rows here that leave the set assert both surfaces through that
//! suite's assertion.
//!
//! Source for the constraints the reports state: `smithy_query(query="shape",
//! shape="TagMap,TagKey,TagValue,TagKeyList")` — `TagKey` `@length(min: 1, max: 128)`,
//! `TagValue` `@length(min: 0, max: 256)`, both
//! `@pattern("^[a-zA-Z0-9_.:/=+\\-@ ]*$")`, and both tag collections
//! `@length(min: 0, max: 200)`. Source for the error shape and its members:
//! `smithy_query(query="shape", shape="ValidationException")` and
//! `smithy_query(query="digest")`, which binds it to every operation of this service.
//!
//! The tables span the class the rule generalises over: WHICH constraint was violated
//! (the minimum length, the maximum length, and the pattern that belongs to the other
//! class), WHICH half of the entry carried the offending text (the key, the value, both
//! at once), WHERE the text arrived (the `tags` map of a create and of `TagResource`,
//! the `tagKeys` list of `UntagResource`) and, on the length rows, each published bound
//! and one past it.
//!
//! The client is the shared `Dsql` harness in `harness.rs`; `UntagResource`'s query
//! encoding is the one the `resource_tags` suite already spells.

use std::collections::BTreeMap;

use serde_json::{json, Map, Value};

use crate::harness::{
    expected_arn, Answer, Dsql, TAG_KEY_MAX, TAG_MUTATION_SUCCESS_STATUS, TAG_VALUE_MAX,
};
use crate::reserved_tag_keys::assert_character_set_refusal;
use crate::resource_tags::untag;

/// The `ValidationExceptionReason` a member that did not validate carries
/// (`smithy_query(query="shape", shape="ValidationExceptionReason")`).
const REASON_FIELD_VALIDATION_FAILED: &str = "fieldValidationFailed";

/// The bundled constraint report for a `tags` KEY: the member the map arrived in, the
/// frame naming the keys, and every constraint `TagKey` declares.
pub const MAP_KEY_REPORT: &str = "Value at 'tags' failed to satisfy constraint: \
     Map keys must satisfy constraint: [Member must have length less than or equal to 128, \
     Member must have length greater than or equal to 1, \
     Member must satisfy regular expression pattern: [a-zA-Z0-9_.:/=+\\-@ ]*]";

/// The bundled constraint report for a `tags` VALUE: the same member, the frame naming
/// the value, and every constraint `TagValue` declares — a wider maximum and a minimum
/// of zero, so this report differs from [`MAP_KEY_REPORT`] in the bounds it states.
pub const MAP_VALUE_REPORT: &str = "Value at 'tags' failed to satisfy constraint: \
     Map value must satisfy constraint: [Member must have length less than or equal to 256, \
     Member must have length greater than or equal to 0, \
     Member must satisfy regular expression pattern: [a-zA-Z0-9_.:/=+\\-@ ]*]";

/// The bundled constraint report for an element of the `tagKeys` list, which targets
/// `TagKey` too: the list member, the frame naming its element, and the same bounds.
pub const KEY_LIST_REPORT: &str = "Value at 'tagKeys' failed to satisfy constraint: \
     Member must satisfy constraint: [Member must have length less than or equal to 128, \
     Member must have length greater than or equal to 1, \
     Member must satisfy regular expression pattern: [a-zA-Z0-9_.:/=+\\-@ ]*]";

/// The counted envelope a set of bundled reports is stated in, as AWS counts them: one
/// report per member and half that failed, joined with `; `.
pub fn expected_message(reports: &[&str]) -> String {
    match reports.len() {
        1 => format!("1 validation error detected: {}", reports[0]),
        n => format!("{n} validation errors detected: {}", reports.join("; ")),
    }
}

/// The member a report names, and the bundled requirement it states — the two halves a
/// `fieldList` entry carries for that member.
fn member_and_requirement(report: &str) -> (&str, &str) {
    let (prefix, requirement) = report
        .split_once("' failed to satisfy constraint: ")
        .unwrap_or_else(|| panic!("{report:?} is a constraint report"));
    let member = prefix
        .split_once('\'')
        .map(|(_, member)| member)
        .unwrap_or_else(|| panic!("{report:?} names a member"));
    (member, requirement)
}

/// Assert one refusal of tag text outside its constraints: the modelled error, the
/// reason a client branches on, the counted envelope of `reports`, and a `fieldList`
/// naming the member of each report with the requirement that report states.
///
/// Shared with the `reserved_tag_keys` suite, which drives the character-set half of
/// the same rule over the same operations.
pub fn assert_tag_constraint_refusal(case: &str, answer: &Answer, reports: &[&str]) {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: tag text outside its constraints is refused 400, got {} {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error.as_deref(),
        Some("ValidationException"),
        "case {case:?}: the wire code must be the modelled ValidationException, got {:?}",
        answer.error
    );
    assert_eq!(
        answer.message(),
        expected_message(reports),
        "case {case:?}: expected {:?}, got {:?}",
        expected_message(reports),
        answer.message()
    );
    assert_eq!(
        answer.str("reason"),
        REASON_FIELD_VALIDATION_FAILED,
        "case {case:?}: a member-value refusal reports {REASON_FIELD_VALIDATION_FAILED}, got {:?}",
        answer.body
    );
    let field_list = answer.get("fieldList");
    let fields = field_list.as_array().map(Vec::as_slice).unwrap_or_default();
    for report in reports {
        let (member, requirement) = member_and_requirement(report);
        assert!(
            fields.iter().any(|field| {
                field.get("name").and_then(Value::as_str) == Some(member)
                    && field.get("message").and_then(Value::as_str) == Some(requirement)
            }),
            "case {case:?}: fieldList must name {member:?} with {requirement:?}, \
             got {field_list:?}"
        );
    }
}

/// What a request carrying one tag pair must earn.
#[derive(Clone, Copy)]
enum Expected {
    /// Every constraint holds, so the pair is written and reads back.
    Served,
    /// The pair is refused with these bundled reports, in this order, on every
    /// operation that carries tags.
    Refused(&'static [&'static str]),
    /// The pair leaves the CHARACTER SET, so the operations that carry tags in their
    /// own request body still state these bundled reports while the ARN-addressed
    /// tagging surface states that class's own fixed sentence instead (the
    /// `reserved_tag_keys` suite owns that rule and spans its characters).
    RefusedOutsideTheCharacterSet(&'static [&'static str]),
}

/// One tag pair put to every operation that carries a `tags` map.
struct Case {
    name: String,
    key: String,
    value: String,
    expected: Expected,
}

/// The table: each constraint of each half violated, both halves at once, and each
/// published bound of each half served — so a refusal is about the constraint under
/// test and not about tagging.
fn cases() -> Vec<Case> {
    vec![
        Case {
            name: "a character the key's pattern excludes".to_string(),
            key: "bad#key".to_string(),
            value: "ordinary".to_string(),
            expected: Expected::RefusedOutsideTheCharacterSet(&[MAP_KEY_REPORT]),
        },
        Case {
            name: "a key one character past TagKey's maximum".to_string(),
            key: "k".repeat(TAG_KEY_MAX + 1),
            value: "ordinary".to_string(),
            expected: Expected::Refused(&[MAP_KEY_REPORT]),
        },
        Case {
            name: "an empty key, one character under TagKey's minimum".to_string(),
            key: String::new(),
            value: "ordinary".to_string(),
            expected: Expected::Refused(&[MAP_KEY_REPORT]),
        },
        Case {
            name: "a character the value's pattern excludes".to_string(),
            key: "env".to_string(),
            value: "bad%value".to_string(),
            expected: Expected::RefusedOutsideTheCharacterSet(&[MAP_VALUE_REPORT]),
        },
        Case {
            name: "a value one character past TagValue's maximum".to_string(),
            key: "env".to_string(),
            value: "v".repeat(TAG_VALUE_MAX + 1),
            expected: Expected::Refused(&[MAP_VALUE_REPORT]),
        },
        Case {
            // Both halves at once, each leaving the character set. The model's own
            // constraint walk reaches a map's VALUES and answers before the handler
            // that checks its KEYS, so a create states the value's report.
            name: "both halves outside their character set".to_string(),
            key: "a#b".to_string(),
            value: "c%d".to_string(),
            expected: Expected::RefusedOutsideTheCharacterSet(&[MAP_VALUE_REPORT]),
        },
        Case {
            // A key past its maximum beside a value past its own: the length class on
            // both halves, counted as two reports.
            name: "both halves past their maximum length".to_string(),
            key: "k".repeat(TAG_KEY_MAX + 1),
            value: "v".repeat(TAG_VALUE_MAX + 1),
            expected: Expected::Refused(&[MAP_VALUE_REPORT]),
        },
        Case {
            name: "a one-character key, TagKey's published minimum".to_string(),
            key: "k".to_string(),
            value: "ordinary".to_string(),
            expected: Expected::Served,
        },
        Case {
            name: "a key at TagKey's published maximum".to_string(),
            key: "k".repeat(TAG_KEY_MAX),
            value: "ordinary".to_string(),
            expected: Expected::Served,
        },
        Case {
            name: "an empty value, TagValue's published minimum".to_string(),
            key: "marker".to_string(),
            value: String::new(),
            expected: Expected::Served,
        },
        Case {
            name: "a value at TagValue's published maximum".to_string(),
            key: "env".to_string(),
            value: "v".repeat(TAG_VALUE_MAX),
            expected: Expected::Served,
        },
    ]
}

/// A `tags` body member carrying one pair.
fn one_tag(key: &str, value: &str) -> Value {
    let mut pairs = Map::new();
    pairs.insert(key.to_string(), Value::String(value.to_string()));
    Value::Object(pairs)
}

/// The tag map an answer reports: an absent member and an empty map are the same tag
/// set (a reader omits the member for an untagged resource).
fn reported_tags(answer: &Answer) -> BTreeMap<String, String> {
    answer
        .get("tags")
        .as_object()
        .map(|members| {
            members
                .iter()
                .map(|(key, value)| (key.clone(), value.as_str().unwrap_or_default().to_string()))
                .collect()
        })
        .unwrap_or_default()
}

/// A `targetDefinition` naming a Kinesis destination, as `CreateStream` requires
/// (`KinesisTargetDefinition`: a `streamArn` and a `roleArn`). A refused create never
/// reaches the destination, which is what lets this suite drive `CreateStream` without
/// the services that own it.
fn kinesis_target(region: &str) -> Value {
    let account = engine::EMULATOR_ACCOUNT_ID;
    json!({"kinesis": {
        "streamArn": format!("arn:aws:kinesis:{region}:{account}:stream/changes"),
        "roleArn": format!("arn:aws:iam::{account}:role/dsql-cdc"),
    }})
}

/// RULE: every operation carrying a `tags` map refuses text outside the length bounds
/// `TagKey` and `TagValue` declare with the bundled constraint report for the half that
/// failed, and writes nothing — while text inside those constraints is written and
/// reads back.
#[tokio::test]
async fn tag_text_outside_its_constraints_is_the_bundled_constraint_report() {
    let region = "us-east-1";
    let dsql = Dsql::in_region(region);
    let target = dsql.create_settled().await;
    let target_arn = expected_arn(region, &target);
    let host_cluster = dsql.create_settled().await;

    for case in cases() {
        let tags = one_tag(&case.key, &case.value);
        let pair: BTreeMap<String, String> =
            [(case.key.clone(), case.value.clone())].into_iter().collect();

        // The create that mints the resource the tags are written onto.
        let name = format!("CreateCluster with {}", case.name);
        let created = dsql
            .create(json!({"deletionProtectionEnabled": false, "tags": tags.clone()}))
            .await;
        match case.expected {
            // A create carries the tags in its own request body, so it states the
            // bundled constraint report whichever constraint the text left.
            Expected::Refused(reports) | Expected::RefusedOutsideTheCharacterSet(reports) => {
                assert_tag_constraint_refusal(&name, &created, reports);
                assert!(
                    created.str("identifier").is_empty(),
                    "case {name:?}: a refused create must hand back no cluster, got {:?}",
                    created.body
                );
            }
            Expected::Served => {
                assert_eq!(
                    created.status, 200,
                    "case {name:?}: must be served, got {} {:?}",
                    created.status, created.body
                );
                // Read back through the resource's own reader: the pair was persisted
                // exactly as sent.
                let fetched = dsql.get(&created.str("identifier")).await;
                assert_eq!(
                    reported_tags(&fetched),
                    pair,
                    "case {name:?}: GetCluster must report the tag it was created with, got {:?}",
                    fetched.get("tags")
                );
            }
        }

        // The ARN-addressed write onto a resource that already exists.
        let name = format!("TagResource with {}", case.name);
        let tagged = dsql.tag_resource(&target_arn, json!({"tags": tags.clone()})).await;
        match case.expected {
            Expected::Refused(reports) => {
                assert_tag_constraint_refusal(&name, &tagged, reports);
                let listed = dsql.list_tags_for_resource(&target_arn).await;
                assert_eq!(
                    reported_tags(&listed),
                    BTreeMap::new(),
                    "case {name:?}: a refused write must leave the tags unchanged, got {:?}",
                    listed.get("tags")
                );
            }
            Expected::RefusedOutsideTheCharacterSet(_) => {
                // The ARN-addressed tagging surface words this class itself.
                assert_character_set_refusal(&name, &tagged, &case.key, &case.value);
                let listed = dsql.list_tags_for_resource(&target_arn).await;
                assert_eq!(
                    reported_tags(&listed),
                    BTreeMap::new(),
                    "case {name:?}: a refused write must leave the tags unchanged, got {:?}",
                    listed.get("tags")
                );
            }
            Expected::Served => {
                assert_eq!(
                    tagged.status, TAG_MUTATION_SUCCESS_STATUS,
                    "case {name:?}: must be served, got {} {:?}",
                    tagged.status, tagged.body
                );
                let listed = dsql.list_tags_for_resource(&target_arn).await;
                assert_eq!(
                    reported_tags(&listed),
                    pair,
                    "case {name:?}: the written pair must read back, got {:?}",
                    listed.get("tags")
                );
                let removed = untag(&dsql, &target_arn, std::slice::from_ref(&case.key)).await;
                assert_eq!(
                    removed.status, TAG_MUTATION_SUCCESS_STATUS,
                    "case {name:?}: the served key must be removable again, got {} {:?}",
                    removed.status, removed.body
                );
            }
        }

        // The other create that carries a tag map. Only the refusals are driven here:
        // a served stream needs the services its destination names, which the suites
        // that own `CreateStream` stand up.
        if !matches!(case.expected, Expected::Served) {
            let name = format!("CreateStream with {}", case.name);
            let answer = dsql
                .create_stream(
                    &host_cluster,
                    json!({
                        "format": "JSON",
                        "ordering": "UNORDERED",
                        "targetDefinition": kinesis_target(region),
                        "tags": tags,
                    }),
                )
                .await;
            match case.expected {
                Expected::Refused(reports) | Expected::RefusedOutsideTheCharacterSet(reports) => {
                    assert_tag_constraint_refusal(&name, &answer, reports)
                }
                Expected::Served => unreachable!("a served case is not driven here"),
            }
            assert!(
                answer.str("arn").is_empty(),
                "case {name:?}: a refused create must hand back no stream, got {:?}",
                answer.body
            );
        }
    }
}

/// RULE: the keys a removal NAMES are held to `TagKey`'s own constraints too, reported
/// as the bundled constraint report for the list they arrived in.
#[tokio::test]
async fn a_key_named_for_removal_is_held_to_the_same_constraints() {
    let region = "us-east-2";
    let dsql = Dsql::in_region(region);
    let cluster = dsql.create_settled().await;
    let arn = expected_arn(region, &cluster);
    let held = dsql.tag_resource(&arn, json!({"tags": one_tag("env", "prod")})).await;
    assert_eq!(
        held.status, TAG_MUTATION_SUCCESS_STATUS,
        "the resource must start out holding a tag, got {} {:?}",
        held.status, held.body
    );

    // One row per LENGTH bound a key can violate. A key carrying a character the
    // pattern excludes is the other class and is driven by the `reserved_tag_keys`
    // suite, which owns it.
    let refused = [(
        "a key one character past TagKey's maximum",
        "k".repeat(TAG_KEY_MAX + 1),
    )];
    for (name, key) in refused {
        let case = format!("UntagResource with {name}");
        let answer = untag(&dsql, &arn, std::slice::from_ref(&key)).await;
        assert_tag_constraint_refusal(&case, &answer, &[KEY_LIST_REPORT]);
        let listed = dsql.list_tags_for_resource(&arn).await;
        assert_eq!(
            reported_tags(&listed),
            [("env".to_string(), "prod".to_string())]
                .into_iter()
                .collect::<BTreeMap<String, String>>(),
            "case {case:?}: a refused removal must leave the tags unchanged, got {:?}",
            listed.get("tags")
        );
    }

    // Control, at the published bounds: a one-character key and a key at TagKey's
    // maximum are keys this service takes for removal, so the refusals above are about
    // the constraints and not about the operation.
    for key in ["k".to_string(), "k".repeat(TAG_KEY_MAX)] {
        let answer = untag(&dsql, &arn, std::slice::from_ref(&key)).await;
        assert_eq!(
            answer.status,
            TAG_MUTATION_SUCCESS_STATUS,
            "case UntagResource with a key of {} characters: must be served, got {} {:?}",
            key.chars().count(),
            answer.status,
            answer.body
        );
    }
}
