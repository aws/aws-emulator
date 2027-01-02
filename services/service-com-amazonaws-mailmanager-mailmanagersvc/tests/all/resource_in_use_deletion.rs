// SPDX-License-Identifier: CC0-1.0

//! Deleting a Mail Manager resource that another stored resource still NAMES, end to end over
//! the wire.
//!
//! RULE: a rule set names the archive an `ArchiveAction` delivers to and the relay a
//! `RelayAction` relays through, and a rule set and a traffic policy both name the address
//! lists a boolean condition evaluates an address against; while such a reference is stored,
//! the delete of the resource it names is REFUSED with the modelled `ConflictException` — the
//! sentence naming the resource and the referring resource's ids, at the client-error status
//! this service's recorded wire answers that refusal at — and the resource is left exactly as it
//! was: readable, and, for an archive, still `ACTIVE`. Once the referring resource is gone, the
//! same delete is served: an empty 200.
//!
//! Every assertion goes through the real request path — `MultiServiceRouter::dispatch` with
//! `awsJson1_0` bodies, `POST /` and `X-Amz-Target: MailManagerSvc.<Operation>` — so what it
//! pins is the emulator's HTTP behaviour, not an internal helper.
//!
//! The tests are tables whose rows span what the rule generalises over: which KIND of resource
//! holds the reference (traffic policy, rule set), which condition list of a rule holds it
//! (`Conditions`, `Unless`), which HANDLE the reference is written with (an id, an ARN, a name,
//! as each referring member's modelled type admits), and how MANY resources hold one.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_mailmanager_mailmanagersvc::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The HTTP status this service's recorded wire answers the in-use refusal at — the
/// client-error status rather than the `@httpError(409)` the modelled `ConflictException`
/// declares, asserted here as the wire status rather than read back out of the
/// implementation.
const IN_USE_STATUS: u16 = 400;

/// The region the test signs for; the ARNs the service returns carry it.
const REGION: &str = "eu-west-1";

/// One emulator holding one MailManager service on one shared engine.
struct Harness {
    router: MultiServiceRouter,
}

impl Harness {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // The signature itself is not under test here, and the fixed test credential below is
        // not this process's signing key.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    /// Call one operation and return `(http status, parsed body)`.
    async fn call(&self, operation: &str, body: Value) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.0")
            .header("x-amz-target", format!("MailManagerSvc.{operation}"))
            // A signed SDK request routes by its SigV4 credential scope, whose 4th field is
            // this service's signing name (`ses`) and whose 3rd is the region the response's
            // ARNs must use.
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20261021/{REGION}/ses/aws4_request, \
                     SignedHeaders=host;x-amz-target, Signature=0000"
                ),
            )
            .body(bytes::Bytes::from(
                serde_json::to_vec(&body).expect("the request body serializes"),
            ))
            .expect("a valid HTTP request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            json!({})
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// Call one operation that must be served, and return its body.
    async fn served(&self, case: &str, operation: &str, body: Value) -> Value {
        let (status, out) = self.call(operation, body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected {operation} to answer 200, got {status} {out:?}"
        );
        out
    }

    /// Create an address list and return `(AddressListId, AddressListArn)`.
    async fn create_address_list(&self, case: &str, name: &str) -> (String, String) {
        let created = self
            .served(case, "CreateAddressList", json!({ "AddressListName": name }))
            .await;
        let id = member(case, &created, "AddressListId");
        let read = self
            .served(case, "GetAddressList", json!({ "AddressListId": &id }))
            .await;
        let arn = member(case, &read, "AddressListArn");
        (id, arn)
    }

    /// Create an archive and return `(ArchiveId, ArchiveArn)`.
    async fn create_archive(&self, case: &str, name: &str) -> (String, String) {
        let created = self
            .served(
                case,
                "CreateArchive",
                json!({ "ArchiveName": name, "Retention": { "RetentionPeriod": "SIX_MONTHS" } }),
            )
            .await;
        let id = member(case, &created, "ArchiveId");
        let read = self
            .served(case, "GetArchive", json!({ "ArchiveId": &id }))
            .await;
        let arn = member(case, &read, "ArchiveArn");
        (id, arn)
    }

    /// Create a relay and return `(RelayId, RelayArn)`.
    async fn create_relay(&self, case: &str, name: &str) -> (String, String) {
        let created = self
            .served(
                case,
                "CreateRelay",
                json!({
                    "RelayName": name,
                    "ServerName": "smtp.example.com",
                    "ServerPort": 587,
                    "Authentication": { "NoAuthentication": {} },
                }),
            )
            .await;
        let id = member(case, &created, "RelayId");
        let read = self.served(case, "GetRelay", json!({ "RelayId": &id })).await;
        let arn = member(case, &read, "RelayArn");
        (id, arn)
    }

    /// Create a rule set carrying `rules` and return its `RuleSetId`.
    async fn create_rule_set(&self, case: &str, name: &str, rules: Value) -> String {
        let created = self
            .served(
                case,
                "CreateRuleSet",
                json!({ "RuleSetName": name, "Rules": rules }),
            )
            .await;
        member(case, &created, "RuleSetId")
    }

    /// Create a traffic policy whose one statement evaluates the recipient against
    /// `address_list_arn`, and return its `TrafficPolicyId`.
    async fn create_traffic_policy(&self, case: &str, name: &str, address_list_arn: &str) -> String {
        let created = self
            .served(
                case,
                "CreateTrafficPolicy",
                json!({
                    "TrafficPolicyName": name,
                    "DefaultAction": "DENY",
                    "PolicyStatements": [{
                        "Conditions": [is_in_address_list_condition(address_list_arn)],
                        "Action": "ALLOW",
                    }],
                }),
            )
            .await;
        member(case, &created, "TrafficPolicyId")
    }
}

