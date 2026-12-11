// SPDX-License-Identifier: CC0-1.0

//! The wire form of this service's `@timestampFormat("date-time")` members.
//!
//! RULE: a structure member the model marks `@timestampFormat("date-time")` travels on
//! the awsJson1_0 wire as an RFC 3339 / ISO-8601 date-time STRING — never as the epoch
//! NUMBER the protocol's default timestamp encoding would produce — and the string names
//! exactly the instant the service holds for it.
//!
//! The members the rule bites on are every `Timestamp` member of this service's surface:
//! `smithy_query(query="operation",operation="GetAccountPlanState")` reports
//! `"timestampFormat": "date-time"` on `accountPlanExpirationDate`, and
//! `smithy_query(query="operation",operation="GetAccountActivity")` the same on
//! `expiresAt`, `startedAt` and `completedAt`. No other operation of this service reports
//! a timestamp at all (`ListAccountActivities`' `ActivitySummary`, `UpgradeAccountPlan`'s
//! response and `GetFreeTierUsage`' `FreeTierUsage` carry none), so these four members
//! are the whole class.
//!
//! The suite checks the rule at each end of the mechanism that carries it:
//!
//! * on the WIRE, over a table of stored instants spanning the span a `Timestamp` can
//!   hold, including the round trip back to the instant the store holds (so a well-formed
//!   string naming the wrong moment fails too);
//! * at the SEAM, directly against the protocol this service returns from
//!   `override_protocol` — the one place the form is supplied, now that no member schema
//!   carries it — with every non-timestamp member of the two shapes as a control row, so
//!   the correction is shown to reach exactly the timestamp members and nothing else;
//! * at the SEAM again, by asking two operations for the same instant: the form is
//!   supplied once for the whole service, so the text cannot differ between the shapes
//!   that report it;
//! * over the CLASS, by taking the census of TIMESTAMP members from the model file
//!   itself, so the condition that one service-wide correction rests on — that every one
//!   of them declares `date-time` — is read off the specification rather than listed by
//!   hand here;
//! * on the SCHEMA, because the walk that supplies the form keys on the member schema's
//!   own absolute id, so a derived schema that mis-numbered or mis-named a member would
//!   carry the form to the wrong one.
//!
//! The harness (router, request signing, response parsing) is the one `free_tier.rs`
//! already builds; this suite drives it rather than copying it.

use std::collections::BTreeSet;
use std::sync::Arc;

use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use serde_json::{json, Value};
use service_com_amazonaws_freetier_awsfreetierservice::ops::types::{
    ActivityReward, GetAccountActivityOutput, GetAccountPlanStateOutput, MonetaryAmount,
};
use service_com_amazonaws_freetier_awsfreetierservice::state::{
    ComAmazonawsFreetierAwsfreetierserviceState, ACTIVITY_STATUS_COMPLETED,
    ACTIVITY_STATUS_IN_PROGRESS, PLAN_STATUS_ACTIVE, PLAN_TYPE_FREE,
};
use service_com_amazonaws_freetier_awsfreetierservice::EmulatedService;
use smithy_server_runtime::Service;

use crate::free_tier::{harness, ok, text, ACTIVITIES_PAGE_SIZE_CEILING};

/// Assert `member` of `payload` is the RFC 3339 date-time string the rule requires, and
/// answer the instant it names in epoch milliseconds.
///
/// The failure messages name the two ways the rule is broken: a non-string (which is what
/// the protocol default's epoch NUMBER is) and a string no date-time parser accepts.
fn date_time_millis(case: &str, payload: &Value, member: &str) -> i64 {
    let value = payload
        .get(member)
        .unwrap_or_else(|| panic!("case {case:?}: expected {member} to be reported, got {payload}"));
    let rendered = value.as_str().unwrap_or_else(|| {
        panic!(
            "case {case:?}: {member} is modelled @timestampFormat(\"date-time\"), so it must be \
             an RFC 3339 string and never the protocol-default epoch number, got {value}"
        )
    });
    let parsed = DateTime::from_str(rendered, Format::DateTime).unwrap_or_else(|error| {
        panic!(
            "case {case:?}: {member} = {rendered:?} must parse as an RFC 3339 date-time: {error}"
        )
    });
    // Smithy's `date-time` is RFC 3339 with a `Z` offset, so the two designators are part
    // of the form a generated SDK's parser is handed.
    assert!(
        rendered.contains('T') && rendered.ends_with('Z'),
        "case {case:?}: {member} must carry the T separator and the Z offset, got {rendered:?}"
    );
    parsed.to_millis().unwrap_or_else(|error| {
        panic!("case {case:?}: {member} = {rendered:?} is unrepresentable: {error}")
    })
}

