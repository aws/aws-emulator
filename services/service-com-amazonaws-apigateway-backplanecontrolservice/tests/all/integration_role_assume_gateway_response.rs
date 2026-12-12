// SPDX-License-Identifier: CC0-1.0

//! Which GATEWAY RESPONSE a deployed method whose integration names a role API Gateway cannot
//! ASSUME is answered through.
//!
//! The rule under test, one level above the recorded case:
//!
//! > `Integration$credentials` is "the credentials required for the integration … To specify an
//! > IAM Role for API Gateway to assume, use the role's Amazon Resource Name (ARN)", so the
//! > call is made under that role and taking the role on is a step of PERFORMING the call. A
//! > role this service cannot take on — one whose trust policy does not grant
//! > `sts:AssumeRole` to `apigateway.amazonaws.com`, and one the account holds nothing under —
//! > therefore fails the request at integration time, and API Gateway places that failure in
//! > NO specific gateway response type: it is answered through the catch-all response of the
//! > 5xx class, `DEFAULT_5XX` — HTTP 500 with the `Internal server error` sentence — so a
//! > customization of `DEFAULT_5XX` renders it with `$context.error.responseType` reading
//! > `DEFAULT_5XX`, and a customization of `API_CONFIGURATION_ERROR` does not apply to it at
//! > all. The call is never made, so nothing reaches the backend, and a twin method whose role
//! > DOES grant the assume keeps answering what that backend returned.
//!
//! The rows span what the rule generalises over: WHY the role cannot be taken on (its trust
//! policy names another service principal — the recorded case — an explicit `Deny` of the
//! assume, a grant of another `sts` action, and a role ARN of this account that IAM holds
//! nothing under), each told apart from the role that does grant the assume.
//!
//! The second test is the discriminating half: on an api that customizes
//! `API_CONFIGURATION_ERROR` and NOT `DEFAULT_5XX`, the un-assumable role is answered with API
//! Gateway's own 5xx body rather than through that customization, while a method whose
//! integration genuinely IS a configuration error the api cannot serve is answered through it.
//!
//! Only this service, the stream api and IAM are needed, mounted on ONE engine: the role and
//! its trust policy are IAM's, the record a served call lands is the stream service's, and what
//! each is read back through is that service's own API.

use bytes::Bytes;
use serde_json::{json, Value};

use crate::account_logging_role::{create_role, form_encoded, iam_query, role_arn, trusting};
use crate::binary_body_content_handling::{given_stream, records_on, stream_arn, REGION};
use crate::execute_api_data_plane::{
    deploy, integration_response, method_response, put_integration, put_method,
};
use crate::rest_api_lifecycle::{
    create_api, gateway_with_kinesis_and_iam, resource_under, Gateway,
};

/// The stage every api of this suite is deployed to.
const STAGE: &str = "live";

/// The stream every integration writes to.
const STREAM: &str = "assume-role-records";

/// The IAM path the roles are held under: the account root.
const ROLE_PATH: &str = "/";

/// The service principal a role has to let assume it for API Gateway to make a call under it.
const API_GATEWAY: &str = "apigateway.amazonaws.com";

/// Another service's principal, which is what the recorded role trusts instead.
const ANOTHER_SERVICE: &str = "lambda.amazonaws.com";

/// The status API Gateway answers a request whose integration failed at integration time.
const INTERNAL_ERROR_STATUS: u16 = 500;

/// The sentence it carries, which is fixed text.
const INTERNAL_ERROR: &str = "Internal server error";

/// The gateway response type the catch-all of the 5xx class is, which is what a customization
/// of it reports as the type that fired.
const DEFAULT_5XX: &str = "DEFAULT_5XX";

/// The gateway response type a call the api's own configuration cannot serve is answered
/// through, customized separately from the class fallback.
const API_CONFIGURATION_ERROR: &str = "API_CONFIGURATION_ERROR";

/// The media type a gateway response's template is keyed under.
const JSON: &str = "application/json";

/// The template the apis below customize a gateway response with: it reports the response type
/// that fired and the message, which is how a client branches on the class.
const TEMPLATE: &str = r#"{"responseType": "$context.error.responseType", "message": $context.error.messageString}"#;

/// The record every integration's request template writes: the `Data` blob of an
/// `awsJson1_1` `PutRecord` travels as base64 text, which is this payload (`record`).
const RECORD_DATA: &str = "cmVjb3Jk";

/// One row: a role, why it cannot be taken on (or that it can), and the method that names it.
struct Row {
    case: &'static str,
    /// The path part the row's method is reached at, which is also its `PartitionKey`.
    path_part: &'static str,
    /// The role's name, which is also the name its ARN is built from.
    role: &'static str,
    /// The trust document the role is created with, or `None` for the row whose role is never
    /// created at all.
    trust: Option<String>,
    /// Whether API Gateway can make the call under it.
    served: bool,
}

/// The trust document denying API Gateway the assume outright.
fn denying() -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Deny",
            "Principal": { "Service": API_GATEWAY },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string()
}

