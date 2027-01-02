// SPDX-License-Identifier: CC0-1.0

//! WHICH IAM record a write's execution role resolves to: the one held under the NAME the
//! ARN carries, and no other.
//!
//! RULE: an operation that STORES the execution role a function runs as resolves that role
//! against the role this account's IAM holds under the name the ARN carries, and no other: the
//! write is served only when the role held under THAT name carries a trust policy admitting
//! this service, and is otherwise refused with `InvalidParameterValueException` (HTTP 400,
//! `x-amzn-errortype` naming the modelled shape, `message` carrying Lambda's fixed sentence for
//! the class), persisting nothing. A name that is a NEAR MISS of a role the account does hold —
//! one character off, a strict prefix of it, that name with something appended or prepended —
//! is a different name, so the admitting document IAM holds says nothing about it and the write
//! is refused exactly as any other name this account's IAM holds no role under is.
//!
//! What this suite adds to its siblings: `execution_role_refusal_envelope.rs`,
//! `execution_role_provisioned_out_of_band.rs` and `create_function_precondition_order.rs`
//! drive names that share no stem with any role in the account's IAM, so a resolution that
//! answered "assumable" for any name merely RELATED to a held one — matched by prefix, by
//! substring, or by "this account holds some role" — would still pass them. Every near-miss
//! row here is built out of the name of a role created in IAM in the same test, on BOTH write
//! paths that store the member (`CreateFunction` and `UpdateFunctionConfiguration`), which is
//! what keeps a client's MISSPELLED execution role from inheriting another role's trust
//! document.
//!
//! IAM is mounted BESIDE Lambda on ONE engine, exactly as `core/router/src/lib.rs` mounts
//! them, and the held role is created through IAM's own `CreateRole`, so what the check reads
//! is the trust document IAM persisted and not a copy this suite made.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::capacity_provider_operator_role::{given_role, router_with_iam, trust};
use crate::function_lifecycle::{
    create_function, json_call, make_update_due, package_bytes, zip_file, Answer, ACCOUNT,
};

/// The service principal a function's execution role has to admit.
const LAMBDA_PRINCIPAL: &str = "lambda.amazonaws.com";

/// AWS's refusal of an execution role Lambda cannot assume: fixed text for this error class,
/// carrying nothing of the request or of the state.
const NOT_ASSUMABLE: &str = "The role defined for the function cannot be assumed by Lambda.";

/// The modelled error the refusal is answered as, and the status the model pins on it
/// (`smithy_query(query="shape", shape="InvalidParameterValueException")`).
const INVALID_PARAMETER: &str = "InvalidParameterValueException";
const REFUSAL_STATUS: u16 = 400;

/// The header restJson1 carries an error's shape name in.
const ERROR_TYPE_HEADER: &str = "x-amzn-errortype";

/// The name the role this account's IAM holds is created under, with a trust policy that
/// ADMITS this service. Every near-miss row below is built out of this name, so each of
/// them names a role one typo away from the only served one.
const HELD_NAME: &str = "exec-name-resolution-role";

/// One row: the role NAME a write carries, and whether IAM's answer about it lets the write
/// through.
struct Row {
    case: &'static str,
    role_name: String,
    served: bool,
}

/// The table: the held name, and the near misses of it a client reaches by mistyping it.
/// Every name here satisfies the model's `RoleArn` pattern
/// (`smithy_query(query="shape", shape="RoleArn")`), so the question each row asks is about
/// resolution and not about the member's grammar.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the name this account's IAM holds the admitting role under",
            role_name: HELD_NAME.to_string(),
            served: true,
        },
        Row {
            case: "the held name with its last character dropped",
            role_name: HELD_NAME[..HELD_NAME.len() - 1].to_string(),
            served: false,
        },
        Row {
            case: "the held name with one character changed",
            role_name: HELD_NAME.replacen("resolution", "resolutiun", 1),
            served: false,
        },
        Row {
            case: "a strict prefix of the held name",
            role_name: "exec-name".to_string(),
            served: false,
        },
        Row {
            case: "the held name with a suffix appended",
            role_name: format!("{HELD_NAME}-2"),
            served: false,
        },
        Row {
            case: "the held name with a segment prepended",
            role_name: format!("pipeline-{HELD_NAME}"),
            served: false,
        },
    ]
}

/// The ARN a row's name is carried as: a role of THIS account, at the account root.
fn role_arn(role_name: &str) -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/{role_name}")
}

