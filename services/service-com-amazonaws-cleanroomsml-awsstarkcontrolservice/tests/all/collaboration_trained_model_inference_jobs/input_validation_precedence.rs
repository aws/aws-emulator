// SPDX-License-Identifier: CC0-1.0

//! What `StartTrainedModelInferenceJob` answers for a request that breaks one of the model's
//! own rules about its input, end to end over HTTP.
//!
//! RULE: the resources a request references are resolved and authorized BEFORE the model's own
//! rules about the rest of its input are judged, so a request whose reference resolves to
//! nothing is answered the modelled `AccessDeniedException` (HTTP 403) even when another member
//! is outside its declared bound or absent altogether. Only a request whose reference DOES
//! resolve reaches the modelled walk, which then answers it the `ValidationException` (HTTP
//! 400) naming the member and the rule it broke. The members the REFERENCE itself sits at are
//! judged by the resolution too: a value outside the reference's own pattern names no resource
//! of that kind, which is what the 403 states.
//!
//! The rows differ along what the rule generalises over: which member breaks a rule (a map
//! bound to the body, a member of a nested structure, a top-level string, a bounded number, one
//! absent altogether), which constraint class it breaks (`@length` on a map, `@length` on a
//! string, `@pattern`, `@range` at each of its two bounds, `@required`), and whether the trained
//! model the start names is one this endpoint holds — which is what decides which of the two
//! answers the same request gets.
//!
//! It is a child module of the suite beside it rather than a suite of its own because this
//! crate's `tests/all.rs` declares each suite by hand and the merge gate refuses a fix that
//! edits that file.

use serde_json::{json, Value};

use super::{
    collaboration_with_membership, emulator_with_memberships, held_association, seed_trained_model,
    start, start_request, trained_model, ACCOUNT, INFERENCE_INSTANCE_TYPE,
    MAX_ENVIRONMENT_ENTRIES, MAX_INSTANCE_COUNT, MIN_INSTANCE_COUNT, REGION,
};

/// `InferenceOutputConfiguration$accept`'s `@length(max: 256)` and `@pattern "^.*$"`
/// (`smithy_query(query="shape", shape="InferenceOutputConfiguration")`). The expression is
/// stated in a clause without the anchors a whole-value pattern wraps it in.
const MAX_ACCEPT: usize = 256;
const ACCEPT_PATTERN: &str = ".*";

/// `NameString`'s `@length(min: 1, max: 63)` (`smithy_query(query="shape",
/// shape="NameString")`).
const MAX_NAME: usize = 63;

/// A resource configuration asking for `instances`, carrying the `@required` instance type the
/// shape declares beside the count, so the only thing a row can be wrong about is the count.
///
/// The bounds the rows drive it to are `InferenceResourceConfig$instanceCount`'s own
/// `@range(min: 1, max: 10)`, read from the suite beside this one
/// ([`MIN_INSTANCE_COUNT`], [`MAX_INSTANCE_COUNT`]) so this crate holds ONE copy of each bound
/// the model publishes; the environment map's `@length(min: 0, max: 16)` is read from there for
/// the same reason. Both stay test-side literals sourced from `smithy_query`, so a wrong bound
/// in the service still fails here.
fn resource_config(instances: i32) -> Value {
    json!({ "instanceType": INFERENCE_INSTANCE_TYPE, "instanceCount": instances })
}

/// An environment map carrying `entries`, each key inside the key shape's own bounds.
fn environment(entries: usize) -> Value {
    (0..entries)
        .map(|index| (format!("KEY_{index}"), Value::from("v")))
        .collect::<serde_json::Map<String, Value>>()
        .into()
}

/// That request with `member` replaced by `value`.
fn with(mut request: Value, member: &str, value: Value) -> Value {
    request
        .as_object_mut()
        .expect("a JSON object request")
        .insert(member.to_owned(), value);
    request
}