/// RULE on `GetAccountPlanState$accountPlanExpirationDate`, over the span of instants a
/// stored plan can carry.
///
/// The rows differ along what the rule generalises over: where the instant sits relative
/// to the epoch (long before it, just before it, on it, after it, far after it), whether
/// it carries a fractional second at all, and whether that fraction's last digit is zero.
#[tokio::test]
async fn the_plan_expiration_date_is_an_rfc_3339_string_naming_the_stored_instant() {
    // (case, stored expiration instant in epoch milliseconds)
    let rows: [(&str, i64); 7] = [
        ("the Unix epoch itself", 0),
        ("one millisecond before the epoch", -1),
        ("an instant long before the epoch", -2_208_988_800_000),
        ("a whole second, with no fractional part", 1_700_000_000_000),
        ("a millisecond fraction", 1_792_729_178_653),
        ("a fraction whose last digit is zero", 1_792_729_178_650),
        ("a far-future instant", 4_102_444_800_123),
    ];

    for (case, expires_at_millis) in rows {
        let (router, engine) = harness();
        {
            let state = engine.state::<ComAmazonawsFreetierAwsfreetierserviceState>();
            let mut store = state.lock();
            let plan = store.plan_mut(engine::emulator_account_id());
            plan.plan_type = PLAN_TYPE_FREE.to_string();
            plan.plan_status = PLAN_STATUS_ACTIVE.to_string();
            plan.expiration_date = Some(DateTime::from_millis(expires_at_millis));
        }

        let payload = ok(&router, "GetAccountPlanState", &json!({})).await;
        let got = date_time_millis(case, &payload, "accountPlanExpirationDate");
        assert_eq!(
            got, expires_at_millis,
            "case {case:?}: accountPlanExpirationDate must name the stored instant \
             {expires_at_millis} ms, got {got} ms from {payload}"
        );
    }
}

