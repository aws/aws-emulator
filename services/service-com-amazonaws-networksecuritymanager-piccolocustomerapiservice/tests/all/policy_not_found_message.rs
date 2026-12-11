// SPDX-License-Identifier: CC0-1.0

//! What a POLICY miss SAYS when the identifier names no policy.
//!
//! RULE under test: resolving a `policyIdentifier` that names no policy is refused with the
//! modelled `ResourceNotFoundException` (HTTP 404, that `x-amzn-errortype`) whose `message`
//! is the fixed sentence `"Policy not found: "` followed by its one variable part — the
//! RESOURCE FIELD of the identifier the REQUEST carried, i.e. everything after the fifth
//! colon of the ARN the model documents the identifier to be ("The identifier of the
//! policy. This is the policy's Amazon Resource Name (ARN)"), resource type and id exactly
//! as that identifier spells them, with a version suffix dropped, or the whole value when
//! the identifier is no ARN and so already names the resource. The sentence is read out of
//! the request alone, so two reads in flight for different identifiers are told apart by
//! their messages, while `resourceId` / `resourceType` report the bare policy id and
//! `Policy`.
//!
//! The rule belongs to the policy ENTITY, not to one operation: every call that resolves a
//! `policyIdentifier` and misses states it, so the read, the update and the snapshot create
//! are each driven below. It is the policy entity's own wording: the other entities' miss
//! sentences quote the bare id instead (pinned here as contrast rows, and in
//! `not_found_refusal_wording.rs`), so the policy wording must not leak into them.
//!
//! The rows span what the rule generalises over — the FORM of the identifier (slash-spelled
//! ARN, colon-spelled ARN, version-qualified ARN, another resource type's ARN, another
//! service's ARN, a bare id), its LENGTH at both published bounds of `PolicyIdentifier`'s
//! `@length(1..1010)` (`smithy_query(query="shape", shape="PolicyIdentifier")`) and one
//! character past the maximum, and the LIFECYCLE that made the policy absent (never minted
//! versus deleted).
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` with a signed
//! restJson1 request — so what is asserted is what a client sees.

use std::sync::Arc;

use service_com_amazonaws_networksecuritymanager_piccolocustomerapiservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The published bounds of `PolicyIdentifier`'s `@length`, from
/// `smithy_query(query="shape", shape="PolicyIdentifier")`.
const IDENTIFIER_MIN_LEN: usize = 1;
const IDENTIFIER_MAX_LEN: usize = 1010;

/// What a caller sees: the HTTP facts it branches on plus the JSON body.
#[derive(Debug)]
struct Reply {
    status: u16,
    error_code: Option<String>,
    json: serde_json::Value,
}

impl Reply {
    /// The modelled error code, with any shape-id or version decoration the protocol
    /// allows around it stripped.
    fn code(&self) -> Option<String> {
        self.error_code
            .as_deref()
            .map(|code| code.split(['#', ':']).next_back().unwrap_or(code).to_string())
    }

    fn string_at(&self, member: &str) -> String {
        self.json[member]
            .as_str()
            .unwrap_or_else(|| panic!("{member} is required, got {:?}", self.json))
            .to_string()
    }
}

/// The emulator under test: this one service mounted on the production router.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // The wire behaviour under test is the operations', not SigV4's.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { router }
    }

    async fn call(&self, method: &str, path: &str, body: Option<serde_json::Value>) -> Reply {
        let payload = match &body {
            Some(value) => bytes::Bytes::from(serde_json::to_vec(value).expect("serialize body")),
            None => bytes::Bytes::new(),
        };
        let request = http::Request::builder()
            .method(method)
            .uri(path)
            .header("host", "network-security-manager.us-east-1.amazonaws.com")
            .header("content-type", "application/json")
            // The credential scope is what routes the request to this service and names
            // the region its ARNs carry.
            .header(
                "authorization",
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20261021/us-east-1/\
                 network-security-manager/aws4_request, SignedHeaders=host, Signature=0",
            )
            .body(payload)
            .expect("build the request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_code = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let raw = response.into_body();
        let json = if raw.is_empty() {
            serde_json::Value::Null
        } else {
            serde_json::from_slice(&raw).unwrap_or(serde_json::Value::Null)
        };
        Reply {
            status,
            error_code,
            json,
        }
    }

    /// `GetPolicy`, with the identifier percent-encoded the way a client's URI builder
    /// carries an ARN in a non-greedy `@httpLabel`.
    async fn get_policy(&self, identifier: &str) -> Reply {
        self.call("GET", &format!("/policies/{}", label(identifier)), None)
            .await
    }

    /// `GetTemplate`, the contrast read: another entity whose miss quotes the bare id.
    async fn get_template(&self, identifier: &str) -> Reply {
        self.call("GET", &format!("/templates/{}", label(identifier)), None)
            .await
    }

    /// `UpdatePolicy` on `identifier`, carrying a well-formed `updateToken`: the identifier
    /// is resolved before the token is compared, so a miss is the refusal under test.
    async fn update_policy(&self, identifier: &str, update_token: &str) -> Reply {
        self.call(
            "PATCH",
            &format!("/policies/{}", label(identifier)),
            Some(serde_json::json!({
                "updateToken": update_token,
                "isPublished": true,
                "priority": 2,
                "policyConfiguration": {
                    "remediationEnabled": true,
                    "resourcesCleanUp": true,
                },
            })),
        )
        .await
    }

    /// `CreatePolicySnapshot` on `identifier`.
    async fn snapshot_policy(&self, identifier: &str) -> Reply {
        self.call(
            "POST",
            &format!("/policies/{}/snapshots", label(identifier)),
            Some(serde_json::json!({})),
        )
        .await
    }

    /// A published SHIELD_ADVANCED policy — the firewall type whose policies carry no
    /// template or rule associations, so one create is all the setup a read needs.
    async fn create_policy(&self, name: &str) -> Reply {
        let reply = self
            .call(
                "POST",
                "/policies",
                Some(serde_json::json!({
                    "policyName": name,
                    "priority": 1,
                    "firewallType": "SHIELD_ADVANCED",
                    "policyConfiguration": {
                        "remediationEnabled": true,
                        "resourcesCleanUp": true,
                    },
                })),
            )
            .await;
        assert_eq!(
            reply.status, 201,
            "setup: creating the policy {name:?} expected 201, got {} {:?}",
            reply.status, reply.json
        );
        reply
    }
}

/// An identifier as a non-greedy `@httpLabel` carries it: both ARN separators escaped,
/// exactly as an AWS SDK sends them.
fn label(identifier: &str) -> String {
    identifier.replace(':', "%3A").replace('/', "%2F")
}

/// An ARN of one of this service's resource types, built from the same helper the handlers
/// mint ARNs with rather than from a hardcoded literal.
fn resource_arn(resource_type: &str, id: &str) -> String {
    engine::emulator_arn(
        "network-security-manager",
        "us-east-1",
        &format!("{resource_type}/{id}"),
    )
}

/// The sentence this refusal is required to state when the identifier's resource field is
/// `resource_field`.
fn not_found_message(resource_field: &str) -> String {
    format!("Policy not found: {resource_field}")
}

/// Assert `reply` is the policy miss quoting `resource_field`, with the bare `policy_id` in
/// the shape's own members.
fn assert_policy_not_found(case: &str, resource_field: &str, policy_id: &str, reply: &Reply) {
    assert_eq!(
        reply.status, 404,
        "case {case:?}: expected 404, got {} {:?}",
        reply.status, reply.json
    );
    assert_eq!(
        reply.code().as_deref(),
        Some("ResourceNotFoundException"),
        "case {case:?}: expected the ResourceNotFoundException error code, got {:?}",
        reply.error_code
    );
    let expected = not_found_message(resource_field);
    assert_eq!(
        reply.json["message"].as_str(),
        Some(expected.as_str()),
        "case {case:?}: expected the message {expected:?}, got {:?}",
        reply.json["message"]
    );
    assert_eq!(
        reply.json["resourceId"].as_str(),
        Some(policy_id),
        "case {case:?}: expected resourceId {policy_id:?}, got {:?}",
        reply.json["resourceId"]
    );
    assert_eq!(
        reply.json["resourceType"].as_str(),
        Some("Policy"),
        "case {case:?}: expected resourceType \"Policy\", got {:?}",
        reply.json["resourceType"]
    );
}

/// The identifier an ARN of `len` characters spells, paired with the resource field and the
/// policy id it carries: the ARN grammar is fixed, so the length is taken up by the id.
fn arn_of_length(len: usize) -> (String, String, String) {
    let prefix = resource_arn("policy", "");
    assert!(
        prefix.len() < len,
        "case an identifier of {len} characters: the ARN prefix {prefix:?} is already that long"
    );
    let id = "a".repeat(len - prefix.len());
    (
        format!("{prefix}{id}"),
        format!("policy/{id}"),
        id,
    )
}

/// RULE: every form and length of a `policyIdentifier` that names no policy is refused with
/// the fixed sentence and the resource field that identifier carries.
#[tokio::test]
async fn an_unresolvable_policy_identifier_states_the_resource_field_it_carries() {
    let emulator = Emulator::new();

    let missing = "nevermintedpolicy1";
    let (longest_identifier, longest_field, longest_id) = arn_of_length(IDENTIFIER_MAX_LEN);
    // (case, identifier sent, resource field the sentence must quote, bare id reported)
    let rows: Vec<(String, String, String, String)> = vec![
        (
            "a slash-spelled ARN naming no policy".to_string(),
            resource_arn("policy", missing),
            format!("policy/{missing}"),
            missing.to_string(),
        ),
        (
            // The other spelling an ARN's resource field admits: the sentence reproduces
            // the field as the identifier spells it.
            "a colon-spelled ARN naming no policy".to_string(),
            engine::emulator_arn(
                "network-security-manager",
                "us-east-1",
                &format!("policy:{missing}"),
            ),
            format!("policy:{missing}"),
            missing.to_string(),
        ),
        (
            "that ARN qualified with a version".to_string(),
            format!("{}:3", resource_arn("policy", missing)),
            format!("policy/{missing}"),
            missing.to_string(),
        ),
        (
            "a bare id naming no policy".to_string(),
            missing.to_string(),
            missing.to_string(),
            missing.to_string(),
        ),
        (
            "another resource type's ARN".to_string(),
            resource_arn("rule", "notapolicyid1"),
            "rule/notapolicyid1".to_string(),
            "notapolicyid1".to_string(),
        ),
        (
            "an ARN of another service entirely".to_string(),
            engine::emulator_arn("other-service", "us-east-1", "policy/foreignpolicy1"),
            "policy/foreignpolicy1".to_string(),
            "foreignpolicy1".to_string(),
        ),
        (
            format!("the shortest identifier the model admits ({IDENTIFIER_MIN_LEN} character)"),
            "x".repeat(IDENTIFIER_MIN_LEN),
            "x".repeat(IDENTIFIER_MIN_LEN),
            "x".repeat(IDENTIFIER_MIN_LEN),
        ),
        (
            format!("the longest identifier the model admits ({IDENTIFIER_MAX_LEN} characters)"),
            longest_identifier,
            longest_field,
            longest_id,
        ),
    ];

    for (case, identifier, resource_field, policy_id) in rows {
        let reply = emulator.get_policy(&identifier).await;
        assert_policy_not_found(&case, &resource_field, &policy_id, &reply);
    }
}

/// RULE: one character past `PolicyIdentifier`'s published maximum is not a lookup at all —
/// the request fails the member's constraint, so the read answers the modelled
/// `ValidationException` (HTTP 400) rather than the not-found sentence.
#[tokio::test]
async fn an_identifier_past_the_modelled_maximum_is_a_validation_failure() {
    let emulator = Emulator::new();
    let (identifier, _, _) = arn_of_length(IDENTIFIER_MAX_LEN + 1);

    let reply = emulator.get_policy(&identifier).await;
    let case = format!("an identifier of {} characters", IDENTIFIER_MAX_LEN + 1);
    assert_eq!(
        reply.status, 400,
        "case {case:?}: expected 400, got {} {:?}",
        reply.status, reply.json
    );
    assert_eq!(
        reply.code().as_deref(),
        Some("ValidationException"),
        "case {case:?}: expected the ValidationException error code, got {:?}",
        reply.error_code
    );
}

/// RULE: the sentence is read from the request that asked, so a policy the lifecycle
/// removed is named by the identifier the caller sent — the published ARN's resource field
/// when that ARN is what was sent, the bare id when that is — while a policy that is still
/// stored is answered, and misses for different identifiers do not borrow each other's.
#[tokio::test]
async fn a_removed_policy_is_named_by_the_identifier_the_request_sent() {
    let emulator = Emulator::new();

    let kept = emulator.create_policy("message-kept-policy").await;
    let kept_id = kept.string_at("policyId");
    let removed = emulator.create_policy("message-removed-policy").await;
    let removed_id = removed.string_at("policyId");
    let removed_arn = removed.string_at("policyArn");

    // The policy reads back while it is stored, so every refusal below is about absence.
    let before = emulator.get_policy(&removed_arn).await;
    assert_eq!(
        before.status, 200,
        "case the policy before it is removed: expected 200, got {} {:?}",
        before.status, before.json
    );

    let deleted = emulator
        .call("DELETE", &format!("/policies/{}", label(&removed_arn)), None)
        .await;
    assert_eq!(
        deleted.status, 204,
        "case removing the policy: expected 204, got {} {:?}",
        deleted.status, deleted.json
    );

    // Every spelling of the removed policy's identifier, each quoted as it was sent.
    let published_field = removed_arn
        .splitn(6, ':')
        .nth(5)
        .expect("the published ARN carries a resource field")
        .to_string();
    for (case, identifier, resource_field) in [
        (
            "the removed policy by its published ARN",
            removed_arn.clone(),
            published_field.clone(),
        ),
        (
            "the removed policy by its bare id",
            removed_id.clone(),
            removed_id.clone(),
        ),
        (
            "the removed policy by its version-qualified ARN",
            format!("{removed_arn}:1"),
            published_field.clone(),
        ),
    ] {
        let reply = emulator.get_policy(&identifier).await;
        assert_policy_not_found(case, &resource_field, &removed_id, &reply);
    }

    // Several reads in flight: each message names the identifier that read asked about, and
    // none of them names the policy that is still stored.
    let other_missing = format!("{removed_id}zz");
    for (identifier, resource_field) in [
        (removed_arn.clone(), published_field.clone()),
        (other_missing.clone(), other_missing.clone()),
        (
            resource_arn("policy", "nosuchpolicyatall1"),
            "policy/nosuchpolicyatall1".to_string(),
        ),
    ] {
        let reply = emulator.get_policy(&identifier).await;
        let case = format!("the miss for {identifier:?} among several reads");
        assert_eq!(
            reply.json["message"].as_str(),
            Some(not_found_message(&resource_field).as_str()),
            "case {case:?}: expected the message {:?}, got {:?}",
            not_found_message(&resource_field),
            reply.json["message"]
        );
        assert!(
            !reply.string_at("message").contains(&kept_id),
            "case {case:?}: the message must not name the stored policy {kept_id:?}, got {:?}",
            reply.json["message"]
        );
    }

    // The refusals changed nothing: the stored policy still reads back.
    let still_there = emulator.get_policy(&kept.string_at("policyArn")).await;
    assert_eq!(
        still_there.status, 200,
        "case the stored policy after every refused read: expected 200, got {} {:?}",
        still_there.status, still_there.json
    );
    assert_eq!(
        still_there.string_at("policyId"),
        kept_id,
        "case the stored policy after every refused read: it must still answer its own id"
    );
}

/// RULE: the sentence belongs to the policy ENTITY, so every call that resolves a
/// `policyIdentifier` states it — the update and the snapshot create as much as the read.
#[tokio::test]
async fn every_call_that_resolves_a_policy_identifier_states_the_same_sentence() {
    let emulator = Emulator::new();

    let stored = emulator.create_policy("message-sibling-policy").await;
    let update_token = stored.string_at("updateToken");

    let missing = "nevermintedsibling1";
    for (case, identifier, resource_field) in [
        (
            "an ARN naming no policy",
            resource_arn("policy", missing),
            format!("policy/{missing}"),
        ),
        (
            "a bare id naming no policy",
            missing.to_string(),
            missing.to_string(),
        ),
    ] {
        let updated = emulator.update_policy(&identifier, &update_token).await;
        assert_policy_not_found(
            &format!("UpdatePolicy on {case}"),
            &resource_field,
            missing,
            &updated,
        );

        let snapshot = emulator.snapshot_policy(&identifier).await;
        assert_policy_not_found(
            &format!("CreatePolicySnapshot on {case}"),
            &resource_field,
            missing,
            &snapshot,
        );
    }

    // The refusals are about the identifier: the stored policy still answers its read.
    let read = emulator.get_policy(&stored.string_at("policyArn")).await;
    assert_eq!(
        read.status, 200,
        "case the stored policy after the refused calls: expected 200, got {} {:?}",
        read.status, read.json
    );
}

/// RULE, contrast: the wording is the POLICY entity's. Another entity's miss quotes the
/// bare id its identifier names, so the policy sentence's resource field must not appear in
/// it.
#[tokio::test]
async fn another_entitys_miss_still_quotes_only_the_bare_id() {
    let emulator = Emulator::new();

    let missing = "nevermintedtemplate1";
    for (case, identifier) in [
        (
            "a template ARN naming no template",
            resource_arn("template", missing),
        ),
        (
            "that template ARN qualified with a version",
            format!("{}:2", resource_arn("template", missing)),
        ),
        ("a bare template id", missing.to_string()),
    ] {
        let reply = emulator.get_template(&identifier).await;
        assert_eq!(
            reply.status, 404,
            "case {case:?}: expected 404, got {} {:?}",
            reply.status, reply.json
        );
        let expected = format!("Template not found: {missing}");
        assert_eq!(
            reply.json["message"].as_str(),
            Some(expected.as_str()),
            "case {case:?}: expected the message {expected:?}, got {:?}",
            reply.json["message"]
        );
    }
}
