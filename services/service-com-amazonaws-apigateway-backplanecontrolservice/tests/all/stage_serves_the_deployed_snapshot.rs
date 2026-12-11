// SPDX-License-Identifier: CC0-1.0

//! WHICH CONFIGURATION a deployed stage answers from: the snapshot the deployment it points
//! at captured, and not the api as it now stands.
//!
//! THE RULE UNDER TEST: "a Deployment resource is a snapshot of your REST API configuration"
//! and a stage serves the deployment its `deploymentId` names, so the API-LEVEL members the
//! `execute-api` data plane serves by — the resource policy `RestApi$policy` carries, the
//! default endpoint `RestApi$disableExecuteApiEndpoint` turns off, and the gateway responses
//! `PutGatewayResponse` customizes — are captured at `CreateDeployment`: editing one of them
//! leaves a serving stage answering exactly as it did until a NEW deployment is created, and
//! the edit reaches the stage at that deployment.
//!
//! And the half of the decision that snapshot feeds: the captured document "applies to this
//! RestApi regardless of the caller and Method configuration" (`RestApi$policy`), so it is
//! evaluated for EVERY invoke the stage answers — a request a method authenticates a
//! principal for (`AWS_IAM`) exactly as much as one it authenticates nobody for — and an
//! explicit `Deny` covering the method refuses the call `403`, under the
//! `AccessDeniedException` class, with the sentence naming the caller, the action, the method
//! as the endpoint reports it and the clause an explicit deny closes it with. A statement
//! naming the caller's whole ACCOUNT — by that account's root ARN or by its bare id — is
//! about every principal of that account where it DENIES, which is the reading IAM publishes
//! for an account named in a resource-based policy.
//!
//! The rows span what each rule generalises over: WHICH api-level member the edit changes
//! (all three), and for the deny — the SPELLING its `Resource` names the method by (the
//! shorthand covering every method of the api, the shorthand naming one method, an ARN
//! written with wildcards, the method's own ARN), the SPELLING its `Principal` names the
//! caller by (every principal, the caller's own ARN, its account's root ARN, the bare
//! account id), WHICH call sets the document (`CreateRestApi` at create time,
//! `UpdateRestApi`'s `/policy` patch afterwards) and WHO calls (a signed caller of an
//! `AWS_IAM` method, and an unsigned one of a method that authenticates nobody). A control
//! row replaces the `Deny` with an `Allow` so a row cannot pass because an unstated document
//! refuses an anonymous caller anyway.
//!
//! The configuration lookup is `src/service/invoke.rs`, the capture is
//! `src/ops/create_deployment.rs` and the record is `crate::state::DeploymentEntry`.

use serde_json::{json, Value};

use crate::execute_api_data_plane::{
    deploy, integration_response, invoke, json_template, method_response, put_integration,
    put_method, Invoked,
};
use crate::rest_api_lifecycle::{resource_under, string_member, Gateway};

/// The Region the control-plane calls of this suite create their api in, which is the Region
/// every `execute-api` ARN of it names — the same Region the sibling
/// `stage_invoke_identity_policy` suite builds its ARNs in.
const REGION: &str = "us-east-1";

/// The stage every row deploys to.
const STAGE: &str = "live";

/// The path part of the one resource every row stands up.
const RESOURCE_PATH: &str = "sealed";

/// The body the `MOCK` integration answers a SERVED request with.
const SERVED_BODY: &str = r#"{"path":"sealed"}"#;

/// The IAM action an invoke of a deployed method asks for.
const INVOKE_ACTION: &str = "execute-api:Invoke";

/// The exception class the `execute-api` endpoint reports an authorization refusal in, as the
/// response header names it (HTTP field names compare case-insensitively, and this plane
/// sends it lowercased).
const ACCESS_DENIED_CLASS: &str = "AccessDeniedException";

/// The header the class is named in.
const ERROR_TYPE_HEADER: &str = "x-amzn-errortype";

/// The principal a request to a method that authenticates NOBODY speaks for, as a refusal
/// names it.
const ANONYMOUS: &str = "anonymous";

