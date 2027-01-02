// SPDX-License-Identifier: CC0-1.0

//! Changing the TEMPLATE a stack is deployed from, through `UpdateResource`.
//!
//! The rule every case here holds the service to: **`AWS::CloudFormation::Stack` reports the
//! template it was deployed from — the type's read handler answers that document
//! (`cloudformation:GetTemplate`), so it is part of the model a client round-trips — and a
//! patch may therefore change it in place: a `replace` of it is accepted and the update it
//! starts deploys the changed document through the owning service's own API. Only the template
//! BY REFERENCE and the stack policy are `writeOnlyProperties` of this type, which no read
//! reports and which only an `add` may name.**
//!
//! A `replace` refused as a write-only property tells the caller to resend the change as an
//! `add`, which is a remedy for a property the read reports nothing at — the wrong advice for
//! one it does report.
//!
//! The rows differ along what the rule generalises over: which property the patch names (the
//! template by value, the template by reference, the stack policy), and the operation it names
//! it with (`replace`, `remove`, `add`).

use serde_json::{json, Value};

use super::emulator::{code, message, progress, text, Emulator, STATUS_SUCCESS};

/// The type whose resources CloudFormation provisions through its own API.
const STACK: &str = "AWS::CloudFormation::Stack";

/// The properties of that type a read reports NOTHING at, which only an `add` may name.
///
/// Catalog source: the `writeOnlyProperties` of the `AWS::CloudFormation::Stack` resource
/// provider schema, minus the template by value, which the read does report.
const WRITE_ONLY: [&str; 2] = ["TemplateURL", "StackPolicyBody"];

/// How the refusal of a non-`add` naming a write-only property is worded.
fn write_only_refusal(pointer: &str) -> String {
    format!(
        "Invalid patch update: writeOnlyProperties [/{pointer}] can only be updated using 'add' \
         operation"
    )
}

/// A template whose only resource is one CloudFormation's own service owns, so the stack's
/// create and update complete without another service being reached.
fn template(description: &str) -> String {
    json!({
        "Description": description,
        "Resources": { "Handle": { "Type": "AWS::CloudFormation::WaitConditionHandle" } },
    })
    .to_string()
}

#[tokio::test]
async fn a_replace_of_the_template_is_applied_and_deploys_it() {
    let emulator = Emulator::with_cloudformation();
    let deployed = template("the template the create deployed");
    let accepted = emulator
        .create_ok(
            STACK,
            &json!({ "StackName": "cc-template-patch", "TemplateBody": &deployed }),
            None,
        )
        .await;
    let identifier = text(
        &emulator
            .terminal(&text(&accepted, "RequestToken"))
            .await,
        "Identifier",
    );

    // The read reports the document the stack was deployed from, which is what makes the patch
    // below a change in place rather than a write of something the model carries nothing at.
    // `TemplateBody` is an OBJECT in this type's schema, so what it reports is that document
    // rather than the text the template was submitted as.
    let reported = emulator.properties(STACK, &identifier).await;
    assert_eq!(
        reported.get("TemplateBody"),
        serde_json::from_str::<Value>(&deployed).ok().as_ref(),
        "expected the read to report the template the stack was deployed from, got {reported:?}"
    );

    let replacement = template("the template the patch deployed");
    let (status, body) = emulator
        .update(
            STACK,
            &identifier,
            &json!([{ "op": "replace", "path": "/TemplateBody", "value": &replacement }]),
            None,
        )
        .await;
    assert_eq!(
        status, 200,
        "expected the patch to be accepted, got {status} with body {body:?}"
    );
    let settled = emulator
        .terminal(&text(&progress(&body), "RequestToken"))
        .await;
    assert_eq!(
        text(&settled, "OperationStatus"),
        STATUS_SUCCESS,
        "expected the stack update to carry the patch out, got {settled:?}"
    );

    // The owning service holds the changed document: the update really deployed it.
    let template_of = emulator
        .cfn_ok("GetTemplate", &[("StackName", &identifier)])
        .await;
    assert!(
        template_of.contains("the template the patch deployed"),
        "expected CloudFormation to hold the template the patch deployed, got {template_of}"
    );
    let patched = emulator.properties(STACK, &identifier).await;
    assert_eq!(
        patched.get("TemplateBody"),
        serde_json::from_str::<Value>(&replacement).ok().as_ref(),
        "expected the read to report the template the patch deployed, got {patched:?}"
    );
}

#[tokio::test]
async fn the_properties_no_read_reports_still_admit_only_an_add() {
    // The control for the rule: the template BY REFERENCE and the stack policy are the
    // write-only properties of this type, so a patch naming one with anything but an `add` is
    // refused for naming it — which is what says the template by value is not one of them.
    let emulator = Emulator::with_cloudformation();
    let accepted = emulator
        .create_ok(
            STACK,
            &json!({
                "StackName": "cc-template-write-only",
                "TemplateBody": template("the write-only control"),
            }),
            None,
        )
        .await;
    let identifier = text(
        &emulator
            .terminal(&text(&accepted, "RequestToken"))
            .await,
        "Identifier",
    );

    for pointer in WRITE_ONLY {
        // (case, the patch)
        let rows: Vec<(String, Value)> = vec![
            (
                format!("replacing {pointer}"),
                json!([{ "op": "replace", "path": format!("/{pointer}"), "value": "x" }]),
            ),
            (
                format!("removing {pointer}"),
                json!([{ "op": "remove", "path": format!("/{pointer}") }]),
            ),
        ];
        for (case, patch) in rows {
            let (status, body) = emulator.update(STACK, &identifier, &patch, None).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status} with body {body:?}"
            );
            assert!(
                code(&body).contains("ValidationException"),
                "case {case:?}: expected ValidationException, got {:?}",
                code(&body)
            );
            let expected = write_only_refusal(pointer);
            assert_eq!(
                message(&body),
                expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                message(&body)
            );
        }
    }
}