/// RULE on `GetAccountActivity`'s three date-time members, over the same span of instants
/// and over every row of the catalog — so the rule is asserted for each member on rows
/// that differ in status, and therefore in which of the three members is reported at all.
#[tokio::test]
async fn every_activity_date_time_member_is_an_rfc_3339_string_naming_the_stored_instant() {
    // (case, the instant `expiresAt` is stored at, in epoch milliseconds). `startedAt`
    // and `completedAt` are stored one and two seconds later, so a serializer that mixed
    // two members up fails too.
    let rows: [(&str, i64); 6] = [
        ("the Unix epoch itself", 0),
        ("one millisecond before the epoch", -1),
        ("an instant long before the epoch", -2_208_988_800_000),
        ("a whole second, with no fractional part", 1_700_000_000_000),
        ("a millisecond fraction", 1_792_729_178_653),
        ("a far-future instant", 4_102_444_800_123),
    ];

    for (case, expires_at_millis) in rows {
        let (router, engine) = harness();
        let started_at_millis = expires_at_millis + 1_000;
        let completed_at_millis = expires_at_millis + 2_000;
        {
            let state = engine.state::<ComAmazonawsFreetierAwsfreetierserviceState>();
            let mut store = state.lock();
            for activity in store
                .activities
                .get_mut(engine::emulator_account_id())
                .expect("the seeded catalog is the caller's own")
            {
                activity.expires_at = Some(DateTime::from_millis(expires_at_millis));
                activity.started_at = Some(DateTime::from_millis(started_at_millis));
                activity.completed_at = Some(DateTime::from_millis(completed_at_millis));
            }
        }

        let listed = ok(
            &router,
            "ListAccountActivities",
            &json!({"maxResults": ACTIVITIES_PAGE_SIZE_CEILING}),
        )
        .await;
        let ids: Vec<String> = listed["activities"]
            .as_array()
            .expect("activities is a list")
            .iter()
            .map(|summary| text(summary, "activityId"))
            .collect();
        assert!(
            !ids.is_empty(),
            "case {case:?}: the catalog must hold at least one activity to assert the rule on"
        );

        for id in ids {
            let detail = ok(&router, "GetAccountActivity", &json!({"activityId": id})).await;
            let status = text(&detail, "status");
            let case = format!("{case} on activity {id} in {status}");

            // `expiresAt` is reported for every row; `startedAt` only for an activity
            // that has started and `completedAt` only for a completed one, which is the
            // handler's own rule — so a member the status withholds is checked to be
            // absent rather than to be a string.
            let expected: [(&str, Option<i64>); 3] = [
                ("expiresAt", Some(expires_at_millis)),
                (
                    "startedAt",
                    (status == ACTIVITY_STATUS_IN_PROGRESS || status == ACTIVITY_STATUS_COMPLETED)
                        .then_some(started_at_millis),
                ),
                (
                    "completedAt",
                    (status == ACTIVITY_STATUS_COMPLETED).then_some(completed_at_millis),
                ),
            ];

            for (member, expected_millis) in expected {
                match expected_millis {
                    Some(expected_millis) => {
                        let got = date_time_millis(&case, &detail, member);
                        assert_eq!(
                            got, expected_millis,
                            "case {case:?}: {member} must name the stored instant \
                             {expected_millis} ms, got {got} ms from {detail}"
                        );
                    }
                    None => assert!(
                        detail[member].is_null(),
                        "case {case:?}: {member} is withheld in this status, got {detail}"
                    ),
                }
            }
        }
    }
}

/// This service's own Smithy model, so the class the rule bites on is read off the
/// SPECIFICATION rather than listed by hand.
const MODEL: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/com-amazonaws-freetier-awsfreetierservice.json"
));

/// The Smithy prelude's own timestamp shape. Every timestamp member of this model targets
/// it directly — `smithy_query(query="shape", shape="GetAccountActivityResponse")` reports
/// `"target": "Timestamp"` on `expiresAt`, `startedAt` and `completedAt` — and the prelude
/// is not declared in the model file, so a census taken from that file resolves it by name.
const PRELUDE_TIMESTAMP: &str = "smithy.api#Timestamp";

/// Every TIMESTAMP member this model declares, as `"Shape$member"`, paired with the
/// `@timestampFormat` it declares (`None` for a member that declares none).
///
/// Members are found by their TARGET rather than by the trait, so a timestamp member that
/// declares no format — or another one — is in the census too, which is what makes the
/// census able to contradict the assertion it feeds. `@timestampFormat` is legal on the
/// member and on the timestamp shape the member targets, and a shape-level one is hoisted
/// onto every member targeting it, so both places are read, the member's own first.
///
/// Every place a Smithy shape can hold a member is walked, not only a structure's or a
/// union's `members` map: a list's and a set's `member`, and a map's `key` and `value`, are
/// members with a target too, so a list-of-timestamp added to this model joins the census
/// rather than slipping past it.
fn timestamp_member_census(model: &Value) -> Vec<(String, Option<String>)> {
    let shapes = model["shapes"]
        .as_object()
        .expect("a JSON AST model has a shape map");

    // The timestamp shapes this model declares of its own, each with the format it
    // declares for every member targeting it, plus the prelude shape above.
    let mut timestamp_shapes: Vec<(&str, Option<&str>)> = shapes
        .iter()
        .filter(|(_, shape)| shape.get("type").and_then(Value::as_str) == Some("timestamp"))
        .map(|(shape_id, shape)| {
            (
                shape_id.as_str(),
                shape
                    .pointer("/traits/smithy.api#timestampFormat")
                    .and_then(Value::as_str),
            )
        })
        .collect();
    timestamp_shapes.push((PRELUDE_TIMESTAMP, None));

    let mut census: Vec<(String, Option<String>)> = Vec::new();
    for (shape_id, shape) in shapes {
        // Every member of this shape, whichever slot the JSON AST keeps it in.
        let mut members: Vec<(&str, &Value)> = shape
            .get("members")
            .and_then(Value::as_object)
            .into_iter()
            .flat_map(|named| named.iter().map(|(name, member)| (name.as_str(), member)))
            .collect();
        for slot in ["member", "key", "value"] {
            if let Some(member) = shape.get(slot).filter(|member| member.is_object()) {
                members.push((slot, member));
            }
        }

        for (member_name, member) in members {
            let target = member.get("target").and_then(Value::as_str).unwrap_or("");
            let Some((_, shape_level)) = timestamp_shapes
                .iter()
                .find(|(timestamp, _)| *timestamp == target)
            else {
                continue;
            };
            let declared = member
                .pointer("/traits/smithy.api#timestampFormat")
                .and_then(Value::as_str)
                .or(*shape_level);
            let local = shape_id.split('#').next_back().unwrap_or(shape_id.as_str());
            census.push((format!("{local}${member_name}"), declared.map(str::to_owned)));
        }
    }
    census.sort();
    census
}