/// A SigV4 credential scope, as a signed request to the data plane carries it. The harness
/// does not verify signatures (the whole argument is in `src/service.rs`), so what matters is
/// that the request PRESENTS a credential: the key id names no session and no IAM user, which
/// is the account's own published credential — the principal every signed row speaks for.
fn credential() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential={key}/20260101/{REGION}/execute-api/aws4_request, \
         SignedHeaders=host, Signature=0123456789abcdef",
        key = "AKIDEXAMPLE",
    )
}

/// The ARN of the principal a SIGNED row speaks for: the IAM user whose long-term key this
/// emulator publishes, which is what `sts:GetCallerIdentity` answers for it.
fn signed_principal() -> String {
    ::service_common::caller_principal::ambient_user_arn()
}

/// The ARN of the deployed `GET /{RESOURCE_PATH}` of `api`: the resource an authorization
/// decision about such a call is taken about.
fn method_arn(api: &str) -> String {
    format!(
        "arn:aws:execute-api:{REGION}:{account}:{api}/{STAGE}/GET/{RESOURCE_PATH}",
        account = ::engine::emulator_account_id(),
    )
}

/// That same ARN as a refusal REPORTS it: all but the last four digits of the account masked,
/// which is how the endpoint publishes a resource in the sentence it refuses a call with.
fn reported_resource(api: &str) -> String {
    let account = ::engine::emulator_account_id();
    let masked = format!(
        "{mask}{tail}",
        mask = "*".repeat(account.len().saturating_sub(4)),
        tail = &account[account.len().saturating_sub(4)..],
    );
    method_arn(api).replacen(&format!(":{account}:"), &format!(":{masked}:"), 1)
}

/// `CreateRestApi` for `name`, carrying `policy` where a row sets its document at create
/// time; answers the api id and its root resource id.
async fn create_api_with(gateway: &Gateway, name: &str, policy: Option<&Value>) -> (String, String) {
    let mut request = json!({ "name": name });
    if let Some(policy) = policy {
        request["policy"] = Value::String(policy.to_string());
    }
    let answer = gateway.call("POST", "/restapis", Some(request)).await;
    assert_eq!(
        answer.status, 201,
        "case CreateRestApi({name:?}): expected 201, got {} with {:?}",
        answer.status, answer.body
    );
    let case = format!("CreateRestApi({name:?})");
    (
        string_member(&answer.body, "id", &case),
        string_member(&answer.body, "rootResourceId", &case),
    )
}

/// One `GET /{RESOURCE_PATH}` on a `MOCK` integration answering [`SERVED_BODY`], whose method
/// carries `authorization_type`, deployed to [`STAGE`].
async fn stand_up(gateway: &Gateway, api: &str, root: &str, authorization_type: &str) {
    let resource = resource_under(gateway, api, root, RESOURCE_PATH).await;
    put_method(
        gateway,
        api,
        &resource,
        "GET",
        json!({ "authorizationType": authorization_type }),
    )
    .await;
    put_integration(gateway, api, &resource, "GET", json!({ "type": "MOCK" })).await;
    method_response(gateway, api, &resource, "GET", "200", json!({})).await;
    integration_response(
        gateway,
        api,
        &resource,
        "GET",
        "200",
        json!({ "responseTemplates": json_template(SERVED_BODY) }),
    )
    .await;
    deploy(gateway, api, STAGE).await;
}

/// `UpdateRestApi` applying `patches`, asserting it was accepted.
async fn patch_api(gateway: &Gateway, case: &str, api: &str, patches: Value) {
    let answer = gateway
        .call(
            "PATCH",
            &format!("/restapis/{api}"),
            Some(json!({ "patchOperations": patches })),
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected UpdateRestApi to answer 200, got {} with {:?}",
        answer.status, answer.body
    );
}

/// One invoke of `GET /{STAGE}/{RESOURCE_PATH}`, signed or not.
async fn invoke_path(gateway: &Gateway, api: &str, signed: bool) -> Invoked {
    let scope = credential();
    let headers: Vec<(&str, &str)> = if signed {
        vec![("authorization", scope.as_str())]
    } else {
        Vec::new()
    };
    invoke(
        gateway,
        api,
        "GET",
        &format!("/{STAGE}/{RESOURCE_PATH}"),
        &headers,
    )
    .await
}

