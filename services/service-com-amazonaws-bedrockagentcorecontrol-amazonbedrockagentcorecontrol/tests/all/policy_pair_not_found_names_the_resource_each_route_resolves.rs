// SPDX-License-Identifier: CC0-1.0

//! Which of the two resources a policy route's path carries its 404 names.
//!
//! A policy route addresses a PAIR: the engine and the policy nested in it
//! (`/policy-engines/{policyEngineId}/policies/{policyId}`, `smithy_query(query="operation",
//! operation="GetPolicy,UpdatePolicy,DeletePolicy")`), and both ids are `@httpLabel` members,
//! so a refusal has two resources it could name.
//!
//! The rule under test, one sentence: a route addressed TO one policy reports the modelled 404
//! for the POLICY, named by the `policyId` the request carried, whichever half of the path
//! failed to resolve — the engine id routes the lookup to the engine that evaluates the
//! policy, so an engine this account holds none under and an engine carrying no policy of
//! that id are one absence — while a route addressed to the ENGINE itself, or to the policy
//! COLLECTION it holds, reports the engine.
//!
//! The rows differ along what the rule generalises over: which route asked (both reads of
//! the pair, the update and the delete), which half of the pair is absent (the engine, the
//! policy, both, or neither because the policy belongs to ANOTHER engine of the account), and
//! the
//! spelling of the ids the path carries (`ResourceId` is 12..59 with
//! `^[A-Za-z][A-Za-z0-9_]*-[a-z0-9_]{10}$`: the shortest id the pattern admits, one
//! carrying underscores, and one at the top of the length range). The control rows drive the
//! routes addressed to the engine and to its policy collection, so no row can pass by naming
//! the policy everywhere.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The Region the rows are signed for.
const REGION: &str = "us-east-1";

fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::default();
    router.register_service(EmulatedService::new(engine));
    router
}

/// One answer: the HTTP status and the parsed body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The error code `restJson1` puts in the body's `__type`.
    fn error_code(&self) -> String {
        self.body
            .get("__type")
            .and_then(Value::as_str)
            .unwrap_or("<no __type>")
            .rsplit('#')
            .next()
            .unwrap_or_default()
            .to_string()
    }

    fn text(&self, member: &str) -> String {
        self.body
            .get(member)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }
}

async fn send(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> Answer {
    let payload = body.map_or_else(Bytes::new, |value| {
        Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
    });
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/bedrock-agentcore/\
                 aws4_request, SignedHeaders=host, Signature=abc"
            ),
        )
        .header("host", "bedrock-agentcore-control.amazonaws.com");
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request.body(payload).expect("a well-formed request");
    let response = router.dispatch(request).await;
    Answer {
        status: response.status().as_u16(),
        body: if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        },
    }
}

/// A Cedar definition: `CedarPolicy$statement` is 35..10000 characters, and its resource
/// position is constrained to a resource type
/// (`smithy_query(query="shape",shape="CedarPolicy")`).
fn cedar_definition(action: &str) -> Value {
    json!({"cedar": {
        "statement": format!(
            "permit(principal, action == Action::\"{action}\", resource is AgentCore::Gateway);"
        ),
    }})
}

/// The sentence the plane words a missing policy engine in; the only variable part is the
/// id the path carried. Reported by the routes addressed to the ENGINE itself and to the
/// policy COLLECTION it holds.
fn engine_not_found(policy_engine_id: &str) -> String {
    format!("Policy engine with ID {policy_engine_id} not found")
}

/// The sentence the plane words a missing policy in. Reported by every route addressed TO
/// one policy.
fn policy_not_found(policy_id: &str) -> String {
    format!("Policy with ID {policy_id} not found")
}

/// Which half of the pair a row makes absent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Absent {
    /// The engine the path names does not exist; the policy id is anything.
    Engine,
    /// The engine exists and holds no policy of that id.
    Policy,
    /// Neither exists.
    Both,
    /// Both exist, but the policy belongs to another engine of the account.
    PolicyOfAnotherEngine,
}

/// The route a row asks on: the two reads of the pair, the update and the delete.
#[derive(Debug, Clone, Copy)]
enum Route {
    Get,
    GetSummary,
    Update,
    Delete,
}

impl Route {
    fn method(self) -> &'static str {
        match self {
            Self::Get | Self::GetSummary => "GET",
            Self::Update => "PATCH",
            Self::Delete => "DELETE",
        }
    }

    fn uri(self, policy_engine_id: &str, policy_id: &str) -> String {
        match self {
            Self::Get | Self::Update | Self::Delete => {
                format!("/policy-engines/{policy_engine_id}/policies/{policy_id}")
            }
            Self::GetSummary => {
                format!("/policy-engines/{policy_engine_id}/policy-summaries/{policy_id}")
            }
        }
    }

    /// The body the route carries, for the one route of the four that takes one.
    /// `UpdatePolicy$description` is the PATCH wrapper `UpdatedDescription`
    /// (`smithy_query(query="shape",shape="UpdatedDescription")`), so the change is carried
    /// in its `optionalValue`.
    fn body(self) -> Option<Value> {
        match self {
            Self::Update => Some(json!({
                "description": {"optionalValue": "a change nothing can apply"},
            })),
            Self::Get | Self::GetSummary | Self::Delete => None,
        }
    }
}

