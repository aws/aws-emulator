// SPDX-License-Identifier: CC0-1.0

//! The decision the CALLER's own identity-based policies take about a call that
//! names ONE MSK CONFIGURATION, driven end to end over the same
//! `MultiServiceRouter` the emulator serves from (the shared `kafka_harness`), with
//! the IAM role and the STS session written through those services' own stores — as
//! `iam:CreateRole`, `iam:PutRolePolicy` and `sts:AssumeRole` write them.
//!
//! RULE under test: every `kafka:<ApiName>` a request asks for over one
//! configuration is authorized against the configuration ARN that request carries,
//! before the configuration is read or changed — so a call the calling principal's
//! identity-based policies do not permit is refused `AccessDeniedException` (403)
//! carrying IAM's own sentence about the principal that signed, the action and that
//! ARN, and nothing it would have read or written happens. Which sentence is IAM's
//! order: a document that explicitly DENIES the action refuses the call whatever
//! else is in force, and a call no readable document ALLOWS falls to IAM's default
//! deny, whose sentence names the action nothing granted. Because the decision is
//! scoped to the ARN, a grant covering one configuration does not cover another.
//!
//! The rows differ along what the rule generalises over: which OPERATION of the
//! family is called (the two readers, the revision listing, the append and the
//! delete), which actions the stored document names (exactly this one, every action
//! of the service, another action of it), which resource it is scoped to (every
//! resource, the configuration addressed, a SIBLING configuration of the same
//! account), and whether a `Deny` sits beside an `Allow`.

use serde_json::{json, Value};

use super::kafka_harness::{
    given_assumed_role_session, given_role_inline_policy, pct, Emulator, Reply, ACCOUNT,
    DEFAULT_ACCESS_KEY_ID, REGION,
};

/// The role the rows below sign as, the session's name, and the access key id that
/// session was minted for.
const ROLE: &str = "kafka-configuration-gate-caller";
const SESSION: &str = "configuration-gate-session";
const SESSION_KEY_ID: &str = "ASIACONFIGGATE000001";

/// A configuration identifier of the form this service mints, for an ARN naming a
/// configuration no registry of this emulator holds.
const GHOST_ID: &str = "11111111-2222-4333-8444-555555555555-1";

/// The wire code and status an authorization refusal carries, spelled out here
/// rather than read from the service so a drift in its own constants fails this
/// suite.
const ACCESS_DENIED_CODE: &str = "AccessDeniedException";
const ACCESS_DENIED_STATUS: u16 = 403;

/// The clause IAM closes a refusal that rests on one of the principal's OWN
/// documents with — the half of the sentence that says a document refused the call,
/// which no other decision's sentence carries.
const EXPLICIT_DENY_CLAUSE: &str = "with an explicit deny in an identity-based policy";

/// The `server.properties` body every configuration of this suite is created with,
/// and the one an append submits: a property Amazon MSK configures, so nothing here
/// is refused for its body.
const FIRST_PROPERTIES: &[u8] = b"auto.create.topics.enable=true\n";
const APPENDED_PROPERTIES: &[u8] = b"auto.create.topics.enable=false\n";

/// The state a configuration this endpoint holds reports while no delete of it has
/// been accepted, and the revision a configuration reports right after its create.
const ACTIVE: &str = "ACTIVE";
const FIRST_REVISION: i64 = 1;

/// What the gate answers one row: the refusal a readable document's explicit `Deny`
/// leaves, the refusal of a call no readable document allows, or the operation's own
/// answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Gate {
    ExplicitDeny,
    NoGrant,
    Served,
}

/// One operation of the configuration family, as this suite calls it.
struct Call {
    /// The API name, which is also what the IAM action it asks for is built from.
    operation: &'static str,
    method: &'static str,
    /// What follows the configuration ARN in the operation's URI.
    suffix: &'static str,
    body: Option<Value>,
    /// Whether the call CHANGES the configuration it names, so a refusal of it has
    /// state to leave untouched.
    mutating: bool,
}

