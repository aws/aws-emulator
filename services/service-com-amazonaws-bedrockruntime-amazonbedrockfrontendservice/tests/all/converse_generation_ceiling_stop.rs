// SPDX-License-Identifier: CC0-1.0

//! What a `Converse` turn reports as the reason it ended, under the ceiling the
//! request set on generation — asserted where a client sees it, on the wire.
//!
//! # The rule
//!
//! `inferenceConfig.maxTokens` is the maximum number of tokens to ALLOW in the
//! generated response (`smithy_query(query="shape", shape="InferenceConfiguration")`,
//! `@range` min 1) — a CEILING, not a target — and the required `stopReason`
//! (`smithy_query(query="operation", operation="Converse")`, the `StopReason` enum)
//! names what ENDED the turn. The ceiling ended it only where it left no room for a
//! completion at all: the shortest completion this emulator serves does not fit, so such
//! a turn spends the whole cap, is cut where the cap falls, and reports `max_tokens`. A
//! turn under any larger ceiling was COMPOSED to fit it — it says whole clauses while the
//! budget has room for the next one — so it said the whole of what it had to say and
//! reports `end_turn`.
//!
//! The guardrail stage runs AFTER generation and, where it intervenes on neither
//! side, changes nothing it produced: such a turn reports the stop reason, the text
//! and the token counts the same request reports unguarded, and carries the output
//! assessment that is the evidence its completion was evaluated — with no word-policy
//! finding, the policy having placed nothing in it.
//!
//! # What the tables below generalise over
//!
//! The first table's rows differ along the cap the request carries — the modelled
//! minimum, caps below, at and above the shortest completion this emulator serves, the
//! modest caps a one-word question is sent with, a cap far above any completion,
//! and no `inferenceConfig` at all — across several model families, which is what the
//! ceiling rule generalises over. The second table's rows differ along the revision
//! of the guardrail that is applied, the trace scope asked for, and the cap the
//! guarded turn is served under; the recorded case — one `trace: 'enabled'` turn,
//! served under a modest cap, whose completion breaks no word policy — is ONE row.

use serde_json::{json, Value};
use service_com_amazonaws_bedrockruntime_amazonbedrockfrontendservice::state;
use service_com_amazonaws_bedrockruntime_amazonbedrockfrontendservice::state::guardrail_registry::{
    PolicyAction, Sides, WordEntry, DRAFT_VERSION,
};

use crate::bedrock_runtime_inference::{emulator, emulator_with_engine, post_json};
use crate::converse_guardrail_trace::{
    answered, placed_words, publish, revision, BLOCKED_INPUT, BLOCKED_OUTPUT, GUARDRAIL_ID,
    PUBLISHED_VERSION,
};

/// The model the guarded rows are served by, one this emulator serves the Converse
/// API for.
const MODEL_ID: &str = "amazon.nova-lite-v1:0";

/// A question whose answer is one short word, which is the shape of request a modest
/// ceiling is sent with.
const PROMPT: &str = "Reply with only the lowercase English word for the result of 2+3.";

/// A word no completion this emulator serves carries, configured as the guardrail's
/// word policy so the output side is evaluated and places nothing.
const UNSAID_WORD: &str = "marzipan";

/// One ceiling row: the cap a request carries, the model it is sent to, and whether
/// the ceiling is what ended the turn served under it.
struct CeilingRow {
    case: &'static str,
    model_id: &'static str,
    /// `inferenceConfig.maxTokens`, or `None` for a request that carries no
    /// `inferenceConfig` at all.
    cap: Option<i64>,
    /// Whether the cap left no room for even the shortest completion, which is the case
    /// the ceiling is what ended generation.
    cut_off: bool,
}

