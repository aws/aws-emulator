// SPDX-License-Identifier: CC0-1.0

//! The WHOLE PATH a create opens once the execution role it names RESOLVES, beside a mounted
//! IAM that answers about it.
//!
//! RULE: an operation that STORES the execution role a function runs as resolves that role
//! against this account's IAM records and serves the write when IAM answers that the role can
//! be assumed — it holds a role under the name the ARN carries whose trust policy lets
//! `lambda.amazonaws.com` perform `sts:AssumeRole` on it — or when no answer about the role can
//! be had at all, which is what a role of ANOTHER account is. Such a create is served, and
//! every operation that then addresses the function it created — a synchronous `Invoke` (200
//! carrying the handler's own payload), an `Event` `Invoke` (202 with no payload member), the
//! legacy `InvokeAsync` (202, likewise) and `DeleteFunction` (204, likewise) — is served too,
//! after which the function reads back as absent.
//!
//! What this suite adds to its siblings: `execution_role_provisioned_out_of_band.rs` and
//! `execution_role_refusal_envelope.rs` pin the answer of the WRITE paths over their tables;
//! this one drives the create-then-invoke-then-delete sequence a client actually makes, so a
//! resolution that served the create while some later step still resolved the function against
//! IAM would fail here and pass there.
//!
//! The rows differ along what the rule generalises over — the form of the ARN the create names
//! for a role the resolution can answer for: at the account root, under a one-segment path,
//! under a nested path, over every character class a role name admits, in another partition
//! (IAM being partition-global, so the field changes no record), and of ANOTHER account, the
//! one case no answer can be had about. The negative controls are the two answers that ARE
//! refusals: a role this account's IAM HOLDS whose trust policy names another service, and a
//! name this account's IAM holds no role under — each must refuse the create and leave nothing
//! behind.
//!
//! IAM is mounted BESIDE Lambda on ONE engine, exactly as `core/router/src/lib.rs` mounts them,
//! and every held role is created through IAM's own `CreateRole`, so every row's role is
//! resolved against the records IAM itself holds.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::capacity_provider_operator_role::{
    given_role, given_role_under_path, router_with_iam, trust, ACCOUNT_ROOT_PATH,
};
use crate::function_lifecycle::{
    create_function, json_call, make_activation_due, send, zip_file, Answer, ACCOUNT,
};
use crate::synchronous_invoke_run::package;

/// The service principal a function's execution role has to admit for this service to assume
/// it.
const LAMBDA_PRINCIPAL: &str = "lambda.amazonaws.com";

/// A principal that is not this service, so the role the control row names withholds the
/// assume this service makes.
const OTHER_PRINCIPAL: &str = "ec2.amazonaws.com";

/// AWS's refusal of an execution role Lambda cannot assume: fixed text for this error class.
const NOT_ASSUMABLE: &str = "The role defined for the function cannot be assumed by Lambda.";

/// The modelled error that refusal is answered as, and the status the model pins on it.
const INVALID_PARAMETER: &str = "InvalidParameterValueException";
const REFUSAL_STATUS: u16 = 400;

/// The header `Invoke$InvocationType` is bound to
/// (`smithy_query(query="operation", operation="Invoke")`).
const INVOCATION_TYPE_HEADER: &str = "x-amz-invocation-type";

/// The runtime and handler every row's package is created with.
const RUNTIME: &str = "python3.12";
const HANDLER: &str = "lambda_function.lambda_handler";

/// The handler every row runs: it answers the event's own `say` value, so the payload a
/// synchronous invoke reports is this row's input rather than a constant.
const SOURCE: &str = "def lambda_handler(event, context):\n    \
                      return {'statusCode': 200, 'body': event['say']}\n";

/// One row: where IAM holds the role this row's create names, if anywhere, the ARN the create
/// carries, and what the row says.
struct Row {
    case: &'static str,
    /// The path and the name IAM is asked to hold the role under, or `None` for a row whose
    /// ARN names a role of another account, which no record of this account answers for.
    held_at: Option<(&'static str, &'static str)>,
    /// The ARN the create names, which for the partition row is not the ARN IAM minted.
    role_arn: String,
    /// What this row's invocations send, which is what the handler must answer back.
    say: &'static str,
}

