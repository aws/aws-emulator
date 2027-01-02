// SPDX-License-Identifier: CC0-1.0

//! An execution role NO RECORD OF THIS ACCOUNT ANSWERS FOR: a role no client created in this
//! emulator's IAM, named on a write that stores the role a function runs as.
//!
//! RULE: an operation that STORES the execution role a function runs as resolves that role
//! against the IAM records of the account the ARN names and refuses the write with
//! `InvalidParameterValueException` (HTTP 400), persisting nothing, exactly when IAM ANSWERED
//! that the role cannot be assumed: this account's IAM holds no role under the name the ARN
//! carries, or it holds one whose trust policy does not let `lambda.amazonaws.com` perform
//! `sts:AssumeRole` on it. A function RUNS AS that role and this service ASSUMES it to run the
//! function, so in both answers there is no session of the role to run anything under. Every
//! answer that is NOT IAM's establishes nothing about the role and refuses nothing: a role of
//! ANOTHER account, whose IAM this emulator is not the one to ask, and an emulator with no IAM
//! mounted at all.
//!
//! Why that matters beyond the create: the refusal is what a client whose role is still being
//! provisioned is told to wait for, rather than being sent to fix its deployment package — the
//! path an ACCEPTED create opens is driven end to end by
//! `execution_role_out_of_band_invoke_path.rs`. The last test here is that complement: a
//! function created under a role IAM does hold serves that same path (`Invoke`
//! synchronously, an `Event` invoke, `InvokeAsync`, and `DeleteFunction`).
//!
//! The rows differ along what the rule generalises over: where the role sits in IAM's
//! namespace (the account root, a one-segment path, a nested path), which characters its name
//! holds, which partition the ARN names, whose account it names, and, on the other side of the
//! rule, a held role that admits this service and a held role that withholds it. Each table is
//! driven on BOTH write paths that store the member: `CreateFunction` and
//! `UpdateFunctionConfiguration`.
//!
//! IAM is mounted BESIDE Lambda on ONE engine, exactly as `core/router/src/lib.rs` mounts
//! them, and every held role is created through IAM's own `CreateRole`, so what the check
//! reads is the trust document IAM persisted and not a copy this suite made.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::capacity_provider_operator_role::{given_role, router_with_iam, trust};
use crate::function_lifecycle::{
    create_function, json_call, make_activation_due, make_update_due, package_bytes, send,
    zip_file, Answer, ACCOUNT,
};
use crate::synchronous_invoke_run::package;

/// The service principal a function's execution role has to admit.
const LAMBDA_PRINCIPAL: &str = "lambda.amazonaws.com";

/// A principal that is not this service, so a role trusting only it withholds the assume.
const OTHER_PRINCIPAL: &str = "ec2.amazonaws.com";

/// AWS's refusal of an execution role Lambda cannot assume: fixed text for this error class.
const NOT_ASSUMABLE: &str = "The role defined for the function cannot be assumed by Lambda.";

/// The modelled error a refused role is answered as, and the status the model pins on it.
const INVALID_PARAMETER: &str = "InvalidParameterValueException";
const REFUSAL_STATUS: u16 = 400;

/// The header `Invoke$InvocationType` is bound to
/// (`smithy_query(query="operation", operation="Invoke")`).
const INVOCATION_TYPE_HEADER: &str = "x-amz-invocation-type";

/// The runtime and handler every package below is created with.
const RUNTIME: &str = "python3.12";
const HANDLER: &str = "lambda_function.lambda_handler";

/// One row: what IAM holds about the role a write names, the ARN the write carries, and
/// whether that answer lets the write through.
struct Row {
    case: &'static str,
    role_arn: String,
    served: bool,
}

/// The table, with the two held rows created through IAM's own `CreateRole` on the engine
/// Lambda reads.
async fn rows(router: &MultiServiceRouter, prefix: &str) -> Vec<Row> {
    let held_admitting = given_role(
        router,
        "a held role admitting this service",
        &format!("{prefix}-admitting"),
        &trust("Allow", LAMBDA_PRINCIPAL),
    )
    .await;
    let held_withholding = given_role(
        router,
        "a held role withholding this service",
        &format!("{prefix}-withholding"),
        &trust("Allow", OTHER_PRINCIPAL),
    )
    .await;

    vec![
        Row {
            case: "a role this account's IAM holds nothing under at the account root",
            role_arn: format!("arn:aws:iam::{ACCOUNT}:role/{prefix}-out-of-band"),
            served: false,
        },
        Row {
            case: "a role this account's IAM holds nothing under, under a path",
            role_arn: format!("arn:aws:iam::{ACCOUNT}:role/service-role/{prefix}-out-of-band"),
            served: false,
        },
        Row {
            case: "a role this account's IAM holds nothing under, under a nested path",
            role_arn: format!("arn:aws:iam::{ACCOUNT}:role/team/platform/{prefix}-out-of-band"),
            served: false,
        },
        Row {
            // Every character class the model's `RoleArn` pattern admits in a role name
            // (`smithy_query(query="shape", shape="RoleArn")`), under a name nothing holds.
            case: "an unheld role name holding every admitted character class",
            role_arn: format!("arn:aws:iam::{ACCOUNT}:role/a_b-1+2=3,4.5@6"),
            served: false,
        },
        Row {
            // IAM is partition-global and this emulator holds the records of one account, so
            // the partition field changes nothing about which record the name resolves to.
            case: "an unheld role of this account in another partition",
            role_arn: format!("arn:aws-us-gov:iam::{ACCOUNT}:role/{prefix}-out-of-band"),
            served: false,
        },
        Row {
            case: "another account's role, which this emulator's IAM is not the one to ask about",
            role_arn: "arn:aws:iam::123456789012:role/remote-exec".to_string(),
            served: true,
        },
        Row {
            case: "a held role whose trust policy admits this service",
            role_arn: held_admitting,
            served: true,
        },
        Row {
            case: "a held role whose trust policy withholds this service",
            role_arn: held_withholding,
            served: false,
        },
    ]
}

