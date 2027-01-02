// SPDX-License-Identifier: CC0-1.0

//! What a generation ceiling does to the completion a turn serves, asserted where a
//! client sees it: on the wire, on both inference surfaces.
//!
//! # The rule
//!
//! A generation cap is the maximum number of tokens to ALLOW in the generated response
//! (`smithy_query(query="shape", shape="InferenceConfiguration")` for the Converse
//! surface's `maxTokens`; the per-family request field for the invoke surface's, as
//! `state::body_max_token_pointers` documents) — a ceiling, not a target — so a completion
//! is COMPOSED to fit it: the clauses a turn says beside the notice it opens with are said
//! only while the whole of the next one fits, and such a turn said all of itself, so it
//! reports the family's completed word. Only a cap too small for even that notice leaves no
//! room for a turn at all: the sentence itself is CUT where the cap falls — spending the
//! whole budget — and the cap is reported as what ended it: `max_tokens` on the Converse
//! surface, the serving family's own length word on the invoke surface. A cap therefore
//! never produces a half-said clause.
//!
//! # What the table generalises over
//!
//! The rows differ along the cap, swept against the two fixed points of the completion
//! served for one request — the shortest sentence it opens with and the whole of it:
//! caps below, at and just above that sentence, a cap halfway up the completion, caps
//! on either side of the whole completion and one far above it. Each sweep is run on
//! each surface row — the Converse API, and `InvokeModel` in the Amazon Nova, Anthropic
//! Claude Messages and Amazon Titan Text envelopes, which word a cut turn differently —
//! so the rule is asserted over a cap set per surface rather than at one recorded cap.

use service_com_amazonaws_bedrockruntime_amazonbedrockfrontendservice::state;

use crate::bedrock_runtime_inference::{emulator, send};

/// A cap the whole completion fits inside, used to read the completion a surface
/// serves for the question every row asks ("Name one planet.") before any cap can cut
/// it. The generation cap is read from a field of its own, so it changes neither the
/// prompt a body carries nor the tokens that prompt is counted as.
const UNCAPPED: u32 = 512;

/// One inference surface the ceiling rule holds on: how a request carrying a cap is
/// addressed and where the answer states the completion, the tokens it was counted as
/// and what ended it.
struct Surface {
    case: &'static str,
    model_id: &'static str,
    /// The request path under the model, as the surface's own route spells it.
    route: &'static str,
    /// The request body, with `CAP` standing in for the cap the row carries.
    template: &'static str,
    text_pointer: &'static str,
    output_tokens_pointer: &'static str,
    stop_pointer: &'static str,
    /// What this surface words a turn the cap cut off as.
    cut_stop: &'static str,
    /// What it words a turn that said the whole of its completion as.
    finished_stop: &'static str,
}

/// The surfaces, with the request envelope each takes its cap in: the Converse API's
/// own `inferenceConfig.maxTokens`, and the three invoke-surface families whose
/// response envelope reports both a token count and a terminal word (the model ids are
/// from "Amazon Bedrock base model IDs (on-demand throughput)" and the envelopes from
/// "Inference request parameters and response fields for foundation models", both in
/// the Amazon Bedrock User Guide).
const SURFACES: &[Surface] = &[
    Surface {
        case: "the Converse API",
        model_id: "amazon.nova-lite-v1:0",
        route: "converse",
        template: r#"{"messages":[{"role":"user","content":[{"text":"Name one planet."}]}],"inferenceConfig":{"maxTokens":CAP}}"#,
        text_pointer: "/output/message/content/0/text",
        output_tokens_pointer: "/usage/outputTokens",
        stop_pointer: "/stopReason",
        cut_stop: "max_tokens",
        finished_stop: "end_turn",
    },
    Surface {
        case: "InvokeModel in the Amazon Nova envelope",
        model_id: "amazon.nova-lite-v1:0",
        route: "invoke",
        template: r#"{"messages":[{"role":"user","content":[{"text":"Name one planet."}]}],"inferenceConfig":{"max_new_tokens":CAP}}"#,
        text_pointer: "/output/message/content/0/text",
        output_tokens_pointer: "/usage/outputTokens",
        stop_pointer: "/stopReason",
        cut_stop: "max_tokens",
        finished_stop: "end_turn",
    },
    Surface {
        case: "InvokeModel in the Anthropic Claude Messages envelope",
        model_id: "anthropic.claude-3-haiku-20240307-v1:0",
        route: "invoke",
        template: r#"{"anthropic_version":"bedrock-2023-05-31","max_tokens":CAP,"messages":[{"role":"user","content":[{"type":"text","text":"Name one planet."}]}]}"#,
        text_pointer: "/content/0/text",
        output_tokens_pointer: "/usage/output_tokens",
        stop_pointer: "/stop_reason",
        cut_stop: "max_tokens",
        finished_stop: "end_turn",
    },
    Surface {
        case: "InvokeModel in the Amazon Titan Text envelope",
        model_id: "amazon.titan-text-premier-v1:0",
        route: "invoke",
        template: r#"{"inputText":"Name one planet.","textGenerationConfig":{"maxTokenCount":CAP}}"#,
        text_pointer: "/results/0/outputText",
        output_tokens_pointer: "/results/0/tokenCount",
        stop_pointer: "/results/0/completionReason",
        cut_stop: "LENGTH",
        finished_stop: "FINISH",
    },
];

/// What one served row carries: the completion, the tokens it was counted as and the
/// word the surface ended it on.
struct Served {
    text: String,
    output_tokens: u32,
    stop: String,
}