/// The create request a row makes: a package that resolves, so the ROLE is the only
/// precondition in question.
fn create_body(name: &str, role: &str) -> Value {
    json!({
        "FunctionName": name,
        "Role": role,
        "Runtime": "python3.12",
        "Handler": "index.handler",
        "Code": { "ZipFile": zip_file(&package_bytes(64)) },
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

/// The refusal AWS words for a role this service cannot assume: the status, the error code the
/// protocol carries in its own header, and the fixed sentence.
fn assert_not_assumable(case: &str, answer: &Answer) {
    let body = String::from_utf8_lossy(&answer.body).to_string();
    assert_eq!(
        answer.status, REFUSAL_STATUS,
        "case {case:?}: expected HTTP {REFUSAL_STATUS}, got {} {body}",
        answer.status
    );
    let errortype = answer.header(ERROR_TYPE_HEADER);
    assert_eq!(
        errortype.as_deref(),
        Some(INVALID_PARAMETER),
        "case {case:?}: expected the {ERROR_TYPE_HEADER} header to name {INVALID_PARAMETER:?}, \
         got {errortype:?}: {body}"
    );
    let message = answer.string("message");
    assert_eq!(
        message.as_deref(),
        Some(NOT_ASSUMABLE),
        "case {case:?}: expected {NOT_ASSUMABLE:?}, got {message:?}"
    );
}

/// RULE (above), on the create path: the name IAM holds the admitting role under is the only
/// one served, and every near miss of it resolves to no record at all and is refused with the
/// modelled envelope and no function behind it.
#[tokio::test]
async fn create_function_resolves_the_role_held_under_the_name_the_arn_carries() {
    let (router, _engine) = router_with_iam();
    let held = given_role(
        &router,
        "the role this account's IAM holds",
        HELD_NAME,
        &trust("Allow", LAMBDA_PRINCIPAL),
    )
    .await;
    assert_eq!(
        held,
        role_arn(HELD_NAME),
        "the held role must be at the ARN this suite's rows are built from, got {held}"
    );

    for (index, row) in rows().iter().enumerate() {
        let name = format!("exec-name-resolution-create-{index}");
        let arn = role_arn(&row.role_name);
        let answer = create_function(&router, &create_body(&name, &arn)).await;
        if row.served {
            assert_eq!(
                answer.status,
                201,
                "case {:?}: expected the function to be created, got {} {}",
                row.case,
                answer.status,
                String::from_utf8_lossy(&answer.body)
            );
        } else {
            assert_not_assumable(row.case, &answer);
        }

        // The answer and the store agree: a refused create persisted nothing, and a served one
        // runs as the role the request named.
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
                Some(arn.as_str()),
                "case {:?}: expected the stored role to be {arn}, got {stored:?}",
                row.case
            );
        }
    }
}

/// RULE (above), on the other write path: `UpdateFunctionConfiguration` resolves the name the
/// same way, and a refused update leaves the role the function already ran as in place.
#[tokio::test]
async fn update_function_configuration_resolves_the_role_held_under_the_name_the_arn_carries() {
    let (router, engine) = router_with_iam();
    given_role(
        &router,
        "the role this account's IAM holds",
        HELD_NAME,
        &trust("Allow", LAMBDA_PRINCIPAL),
    )
    .await;

    // The function starts under a role IAM holds whose trust policy ADMITS this service, so
    // each row's update is judged on the name it names and nothing else.
    let base = given_role(
        &router,
        "the function's first role",
        "exec-name-resolution-base",
        &trust("Allow", LAMBDA_PRINCIPAL),
    )
    .await;
    let name = "exec-name-resolution-update";
    let created = create_function(&router, &create_body(name, &base)).await;
    assert_eq!(
        created.status,
        201,
        "case \"the function's first role\": expected the function to be created, got {} {}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    let mut current = base;

    for row in &rows() {
        // "During this time, you can't invoke or modify the function": the clock-owed
        // transitions are brought forward rather than waited out.
        make_update_due(&engine);
        let arn = role_arn(&row.role_name);
        let answer = json_call(
            &router,
            "PUT",
            &format!("/2015-03-31/functions/{name}/configuration"),
            &json!({ "Role": arn }),
        )
        .await;
        if row.served {
            assert_eq!(
                answer.status,
                200,
                "case {:?}: expected the role to be stored, got {} {}",
                row.case,
                answer.status,
                String::from_utf8_lossy(&answer.body)
            );
            current = arn.clone();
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