/// The ceiling table, placed against the shortest completion this emulator serves: a cap
/// below that sentence cannot carry even it, and every cap from it upwards is one the turn
/// is composed to fit.
fn ceiling_rows() -> Vec<CeilingRow> {
    let floor = i64::from(state::count_text_tokens(state::EMULATED_COMPLETION_FLOOR));
    vec![
        CeilingRow {
            case: "the modelled minimum cap",
            model_id: "amazon.nova-lite-v1:0",
            cap: Some(1),
            cut_off: true,
        },
        CeilingRow {
            case: "one token below the shortest completion",
            model_id: "anthropic.claude-3-sonnet-20240229-v1:0",
            cap: Some(floor - 1),
            cut_off: true,
        },
        CeilingRow {
            case: "exactly the shortest completion",
            model_id: "mistral.mistral-7b-instruct-v0:2",
            cap: Some(floor),
            cut_off: false,
        },
        CeilingRow {
            case: "one token above the shortest completion",
            model_id: "amazon.titan-text-premier-v1:0",
            cap: Some(floor + 1),
            cut_off: false,
        },
        CeilingRow {
            case: "the modest cap a one-word question is sent with",
            model_id: "amazon.nova-lite-v1:0",
            cap: Some(20),
            cut_off: false,
        },
        CeilingRow {
            case: "a cap a short answer is sent with",
            model_id: "anthropic.claude-3-haiku-20240307-v1:0",
            cap: Some(64),
            cut_off: false,
        },
        CeilingRow {
            case: "a cap far above any completion",
            model_id: "amazon.nova-lite-v1:0",
            cap: Some(4096),
            cut_off: false,
        },
        CeilingRow {
            case: "no inferenceConfig at all",
            model_id: "amazon.nova-lite-v1:0",
            cap: None,
            cut_off: false,
        },
    ]
}

/// RULE: a Converse turn reports `max_tokens` only where the ceiling is what ended
/// generation — a cap too small for even the shortest completion, spent in full — and
/// `end_turn` for a turn composed to fit the cap, which says whole sentences inside it.
#[tokio::test]
async fn a_turn_composed_to_fit_the_ceiling_stops_on_end_turn() {
    let router = emulator();

    for row in ceiling_rows() {
        let case = row.case;
        let mut request = json!({
            "messages": [{ "role": "user", "content": [{ "text": PROMPT }] }],
        });
        if let Some(cap) = row.cap {
            request["inferenceConfig"] = json!({ "maxTokens": cap, "temperature": 0.0 });
        }
        let call = post_json(
            &router,
            &format!("/model/{}/converse", row.model_id),
            &request,
        )
        .await;
        assert_eq!(
            call.status,
            200,
            "case {case:?}: expected the turn to be served, got {} / {}",
            call.status,
            String::from_utf8_lossy(&call.body)
        );
        let turn = call.json();
        let output = turn["usage"]["outputTokens"].as_i64().unwrap_or_default();
        let text = answered(&turn);
        assert_eq!(
            i64::from(state::count_text_tokens(&text)),
            output,
            "case {case:?}: expected outputTokens to be the tokens of {text:?}, got {output}"
        );

        let expected = match row.cut_off {
            true => "max_tokens",
            false => "end_turn",
        };
        assert_eq!(
            turn["stopReason"].as_str(),
            Some(expected),
            "case {case:?}: expected stopReason {expected:?} for maxTokens={:?} with \
             {output} generated token(s), got {:?} with text {text:?}",
            row.cap,
            turn["stopReason"]
        );
        if let Some(cap) = row.cap {
            // The ceiling bounds the turn either way; a turn it ENDED spent it to the
            // last token, and a turn composed to fit stayed inside it.
            match row.cut_off {
                true => assert_eq!(
                    output, cap,
                    "case {case:?}: a turn the ceiling ended spends the whole cap, got \
                     {output} of {cap} with text {text:?}"
                ),
                false => assert!(
                    output <= cap,
                    "case {case:?}: a turn composed to fit the cap stays inside it, got \
                     {output} of {cap} with text {text:?}"
                ),
            }
        }
        if !row.cut_off {
            // Nothing was cut in half: a turn composed to fit served whole sentences.
            assert!(
                text.ends_with('.'),
                "case {case:?}: a turn composed to fit the cap answers whole sentences, \
                 got {text:?}"
            );
        }
    }
}

/// One guarded row: the revision applied to the turn, the trace scope asked for, the
/// cap the turn is served under and the stop reason that cap implies for it.
struct GuardedRow {
    case: &'static str,
    version: &'static str,
    trace: &'static str,
    cap: i64,
    /// What the turn under this cap ends on, by the ceiling rule the table above asserts:
    /// a cap below the shortest completion leaves no room for a turn at all, and every
    /// larger one is a cap the turn is composed to fit.
    stop: &'static str,
}