/// The status, the two headers a row reads and the body of an answer, as a row compares one
/// answer with another.
fn answered(invoked: &Invoked) -> (u16, Option<String>, Option<String>, String) {
    (
        invoked.status,
        invoked.header(ERROR_TYPE_HEADER).map(str::to_owned),
        invoked.header(CUSTOM_REFUSAL_HEADER).map(str::to_owned),
        invoked.body.clone(),
    )
}

/// The header a row's gateway-response customization maps onto the refusal it reshapes, and
/// the value it maps — a static literal, which is one of the forms a `responseParameters`
/// mapping expression takes.
const CUSTOM_REFUSAL_HEADER: &str = "x-refusal";
const CUSTOM_REFUSAL_VALUE: &str = "unsigned";

/// The status the same customization answers with, and the body its template renders: the
/// response type the refusal was answered through, which `$context.error.responseType` names.
const CUSTOM_REFUSAL_STATUS: u16 = 401;
const CUSTOM_REFUSAL_BODY: &str = r#"{"refusal":"MISSING_AUTHENTICATION_TOKEN"}"#;

/// WHICH api-level member a row of the snapshot table edits.
#[derive(Debug, Clone, Copy)]
enum Edit {
    /// The document `RestApi$policy` carries, replaced by one that denies every invoke.
    ResourcePolicy,
    /// `RestApi$disableExecuteApiEndpoint`, turned on.
    DefaultEndpoint,
    /// The api's `MISSING_AUTHENTICATION_TOKEN` gateway response, customized.
    GatewayResponse,
}

impl Edit {
    /// The `authorizationType` the row's method carries, which decides what the invoke it
    /// asserts is answered with BEFORE the edit: the gateway-response row reshapes a REFUSAL,
    /// so its method is the one an unsigned request earns the missing-token refusal from.
    fn authorization_type(self) -> &'static str {
        match self {
            Self::GatewayResponse => "AWS_IAM",
            _ => "NONE",
        }
    }

    /// Apply the edit to `api` through the control plane, WITHOUT deploying it.
    async fn apply(self, gateway: &Gateway, case: &str, api: &str) {
        match self {
            Self::ResourcePolicy => {
                patch_api(
                    gateway,
                    case,
                    api,
                    json!([{
                        "op": "replace",
                        "path": "/policy",
                        "value": deny_document("execute-api:/*").to_string(),
                    }]),
                )
                .await;
            }
            Self::DefaultEndpoint => {
                patch_api(
                    gateway,
                    case,
                    api,
                    json!([{
                        "op": "replace",
                        "path": "/disableExecuteApiEndpoint",
                        "value": "true",
                    }]),
                )
                .await;
            }
            Self::GatewayResponse => {
                let answer = gateway
                    .call(
                        "PUT",
                        &format!(
                            "/restapis/{api}/gatewayresponses/MISSING_AUTHENTICATION_TOKEN"
                        ),
                        Some(json!({
                            "statusCode": CUSTOM_REFUSAL_STATUS.to_string(),
                            "responseTemplates": {
                                "application/json": r#"{"refusal":"$context.error.responseType"}"#,
                            },
                            "responseParameters": {
                                "gatewayresponse.header.x-refusal":
                                    format!("'{CUSTOM_REFUSAL_VALUE}'"),
                            },
                        })),
                    )
                    .await;
                assert_eq!(
                    answer.status, 201,
                    "case {case}: expected PutGatewayResponse to answer 201, got {} with {:?}",
                    answer.status, answer.body
                );
            }
        }
    }

    /// What the invoke answers BEFORE the edit is deployed, which is also what it must keep
    /// answering while the edit is undeployed.
    fn before(self) -> (u16, Option<String>, Option<String>, String) {
        match self {
            Self::GatewayResponse => (
                403,
                Some("MissingAuthenticationTokenException".to_owned()),
                None,
                gateway_body("message", "\"Missing Authentication Token\""),
            ),
            _ => (200, None, None, SERVED_BODY.to_owned()),
        }
    }

    /// What the same invoke answers once the edit IS deployed.
    fn after(self, api: &str) -> (u16, Option<String>, Option<String>, String) {
        match self {
            Self::ResourcePolicy => (
                403,
                Some(ACCESS_DENIED_CLASS.to_owned()),
                None,
                authorization_body(&explicit_deny_sentence(ANONYMOUS, api)),
            ),
            Self::DefaultEndpoint => (
                403,
                Some("ForbiddenException".to_owned()),
                None,
                gateway_body("message", "\"Forbidden\""),
            ),
            Self::GatewayResponse => (
                CUSTOM_REFUSAL_STATUS,
                Some("MissingAuthenticationTokenException".to_owned()),
                Some(CUSTOM_REFUSAL_VALUE.to_owned()),
                CUSTOM_REFUSAL_BODY.to_owned(),
            ),
        }
    }
}