impl Call {
    /// The IAM action this call asks for: `kafka:<ApiName>`.
    fn action(&self) -> String {
        format!("kafka:{}", self.operation)
    }

    /// The URI that addresses `arn` — the ARN travels in a path label, so it is
    /// percent-encoded.
    fn uri(&self, arn: &str) -> String {
        format!("/v1/configurations/{}{}", pct(arn), self.suffix)
    }
}

/// Every operation that names one configuration by `Arn`, as the model binds them.
fn calls() -> Vec<Call> {
    vec![
        Call {
            operation: "DescribeConfiguration",
            method: "GET",
            suffix: "",
            body: None,
            mutating: false,
        },
        Call {
            operation: "DescribeConfigurationRevision",
            method: "GET",
            suffix: "/revisions/1",
            body: None,
            mutating: false,
        },
        Call {
            operation: "ListConfigurationRevisions",
            method: "GET",
            suffix: "/revisions",
            body: None,
            mutating: false,
        },
        Call {
            operation: "UpdateConfiguration",
            method: "PUT",
            suffix: "",
            body: Some(json!({
                "serverProperties": ::aws_smithy_types::base64::encode(APPENDED_PROPERTIES),
            })),
            mutating: true,
        },
        Call {
            operation: "DeleteConfiguration",
            method: "DELETE",
            suffix: "",
            body: None,
            mutating: true,
        },
    ]
}

/// The sentence IAM refuses a request an identity-based document explicitly denies
/// with: fixed text around the principal that signed, the action and the resource.
fn explicit_deny_message(principal: &str, action: &str, resource: &str) -> String {
    format!(
        "User: {principal} is not authorized to perform: {action} on resource: {resource} \
         {EXPLICIT_DENY_CLAUSE}"
    )
}

/// The sentence IAM refuses a request no readable document ALLOWS with — its default
/// deny, which closes by naming the action nothing granted rather than a document.
fn no_grant_message(principal: &str, action: &str, resource: &str) -> String {
    format!(
        "User: {principal} is not authorized to perform: {action} on resource: {resource} \
         because no identity-based policy allows the {action} action"
    )
}

/// The sentence the gate refuses `call` on `target` with for a row, and `None` for a
/// row it serves.
fn gate_message(gate: Gate, principal: &str, call: &Call, target: &str) -> Option<String> {
    match gate {
        Gate::ExplicitDeny => Some(explicit_deny_message(principal, &call.action(), target)),
        Gate::NoGrant => Some(no_grant_message(principal, &call.action(), target)),
        Gate::Served => None,
    }
}

