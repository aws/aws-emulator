// SPDX-License-Identifier: CC0-1.0

//! What `StartCommandExecution` does with the VALUE of a `D` command parameter.
//!
//! The rule under test: `CommandParameterValue$D` is a modelled `double` with no range
//! (`smithy_query(query="shape", shape="CommandParameterValue,DoubleParameterValue")`),
//! so every double a caller can spell is a value this operation has to carry — and the
//! JSON protocols spell a double as a numeric literal when it is finite and as one of
//! the strings `"NaN"`, `"Infinity"` and `"-Infinity"` when it is not, there being no
//! JSON literal for those three. The value therefore reaches the persisted job document
//! in that same spelling, so the device reading the document back is handed the double
//! the request carried, and two starts carrying two different doubles stay two
//! different requests — which is what makes the same `clientToken` with the other one
//! the member's documented 409 conflict rather than a replay.
//!
//! The tables span the value domain the rule generalises over: the sign and magnitude
//! of a finite double (zero, a fraction, a negative, the largest finite and the
//! smallest positive normal), an integral double sent as an integer literal, and each
//! of the three non-finite values. The reported case — a not-a-number silently lost —
//! is one row of it.
//!
//! Every request goes over the wire (restJson1 through the multi-service router), so
//! what is asserted is the HTTP behaviour a device agent and a fleet-control client
//! see.

use serde_json::{json, Value};

use crate::support::{error_code, Emulator, COMMAND_ARN};

/// The name every row's single parameter is carried under: one the map's key shape
/// admits, since what a NAME has to satisfy is a different rule
/// (`command_execution_parameter_names.rs`).
const PARAMETER_NAME: &str = "ratio";

/// One round-trip row: the JSON the request carries for `D`, and the JSON the stored
/// job document has to carry for it.
struct Row {
    case: &'static str,
    sent: Value,
    stored: Value,
}

/// The rows, spanning the double's own value domain.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "zero",
            sent: json!(0.0),
            stored: json!(0.0),
        },
        Row {
            case: "a fraction",
            sent: json!(0.5),
            stored: json!(0.5),
        },
        Row {
            case: "a negative fraction",
            sent: json!(-2.25),
            stored: json!(-2.25),
        },
        Row {
            // A double is a double however the wire spells it, so an integer literal
            // is read as one and stored as the double it names.
            case: "an integral double sent as an integer literal",
            sent: json!(3),
            stored: json!(3.0),
        },
        Row {
            case: "the largest finite double",
            sent: json!(f64::MAX),
            stored: json!(f64::MAX),
        },
        Row {
            case: "the most negative finite double",
            sent: json!(f64::MIN),
            stored: json!(f64::MIN),
        },
        Row {
            case: "the smallest positive normal double",
            sent: json!(f64::MIN_POSITIVE),
            stored: json!(f64::MIN_POSITIVE),
        },
        Row {
            case: "a not-a-number, in the string form the protocol carries it in",
            sent: json!("NaN"),
            stored: json!("NaN"),
        },
        Row {
            case: "a positive infinity",
            sent: json!("Infinity"),
            stored: json!("Infinity"),
        },
        Row {
            case: "a negative infinity",
            sent: json!("-Infinity"),
            stored: json!("-Infinity"),
        },
    ]
}

/// The job document of `execution_id`, read back the way the device reads it and parsed
/// as the JSON it is.
async fn stored_document(emulator: &Emulator, case: &str, thing: &str, execution_id: &str) -> Value {
    let (status, described) = emulator
        .describe(thing, execution_id, "?includeJobDocument=true")
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected to read the execution back, got {status} {described}"
    );
    described["execution"]["jobDocument"]
        .as_str()
        .map(|document| {
            serde_json::from_str(document)
                .unwrap_or_else(|why| panic!("case {case:?}: the job document must be JSON: {why}"))
        })
        .unwrap_or_else(|| panic!("case {case:?}: expected a job document, got {described}"))
}

/// RULE: every double the model admits for `D` is carried into the persisted job
/// document in the JSON spelling of its value — a numeric literal for a finite one and
/// the protocol's string for a non-finite one — so the device is handed the value the
/// request sent and never `null` in its place.
#[tokio::test]
async fn every_double_a_parameter_carries_reaches_the_job_document() {
    let emulator = Emulator::new();

    for (index, row) in rows().into_iter().enumerate() {
        let Row { case, sent, stored } = row;
        // One device per row, so a row's own queue holds exactly what its own start
        // created.
        let thing = format!("laser-double-{index}");
        let parameters = json!({ PARAMETER_NAME: { "D": sent } });

        let (status, body) = emulator
            .start_command_with_parameters(&thing, &parameters)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the start served, got {status} {body}"
        );
        let execution_id = body["executionId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?}: a served start mints an executionId, got {body}")
            })
            .to_string();

        let document = stored_document(&emulator, case, &thing, &execution_id).await;
        assert_eq!(
            document["parameters"],
            json!({ PARAMETER_NAME: { "D": stored } }),
            "case {case:?}: expected the double the request carried in the stored document, got \
             {document}"
        );
        assert!(
            !document["parameters"][PARAMETER_NAME]["D"].is_null(),
            "case {case:?}: the stored document must not drop the value, got {document}"
        );
    }
}