/// A document whose ONE statement DENIES `execute-api:Invoke` on `resource` to every
/// principal.
fn deny_document(resource: &str) -> Value {
    denying(resource, &json!("*"))
}

/// The same, naming `principal` in the `Principal` element the way a statement names one.
fn denying(resource: &str, principal: &Value) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Deny",
            "Principal": principal,
            "Action": INVOKE_ACTION,
            "Resource": resource,
        }],
    })
}

/// The same document ALLOWING the action instead: the control a deny row is read against.
fn allow_document(resource: &str) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": "*",
            "Action": INVOKE_ACTION,
            "Resource": resource,
        }],
    })
}

/// The body an authorization refusal carries: the sentence under the `Message` member API
/// Gateway answers an authorization failure with, rendered by that response type's own
/// default template ([`gateway_body`]).
fn authorization_body(sentence: &str) -> String {
    gateway_body("Message", &Value::String(sentence.to_owned()).to_string())
}

/// The body API Gateway's OWN default gateway-response template renders: the sentence under
/// the member the response type carries it in, written compactly and terminated by one
/// newline — the bytes the endpoint sends for an UNCUSTOMIZED refusal.
///
/// A body a DEVELOPER's own `responseTemplates` entry rendered carries no terminator of its
/// own: it is served exactly as the template wrote it ([`CUSTOM_REFUSAL_BODY`]), which is the
/// contrast the rows below read the two renderings apart by.
fn gateway_body(member: &str, quoted_value: &str) -> String {
    format!(
        "{{{member}:{quoted_value}}}{DEFAULT_BODY_TERMINATOR}",
        member = Value::String(member.to_owned()),
    )
}

/// The terminator of such a body; see [`gateway_body`].
const DEFAULT_BODY_TERMINATOR: &str = "\n";

/// The sentence a call the api's own document explicitly DENIED is refused with.
fn explicit_deny_sentence(principal: &str, api: &str) -> String {
    format!(
        "User: {principal} is not authorized to perform: {INVOKE_ACTION} on resource: \
         {resource} with an explicit deny in a resource-based policy",
        resource = reported_resource(api),
    )
}

/// RULE: an edit to an api-level member the data plane serves by reaches a deployed stage only
/// at the NEXT deployment — until then the stage answers exactly as it did.
#[tokio::test]
async fn an_api_level_edit_reaches_the_stage_only_at_the_next_deployment() {
    // Rows differ along WHICH api-level member the edit changes: the resource policy, the
    // default endpoint, and the customization of a gateway response.
    let rows: &[(&str, Edit)] = &[
        ("the resource policy", Edit::ResourcePolicy),
        ("the default endpoint", Edit::DefaultEndpoint),
        ("a gateway response", Edit::GatewayResponse),
    ];
    for (case, edit) in rows {
        let gateway = Gateway::new();
        let (api, root) = create_api_with(&gateway, &format!("snapshot-{case}"), None).await;
        stand_up(&gateway, &api, &root, edit.authorization_type()).await;

        let served = invoke_path(&gateway, &api, false).await;
        assert_eq!(
            answered(&served),
            edit.before(),
            "case {case:?}: expected the deployed stage to answer {:?} before the edit, got {:?}",
            edit.before(),
            answered(&served)
        );

        edit.apply(&gateway, case, &api).await;
        // Three reads, because the rule is about what the stage KEEPS answering: an edit that
        // reached it would show on any of them.
        for read in 1..=3 {
            let unchanged = invoke_path(&gateway, &api, false).await;
            assert_eq!(
                answered(&unchanged),
                edit.before(),
                "case {case:?}: read {read} after the undeployed edit expected {:?}, got {:?}",
                edit.before(),
                answered(&unchanged)
            );
        }

        deploy(&gateway, &api, STAGE).await;
        let reshaped = invoke_path(&gateway, &api, false).await;
        assert_eq!(
            answered(&reshaped),
            edit.after(&api),
            "case {case:?}: expected the redeployed stage to answer {:?}, got {:?}",
            edit.after(&api),
            answered(&reshaped)
        );
    }
}