/// The documents one call is decided under, each with the answer the gate owes it.
/// `target` is the configuration the call addresses and `sibling` another
/// configuration of the same account, so a row can scope a statement to either.
fn documents(call: &Call, target: &str, sibling: &str) -> Vec<(&'static str, Option<Value>, Gate)> {
    let action = call.action();
    vec![
        ("no policy at all", None, Gate::NoGrant),
        (
            "a deny of exactly this action on every resource",
            Some(json!({
                "Version": "2012-10-17",
                "Statement": [{ "Effect": "Deny", "Action": action, "Resource": "*" }],
            })),
            Gate::ExplicitDeny,
        ),
        (
            "a deny of every action of this service",
            Some(json!({
                "Version": "2012-10-17",
                "Statement": [{ "Effect": "Deny", "Action": "kafka:*", "Resource": "*" }],
            })),
            Gate::ExplicitDeny,
        ),
        (
            "a deny scoped to the configuration the request names",
            Some(json!({
                "Version": "2012-10-17",
                "Statement": [{ "Effect": "Deny", "Action": action, "Resource": target }],
            })),
            Gate::ExplicitDeny,
        ),
        (
            "a deny beside an allow of the same action",
            Some(json!({
                "Version": "2012-10-17",
                "Statement": [
                    { "Effect": "Allow", "Action": action, "Resource": "*" },
                    { "Effect": "Deny", "Action": action, "Resource": "*" },
                ],
            })),
            Gate::ExplicitDeny,
        ),
        (
            "a deny of another action of this service",
            Some(json!({
                "Version": "2012-10-17",
                "Statement": [
                    { "Effect": "Deny", "Action": "kafka:CreateConfiguration", "Resource": "*" }
                ],
            })),
            Gate::NoGrant,
        ),
        (
            "an allow of another action of this service",
            Some(json!({
                "Version": "2012-10-17",
                "Statement": [
                    { "Effect": "Allow", "Action": "kafka:CreateConfiguration", "Resource": "*" }
                ],
            })),
            Gate::NoGrant,
        ),
        (
            "an allow of this action scoped to a sibling configuration",
            Some(json!({
                "Version": "2012-10-17",
                "Statement": [{ "Effect": "Allow", "Action": action, "Resource": sibling }],
            })),
            Gate::NoGrant,
        ),
        (
            "an allow of this action scoped to the configuration the request names",
            Some(json!({
                "Version": "2012-10-17",
                "Statement": [{ "Effect": "Allow", "Action": action, "Resource": target }],
            })),
            Gate::Served,
        ),
        (
            "an allow of this action on every resource",
            Some(json!({
                "Version": "2012-10-17",
                "Statement": [{ "Effect": "Allow", "Action": action, "Resource": "*" }],
            })),
            Gate::Served,
        ),
        (
            "an allow of every action of this service",
            Some(json!({
                "Version": "2012-10-17",
                "Statement": [{ "Effect": "Allow", "Action": "kafka:*", "Resource": "*" }],
            })),
            Gate::Served,
        ),
    ]
}

/// What `DescribeConfiguration` reports for `arn` to the account's own credential,
/// which no document denies: the state the configuration is in and the revision it
/// reports as its latest — what a refused call must have left alone.
async fn held_state(emulator: &Emulator, arn: &str, case: &str) -> (String, i64) {
    let reply = emulator.describe_configuration(arn).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected the configuration to still be readable, got {} {}",
        reply.status, reply.body
    );
    let state = reply
        .at("/state")
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: DescribeConfiguration reported no state"))
        .to_string();
    let revision = reply
        .at("/latestRevision/revision")
        .as_i64()
        .unwrap_or_else(|| panic!("case {case:?}: DescribeConfiguration reported no revision"));
    (state, revision)
}

/// Make `call` against `target`, signed with `access_key_id`.
async fn make(emulator: &Emulator, call: &Call, target: &str, access_key_id: &str) -> Reply {
    emulator
        .call_as_in(
            access_key_id,
            REGION,
            call.method,
            &call.uri(target),
            call.body.clone(),
        )
        .await
}

