// SPDX-License-Identifier: CC0-1.0

//! WHICH IAM record an execution-role ARN that carries a PATH resolves to.
//!
//! RULE: IAM holds a role under a NAME and a PATH, and the ARN of such a role writes the path
//! between the entity type and the name (`:role<path><name>`), so an operation that STORES a
//! function's execution role resolves the ARN to the role this account's IAM holds under the
//! name that ARN carries after its last `/` — whatever path IAM holds that role at — and
//! refuses the write with `InvalidParameterValueException` (HTTP 400, `x-amzn-errortype`
//! naming the modelled shape, `message` carrying Lambda's fixed sentence for the class),
//! persisting nothing, when IAM answers that the role it HOLDS under that name withholds this
//! service's principal, and when it answers that this account holds no role under that name at
//! all — whatever path the ARN writes in front of the name.
//!
//! What this suite adds to its siblings: `execution_role_name_resolution.rs` builds every one
//! of its ARNs "at the account root", so a resolution that read the path and the name together
//! as one opaque label — and therefore found nothing for a role a client created under a path —
//! would still pass it. Every row here names a role under a path IAM really holds it at, which
//! is the shape a client's own execution role routinely has: the roles AWS's consoles create
//! for a function sit under `/service-role/`, and a client that files its roles by team or by
//! environment nests them further.
//!
//! The rows span what the rule generalises over: the DEPTH of the path (the account root, one
//! segment, two), the characters a segment carries, and what IAM answers about the name (a role
//! admitting this service's principal, a role withholding it, no role at all) — the path forms
//! being the ones `CreateRole$Path` publishes ("either a forward slash (/) by itself or a string
//! that must begin and end with forward slashes", `pathType`). The ARNs all satisfy the
//! model's own grammar for the member, whose resource admits the delimiter
//! (`smithy_query(query="shape", shape="RoleArn")`, pattern
//! `^arn:(aws[a-zA-Z-]*)?:iam::\d{12}:role/?[a-zA-Z_0-9+=,.@\-_/]+$`).
//!
//! IAM is mounted BESIDE Lambda on ONE engine, exactly as `core/router/src/lib.rs` mounts them,
//! and every role is created through IAM's own `CreateRole`, so what the resolution reads is the
//! record IAM persisted and not a copy this suite made.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::capacity_provider_operator_role::{given_role_under_path, router_with_iam, trust};
use crate::function_lifecycle::{
    create_function, json_call, package_bytes, zip_file, Answer, ACCOUNT,
};

/// The service principal a function's execution role has to admit, and another service's, which
/// grants this service no assume at all.
const LAMBDA_PRINCIPAL: &str = "lambda.amazonaws.com";
const OTHER_PRINCIPAL: &str = "ec2.amazonaws.com";

/// AWS's refusal of an execution role Lambda cannot assume: fixed text for this error class,
/// carrying nothing of the request or of the state.
const NOT_ASSUMABLE: &str = "The role defined for the function cannot be assumed by Lambda.";

/// The modelled error the refusal is answered as, and the status the model pins on it
/// (`smithy_query(query="shape", shape="InvalidParameterValueException")`).
const INVALID_PARAMETER: &str = "InvalidParameterValueException";
const REFUSAL_STATUS: u16 = 400;

/// The header restJson1 carries an error's shape name in.
const ERROR_TYPE_HEADER: &str = "x-amzn-errortype";

/// One row: the path IAM holds the role at and the ARN writes, what IAM holds under the row's
/// role name, and whether the write is served.
struct Row {
    case: &'static str,
    /// The published form of an IAM path: `/` for the account root, and `/<segments>/`
    /// otherwise.
    path: &'static str,
    /// The principal the role's stored trust policy admits, or `None` for a name this account's
    /// IAM holds no role under at all.
    admits: Option<&'static str>,
    served: bool,
}

/// The table: a held role at every path depth, a held role under a path that withholds this
/// service, and a name nothing is held under though the ARN writes a path in front of it.
const ROWS: &[Row] = &[
    Row {
        case: "a role at the account root",
        path: "/",
        admits: Some(LAMBDA_PRINCIPAL),
        served: true,
    },
    Row {
        case: "a role under the path a service-linked execution role is filed at",
        path: "/service-role/",
        admits: Some(LAMBDA_PRINCIPAL),
        served: true,
    },
    Row {
        case: "a role under a path of two segments",
        path: "/team/platform/",
        admits: Some(LAMBDA_PRINCIPAL),
        served: true,
    },
    Row {
        case: "a role under a path whose segment carries digits and hyphens",
        path: "/env-2/",
        admits: Some(LAMBDA_PRINCIPAL),
        served: true,
    },
    Row {
        case: "a role under a path whose trust policy admits another service",
        path: "/service-role/",
        admits: Some(OTHER_PRINCIPAL),
        served: false,
    },
    Row {
        case: "a name this account's IAM holds no role under, written under a path",
        path: "/service-role/",
        admits: None,
        served: false,
    },
];

/// The ARN a role of this account held at `path` under `name` carries: the path is written
/// between the entity type and the name, with the delimiters IAM reports it with.
fn role_arn(path: &str, name: &str) -> String {
    format!("arn:aws:iam::{ACCOUNT}:role{path}{name}")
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

/// RULE (above): a function whose execution role IAM holds under a PATH is created and runs as
/// the role the ARN names, while a path in front of a role withholding this service's principal,
/// and a path in front of a name IAM holds nothing under, are each refused with the modelled
/// envelope and leave no function behind.
#[tokio::test]
async fn create_function_resolves_an_execution_role_held_under_a_path() {
    let (router, _engine) = router_with_iam();

    for (index, row) in ROWS.iter().enumerate() {
        let role_name = format!("exec-path-role-{index}");
        let arn = role_arn(row.path, &role_name);
        if let Some(principal) = row.admits {
            let held = given_role_under_path(
                &router,
                row.case,
                row.path,
                &role_name,
                &trust("Allow", principal),
            )
            .await;
            // The record IAM persisted is at the ARN the row's request names, so the row asks
            // about a role that really is held at that path.
            assert_eq!(
                held, arn,
                "case {:?}: expected IAM to hold the role at {arn}, got {held}",
                row.case
            );
        }

        let name = format!("exec-path-function-{index}");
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
        // runs as the role the request named, path and all.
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