/// RULE: a guardrail that intervenes on neither side leaves the turn generation
/// produced — the same stop reason, text and token counts the unguarded request is
/// answered with — and reports the output assessment of its completion with no
/// word-policy finding in it.
#[tokio::test]
async fn a_guardrail_that_intervenes_on_neither_side_leaves_the_turns_own_stop_reason() {
    let rows: [GuardedRow; 5] = [
        GuardedRow {
            case: "the draft revision under a modest cap",
            version: DRAFT_VERSION,
            trace: "enabled",
            cap: 20,
            stop: "end_turn",
        },
        GuardedRow {
            case: "a published version under a modest cap",
            version: PUBLISHED_VERSION,
            trace: "enabled",
            cap: 20,
            stop: "end_turn",
        },
        GuardedRow {
            case: "the whole trace asked for under a modest cap",
            version: DRAFT_VERSION,
            trace: "enabled_full",
            cap: 20,
            stop: "end_turn",
        },
        GuardedRow {
            case: "a cap below the shortest completion",
            version: DRAFT_VERSION,
            trace: "enabled",
            cap: 4,
            stop: "max_tokens",
        },
        GuardedRow {
            case: "a cap the whole completion fits inside",
            version: DRAFT_VERSION,
            trace: "enabled",
            cap: 512,
            stop: "end_turn",
        },
    ];

    for row in rows {
        let case = row.case;
        let (engine, router) = emulator_with_engine();
        // A word policy on a word neither the prompt nor the completion carries: the
        // guardrail is applied, and places nothing on either side.
        publish(
            &engine,
            state::guardrail_registry::GuardrailPolicies {
                words: vec![WordEntry {
                    text: UNSAID_WORD.to_string(),
                    sides: Sides::both(PolicyAction::Block),
                }],
                ..revision()
            },
        );

        let body = |guardrail: Option<Value>| {
            let mut body = json!({
                "messages": [{ "role": "user", "content": [{ "text": PROMPT }] }],
                "inferenceConfig": { "maxTokens": row.cap, "temperature": 0.0 },
            });
            if let Some(guardrail) = guardrail {
                body["guardrailConfig"] = guardrail;
            }
            body
        };
        let serve = |request: Value| {
            let router = &router;
            async move {
                let call =
                    post_json(router, &format!("/model/{MODEL_ID}/converse"), &request).await;
                assert_eq!(
                    call.status,
                    200,
                    "case {case:?}: expected the turn to be served, got {} / {}",
                    call.status,
                    String::from_utf8_lossy(&call.body)
                );
                call.json()
            }
        };

        // The unguarded control: what generation produced for this request.
        let control = serve(body(None)).await;
        let guarded = serve(body(Some(json!({
            "guardrailIdentifier": GUARDRAIL_ID,
            "guardrailVersion": row.version,
            "trace": row.trace,
        }))))
        .await;

        assert_eq!(
            control["stopReason"].as_str(),
            Some(row.stop),
            "case {case:?}: the unguarded turn under a cap of {} ends on {:?}, got {control}",
            row.cap,
            row.stop
        );
        assert_eq!(
            guarded["stopReason"].as_str(),
            Some(row.stop),
            "case {case:?}: a turn the guardrail passed keeps its own stop reason, got \
             {guarded}"
        );
        let text = answered(&guarded);
        assert_eq!(
            text,
            answered(&control),
            "case {case:?}: a turn the guardrail passed answers what generation \
             produced, got {text:?}"
        );
        assert!(
            !text.is_empty() && text != BLOCKED_OUTPUT && text != BLOCKED_INPUT,
            "case {case:?}: a turn the guardrail passed answers neither nothing nor the \
             blocked messaging, got {text:?}"
        );
        for member in ["inputTokens", "outputTokens"] {
            let counted = guarded["usage"][member].as_i64().unwrap_or_default();
            assert_eq!(
                Some(counted),
                control["usage"][member].as_i64(),
                "case {case:?}: a turn the guardrail passed reports the counts the \
                 unguarded turn reports, got {} for {member}",
                guarded["usage"]
            );
            assert!(
                counted > 0,
                "case {case:?}: generation happened, so {member} is positive, got {}",
                guarded["usage"]
            );
        }

        // The evidence the completion was evaluated: one output assessment under the
        // applied guardrail's id, carrying no finding of the configured word, which
        // the completion does not contain.
        let assessments = guarded["trace"]["guardrail"]["outputAssessments"][GUARDRAIL_ID]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            assessments.len(),
            1,
            "case {case:?}: the turn reports one output assessment under {GUARDRAIL_ID}, \
             got {}",
            guarded["trace"]
        );
        for (side, assessment) in [
            (
                "input",
                guarded["trace"]["guardrail"]["inputAssessment"][GUARDRAIL_ID].clone(),
            ),
            ("output", assessments[0].clone()),
        ] {
            let placed = placed_words(&assessment);
            assert!(
                placed.is_empty(),
                "case {case:?}: the {side} side carries no word the policy configures, \
                 so it places none, got {placed:?} in {assessment}"
            );
        }
    }
}