/// RULE: over every operation that names one configuration, a document that
/// explicitly denies the action refuses the call, one that allows it on that
/// configuration leaves the call to the operation, and one that says nothing about
/// it — including one that allows the same action on a SIBLING configuration — leaves
/// the call with no grant at all.
#[tokio::test]
async fn an_identity_policy_decides_every_configuration_scoped_call() {
    let emulator = Emulator::new();
    let principal = given_assumed_role_session(&emulator.engine, ROLE, SESSION, SESSION_KEY_ID);
    // Another configuration of the same account, for the rows that scope a grant to
    // a configuration the request does NOT address.
    let sibling = emulator
        .create_configuration_ok("gate-sibling", None, FIRST_PROPERTIES)
        .await;

    for (index, call) in calls().iter().enumerate() {
        // A reader leaves the configuration exactly as it found it, so one serves
        // every row of it; a call that CHANGES what it names gets a configuration of
        // its own per row, so every row is decided over one in the state its create
        // left.
        let shared = match call.mutating {
            true => None,
            false => Some(
                emulator
                    .create_configuration_ok(&format!("gate-{index}"), None, FIRST_PROPERTIES)
                    .await,
            ),
        };

        for row in 0..documents(call, &sibling, &sibling).len() {
            let target = match &shared {
                Some(arn) => arn.clone(),
                None => {
                    emulator
                        .create_configuration_ok(
                            &format!("gate-{index}-{row}"),
                            None,
                            FIRST_PROPERTIES,
                        )
                        .await
                }
            };
            // Built for the configuration this row is driven over, so a statement
            // scoped to "the configuration the request names" really names it.
            let (case, document, gate) = documents(call, &target, &sibling).swap_remove(row);

            given_role_inline_policy(&emulator.engine, ROLE, document.as_ref());
            let reply = make(&emulator, call, &target, SESSION_KEY_ID).await;
            match gate_message(gate, &principal, call, &target) {
                Some(expected) => {
                    assert_eq!(
                        (reply.status, reply.error_code(), reply.error_message()),
                        (ACCESS_DENIED_STATUS, ACCESS_DENIED_CODE, expected.as_str()),
                        "case {case:?}/{}: expected IAM's {gate:?} refusal, got {} {}",
                        call.operation,
                        reply.status,
                        reply.body
                    );
                    if call.mutating {
                        // A refused call changes nothing: the configuration is
                        // still there, in the state and at the revision its create
                        // left it at.
                        let held = held_state(
                            &emulator,
                            &target,
                            &format!("{case}/{}", call.operation),
                        )
                        .await;
                        assert_eq!(
                            held,
                            (ACTIVE.to_string(), FIRST_REVISION),
                            "case {case:?}/{}: a refused call must leave the configuration \
                             untouched, got {held:?}",
                            call.operation
                        );
                    }
                }
                None => assert_eq!(
                    reply.status,
                    200,
                    "case {case:?}/{}: this caller's policies allow the action on this \
                     configuration, so the call must be served, got {} {}",
                    call.operation,
                    reply.status,
                    reply.body
                ),
            }
        }
    }

    // The documents are off the role again, so nothing the rows above stored
    // outlives them.
    given_role_inline_policy(&emulator.engine, ROLE, None);
}

/// RULE: the decision comes FIRST, so a denied caller is told it is not authorized
/// rather than told anything about the configuration the request named — one this
/// endpoint holds no record of, and a value that is no configuration ARN at all, are
/// both answered with the denial; and the account's own credential, which no document
/// denies, reaches each operation's own answer for the identical request.
#[tokio::test]
async fn the_identity_decision_precedes_resolving_the_configuration() {
    let emulator = Emulator::new();
    let principal = given_assumed_role_session(&emulator.engine, ROLE, SESSION, SESSION_KEY_ID);
    given_role_inline_policy(
        &emulator.engine,
        ROLE,
        Some(&json!({
            "Version": "2012-10-17",
            "Statement": [{ "Effect": "Deny", "Action": "kafka:*", "Resource": "*" }],
        })),
    );

    // Targets each operation would otherwise refuse for a reason of its own.
    let absent = format!("arn:aws:kafka:{REGION}:{ACCOUNT}:configuration/never-minted/{GHOST_ID}");
    for target in [absent.as_str(), "not-a-configuration-arn"] {
        for call in calls() {
            let denied = make(&emulator, &call, target, SESSION_KEY_ID).await;
            assert_eq!(
                (denied.status, denied.error_code(), denied.error_message()),
                (
                    ACCESS_DENIED_STATUS,
                    ACCESS_DENIED_CODE,
                    explicit_deny_message(&principal, &call.action(), target).as_str()
                ),
                "case {target:?}/{}: expected the denial before anything resolves the \
                 configuration, got {} {}",
                call.operation,
                denied.status,
                denied.body
            );

            // The control: the same request from the account's own credential,
            // which no document denies, is answered by the operation itself —
            // whatever it answers, it names no document.
            let own = make(&emulator, &call, target, DEFAULT_ACCESS_KEY_ID).await;
            assert!(
                !own.error_message().contains(EXPLICIT_DENY_CLAUSE),
                "case {target:?}/{}: nothing denies the account's own credential, so no \
                 document may be named in its answer, got {} {}",
                call.operation,
                own.status,
                own.body
            );
        }
    }

    given_role_inline_policy(&emulator.engine, ROLE, None);
}