/// The table: the forms of an ARN a create names for a role the resolution can answer for.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a role of this account held at the account root",
            held_at: Some((ACCOUNT_ROOT_PATH, "invoke-path-root")),
            role_arn: format!("arn:aws:iam::{ACCOUNT}:role/invoke-path-root"),
            say: "root",
        },
        Row {
            case: "a role held under the path a console-created execution role is filed at",
            held_at: Some(("/service-role/", "invoke-path-service-role")),
            role_arn: format!("arn:aws:iam::{ACCOUNT}:role/service-role/invoke-path-service-role"),
            say: "service-role",
        },
        Row {
            case: "a role held under a nested path",
            held_at: Some(("/team/platform/", "invoke-path-nested")),
            role_arn: format!("arn:aws:iam::{ACCOUNT}:role/team/platform/invoke-path-nested"),
            say: "nested",
        },
        Row {
            // Every character class the model's `RoleArn` pattern admits in a role name
            // (`smithy_query(query="shape", shape="RoleArn")`), which is also every class IAM
            // admits in one.
            case: "a role name holding every admitted character class",
            held_at: Some((ACCOUNT_ROOT_PATH, "a_b-1+2=3,4.5@6")),
            role_arn: format!("arn:aws:iam::{ACCOUNT}:role/a_b-1+2=3,4.5@6"),
            say: "punctuated",
        },
        Row {
            // IAM is partition-global and this emulator holds one account's records, so the
            // partition field names no other store: the name resolves to the same held role.
            case: "a role of this account named in another partition",
            held_at: Some((ACCOUNT_ROOT_PATH, "invoke-path-partition")),
            role_arn: format!("arn:aws-us-gov:iam::{ACCOUNT}:role/invoke-path-partition"),
            say: "partition",
        },
        Row {
            case: "another account's role, which this emulator's IAM is not the one to ask about",
            held_at: None,
            role_arn: "arn:aws:iam::123456789012:role/remote-exec".to_string(),
            say: "cross-account",
        },
    ]
}

/// The create body a row makes: a package whose handler runs, so each invocation below answers
/// what the run produced.
fn create_body(name: &str, role_arn: &str) -> Value {
    json!({
        "FunctionName": name,
        "Role": role_arn,
        "Runtime": RUNTIME,
        "Handler": HANDLER,
        "Timeout": 5,
        "Code": { "ZipFile": zip_file(&package(SOURCE)) },
    })
}

/// `GetFunctionConfiguration` on `name`.
async fn read_configuration(router: &MultiServiceRouter, name: &str) -> Answer {
    json_call(
        router,
        "GET",
        &format!("/2015-03-31/functions/{name}/configuration"),
        &Value::Null,
    )
    .await
}

/// One invocation of `name`, carrying `event`, under the invocation type `headers` state.
async fn invoke(
    router: &MultiServiceRouter,
    name: &str,
    event: &Value,
    headers: &[(&str, String)],
) -> Answer {
    send(
        router,
        "POST",
        &format!("/2015-03-31/functions/{name}/invocations"),
        "application/json",
        serde_json::to_vec(event).expect("the event serializes"),
        headers,
    )
    .await
}

/// Assert that `answer` carries no body member at all: an accepted asynchronous invocation
/// answers the acceptance and nothing of the run.
fn assert_no_body_members(case: &str, answer: &Answer) {
    let text = String::from_utf8_lossy(&answer.body).to_string();
    let members = if answer.body.is_empty() {
        0
    } else {
        serde_json::from_slice::<Value>(&answer.body)
            .ok()
            .and_then(|document| document.as_object().map(serde_json::Map::len))
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected an empty payload, got {text}");
            })
    };
    assert_eq!(
        members, 0,
        "case {case:?}: expected a payload carrying no members, got {text}"
    );
}

/// Assert that `answer` is the modelled refusal of a role this service cannot assume, and that
/// the create left no function behind.
async fn assert_refused_and_nothing_created(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    answer: &Answer,
) {
    let body = String::from_utf8_lossy(&answer.body).to_string();
    assert_eq!(
        answer.status, REFUSAL_STATUS,
        "case {case:?}: expected HTTP {REFUSAL_STATUS}, got {} {body}",
        answer.status
    );
    let code = answer.error_code();
    assert_eq!(
        code, INVALID_PARAMETER,
        "case {case:?}: expected the error code {INVALID_PARAMETER:?}, got {code:?}: {body}"
    );
    let message = answer.string("message").or_else(|| answer.string("Message"));
    assert_eq!(
        message.as_deref(),
        Some(NOT_ASSUMABLE),
        "case {case:?}: expected {NOT_ASSUMABLE:?}, got {message:?}"
    );

    let gone = read_configuration(router, name).await;
    assert_eq!(
        gone.status,
        404,
        "case {case:?}: a refused create must leave no function behind, got {} {}",
        gone.status,
        String::from_utf8_lossy(&gone.body)
    );

    // And nothing to invoke: the function the refused create would have made is not there.
    let invoked = invoke(
        router,
        name,
        &json!({ "say": "withheld" }),
        &[(INVOCATION_TYPE_HEADER, "RequestResponse".to_string())],
    )
    .await;
    assert_eq!(
        invoked.status,
        404,
        "case {case:?}: expected the invoke of a function that was never created to be refused, \
         got {} {}",
        invoked.status,
        String::from_utf8_lossy(&invoked.body)
    );
}