/// One string member of a served body, failing the test when it is not there.
fn member(case: &str, body: &Value, name: &str) -> String {
    body[name]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no {name} in {body:?}"))
        .to_string()
}

/// The wire error code of a failure body: the `__type` member, without its namespace.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .or_else(|| body.get("Code").and_then(Value::as_str))
        .unwrap_or("<no __type>")
        .split('#')
        .next_back()
        .unwrap_or_default()
        .to_string()
}

/// The message of a failure body, whichever casing the plane that answered uses.
fn error_message(body: &Value) -> String {
    body.get("Message")
        .or_else(|| body.get("message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// A boolean condition that evaluates the recipient against one address list — the one
/// condition that names an address list, on both surfaces that have one: a traffic policy's
/// `IngressIsInAddressList` and a rule's `RuleIsInAddressList`
/// (`smithy_query(query="shape",shape="IngressIsInAddressList,RuleIsInAddressList")`), which
/// carry the same members and therefore the same body.
fn is_in_address_list_condition(address_list_arn: &str) -> Value {
    json!({
        "BooleanExpression": {
            "Evaluate": {
                "IsInAddressList": {
                    "Attribute": "RECIPIENT",
                    "AddressLists": [address_list_arn],
                }
            },
            "Operator": "IS_TRUE",
        }
    })
}

/// Assert one answer is the in-use refusal, worded `expected`.
fn assert_in_use(case: &str, status: u16, body: &Value, expected: &str) {
    assert_eq!(
        status, IN_USE_STATUS,
        "case {case:?}: expected the in-use refusal's status, got {status} {body:?}"
    );
    assert_eq!(
        error_code(body),
        "ConflictException",
        "case {case:?}: unexpected error code, got {body:?}"
    );
    assert_eq!(
        error_message(body),
        expected,
        "case {case:?}: unexpected refusal message, got {body:?}"
    );
}

/// RULE: an address list a stored traffic policy or rule set still evaluates an address against
/// is not deleted — the delete is refused naming the referring resources, the list stays
/// readable, and the same delete is served once the reference is gone.
///
/// The rows span the resources that can hold the reference and, for a rule set, both condition
/// lists a rule carries: `Conditions` and the "unless conditions" of `Unless`
/// (`smithy_query(query="shape",shape="Rule")`).
#[tokio::test]
async fn an_address_list_a_policy_or_rule_set_names_is_not_deleted_until_the_reference_is_gone() {
    // (case, the kind as the refusal spells it, how the referrer is created, how it is deleted)
    enum Referrer {
        TrafficPolicy,
        RuleSetConditions,
        RuleSetUnless,
    }
    let rows: [(&str, &str, Referrer); 3] = [
        (
            "a traffic policy statement",
            "TrafficPolicy",
            Referrer::TrafficPolicy,
        ),
        (
            "a rule set's Conditions",
            "RuleSet",
            Referrer::RuleSetConditions,
        ),
        ("a rule set's Unless", "RuleSet", Referrer::RuleSetUnless),
    ];

    for (index, (case, kind, referrer)) in rows.into_iter().enumerate() {
        let harness = Harness::new();
        let (address_list_id, address_list_arn) = harness
            .create_address_list(case, &format!("in-use-{index}"))
            .await;

        let (referrer_id, referrer_delete) = match referrer {
            Referrer::TrafficPolicy => (
                harness
                    .create_traffic_policy(case, &format!("policy-{index}"), &address_list_arn)
                    .await,
                "DeleteTrafficPolicy",
            ),
            Referrer::RuleSetConditions => (
                harness
                    .create_rule_set(
                        case,
                        &format!("ruleset-{index}"),
                        json!([{
                            "Name": "gate",
                            "Conditions": [is_in_address_list_condition(&address_list_arn)],
                            "Actions": [{ "Drop": {} }],
                        }]),
                    )
                    .await,
                "DeleteRuleSet",
            ),
            Referrer::RuleSetUnless => (
                harness
                    .create_rule_set(
                        case,
                        &format!("ruleset-{index}"),
                        json!([{
                            "Name": "gate",
                            "Conditions": [],
                            "Unless": [is_in_address_list_condition(&address_list_arn)],
                            "Actions": [{ "Drop": {} }],
                        }]),
                    )
                    .await,
                "DeleteRuleSet",
            ),
        };

        let (status, out) = harness
            .call(
                "DeleteAddressList",
                json!({ "AddressListId": &address_list_id }),
            )
            .await;
        assert_in_use(
            case,
            status,
            &out,
            &format!(
                "AddressList {address_list_id} is in use by {kind}(s) with id(s) {referrer_id}"
            ),
        );

        // The refused delete wrote nothing: the list is still there to read.
        let read = harness
            .served(
                case,
                "GetAddressList",
                json!({ "AddressListId": &address_list_id }),
            )
            .await;
        assert_eq!(
            read["AddressListId"].as_str(),
            Some(address_list_id.as_str()),
            "case {case:?}: the refused list must still resolve, got {read:?}"
        );

        // Take the reference out, and the very same delete is served.
        let request = match referrer_delete {
            "DeleteTrafficPolicy" => json!({ "TrafficPolicyId": &referrer_id }),
            _ => json!({ "RuleSetId": &referrer_id }),
        };
        harness.served(case, referrer_delete, request).await;
        let (status, out) = harness
            .call(
                "DeleteAddressList",
                json!({ "AddressListId": &address_list_id }),
            )
            .await;
        assert_eq!(
            (status, &out),
            (200, &json!({})),
            "case {case:?}: the delete must be served once nothing names the list, got {status} \
             {out:?}"
        );
        let (status, out) = harness
            .call(
                "GetAddressList",
                json!({ "AddressListId": &address_list_id }),
            )
            .await;
        assert_eq!(
            error_code(&out),
            "ResourceNotFoundException",
            "case {case:?}: the deleted list must be gone, got {status} {out:?}"
        );
    }
}

/// RULE: the refusal names EVERY resource that holds a reference, in one sentence whose `id(s)`
/// is the ids of those resources.
#[tokio::test]
async fn the_refusal_names_every_traffic_policy_that_holds_the_reference() {
    let case = "two traffic policies naming one address list";
    let harness = Harness::new();
    let (address_list_id, address_list_arn) = harness.create_address_list(case, "shared").await;
    let mut referrers: [String; 2] = [
        harness
            .create_traffic_policy(case, "policy-a", &address_list_arn)
            .await,
        harness
            .create_traffic_policy(case, "policy-b", &address_list_arn)
            .await,
    ];
    // The refusal walks the store's one stable order, which is the order of the ids.
    referrers.sort();

    let (status, out) = harness
        .call(
            "DeleteAddressList",
            json!({ "AddressListId": &address_list_id }),
        )
        .await;
    assert_in_use(
        case,
        status,
        &out,
        &format!(
            "AddressList {address_list_id} is in use by TrafficPolicy(s) with id(s) {}",
            referrers.join(", ")
        ),
    );
}

/// RULE: an archive a stored rule set still delivers to is not marked for deletion — the delete
/// is refused naming the rule set, the archive stays `ACTIVE`, and once the rule set is gone the
/// same delete is served and moves the archive to `PENDING_DELETION`.
///
/// The rows span the handles `ArchiveAction$TargetArchive` may carry: it is a `NameOrArn`
/// (`smithy_query(query="shape",shape="ArchiveAction")`), so an `ArchiveId`, an archive ARN and
/// an `ArchiveName` all name the same archive.
#[tokio::test]
async fn an_archive_a_rule_set_delivers_to_is_not_deleted_until_the_rule_set_is_gone() {
    // Which handle the action writes: the three a `NameOrArn` may carry.
    enum ArchiveHandle {
        Id,
        Arn,
        Name,
    }
    let rows: [(&str, ArchiveHandle); 3] = [
        ("TargetArchive as the ArchiveId", ArchiveHandle::Id),
        ("TargetArchive as the archive ARN", ArchiveHandle::Arn),
        ("TargetArchive as the ArchiveName", ArchiveHandle::Name),
    ];

    for (index, (case, handle_kind)) in rows.into_iter().enumerate() {
        let harness = Harness::new();
        let name = format!("archived-{index}");
        let (archive_id, archive_arn) = harness.create_archive(case, &name).await;
        let handle = match handle_kind {
            ArchiveHandle::Id => archive_id.clone(),
            ArchiveHandle::Arn => archive_arn.clone(),
            ArchiveHandle::Name => name.clone(),
        };
        let rule_set_id = harness
            .create_rule_set(
                case,
                &format!("archiver-{index}"),
                json!([{
                    "Name": "archive-it",
                    "Actions": [{ "Archive": { "TargetArchive": handle } }],
                }]),
            )
            .await;

        let (status, out) = harness
            .call("DeleteArchive", json!({ "ArchiveId": &archive_id }))
            .await;
        assert_in_use(
            case,
            status,
            &out,
            &format!("Archive <{archive_id}> is in use by ruleset with id <{rule_set_id}>."),
        );

        // The refused delete changed no state: the archive still takes the mail that rule set
        // archives.
        let read = harness
            .served(case, "GetArchive", json!({ "ArchiveId": &archive_id }))
            .await;
        assert_eq!(
            read["ArchiveState"].as_str(),
            Some("ACTIVE"),
            "case {case:?}: a refused delete must leave the archive ACTIVE, got {read:?}"
        );

        harness
            .served(case, "DeleteRuleSet", json!({ "RuleSetId": &rule_set_id }))
            .await;
        let (status, out) = harness
            .call("DeleteArchive", json!({ "ArchiveId": &archive_id }))
            .await;
        assert_eq!(
            (status, &out),
            (200, &json!({})),
            "case {case:?}: the delete must be served once no rule set names the archive, got \
             {status} {out:?}"
        );
        let read = harness
            .served(case, "GetArchive", json!({ "ArchiveId": &archive_id }))
            .await;
        assert_eq!(
            read["ArchiveState"].as_str(),
            Some("PENDING_DELETION"),
            "case {case:?}: the served delete must move the archive to pending deletion, got \
             {read:?}"
        );
    }
}

/// RULE: a relay a stored rule set still relays through is not deleted — the delete is refused
/// naming the rule set, the relay stays readable, and once the rule set is gone the same delete
/// is served.
///
/// The rows span the handles `RelayAction$Relay` may carry: it is an `IdOrArn`
/// (`smithy_query(query="shape",shape="RelayAction")`), so a `RelayId` and a relay ARN both name
/// the same relay.
#[tokio::test]
async fn a_relay_a_rule_set_relays_through_is_not_deleted_until_the_rule_set_is_gone() {
    // Which handle the action writes: the two an `IdOrArn` may carry.
    enum RelayHandle {
        Id,
        Arn,
    }
    let rows: [(&str, RelayHandle); 2] = [
        ("Relay as the RelayId", RelayHandle::Id),
        ("Relay as the relay ARN", RelayHandle::Arn),
    ];

    for (index, (case, handle_kind)) in rows.into_iter().enumerate() {
        let harness = Harness::new();
        let (relay_id, relay_arn) = harness
            .create_relay(case, &format!("relayed-{index}"))
            .await;
        let handle = match handle_kind {
            RelayHandle::Id => relay_id.clone(),
            RelayHandle::Arn => relay_arn.clone(),
        };
        let rule_set_id = harness
            .create_rule_set(
                case,
                &format!("relayer-{index}"),
                json!([{
                    "Name": "relay-it",
                    "Actions": [{ "Relay": { "Relay": handle } }],
                }]),
            )
            .await;

        let (status, out) = harness
            .call("DeleteRelay", json!({ "RelayId": &relay_id }))
            .await;
        assert_in_use(
            case,
            status,
            &out,
            &format!("Relay <{relay_id}> is in use by ruleset with id <{rule_set_id}>."),
        );

        // The refused delete removed nothing: the relay still reports the destination it was
        // created with.
        let read = harness
            .served(case, "GetRelay", json!({ "RelayId": &relay_id }))
            .await;
        assert_eq!(
            (read["RelayId"].as_str(), read["ServerPort"].as_i64()),
            (Some(relay_id.as_str()), Some(587)),
            "case {case:?}: the refused relay must still resolve, got {read:?}"
        );

        harness
            .served(case, "DeleteRuleSet", json!({ "RuleSetId": &rule_set_id }))
            .await;
        let (status, out) = harness
            .call("DeleteRelay", json!({ "RelayId": &relay_id }))
            .await;
        assert_eq!(
            (status, &out),
            (200, &json!({})),
            "case {case:?}: the delete must be served once no rule set names the relay, got \
             {status} {out:?}"
        );
        let (status, out) = harness.call("GetRelay", json!({ "RelayId": &relay_id })).await;
        assert_eq!(
            error_code(&out),
            "ResourceNotFoundException",
            "case {case:?}: the deleted relay must be gone, got {status} {out:?}"
        );
    }
}

/// RULE (the other side of it): only a reference to THIS resource refuses its delete, so a
/// resource nothing names, and one whose neighbour of the same kind is the one named, are
/// deleted as before.
#[tokio::test]
async fn a_resource_no_stored_reference_names_is_deleted() {
    let harness = Harness::new();

    // An address list named by nobody, beside one a traffic policy and a rule set both name.
    let (named_list, named_list_arn) = harness.create_address_list("control", "named").await;
    let (free_list, _) = harness.create_address_list("control", "free").await;
    harness
        .create_traffic_policy("control", "policy", &named_list_arn)
        .await;

    // An archive and a relay named by a rule set that names the OTHER one of each kind.
    let (named_archive, _) = harness.create_archive("control", "named-archive").await;
    let (free_archive, _) = harness.create_archive("control", "free-archive").await;
    let (named_relay, _) = harness.create_relay("control", "named-relay").await;
    let (free_relay, _) = harness.create_relay("control", "free-relay").await;
    harness
        .create_rule_set(
            "control",
            "namer",
            json!([{
                "Name": "names-the-others",
                "Conditions": [is_in_address_list_condition(&named_list_arn)],
                "Actions": [
                    { "Archive": { "TargetArchive": &named_archive } },
                    { "Relay": { "Relay": &named_relay } },
                ],
            }]),
        )
        .await;

    // (case, operation, request) — each naming a resource no stored reference points at.
    let rows: [(&str, &str, Value); 3] = [
        (
            "an address list nothing names",
            "DeleteAddressList",
            json!({ "AddressListId": &free_list }),
        ),
        (
            "an archive no rule set delivers to",
            "DeleteArchive",
            json!({ "ArchiveId": &free_archive }),
        ),
        (
            "a relay no rule set relays through",
            "DeleteRelay",
            json!({ "RelayId": &free_relay }),
        ),
    ];
    for (case, operation, request) in rows {
        let (status, out) = harness.call(operation, request).await;
        assert_eq!(
            (status, &out),
            (200, &json!({})),
            "case {case:?}: expected {operation} to be served, got {status} {out:?}"
        );
    }

    // And the resources the references DO name are still refused, so the control above is not
    // the guard being off.
    for (case, operation, request) in [
        (
            "the named address list",
            "DeleteAddressList",
            json!({ "AddressListId": &named_list }),
        ),
        (
            "the named archive",
            "DeleteArchive",
            json!({ "ArchiveId": &named_archive }),
        ),
        (
            "the named relay",
            "DeleteRelay",
            json!({ "RelayId": &named_relay }),
        ),
    ] {
        let (status, out) = harness.call(operation, request).await;
        assert_eq!(
            status, IN_USE_STATUS,
            "case {case:?}: expected {operation} to be refused, got {status} {out:?}"
        );
    }
}