/// The whole sentence this plane refuses a remembered `clientToken` with. Spelled out
/// here from the error class rather than read back from the crate, so the suite pins the
/// text a fleet-control client reads; it is about the TOKEN's own lifetime and quotes
/// nothing of the request.
const TOKEN_CONFLICT: &str = "Client token was previously used and hasn't been expired yet.";

/// One idempotency row: the `D` value the call that commits the token carries, the one
/// the second call under the same token carries, and whether the two are the SAME
/// request (a replay) or two different ones (the token's conflict).
struct TokenRow {
    case: &'static str,
    committed: Value,
    retried: Value,
    replay: bool,
}

/// The rows, spanning which pair of doubles the two calls differ by — including the two
/// non-finite values the collapsed form made indistinguishable — and the replays that
/// bound the rule from the other side.
fn token_rows() -> Vec<TokenRow> {
    vec![
        TokenRow {
            case: "a not-a-number then a positive infinity",
            committed: json!("NaN"),
            retried: json!("Infinity"),
            replay: false,
        },
        TokenRow {
            case: "a positive infinity then a negative one",
            committed: json!("Infinity"),
            retried: json!("-Infinity"),
            replay: false,
        },
        TokenRow {
            case: "a negative infinity then a finite double",
            committed: json!("-Infinity"),
            retried: json!(0.0),
            replay: false,
        },
        TokenRow {
            case: "a finite double then a not-a-number",
            committed: json!(0.5),
            retried: json!("NaN"),
            replay: false,
        },
        TokenRow {
            case: "the same not-a-number twice",
            committed: json!("NaN"),
            retried: json!("NaN"),
            replay: true,
        },
        TokenRow {
            case: "the same negative infinity twice",
            committed: json!("-Infinity"),
            retried: json!("-Infinity"),
            replay: true,
        },
        TokenRow {
            case: "the same finite double twice",
            committed: json!(0.5),
            retried: json!(0.5),
            replay: true,
        },
    ]
}

/// RULE, the consequence for `clientToken`: the values a token covers include the
/// parameters' own, so two starts whose `D` values differ are two different requests —
/// the same token with the other one is the member's documented 409 `ConflictException`
/// naming the execution the token holds, and creates nothing — while the same token with
/// the same request completes with the execution the first call minted.
#[tokio::test]
async fn a_token_reused_for_a_different_double_is_the_tokens_conflict() {
    for (index, row) in token_rows().into_iter().enumerate() {
        let TokenRow {
            case,
            committed,
            retried,
            replay,
        } = row;
        let emulator = Emulator::new();
        let thing = format!("laser-token-{index}");
        let target_arn = format!("arn:aws:iot:us-east-1:111122223333:thing/{thing}");
        let token = format!("token-{index}");
        let start = |value: Value| {
            json!({
                "targetArn": target_arn.clone(),
                "commandArn": COMMAND_ARN,
                "clientToken": token.clone(),
                "parameters": { PARAMETER_NAME: { "D": value } },
            })
        };

        let first = emulator
            .answer("POST", "/command-executions", Some(start(committed)))
            .await;
        assert_eq!(
            first.status, 200,
            "case {case:?}: the first start must be served, got {} {}",
            first.status, first.body
        );
        let minted = first.body["executionId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: a served start mints an executionId, got {}",
                    first.body
                )
            })
            .to_string();

        let second = emulator
            .answer("POST", "/command-executions", Some(start(retried)))
            .await;
        let (status, body) = (second.status, second.body);
        if replay {
            assert_eq!(
                status, 200,
                "case {case:?}: the identical retry must complete, got {status} {body}"
            );
            assert_eq!(
                body["executionId"].as_str().unwrap_or_default(),
                minted,
                "case {case:?}: the retry must answer the first call's executionId, got {body}"
            );
        } else {
            assert_eq!(
                status, 409,
                "case {case:?}: expected 409 for a token reused with a different double, got \
                 {status} {body}"
            );
            assert_eq!(
                error_code(&body),
                "ConflictException",
                "case {case:?}: expected ConflictException, got {body}"
            );
            assert_eq!(
                body["message"].as_str().unwrap_or_default(),
                TOKEN_CONFLICT,
                "case {case:?}: expected the message {TOKEN_CONFLICT:?}, got {body}"
            );
            assert_eq!(
                body["resourceId"].as_str().unwrap_or_default(),
                minted,
                "case {case:?}: the conflict must name the execution the token holds, got {body}"
            );
        }

        // Either way the token committed exactly one execution: a replay creates no
        // second one, and a conflict creates none at all.
        let (status, queue) = emulator.pending(&thing).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected to be able to poll the queue, got {status} {queue}"
        );
        let queued: Vec<&Value> = queue["queuedJobs"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected a list of summaries, got {queue}"))
            .iter()
            .collect();
        assert_eq!(
            queued.len(),
            1,
            "case {case:?}: the token must have committed exactly one execution, got {queue}"
        );
        assert_eq!(
            queued[0]["jobId"].as_str().unwrap_or_default(),
            minted,
            "case {case:?}: the queued execution is the one the first call minted, got {queue}"
        );
    }
}