/// RULE, stated over the whole class at once as the condition the service-wide correction
/// rests on: EVERY timestamp member this model declares declares the `date-time` form, so
/// supplying that form for every format-less timestamp member — which is what this service
/// takes from the shared module at its protocol seam — can never put a member into a form
/// its model does not declare.
///
/// The census comes from the model itself, so a timestamp member added later in another
/// form (`epoch-seconds`, `http-date`) fails here instead of being answered silently as a
/// date-time string: such a model wants the selective constructor, which corrects only the
/// members named to it.
#[test]
fn every_timestamp_member_the_model_declares_carries_the_date_time_form() {
    let model: Value = serde_json::from_str(MODEL).expect("the service's own model is JSON AST");
    let census = timestamp_member_census(&model);

    assert!(
        !census.is_empty(),
        "case \"the census\": the model must declare at least one timestamp member for the \
         rule to be about, got none — the model or its path has moved"
    );

    for (case, declared) in &census {
        assert_eq!(
            declared.as_deref(),
            Some("date-time"),
            "case {case:?}: every timestamp member of this model must declare the date-time \
             form for the service-wide correction to be the right one, got {declared:?} \
             against the census {census:?}"
        );
    }
}

/// One output shape: the model's local name, the schema this service emits for it, and the
/// model's own member list in the model's own order.
type ShapeRow<'a> = (&'a str, &'a aws_smithy_schema::Schema, &'a [&'a str]);

/// RULE on the schema: each structure this service reports a date-time from names every
/// member the model declares for it, in the model's order and under the model's wire name,
/// with the member's own absolute id — which is what makes the walk that supplies the
/// `date-time` form reach the member the model marked, since that walk keys on nothing but
/// the member schema's id.
///
/// The hand-written lists below are responsible for the ORDER only: the member SET is
/// compared against the model file, so a member added to, removed from or renamed in the
/// model fails here rather than drifting silently.
#[test]
fn the_output_schemas_name_every_modelled_member_in_order() {
    // The model's own member lists, from `smithy_query(query="shape",
    // shape="GetAccountPlanStateResponse,GetAccountActivityResponse")`.
    let shapes: [ShapeRow<'_>; 2] = [
        (
            "GetAccountPlanStateResponse",
            &GetAccountPlanStateOutput::SCHEMA,
            &[
                "accountId",
                "accountPlanType",
                "accountPlanStatus",
                "accountPlanRemainingCredits",
                "accountPlanExpirationDate",
            ],
        ),
        (
            "GetAccountActivityResponse",
            &GetAccountActivityOutput::SCHEMA,
            &[
                "activityId",
                "title",
                "description",
                "status",
                "instructionsUrl",
                "reward",
                "estimatedTimeToCompleteInMinutes",
                "expiresAt",
                "startedAt",
                "completedAt",
            ],
        ),
    ];

    let model: Value = serde_json::from_str(MODEL).expect("the service's own model is JSON AST");
    let model_shapes = model["shapes"]
        .as_object()
        .expect("a JSON AST model has a shape map");

    for (shape, schema, expected) in shapes {
        // The member set the MODEL declares, so the order list below cannot quietly fall
        // out of step with the specification.
        let modelled: BTreeSet<&str> = model_shapes
            .get(&format!("com.amazonaws.freetier#{shape}"))
            .and_then(|shape| shape.get("members"))
            .and_then(Value::as_object)
            .unwrap_or_else(|| panic!("case {shape:?}: the model must declare this structure"))
            .keys()
            .map(String::as_str)
            .collect();
        let listed: BTreeSet<&str> = expected.iter().copied().collect();
        assert_eq!(
            listed, modelled,
            "case {shape:?}: the member list asserted here must be the model's own, \
             got {listed:?} against the model's {modelled:?}"
        );

        let on_schema: Vec<&str> = schema
            .members()
            .iter()
            .map(|member| member.member_name().unwrap_or("<unnamed>"))
            .collect();
        assert_eq!(
            on_schema, expected,
            "case {shape:?}: SCHEMA must name every modelled member in order, got {on_schema:?}"
        );

        for (index, member) in schema.members().iter().enumerate() {
            let wire_name = expected[index];
            let case = format!("{shape}${wire_name}");
            assert_eq!(
                member.member_index(),
                Some(index),
                "case {case:?}: the member must sit at the model's index {index}, got {:?}",
                member.member_index()
            );
            let id = member.shape_id().to_string();
            let expected_id = format!("com.amazonaws.freetier#{shape}${wire_name}");
            assert_eq!(
                id, expected_id,
                "case {case:?}: the member schema's absolute id is what the date-time walk \
                 keys on, so it must be the model's, got {id:?}"
            );
        }
    }
}

/// RULE at the seam the two formerly hand-written schemas now share: the `date-time` form
/// is supplied ONCE for the whole service, so one instant is answered by one text whichever
/// operation reports it — `GetAccountPlanState` through
/// `GetAccountPlanStateResponse$accountPlanExpirationDate` and `GetAccountActivity` through
/// `GetAccountActivityResponse$expiresAt`, the two shapes that used to carry a schema and a
/// codec of their own.
///
/// The rows differ along what the rendering generalises over: which side of the epoch the
/// instant falls, whether it carries a fractional second, and whether that fraction's last
/// digit is zero — the three things a renderer can disagree with another renderer about.
#[tokio::test]
async fn one_instant_is_answered_identically_by_both_reporting_operations() {
    // (case, the instant both records are stored at, in epoch milliseconds)
    let rows: [(&str, i64); 6] = [
        ("the Unix epoch itself", 0),
        ("one millisecond before the epoch", -1),
        ("an instant long before the epoch", -2_208_988_800_000),
        ("a whole second, with no fractional part", 1_700_000_000_000),
        ("a millisecond fraction", 1_792_729_178_653),
        ("a fraction whose last digit is zero", 1_792_729_178_650),
    ];

    for (case, millis) in rows {
        let (router, engine) = harness();
        {
            let state = engine.state::<ComAmazonawsFreetierAwsfreetierserviceState>();
            let mut store = state.lock();
            let plan = store.plan_mut(engine::emulator_account_id());
            plan.plan_type = PLAN_TYPE_FREE.to_string();
            plan.plan_status = PLAN_STATUS_ACTIVE.to_string();
            plan.expiration_date = Some(DateTime::from_millis(millis));
            for activity in store
                .activities
                .get_mut(engine::emulator_account_id())
                .expect("the seeded catalog is the caller's own")
            {
                activity.expires_at = Some(DateTime::from_millis(millis));
            }
        }

        let plan = ok(&router, "GetAccountPlanState", &json!({})).await;
        let listed = ok(
            &router,
            "ListAccountActivities",
            &json!({"maxResults": ACTIVITIES_PAGE_SIZE_CEILING}),
        )
        .await;
        let id = listed["activities"]
            .as_array()
            .expect("activities is a list")
            .first()
            .map(|summary| text(summary, "activityId"))
            .unwrap_or_else(|| {
                panic!("case {case:?}: the catalog must hold an activity to assert the rule on")
            });
        let activity = ok(&router, "GetAccountActivity", &json!({"activityId": id})).await;

        let from_plan = text(&plan, "accountPlanExpirationDate");
        let from_activity = text(&activity, "expiresAt");
        assert_eq!(
            from_plan, from_activity,
            "case {case:?}: one correction serves both shapes, so the same instant must be \
             rendered identically, got {from_plan:?} from GetAccountPlanState and \
             {from_activity:?} from GetAccountActivity"
        );
        let got = date_time_millis(case, &plan, "accountPlanExpirationDate");
        assert_eq!(
            got, millis,
            "case {case:?}: the shared rendering must still name the stored instant \
             {millis} ms, got {got} ms from {from_plan:?}"
        );
    }
}

/// The JSON type a member of a serialized output body must carry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum JsonType {
    /// The form a `date-time` member travels in: the correction's whole effect.
    DateTimeString,
    /// A control row: a member the correction must leave exactly as the codec wrote it.
    Untouched(&'static str),
}

/// The JSON type `member` of `payload` actually carries, named the way [`JsonType`] names
/// one, or `None` for a member the body does not report.
fn json_type_of(payload: &Value, member: &str) -> Option<&'static str> {
    match payload.get(member)? {
        Value::Null => None,
        Value::String(_) => Some("string"),
        Value::Number(_) => Some("number"),
        Value::Bool(_) => Some("boolean"),
        Value::Array(_) => Some("array"),
        Value::Object(_) => Some("object"),
    }
}