/// RULE (above): every row's create is served, and the function it created serves the
/// synchronous invoke, both asynchronous entry points and the teardown delete, after which it
/// is gone.
#[tokio::test]
async fn a_function_created_under_a_resolved_role_serves_its_whole_path() {
    let (router, engine) = router_with_iam();

    for (index, row) in rows().iter().enumerate() {
        if let Some((path, role_name)) = row.held_at {
            given_role_under_path(
                &router,
                row.case,
                path,
                role_name,
                &trust("Allow", LAMBDA_PRINCIPAL),
            )
            .await;
        }

        let name = format!("invoke-path-resolved-{index}");
        let created = create_function(&router, &create_body(&name, &row.role_arn)).await;
        assert_eq!(
            created.status,
            201,
            "case {:?}: expected 201 from CreateFunction, got {} {}",
            row.case,
            created.status,
            String::from_utf8_lossy(&created.body)
        );
        let stored = created.string("Role");
        assert_eq!(
            stored.as_deref(),
            Some(row.role_arn.as_str()),
            "case {:?}: expected the function to run as the role the request named, got \
             {stored:?}",
            row.case
        );

        // "When you create a function, Lambda provisions an instance of the function": the
        // clock-owed `Pending` -> `Active` move is brought forward rather than waited out.
        make_activation_due(&engine);

        // Synchronous: the answer is what the run produced for THIS row's event.
        let event = json!({ "say": row.say });
        let synchronous = invoke(
            &router,
            &name,
            &event,
            &[(INVOCATION_TYPE_HEADER, "RequestResponse".to_string())],
        )
        .await;
        assert_eq!(
            synchronous.status,
            200,
            "case {:?}: expected 200 from a synchronous Invoke, got {} {}",
            row.case,
            synchronous.status,
            String::from_utf8_lossy(&synchronous.body)
        );
        let answered: Value = serde_json::from_slice(&synchronous.body).unwrap_or_else(|error| {
            panic!(
                "case {:?}: expected a JSON payload ({error}), got {}",
                row.case,
                String::from_utf8_lossy(&synchronous.body)
            )
        });
        assert_eq!(
            answered,
            json!({ "statusCode": 200, "body": row.say }),
            "case {:?}: expected the handler's own document, got {answered}",
            row.case
        );

        // Asynchronous: accepted, with no payload at all.
        let queued = invoke(
            &router,
            &name,
            &event,
            &[(INVOCATION_TYPE_HEADER, "Event".to_string())],
        )
        .await;
        assert_eq!(
            queued.status,
            202,
            "case {:?}: expected 202 from an Event Invoke, got {} {}",
            row.case,
            queued.status,
            String::from_utf8_lossy(&queued.body)
        );
        assert_no_body_members(row.case, &queued);

        // The legacy invoke-async route: accepted, likewise.
        let legacy = send(
            &router,
            "POST",
            &format!("/2014-11-13/functions/{name}/invoke-async"),
            "application/json",
            serde_json::to_vec(&event).expect("the event serializes"),
            &[],
        )
        .await;
        assert_eq!(
            legacy.status,
            202,
            "case {:?}: expected 202 from InvokeAsync, got {} {}",
            row.case,
            legacy.status,
            String::from_utf8_lossy(&legacy.body)
        );
        assert_no_body_members(row.case, &legacy);

        // Teardown: the delete of an existing function answers no content, and the function is
        // then absent.
        let deleted = json_call(
            &router,
            "DELETE",
            &format!("/2015-03-31/functions/{name}"),
            &Value::Null,
        )
        .await;
        assert_eq!(
            deleted.status,
            204,
            "case {:?}: expected 204 from DeleteFunction, got {} {}",
            row.case,
            deleted.status,
            String::from_utf8_lossy(&deleted.body)
        );
        assert_no_body_members(row.case, &deleted);
        let gone = read_configuration(&router, &name).await;
        assert_eq!(
            gone.status,
            404,
            "case {:?}: expected the deleted function to read back as absent, got {} {}",
            row.case,
            gone.status,
            String::from_utf8_lossy(&gone.body)
        );
    }
}

/// RULE (the negative controls): each answer that IS a refusal still refuses the very same
/// create — a role this account's IAM HOLDS whose trust policy names another service, and a
/// name this account's IAM holds no role under — and leaves no function to invoke or delete.
#[tokio::test]
async fn an_unassumable_role_refuses_the_same_create() {
    let (router, _engine) = router_with_iam();
    let withholding = given_role(
        &router,
        "a held role whose trust policy names another service",
        "invoke-path-withholding",
        &trust("Allow", OTHER_PRINCIPAL),
    )
    .await;

    // (case, the role the create names, the function it would have created)
    let rows = [
        (
            "a held role withholding this service",
            withholding,
            "invoke-path-withheld",
        ),
        (
            "a name this account's IAM holds no role under",
            format!("arn:aws:iam::{ACCOUNT}:role/invoke-path-never-created"),
            "invoke-path-absent",
        ),
    ];

    for (case, role_arn, name) in rows {
        let refused = create_function(&router, &create_body(name, &role_arn)).await;
        assert_refused_and_nothing_created(&router, case, name, &refused).await;
    }
}