/// A request whose reference resolves to nothing is refused for THAT, whatever else its input
/// breaks — and the same request naming a trained model this endpoint holds reaches the
/// modelled walk, which refuses it for the member and the rule it broke.
#[tokio::test]
async fn the_references_are_resolved_before_a_modelled_rule_is_judged() {
    let (router, engine) = emulator_with_memberships();
    let (collaboration, membership) =
        collaboration_with_membership(&router, REGION, "inference-input-rules").await;
    // A trained model ARN of this membership that no create ever minted: the rows name it to
    // pin that the 403 comes first.
    let absent_model = format!(
        "arn:aws:cleanrooms-ml:{REGION}:{ACCOUNT}:membership/{membership}/trained-model/never"
    );
    // And a model this endpoint really holds, trained through an association this
    // collaboration holds, so a start naming it resolves its reference and the modelled walk
    // is what answers.
    let held = held_association(&router, REGION, &membership, "assoc-for-input-rules").await;
    let mut record = trained_model(&collaboration, &membership, REGION, "input-rules");
    record.configured_model_algorithm_association_arn = held.clone();
    let held_model = seed_trained_model(&engine, record);

    // (case, the request as the rows break it, the member the clause names, the requirement it
    //  states) — each built over a sound request, so the only thing wrong with it is the row's
    //  own member.
    let sound = start_request(&membership, REGION, &absent_model, None);
    // What the reference refusal states for every row naming that model: the association the
    // model would be run through is the one its own record names, so the only reference such a
    // refusal can state is the trained model the request did name, closed with the clause every
    // authorization refusal of this service ends in. Spelled here, from the fixture the rule was
    // recorded in, so a reworded refusal fails.
    let unresolved_reference = format!(
        "Configured Model Algorithm Association not found for Trained Model {absent_model}. \
         because no resource-based policy allows the cleanrooms-ml:StartTrainedModelInferenceJob \
         action"
    );
    let rows: Vec<(&str, Value, String, String)> = vec![
        (
            "one environment entry more than the map admits",
            with(
                sound.clone(),
                "environment",
                environment(MAX_ENVIRONMENT_ENTRIES + 1),
            ),
            "environment".to_string(),
            format!("Member must have length less than or equal to {MAX_ENVIRONMENT_ENTRIES}"),
        ),
        (
            "an accept type carrying a line feed",
            with(
                sound.clone(),
                "outputConfiguration",
                json!({
                    "accept": "text/csv\napplication/json",
                    "members": [{ "accountId": "123456789012" }],
                }),
            ),
            "outputConfiguration.accept".to_string(),
            format!("Member must satisfy regular expression pattern: {ACCEPT_PATTERN}"),
        ),
        (
            "an accept type longer than the member admits",
            with(
                sound.clone(),
                "outputConfiguration",
                json!({
                    "accept": "a".repeat(MAX_ACCEPT + 1),
                    "members": [{ "accountId": "123456789012" }],
                }),
            ),
            "outputConfiguration.accept".to_string(),
            format!("Member must have length less than or equal to {MAX_ACCEPT}"),
        ),
        (
            "one instance more than the resource config admits",
            with(
                sound.clone(),
                "resourceConfig",
                resource_config(MAX_INSTANCE_COUNT + 1),
            ),
            "resourceConfig.instanceCount".to_string(),
            format!("Member must have value less than or equal to {MAX_INSTANCE_COUNT}"),
        ),
        (
            "one instance fewer than the resource config admits",
            with(
                sound.clone(),
                "resourceConfig",
                resource_config(MIN_INSTANCE_COUNT - 1),
            ),
            "resourceConfig.instanceCount".to_string(),
            format!("Member must have value greater than or equal to {MIN_INSTANCE_COUNT}"),
        ),
        (
            "a name longer than the shape admits",
            with(sound.clone(), "name", Value::from("n".repeat(MAX_NAME + 1))),
            "name".to_string(),
            format!("Member must have length less than or equal to {MAX_NAME}"),
        ),
        (
            "no name at all",
            {
                let mut request = sound.clone();
                request
                    .as_object_mut()
                    .expect("a JSON object request")
                    .remove("name");
                request
            },
            "name".to_string(),
            "Member must not be null".to_string(),
        ),
        (
            "no output configuration at all",
            {
                let mut request = sound.clone();
                request
                    .as_object_mut()
                    .expect("a JSON object request")
                    .remove("outputConfiguration");
                request
            },
            "outputConfiguration".to_string(),
            "Member must not be null".to_string(),
        ),
    ];

    for (case, broken, member, requirement) in rows {
        // Naming the absent model: the reference is resolved first, so the 403 is the answer
        // even though this very request breaks a rule the model declares.
        let answered = start(&router, REGION, &membership, broken.clone()).await;
        assert_eq!(
            (answered.status, answered.error_code()),
            (403, "AccessDeniedException"),
            "case {case:?}: expected the reference refusal to come first, got {} with {:?}",
            answered.status,
            answered.body
        );
        // And it states the reference that did not resolve, not the member the row broke: the
        // three things the wire carries — status, error code and message — are all the
        // reference's.
        let denial = answered.at("message").as_str().unwrap_or_default().to_string();
        assert_eq!(
            denial, unresolved_reference,
            "case {case:?}: expected {unresolved_reference:?}, got {denial:?}"
        );

        // The same row naming the held model: its reference resolves, so the modelled walk
        // answers for the member and the rule.
        let resolvable = with(broken, "trainedModelArn", Value::from(held_model.clone()));
        let answered = start(&router, REGION, &membership, resolvable).await;
        assert_eq!(
            (answered.status, answered.error_code()),
            (400, "ValidationException"),
            "case {case:?}: expected the modelled input refusal, got {} with {:?}",
            answered.status,
            answered.body
        );
        let expected = format!(
            "1 validation error detected: Value at '{member}' failed to satisfy constraint: \
             {requirement}"
        );
        let stated = answered.at("message").as_str().unwrap_or_default().to_string();
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }

    // A request whose shape is sound and whose reference resolves to nothing gets the same
    // 403 the rows above do: the reference, not the shape, is what is wrong with it.
    let answered = start(&router, REGION, &membership, sound.clone()).await;
    assert_eq!(
        (answered.status, answered.error_code()),
        (403, "AccessDeniedException"),
        "case \"a sound request naming no held model\": expected the reference refusal, got {} \
         with {:?}",
        answered.status,
        answered.body
    );

    // And a request whose environment is at the bound, not past it, is judged sound too.
    let at_the_bound = with(
        sound.clone(),
        "environment",
        environment(MAX_ENVIRONMENT_ENTRIES),
    );
    let answered = start(&router, REGION, &membership, at_the_bound).await;
    assert_eq!(
        (answered.status, answered.error_code()),
        (403, "AccessDeniedException"),
        "case \"an environment at its bound\": expected the reference refusal, got {} with {:?}",
        answered.status,
        answered.body
    );

    // And a request asking for an instance count AT either bound of the range, rather than past
    // it, is judged sound too — so the reference is again the only thing wrong with it.
    for instances in [MIN_INSTANCE_COUNT, MAX_INSTANCE_COUNT] {
        let at_the_bound = with(sound.clone(), "resourceConfig", resource_config(instances));
        let answered = start(&router, REGION, &membership, at_the_bound).await;
        assert_eq!(
            (answered.status, answered.error_code()),
            (403, "AccessDeniedException"),
            "case \"an instance count at the bound {instances}\": expected the reference refusal, \
             got {} with {:?}",
            answered.status,
            answered.body
        );
    }

    // The REFERENCE member itself is judged by the resolution: what a value outside
    // `TrainedModelArn`'s own pattern fails to be is a trained model, which the resolution
    // reports as the reference that did not resolve rather than as a member outside its
    // pattern.
    let names_another_kind = format!(
        "arn:aws:cleanrooms-ml:{REGION}:{ACCOUNT}:membership/{membership}/audience-model/other"
    );
    let answered = start(
        &router,
        REGION,
        &membership,
        with(sound, "trainedModelArn", Value::from(names_another_kind)),
    )
    .await;
    assert_eq!(
        (answered.status, answered.error_code()),
        (403, "AccessDeniedException"),
        "case \"a reference outside its own pattern\": expected the reference refusal, got {} \
         with {:?}",
        answered.status,
        answered.body
    );
}