/// The trust document granting API Gateway an `sts` action that is NOT the assume.
fn another_action() -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": API_GATEWAY },
            "Action": "sts:TagSession",
        }],
    })
    .to_string()
}

/// The rows, built here because three of the trust documents are rendered rather than fixed.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a role whose trust policy grants API Gateway the assume",
            path_part: "trusted",
            role: "apigateway-kinesis-trusted",
            trust: Some(trusting(API_GATEWAY)),
            served: true,
        },
        Row {
            case: "a role whose trust policy names another service principal",
            path_part: "untrusted",
            role: "apigateway-kinesis-untrusted",
            trust: Some(trusting(ANOTHER_SERVICE)),
            served: false,
        },
        Row {
            case: "a role whose trust policy denies the assume",
            path_part: "denied",
            role: "apigateway-kinesis-denied",
            trust: Some(denying()),
            served: false,
        },
        Row {
            case: "a role whose trust policy grants another sts action",
            path_part: "other-action",
            role: "apigateway-kinesis-other-action",
            trust: Some(another_action()),
            served: false,
        },
        Row {
            case: "a role ARN this account holds nothing under",
            path_part: "absent",
            role: "apigateway-kinesis-never-created",
            trust: None,
            served: false,
        },
    ]
}

/// `iam:PutRolePolicy` giving `role` the one write every row's integration makes.
async fn allow_the_write(gateway: &Gateway, role: &str) {
    let document = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": "kinesis:PutRecord",
            "Resource": stream_arn(STREAM),
        }],
    })
    .to_string();
    iam_query(
        gateway,
        &format!("PutRolePolicy({role:?})"),
        format!(
            "Action=PutRolePolicy&Version=2010-05-08&RoleName={}&PolicyName=writes\
             &PolicyDocument={}",
            form_encoded(role),
            form_encoded(&document)
        ),
    )
    .await;
}

/// Create the role `row` names, where it names one that exists, with the write allowed on it:
/// every row's role is allowed the call, so what a row shows is the ASSUME alone. Answers the
/// ARN the integration names.
async fn given_role(gateway: &Gateway, row: &Row) -> String {
    if let Some(trust) = row.trust.as_deref() {
        create_role(gateway, row.role, ROLE_PATH, trust).await;
        allow_the_write(gateway, row.role).await;
    }
    role_arn(ROLE_PATH, row.role)
}

/// The request template one row's integration renders the stream write from: the record is the
/// row's own partition key, so a record on the shard names the method that wrote it.
fn request_template(row: &Row) -> String {
    json!({
        "StreamName": STREAM,
        "PartitionKey": row.path_part,
        "Data": RECORD_DATA,
    })
    .to_string()
}

/// Stand one row's method up: the method, the `AWS` integration naming the stream action under
/// the row's role, and the responses that map what the stream api answered.
async fn given_method(gateway: &Gateway, api: &str, root: &str, row: &Row) {
    let resource = resource_under(gateway, api, root, row.path_part).await;
    put_method(
        gateway,
        api,
        &resource,
        "POST",
        json!({ "authorizationType": "NONE" }),
    )
    .await;
    let role = given_role(gateway, row).await;
    put_integration(
        gateway,
        api,
        &resource,
        "POST",
        json!({
            "type": "AWS",
            "httpMethod": "POST",
            "uri": format!("arn:aws:apigateway:{REGION}:kinesis:action/PutRecord"),
            "credentials": role,
            "passthroughBehavior": "NEVER",
            "requestTemplates": { JSON: request_template(row) },
        }),
    )
    .await;
    method_response(gateway, api, &resource, "POST", "200", json!({})).await;
    integration_response(
        gateway,
        api,
        &resource,
        "POST",
        "200",
        json!({ "statusCode": "200" }),
    )
    .await;
}

/// Customize one gateway response of `api`, asserting the modelled 201.
async fn customize(gateway: &Gateway, api: &str, response_type: &str, request: Value) {
    let answer = gateway
        .call(
            "PUT",
            &format!("/restapis/{api}/gatewayresponses/{response_type}"),
            Some(request),
        )
        .await;
    assert_eq!(
        answer.status, 201,
        "setup PutGatewayResponse({response_type}): expected 201, got {} with {:?}",
        answer.status, answer.body
    );
}

/// Issue one POST to the deployed stage at `path`, answering its status and body verbatim.
async fn invoke(gateway: &Gateway, api: &str, path: &str) -> (u16, String) {
    let host = format!("{api}.execute-api.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/{STAGE}/{path}"))
        .header("host", &host)
        .header("content-type", JSON)
        .body(Bytes::new())
        .expect("the invoke request is well formed");
    let response = gateway.send(request).await;
    let status = response.status().as_u16();
    let body = String::from_utf8_lossy(&response.into_body()).into_owned();
    (status, body)
}

/// One string member of a body that has to be JSON, named for the case.
fn member(body: &str, name: &str) -> Option<String> {
    serde_json::from_str::<Value>(body)
        .ok()?
        .get(name)?
        .as_str()
        .map(str::to_owned)
}