/// WHICH call sets the document a row deploys.
#[derive(Debug, Clone, Copy)]
enum SetBy {
    /// `CreateRestApi`'s own `policy` member, before the api has an id a statement could
    /// name.
    Create,
    /// `UpdateRestApi`'s `/policy` patch, afterwards.
    Update,
}

/// RULE: the document the deployment captured is evaluated for EVERY invoke the stage
/// answers, and an explicit `Deny` covering the method refuses the call — whatever spelling
/// its `Resource` names the method by, whichever call set the document, and whether or not the
/// method authenticates the caller.
#[tokio::test]
async fn a_deployed_explicit_deny_refuses_every_caller_of_the_method() {
    // Rows differ along the SPELLING the statement names the method by, the call that set the
    // document, and whether the method authenticates the caller — the three axes the rule
    // generalises over. `{api}` stands for the api id a row only knows after the create.
    let rows: &[(&str, &str, SetBy, bool)] = &[
        (
            "the shorthand covering every method, set at create, unsigned",
            "execute-api:/*",
            SetBy::Create,
            false,
        ),
        (
            "the shorthand naming the method, set at create, signed",
            "execute-api:/live/GET/sealed",
            SetBy::Create,
            true,
        ),
        (
            "an ARN written with wildcards, set at create, signed",
            "arn:aws:execute-api:*:*:*/*/GET/sealed",
            SetBy::Create,
            true,
        ),
        (
            "the method's own ARN, patched afterwards, signed",
            "{method_arn}",
            SetBy::Update,
            true,
        ),
        (
            "the shorthand covering every method, patched afterwards, unsigned",
            "execute-api:/*",
            SetBy::Update,
            false,
        ),
        (
            "an ARN naming the api's whole path space, patched afterwards, unsigned",
            "{api_arn}/*",
            SetBy::Update,
            false,
        ),
    ];
    for (case, spelling, set_by, signed) in rows {
        let gateway = Gateway::new();
        let authorization_type = if *signed { "AWS_IAM" } else { "NONE" };
        // The document is written at create where the row says so, which is before the api
        // has an id: such a row spells its resource without one.
        let created = matches!(set_by, SetBy::Create).then(|| deny_document(spelling));
        let (api, root) =
            create_api_with(&gateway, &format!("deny-{case}"), created.as_ref()).await;
        let resource = spelling
            .replace("{method_arn}", &method_arn(&api))
            .replace(
                "{api_arn}",
                &format!(
                    "arn:aws:execute-api:{REGION}:{account}:{api}",
                    account = ::engine::emulator_account_id(),
                ),
            );
        if matches!(set_by, SetBy::Update) {
            patch_api(
                &gateway,
                case,
                &api,
                json!([{
                    "op": "replace",
                    "path": "/policy",
                    "value": deny_document(&resource).to_string(),
                }]),
            )
            .await;
        }
        // Deployed AFTER the document is set, so the stage serves a snapshot that carries it.
        stand_up(&gateway, &api, &root, authorization_type).await;

        let refused = invoke_path(&gateway, &api, *signed).await;
        let principal = if *signed { signed_principal() } else { ANONYMOUS.to_owned() };
        let expected = (
            403,
            Some(ACCESS_DENIED_CLASS.to_owned()),
            None,
            authorization_body(&explicit_deny_sentence(&principal, &api)),
        );
        assert_eq!(
            answered(&refused),
            expected,
            "case {case:?}: expected the explicit deny to refuse with {expected:?}, got {:?}",
            answered(&refused)
        );

        // The CONTROL: the same document stating an ALLOW instead serves the same call, so
        // the refusal above is the DENY's and not what an unstated document does to a caller
        // the method authenticates nobody for.
        patch_api(
            &gateway,
            case,
            &api,
            json!([{
                "op": "replace",
                "path": "/policy",
                "value": allow_document(&resource).to_string(),
            }]),
        )
        .await;
        deploy(&gateway, &api, STAGE).await;
        let served = invoke_path(&gateway, &api, *signed).await;
        assert_eq!(
            answered(&served),
            (200, None, None, SERVED_BODY.to_owned()),
            "case {case:?}: expected the allow to serve the integration's body, got {:?}",
            answered(&served)
        );
    }
}