/// The create body a row makes: a package that resolves, so the ROLE is the only precondition
/// in question.
fn create_body(name: &str, role_arn: &str) -> Value {
    json!({
        "FunctionName": name,
        "Role": role_arn,
        "Runtime": RUNTIME,
        "Handler": "index.handler",
        "Code": { "ZipFile": zip_file(&package_bytes(96)) },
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

/// Assert that `answer` is the modelled refusal of a role this service cannot assume.
fn assert_not_assumable(case: &str, answer: &Answer) {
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
}

/// Assert that `answer` carries no body members at all: an accepted asynchronous invocation
/// answers the acceptance and nothing of the run, so the body is empty or the serialization of
/// an output with no member bound to it.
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

/// RULE (above), on the create path: a role IAM answers cannot be assumed — a name this
/// account's IAM holds no record under, whatever path or characters it carries, and a held role
/// whose trust policy withholds this service — is refused with nothing persisted, while a held
/// role that admits this service, and another account's role, which this emulator's IAM is not
/// the one to answer about, are stored as supplied.
#[tokio::test]
async fn create_function_resolves_a_role_provisioned_out_of_band() {
    let (router, _engine) = router_with_iam();

    for (index, row) in rows(&router, "out-of-band-create").await.iter().enumerate() {
        let name = format!("out-of-band-create-{index}");
        let answer = create_function(&router, &create_body(&name, &row.role_arn)).await;
        if row.served {
            assert_eq!(
                answer.status,
                201,
                "case {:?}: expected 201 from CreateFunction, got {} {}",
                row.case,
                answer.status,
                String::from_utf8_lossy(&answer.body)
            );
        } else {
            assert_not_assumable(row.case, &answer);
        }

        // The answer and the store agree: a served create runs as the role the request named,
        // and a refused one persisted nothing.
        let read = read_configuration(&router, &name).await;
        let expected_status = if row.served { 200 } else { 404 };
        assert_eq!(
            read.status,
            expected_status,
            "case {:?}: expected HTTP {expected_status} reading the function back, got {} {}",
            row.case,
            read.status,
            String::from_utf8_lossy(&read.body)
        );
        if row.served {
            let stored = read.string("Role");
            assert_eq!(
                stored.as_deref(),
                Some(row.role_arn.as_str()),
                "case {:?}: expected the stored role to be {}, got {stored:?}",
                row.case,
                row.role_arn
            );
        }
    }
}

/// RULE (above), on the other write path: `UpdateFunctionConfiguration` answers the same way
/// for the same answers, and a refused update leaves the role the function already ran as in
/// place.
#[tokio::test]
async fn update_function_configuration_resolves_a_role_provisioned_out_of_band() {
    let (router, engine) = router_with_iam();
    let rows = rows(&router, "out-of-band-update").await;

    // The function starts under a role this account's IAM holds and whose trust policy admits
    // this service, so each row's update is judged on the role it names and nothing else.
    let base = given_role(
        &router,
        "the function's first role",
        "out-of-band-update-base",
        &trust("Allow", LAMBDA_PRINCIPAL),
    )
    .await;
    let name = "out-of-band-update";
    let created = create_function(&router, &create_body(name, &base)).await;
    assert_eq!(
        created.status,
        201,
        "case \"the function's first role\": expected the function to be created, got {} {}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );

    let mut current = base;
    for row in &rows {
        // "During this time, you can't invoke or modify the function": the clock-owed
        // transitions are brought forward rather than waited out.
        make_update_due(&engine);
        let answer = json_call(
            &router,
            "PUT",
            &format!("/2015-03-31/functions/{name}/configuration"),
            &json!({ "Role": row.role_arn }),
        )
        .await;
        if row.served {
            assert_eq!(
                answer.status,
                200,
                "case {:?}: expected 200 from the update, got {} {}",
                row.case,
                answer.status,
                String::from_utf8_lossy(&answer.body)
            );
            current = row.role_arn.clone();
        } else {
            assert_not_assumable(row.case, &answer);
        }

        make_update_due(&engine);
        let read = read_configuration(&router, name).await;
        assert_eq!(
            read.status,
            200,
            "case {:?}: expected the configuration to read back, got {} {}",
            row.case,
            read.status,
            String::from_utf8_lossy(&read.body)
        );
        let stored = read.string("Role");
        assert_eq!(
            stored.as_deref(),
            Some(current.as_str()),
            "case {:?}: expected the stored role to be {current}, got {stored:?}",
            row.case
        );
    }
}

/// RULE (the consequence the refusal exists for): once the role resolves, the create it admits
/// serves the whole path that depends on it. One function, created under a role this account's
/// IAM holds whose trust policy admits this service, is invoked synchronously (200 with the
/// handler's own document), asynchronously (202 carrying no payload member), through the legacy
/// `InvokeAsync` route (202, likewise), and then deleted (204, likewise), after which it reads
/// back as absent.
#[tokio::test]
async fn a_function_created_under_a_resolvable_role_serves_its_whole_path() {
    let (router, engine) = router_with_iam();
    let role = given_role(
        &router,
        "the function's role",
        "out-of-band-path",
        &trust("Allow", LAMBDA_PRINCIPAL),
    )
    .await;
    let name = "out-of-band-path";
    let source = "def lambda_handler(event, context):\n    \
                  return {'statusCode': 200, 'body': event.get('say', 'hello')}\n";

    let created = create_function(
        &router,
        &json!({
            "FunctionName": name,
            "Role": role,
            "Runtime": RUNTIME,
            "Handler": HANDLER,
            "Timeout": 5,
            "Code": { "ZipFile": zip_file(&package(source)) },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "case \"the create\": expected 201 from CreateFunction, got {} {}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    // "When you create a function, Lambda provisions an instance of the function": the
    // clock-owed `Pending` -> `Active` move is brought forward rather than waited out.
    make_activation_due(&engine);

    let invocations = format!("/2015-03-31/functions/{name}/invocations");

    // Synchronous: the answer is what the run produced.
    let synchronous = send(
        &router,
        "POST",
        &invocations,
        "application/json",
        serde_json::to_vec(&json!({ "say": "hello" })).expect("the event serializes"),
        &[(
            INVOCATION_TYPE_HEADER,
            "RequestResponse".to_string(),
        )],
    )
    .await;
    assert_eq!(
        synchronous.status,
        200,
        "case \"a synchronous invoke\": expected 200, got {} {}",
        synchronous.status,
        String::from_utf8_lossy(&synchronous.body)
    );
    let answered: Value = serde_json::from_slice(&synchronous.body).unwrap_or_else(|error| {
        panic!(
            "case \"a synchronous invoke\": expected a JSON payload ({error}), got {}",
            String::from_utf8_lossy(&synchronous.body)
        )
    });
    assert_eq!(
        answered,
        json!({ "statusCode": 200, "body": "hello" }),
        "case \"a synchronous invoke\": expected the handler's own document, got {answered}"
    );

    // Asynchronous: accepted, with no payload at all.
    let event = send(
        &router,
        "POST",
        &invocations,
        "application/json",
        serde_json::to_vec(&json!({ "say": "queued" })).expect("the event serializes"),
        &[(INVOCATION_TYPE_HEADER, "Event".to_string())],
    )
    .await;
    assert_eq!(
        event.status,
        202,
        "case \"an Event invoke\": expected 202, got {} {}",
        event.status,
        String::from_utf8_lossy(&event.body)
    );
    assert_no_body_members("an Event invoke", &event);

    // The legacy invoke-async route: accepted, with no body.
    let invoke_async = send(
        &router,
        "POST",
        &format!("/2014-11-13/functions/{name}/invoke-async"),
        "application/json",
        serde_json::to_vec(&json!({ "say": "legacy" })).expect("the event serializes"),
        &[],
    )
    .await;
    assert_eq!(
        invoke_async.status,
        202,
        "case \"InvokeAsync\": expected 202, got {} {}",
        invoke_async.status,
        String::from_utf8_lossy(&invoke_async.body)
    );
    assert_no_body_members("InvokeAsync", &invoke_async);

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
        "case \"the delete\": expected 204, got {} {}",
        deleted.status,
        String::from_utf8_lossy(&deleted.body)
    );
    assert_no_body_members("the delete", &deleted);
    let gone = read_configuration(&router, name).await;
    assert_eq!(
        gone.status,
        404,
        "case \"the delete\": expected the function to read back as absent, got {} {}",
        gone.status,
        String::from_utf8_lossy(&gone.body)
    );
}