/// RULE: see the module docs — a role API Gateway cannot assume fails the request at
/// integration time, which is answered through the catch-all `DEFAULT_5XX` gateway response,
/// and nothing of the call reaches the backend.
#[tokio::test]
async fn an_unassumable_integration_role_is_answered_through_the_class_default() {
    let gateway = gateway_with_kinesis_and_iam();
    given_stream(&gateway, STREAM).await;
    let (api, root) = create_api(&gateway, "unassumable-integration-role").await;

    let rows = rows();
    for row in &rows {
        given_method(&gateway, &api, &root, row).await;
    }
    // The api customizes the CLASS fallback, which is what reports the response type that
    // fired.
    customize(
        &gateway,
        &api,
        DEFAULT_5XX,
        json!({ "responseTemplates": { JSON: TEMPLATE } }),
    )
    .await;
    deploy(&gateway, &api, STAGE).await;

    for row in &rows {
        let case = row.case;
        let (status, body) = invoke(&gateway, &api, row.path_part).await;
        if row.served {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the stream's own answer, got {status} with {body:?}"
            );
            assert!(
                member(&body, "SequenceNumber").is_some_and(|value| !value.is_empty()),
                "case {case:?}: expected the stream's own SequenceNumber, got {body:?}"
            );
            continue;
        }
        assert_eq!(
            status, INTERNAL_ERROR_STATUS,
            "case {case:?}: expected HTTP {INTERNAL_ERROR_STATUS}, got {status} with {body:?}"
        );
        assert_eq!(
            (
                member(&body, "responseType").as_deref(),
                member(&body, "message").as_deref()
            ),
            (Some(DEFAULT_5XX), Some(INTERNAL_ERROR)),
            "case {case:?}: expected the class default to be the type that fired, got {body:?}"
        );
    }

    // Nothing of a refused call reached the stream: the only record on the shard is the one the
    // served row wrote, read back through the owning service.
    let written: Vec<String> = records_on(&gateway, STREAM)
        .await
        .iter()
        .filter_map(|record| record["PartitionKey"].as_str().map(str::to_owned))
        .collect();
    let served: Vec<String> = rows
        .iter()
        .filter(|row| row.served)
        .map(|row| row.path_part.to_owned())
        .collect();
    assert_eq!(
        written, served,
        "case the stream's records: expected only the served rows' writes, got {written:?}"
    );
}

/// RULE: the same rule's discriminating half — a customization of `API_CONFIGURATION_ERROR`
/// does not apply to an un-assumable integration role, because that is not the type API
/// Gateway selected for it; it does apply to an integration the api genuinely cannot serve.
#[tokio::test]
async fn a_configuration_error_customization_does_not_cover_the_unassumable_role() {
    /// The status the api customizes that response type with, which is NOT the class's own.
    const CUSTOM_STATUS: u16 = 503;

    let gateway = gateway_with_kinesis_and_iam();
    given_stream(&gateway, STREAM).await;
    let (api, root) = create_api(&gateway, "configuration-error-customization").await;

    // One method whose role cannot be assumed, and one whose integration names an endpoint this
    // api cannot call at all — a configuration error of the api itself.
    let rows = rows();
    let unassumable = rows
        .iter()
        .find(|row| !row.served)
        .expect("the table carries a row whose role cannot be assumed");
    given_method(&gateway, &api, &root, unassumable).await;

    let unservable = resource_under(&gateway, &api, &root, "unservable").await;
    put_method(
        &gateway,
        &api,
        &unservable,
        "POST",
        json!({ "authorizationType": "NONE" }),
    )
    .await;
    put_integration(
        &gateway,
        &api,
        &unservable,
        "POST",
        json!({
            "type": "HTTP",
            "httpMethod": "GET",
            "uri": "https://example.invalid/upstream",
        }),
    )
    .await;

    customize(
        &gateway,
        &api,
        API_CONFIGURATION_ERROR,
        json!({
            "statusCode": CUSTOM_STATUS.to_string(),
            "responseTemplates": { JSON: TEMPLATE },
        }),
    )
    .await;
    deploy(&gateway, &api, STAGE).await;

    let (status, body) = invoke(&gateway, &api, unassumable.path_part).await;
    assert_eq!(
        (status, member(&body, "message").as_deref()),
        (INTERNAL_ERROR_STATUS, Some(INTERNAL_ERROR)),
        "case {case:?}: expected API Gateway's own 5xx answer rather than the \
         {API_CONFIGURATION_ERROR} customization, got {status} with {body:?}",
        case = unassumable.case
    );
    assert_eq!(
        member(&body, "responseType"),
        None,
        "case {case:?}: the {API_CONFIGURATION_ERROR} template must not have rendered this \
         answer, got {body:?}",
        case = unassumable.case
    );

    let (status, body) = invoke(&gateway, &api, "unservable").await;
    assert_eq!(
        (status, member(&body, "responseType").as_deref()),
        (CUSTOM_STATUS, Some(API_CONFIGURATION_ERROR)),
        "case an integration this api cannot serve: expected the {API_CONFIGURATION_ERROR} \
         customization, got {status} with {body:?}"
    );
}