/// RULE: a statement whose `Principal` names an ACCOUNT — by that account's root ARN or by
/// its bare id — DENIES every principal of that account, so a signed caller of the account is
/// refused by it; a method that authenticates nobody speaks for no account, so the same
/// statement is about no request it answers.
#[tokio::test]
async fn a_deny_naming_the_callers_account_refuses_every_principal_of_it() {
    let account = ::engine::emulator_account_id().to_string();
    let root = format!("arn:aws:iam::{account}:root");
    let caller = signed_principal();
    // Rows differ along the SPELLING the statement names the caller by — every principal, the
    // caller's own ARN, its account's root ARN, the bare account id, and an account that is
    // not the caller's — and along the FORM the element is written in (the bare string and
    // the `{"AWS": …}` object the language also takes). The last row is the control: a
    // statement about another account is about no request of this one.
    let rows: &[(&str, Value, bool)] = &[
        ("every principal", json!("*"), true),
        ("the caller's own ARN", json!({ "AWS": caller.clone() }), true),
        ("its account's root ARN", json!({ "AWS": root.clone() }), true),
        ("the bare account id", json!({ "AWS": account.clone() }), true),
        ("the account root as a bare string", json!(root.clone()), true),
        (
            "another account's root ARN",
            json!({ "AWS": "arn:aws:iam::210987654321:root" }),
            false,
        ),
    ];
    for (case, principal, refused) in rows {
        let gateway = Gateway::new();
        let (api, root_resource) = create_api_with(
            &gateway,
            &format!("account-principal-{case}"),
            Some(&denying("execute-api:/*", principal)),
        )
        .await;
        // `AWS_IAM`, because the rule is about the account a request SPEAKS FOR: the sibling
        // row below reads the same document for a method that authenticates nobody.
        stand_up(&gateway, &api, &root_resource, "AWS_IAM").await;

        let answer = invoke_path(&gateway, &api, true).await;
        let expected = if *refused {
            (
                403,
                Some(ACCESS_DENIED_CLASS.to_owned()),
                None,
                authorization_body(&explicit_deny_sentence(&caller, &api)),
            )
        } else {
            (200, None, None, SERVED_BODY.to_owned())
        };
        assert_eq!(
            answered(&answer),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            answered(&answer)
        );
    }

    // A method that authenticates NOBODY: the request speaks for no principal and so for no
    // account, so the account-named deny is about no request it answers — and the document,
    // which then allows nothing either, is what refuses such a call, with the clause a
    // document that merely states nothing closes its refusal with.
    let gateway = Gateway::new();
    let (api, root_resource) = create_api_with(
        &gateway,
        "account-principal-anonymous",
        Some(&denying("execute-api:/*", &json!({ "AWS": root.clone() }))),
    )
    .await;
    stand_up(&gateway, &api, &root_resource, "NONE").await;
    let answer = invoke_path(&gateway, &api, false).await;
    let unstated = format!(
        "User: {ANONYMOUS} is not authorized to perform: {INVOKE_ACTION} on resource: \
         {resource} because no resource-based policy allows the {INVOKE_ACTION} action",
        resource = reported_resource(&api),
    );
    assert_eq!(
        answered(&answer),
        (
            403,
            Some(ACCESS_DENIED_CLASS.to_owned()),
            None,
            authorization_body(&unstated),
        ),
        "case \"a method that authenticates nobody\": expected the unstated-document refusal, \
         got {:?}",
        answered(&answer)
    );
}