/// Serve `surface` under `cap` and read the three values the rule is about.
async fn serve(
    router: &smithy_server_runtime::MultiServiceRouter,
    surface: &Surface,
    cap: u32,
) -> Served {
    let case = surface.case;
    let call = send(
        router,
        "POST",
        &format!("/model/{}/{}", surface.model_id, surface.route),
        &[
            ("content-type", "application/json"),
            ("accept", "application/json"),
        ],
        surface.template.replace("CAP", &cap.to_string()).into_bytes(),
    )
    .await;
    assert_eq!(
        call.status,
        200,
        "case {case:?} at a cap of {cap}: expected the turn to be served, got {} / {}",
        call.status,
        String::from_utf8_lossy(&call.body)
    );
    let answer = call.json();
    let text = answer
        .pointer(surface.text_pointer)
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| {
            panic!(
                "case {case:?} at a cap of {cap}: no completion at {} in {answer}",
                surface.text_pointer
            )
        })
        .to_string();
    let output_tokens = answer
        .pointer(surface.output_tokens_pointer)
        .and_then(serde_json::Value::as_u64)
        .unwrap_or_else(|| {
            panic!(
                "case {case:?} at a cap of {cap}: no output token count at {} in {answer}",
                surface.output_tokens_pointer
            )
        });
    let stop = answer
        .pointer(surface.stop_pointer)
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| {
            panic!(
                "case {case:?} at a cap of {cap}: no stop reason at {} in {answer}",
                surface.stop_pointer
            )
        })
        .to_string();
    Served {
        text,
        output_tokens: u32::try_from(output_tokens).unwrap_or(u32::MAX),
        stop,
    }
}

/// The caps one surface is swept with: the two fixed points of the completion it
/// serves — the sentence it always opens with, and the whole of it — with caps on
/// either side of each, one halfway up and one far above everything.
fn caps(whole: u32) -> Vec<u32> {
    let floor = state::count_text_tokens(state::EMULATED_COMPLETION_FLOOR);
    let mut caps = vec![
        1,
        floor.saturating_sub(1),
        floor,
        floor + 1,
        floor + 3,
        whole / 2,
        whole.saturating_sub(1),
        whole,
        whole + 1,
        UNCAPPED,
    ];
    caps.sort_unstable();
    caps.dedup();
    caps
}

/// RULE: only a cap below the notice the completion opens with cuts the turn, at the cap,
/// and is reported as what ended it; every larger cap is one the turn is composed to fit
/// and is answered with the family's completed word. The text served under every cap is a
/// prefix of the one completion the request is answered with: nothing is composed for a
/// capped turn that an uncapped one does not say.
#[tokio::test]
async fn only_a_cap_below_the_shortest_completion_cuts_the_turn_and_reports_the_cap() {
    let router = emulator();
    let floor = state::count_text_tokens(state::EMULATED_COMPLETION_FLOOR);

    for surface in SURFACES {
        // What this surface answers for the request when the cap cannot bite: the whole
        // completion, which is what every capped row below is measured against.
        let reference = serve(&router, surface, UNCAPPED).await;
        let whole = reference.output_tokens;
        assert!(
            whole > floor,
            "case {:?}: the completion this emulator serves is longer than the sentence \
             it opens with, so a cap between the two has something to cut; got {whole} \
             token(s) for {:?}",
            surface.case,
            reference.text
        );

        for cap in caps(whole) {
            let case = format!("{} at a cap of {cap} of {whole}", surface.case);
            let served = serve(&router, surface, cap).await;

            assert_eq!(
                served.output_tokens,
                state::count_text_tokens(&served.text),
                "case {case:?}: the reported output tokens are the tokens of the text \
                 served, got {} for {:?}",
                served.output_tokens,
                served.text
            );
            assert!(
                served.output_tokens <= cap,
                "case {case:?}: the cap is a ceiling, so no turn exceeds it, got {} \
                 token(s) in {:?}",
                served.output_tokens,
                served.text
            );
            assert!(
                reference.text.starts_with(&served.text),
                "case {case:?}: a capped turn serves a prefix of the completion the \
                 uncapped turn serves, got {:?} against {:?}",
                served.text,
                reference.text
            );

            let cut = cap < floor;
            let expected = match cut {
                true => surface.cut_stop,
                false => surface.finished_stop,
            };
            assert_eq!(
                served.stop, expected,
                "case {case:?}: expected the stop reason {expected:?}, got {:?} with \
                 {} of {cap} token(s) in {:?}",
                served.stop, served.output_tokens, served.text
            );

            if cut {
                // A cut turn spent the budget: all of it, less at most the single
                // trailing space the cut is trimmed of.
                assert!(
                    served.output_tokens + 1 >= cap,
                    "case {case:?}: a turn the cap cut off spends the whole budget, got \
                     {} of {cap} token(s) in {:?}",
                    served.output_tokens,
                    served.text
                );
                assert!(
                    served.text.len() < reference.text.len(),
                    "case {case:?}: a turn the cap cut off says less than the whole \
                     completion, got {:?}",
                    served.text
                );
            } else {
                // A turn composed to fit says whole clauses, so what it served ends where
                // a sentence of the completion ends, and a cap the whole completion fits
                // inside serves the whole of it.
                assert!(
                    served.text.ends_with('.'),
                    "case {case:?}: a turn composed to fit the cap says whole sentences, \
                     got {:?}",
                    served.text
                );
                if cap >= whole {
                    assert_eq!(
                        served.text, reference.text,
                        "case {case:?}: a cap the whole completion fits inside says the \
                         whole completion, got {:?}",
                        served.text
                    );
                }
            }

            if cap >= floor {
                // Whatever the cap cut, a completion a client reads still opens with the
                // notice that no language model ran.
                assert!(
                    served.text.starts_with(state::EMULATED_COMPLETION_FLOOR),
                    "case {case:?}: a cap that admits it keeps the notice that no model \
                     ran, got {:?}",
                    served.text
                );
            }
        }
    }
}