/// Serialize `output` against `schema` through the protocol THIS SERVICE returns from
/// `override_protocol`, and answer the JSON body it produced.
///
/// The protocol is taken off a built [`EmulatedService`] rather than constructed here, so
/// a build of this service that stopped installing the correction — or installed a
/// different one — fails the assertions below instead of them testing a protocol nothing
/// serves with.
fn serialized_through_this_services_protocol(
    output: &dyn aws_smithy_schema::serde::SerializableStruct,
    schema: &aws_smithy_schema::Schema,
    operation: &str,
) -> Value {
    let service = EmulatedService::new(Arc::new(engine::InMemoryEngine::new()));
    let protocol = Service::override_protocol(&service)
        .expect("this service overrides its protocol, which is where the correction lives");
    let response = protocol
        .serialize_output(output, schema, operation, 200)
        .expect("the output serializes");
    let body = response
        .body()
        .bytes()
        .expect("the serialized body is in memory");
    serde_json::from_slice(body).expect("the serialized body is JSON")
}

/// RULE at the one location the correction now lives: the PROTOCOL this service installs is
/// what puts a format-less timestamp member into the `date-time` form — no member schema
/// carries that format any more — and it touches nothing else.
///
/// Every non-timestamp member of the two shapes is a control row: each must come out
/// carrying the JSON type the codec gave it, nested members included, so the correction is
/// pinned as confined to the timestamp members rather than merely present. A member left
/// unset is a row too: the correction must not conjure one.
#[test]
fn this_services_protocol_date_time_forms_the_timestamp_members_and_only_those() {
    let instant = DateTime::from_millis(1_792_729_178_653);

    // (member, the JSON type the member must carry). The non-timestamp members come from
    // `smithy_query(query="shape", shape="GetAccountActivityResponse")`: five strings
    // (`activityId`, `title`, `description`, the `ActivityStatus` enum `status`,
    // `instructionsUrl`), one integer and one union.
    let activity_members: [(&str, JsonType); 10] = [
        ("activityId", JsonType::Untouched("string")),
        ("title", JsonType::Untouched("string")),
        ("description", JsonType::Untouched("string")),
        ("status", JsonType::Untouched("string")),
        ("instructionsUrl", JsonType::Untouched("string")),
        ("reward", JsonType::Untouched("object")),
        (
            "estimatedTimeToCompleteInMinutes",
            JsonType::Untouched("number"),
        ),
        ("expiresAt", JsonType::DateTimeString),
        ("startedAt", JsonType::DateTimeString),
        ("completedAt", JsonType::DateTimeString),
    ];

    let activity = GetAccountActivityOutput {
        activity_id: "a".repeat(32),
        title: "a title".to_string(),
        description: "a description".to_string(),
        status: ACTIVITY_STATUS_COMPLETED.to_string(),
        instructions_url: "https://example.invalid/instructions".to_string(),
        reward: ActivityReward::Credit(MonetaryAmount {
            amount: 25.5,
            unit: "USD".to_string(),
        }),
        estimated_time_to_complete_in_minutes: Some(15),
        expires_at: Some(instant),
        started_at: Some(instant),
        completed_at: Some(instant),
    };
    let body = serialized_through_this_services_protocol(
        &activity,
        &GetAccountActivityOutput::SCHEMA,
        "GetAccountActivity",
    );

    for (member, expected) in activity_members {
        let case = format!("GetAccountActivityResponse${member}");
        match expected {
            JsonType::DateTimeString => {
                let got = date_time_millis(&case, &body, member);
                let want = instant.to_millis().expect("the instant is representable");
                assert_eq!(
                    got, want,
                    "case {case:?}: the protocol must render this member as the date-time \
                     string naming {want} ms, got {got} ms from {body}"
                );
            }
            JsonType::Untouched(json_type) => assert_eq!(
                json_type_of(&body, member),
                Some(json_type),
                "case {case:?}: the correction must leave a non-timestamp member exactly as \
                 the codec wrote it, so this member must still be a {json_type}, got {body}"
            ),
        }
    }

    // The NESTED control row: the union's own structure is walked by the same wrapper, and
    // its numeric member must come through as a number rather than as text.
    let amount = &body["reward"]["credit"]["amount"];
    assert!(
        amount.is_number(),
        "case \"GetAccountActivityResponse$reward.credit.amount\": a nested non-timestamp \
         member must keep its JSON type through the nested walk, got {amount} in {body}"
    );

    // The same two kinds of row on the other formerly hand-written shape, plus the ABSENT
    // row: a timestamp member left unset must stay unreported.
    let plan = GetAccountPlanStateOutput {
        account_id: "000000000000".to_string(),
        account_plan_type: PLAN_TYPE_FREE.to_string(),
        account_plan_status: PLAN_STATUS_ACTIVE.to_string(),
        account_plan_remaining_credits: Some(MonetaryAmount {
            amount: 100.0,
            unit: "USD".to_string(),
        }),
        account_plan_expiration_date: None,
    };
    let body = serialized_through_this_services_protocol(
        &plan,
        &GetAccountPlanStateOutput::SCHEMA,
        "GetAccountPlanState",
    );
    for (member, json_type) in [
        ("accountId", Some("string")),
        ("accountPlanType", Some("string")),
        ("accountPlanStatus", Some("string")),
        ("accountPlanRemainingCredits", Some("object")),
        ("accountPlanExpirationDate", None),
    ] {
        let case = format!("GetAccountPlanStateResponse${member}");
        assert_eq!(
            json_type_of(&body, member),
            json_type,
            "case {case:?}: expected {json_type:?}, got {body}"
        );
    }

    // And with the member SET, the same shape's date-time comes out as the string.
    let plan = GetAccountPlanStateOutput {
        account_plan_expiration_date: Some(instant),
        ..plan
    };
    let body = serialized_through_this_services_protocol(
        &plan,
        &GetAccountPlanStateOutput::SCHEMA,
        "GetAccountPlanState",
    );
    let case = "GetAccountPlanStateResponse$accountPlanExpirationDate";
    let got = date_time_millis(case, &body, "accountPlanExpirationDate");
    let want = instant.to_millis().expect("the instant is representable");
    assert_eq!(
        got, want,
        "case {case:?}: the protocol must render this member as the date-time string \
         naming {want} ms, got {got} ms from {body}"
    );
}