/// Every route addressed TO one policy reports the modelled 404 naming the POLICY whichever
/// half of the path is the gap — while the routes addressed to the ENGINE and to its policy
/// COLLECTION name the engine, so the two resources stay distinguishable.
#[tokio::test]
async fn a_policy_route_names_the_policy_it_is_addressed_to() {
    // Ids `ResourceId` admits that no resource of the account carries, so every refusal is
    // the handler's own lookup rather than the boundary constraint walk.
    let unknown_ids: [&str; 3] = [
        "A-0123456789",
        "Missing_resource-abcdefghij",
        "Engine_with_a_long_but_valid_name_for_account-zz00zz00zz",
    ];

    for unknown in unknown_ids {
        let router = router();
        let holding = send(
            &router,
            "POST",
            "/policy-engines",
            Some(&json!({"name": "Holding_engine"})),
        )
        .await;
        assert_eq!(
            holding.status, 202,
            "setup {unknown:?}: the holding engine must be created, got {} ({})",
            holding.status, holding.body
        );
        let holding_id = holding.text("policyEngineId");
        let other = send(
            &router,
            "POST",
            "/policy-engines",
            Some(&json!({"name": "Other_engine"})),
        )
        .await;
        assert_eq!(
            other.status, 202,
            "setup {unknown:?}: the second engine must be created, got {} ({})",
            other.status, other.body
        );
        let other_id = other.text("policyEngineId");
        let created = send(
            &router,
            "POST",
            &format!("/policy-engines/{holding_id}/policies"),
            Some(&json!({
                "name": "HeldPolicy",
                "definition": cedar_definition("invokeTool"),
            })),
        )
        .await;
        assert_eq!(
            created.status, 202,
            "setup {unknown:?}: the policy must be created, got {} ({})",
            created.status, created.body
        );
        let held_policy = created.text("policyId");

        for absent in [
            Absent::Engine,
            Absent::Policy,
            Absent::Both,
            Absent::PolicyOfAnotherEngine,
        ] {
            let (engine_id, policy_id) = match absent {
                Absent::Engine => (unknown.to_string(), held_policy.clone()),
                Absent::Policy => (holding_id.clone(), unknown.to_string()),
                Absent::Both => (unknown.to_string(), unknown.to_string()),
                Absent::PolicyOfAnotherEngine => (other_id.clone(), held_policy.clone()),
            };

            for route in [Route::Get, Route::GetSummary, Route::Update, Route::Delete] {
                let case = format!("{unknown:?}/{absent:?}/{route:?}");
                let refused = send(
                    &router,
                    route.method(),
                    &route.uri(&engine_id, &policy_id),
                    route.body().as_ref(),
                )
                .await;
                let expected = policy_not_found(&policy_id);
                assert_eq!(
                    (
                        refused.status,
                        refused.error_code(),
                        refused.text("message")
                    ),
                    (404, "ResourceNotFoundException".to_string(), expected.clone()),
                    "case {case}: expected HTTP 404 ResourceNotFoundException {expected:?}, \
                     got {} ({})",
                    refused.status,
                    refused.body
                );
            }
        }

        // None of those refusals touched the policy that IS held: it still reads back
        // through the engine that holds it.
        let still_there = send(
            &router,
            "GET",
            &format!("/policy-engines/{holding_id}/policies/{held_policy}"),
            None,
        )
        .await;
        assert_eq!(
            still_there.status, 200,
            "case {unknown:?}: the held policy is still readable, got {} ({})",
            still_there.status, still_there.body
        );

        // And the routes addressed to the ENGINE still name the engine: its own read, and a
        // create addressed to the policy COLLECTION it holds. The two resources are reported
        // apart, each by the route that asks for it.
        let engine_read = send(&router, "GET", &format!("/policy-engines/{unknown}"), None).await;
        assert_eq!(
            (engine_read.status, engine_read.text("message")),
            (404, engine_not_found(unknown)),
            "case {unknown:?}: a read of the engine itself names the engine, got {} ({})",
            engine_read.status,
            engine_read.body
        );
        let into_collection = send(
            &router,
            "POST",
            &format!("/policy-engines/{unknown}/policies"),
            Some(&json!({
                "name": "PolicyForNoEngine",
                "definition": cedar_definition("invokeTool"),
            })),
        )
        .await;
        assert_eq!(
            (into_collection.status, into_collection.text("message")),
            (404, engine_not_found(unknown)),
            "case {unknown:?}: a create addressed to the engine's policy collection names the \
             engine, got {} ({})",
            into_collection.status,
            into_collection.body
        );
    }
}
