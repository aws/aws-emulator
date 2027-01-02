// SPDX-License-Identifier: CC0-1.0

//! What the ten entry points whose refusal is a CONFLICT with the account's records or a
//! resource the account does not hold answer, end to end over HTTP.
//!
//! THE RULE UNDER TEST: on an account this service is initialized in, every operation whose
//! model declares `UninitializedAccountException` answers by its OWN contract — the account
//! precondition decides an answer only for an account this service holds no initialization of,
//! and never stands in for a per-resource or per-request refusal. Read over the refusal classes
//! these ten operations carry, that contract is:
//!
//! * a bulk start taking a `sourceServerIDs` list (`StartTest`, `StartCutover`,
//!   `TerminateTargetInstances`, none of which binds a not-found of its own) answers ids that
//!   resolve to nothing with the modelled `ConflictException` (HTTP 409) whose `errors` list
//!   carries ONE entry per offending id — `resourceId` that id, `resourceType` the source-server
//!   kind, `code` the not-found condition's own error shape and `message` this service's
//!   missing-source-server sentence;
//! * a request asking for a state change the API does not serve
//!   (`UpdateSourceServerReplicationType` naming a replication type it may not set) answers the
//!   same 409 with the fixed sentence that condition is worded with, whose only variable part is
//!   the API the caller named by calling it;
//! * a create whose name identifies the resource within the account (`CreateConnector`) answers a
//!   name the account already holds with that 409 carrying the condition's own `code`;
//! * an operation ADDRESSING one resource by its typed id (`ListRemoteSourceActionInvocations`,
//!   `DeleteReplicationConfigurationTemplate`, `ListSourceServerActions`,
//!   `PutSourceServerAction`, `RemoveSourceServerAction`) answers an id the account holds no such
//!   resource under with the modelled `ResourceNotFoundException` (HTTP 404), `resourceId` the id
//!   asked for, `resourceType` the kind the API spells the resource as, and the sentence built
//!   from those two.
//!
//! Each refusal states its shape in the `x-amzn-errortype` header and in the body's `__type`
//! alike, and NONE of them is the account refusal (HTTP 400 `UninitializedAccountException`,
//! the fixed sentence `Account not initialized`) — which the second test holds the same requests
//! against an account with no initialization to show is still evaluated, and the third shows
//! every refusal follows a real lookup by serving the same operations on the records the account
//! does hold.
//!
//! The rows differ along what the rule generalises over: WHICH operation answers (three bulk
//! starts, a state-change write, a named create, two reads, a delete, an action write and an
//! action removal), the refusal CLASS (a per-id `errors` list, a fixed sentence, a coded
//! conflict, a not-found), the resource KIND addressed (source server, remote source action job,
//! replication configuration template, connector), the ALPHABET of the id asked for across each
//! kind's modelled `[0-9a-zA-Z]{17}` body, HOW MANY ids a batch carries and where the offending
//! ones sit in it, whether the account already holds a record of the same kind, and the FORM of
//! the request (its required members alone, or the optional ones its model carries beside them).
//!
//! What this suite adds to its siblings: each of these refusals has a suite of its own
//! (`bulk_job_and_action_refusals_reach_a_first_request.rs`,
//! `source_server_replication_type.rs`, `connector_name_uniqueness.rs`,
//! `replication_configuration_template_delete.rs`,
//! `unheld_ids_are_refused_per_resource_on_a_first_request.rs`,
//! `source_server_post_migration_actions.rs`); the rows here read the whole class through ONE
//! table, so an operation whose per-resource answer is replaced by the account precondition is
//! caught wherever in the class it happens. The served leg of
//! `ListRemoteSourceActionInvocations`, whose job record no single call mints, is
//! `remote_source_action_jobs.rs`'s.
//!
//! Every assertion goes through the router's `dispatch`, so it exercises the same restJson1
//! deserialize → handle → serialize path a client drives. The harness (`Mgn`, `error_code`, the
//! account constants) is the one `application_lifecycle.rs` defines, the source-server seeding is
//! `source_server_post_migration_actions.rs`'s — nothing in this API registers a source server —
//! and the template create body is `replication_configuration_template_delete.rs`'s.

use serde_json::{json, Value};

use crate::application_lifecycle::{error_code, Mgn, EMULATOR_ACCOUNT};
use crate::replication_configuration_template_delete::minimal_request;
use crate::source_server_post_migration_actions::{seed_source_servers, server_id};

/// The modelled refusal for a request that conflicts with the current state of what it acts on,
/// and its status (`smithy_query(query="shape",shape="ConflictException")`: `errorKind` client,
/// `httpError` 409).
const CONFLICT: &str = "ConflictException";
const CONFLICT_STATUS: u16 = 409;

/// The modelled refusal for an id the account holds no resource under, and its status
/// (`smithy_query(query="shape",shape="ResourceNotFoundException")`: `errorKind` client,
/// `httpError` 404) — the shape whose NAME a bulk start's per-id entry reports in `code`, that
/// operation binding no 404 of its own.
const NOT_FOUND: &str = "ResourceNotFoundException";
const NOT_FOUND_STATUS: u16 = 404;

/// The refusal an account this service holds no initialization of is answered with, its status
/// (`smithy_query(query="operation",operation="StartCutover")`: `UninitializedAccountException`,
/// `httpError` 400) and the one fixed sentence this service words it with.
const UNINITIALIZED: &str = "UninitializedAccountException";
const UNINITIALIZED_STATUS: u16 = 400;
const UNINITIALIZED_MESSAGE: &str = "Account not initialized";

/// The namespace this service's front end declares its shapes under, which the body's `__type`
/// discriminator carries ahead of the shape's name (see the crate's `service::wire`); the
/// `x-amzn-errortype` header carries the bare name.
const WIRE_NAMESPACE: &str = "com.amazon.mgn";

/// How this service names each addressed kind in `resourceType` and in the sentence built from
/// it: the API's own spelling of the kind, written out in words where the API words it that way
/// (`smithy_query(query="doc",shape="DeleteSourceServer")`: "Deletes a single source server by
/// ID"; the remote source action job of
/// `smithy_query(query="operation",operation="ListRemoteSourceActionJobs")`; the replication
/// configuration template of
/// `smithy_query(query="operation",operation="DeleteReplicationConfigurationTemplate")`).
const SOURCE_SERVER_KIND: &str = "Source server";
const JOB_KIND: &str = "Remote source action job";
const TEMPLATE_KIND: &str = "Replication Configuration Template";

/// The statuses these operations state for a served answer
/// (`smithy_query(query="operation",operation="StartCutover,UpdateSourceServerReplicationType,
/// CreateConnector,ListSourceServerActions,PutSourceServerAction,RemoveSourceServerAction,
/// DeleteReplicationConfigurationTemplate,CreateReplicationConfigurationTemplate")`: `http.code`
/// 202 for a bulk start, 200 for a read and for the two writes that answer a record, 201 for a
/// create, 204 for a removal and for the template delete).
const ACCEPTED_STATUS: u16 = 202;
const SERVED_STATUS: u16 = 200;
const CREATE_STATUS: u16 = 201;
const NO_CONTENT_STATUS: u16 = 204;

/// The bulk starts this rule spans: every operation of this service taking a `sourceServerIDs`
/// list (`smithy_query(query="operation",operation="StartTest,StartCutover,
/// TerminateTargetInstances")`: `sourceServerIDs` required `@length` 1..200, errors
/// `ConflictException`, `UninitializedAccountException`, `ValidationException`).
const BULK_STARTS: &[&str] = &["StartTest", "StartCutover", "TerminateTargetInstances"];

/// The replication type `UpdateSourceServerReplicationType` may not set, and the one it may
/// (`smithy_query(query="shape",shape="ReplicationType")`: `AGENT_BASED`, `SNAPSHOT_SHIPPING`).
const AGENT_BASED: &str = "AGENT_BASED";
const SNAPSHOT_SHIPPING: &str = "SNAPSHOT_SHIPPING";

/// `sourceServerID`s of the modelled shape (`^s-[0-9a-zA-Z]{17}$`, `@length` 19..19) that no
/// account in a fresh store holds a source server under, one per alphabet the body admits. The
/// all-digit one differs from the seeded `server_id(0)`, so a row holding that server is still
/// refused about these.
const UNHELD_SERVER_DIGITS: &str = "s-99999999999999999";
const UNHELD_SERVER_LETTERS: &str = "s-zzzzzzzzzzzzzzzzz";
const UNHELD_SERVER_MIXED: &str = "s-A1b2C3d4E5f6G7h8I";

/// The id alphabets every addressed kind's modelled `[0-9a-zA-Z]{17}` body spans, so what the
/// rule is read over is the id's SHAPE rather than one spelling of it.
const ID_BODIES: &[(&str, &str)] = &[
    ("an all-digit id", "00000000000000000"),
    ("an all-letter id", "zzzzzzzzzzzzzzzzz"),
    ("a mixed-case id", "A1b2C3d4E5f6G7h8I"),
];

/// The name the held connector carries, and the SSM instance it runs on
/// (`smithy_query(query="operation",operation="CreateConnector")`: `ConnectorName` pattern
/// `^[A-Za-z0-9_-]+$`, `SsmInstanceID` pattern `(^i-[0-9a-zA-Z]{17}$)|(^mi-[0-9a-zA-Z]{17}$)`).
const HELD_CONNECTOR_NAME: &str = "migration-connector";
const HELD_SSM_INSTANCE: &str = "i-0123456789abcdefg";

/// Two further well-formed `ssmInstanceID`s no connector of the account runs on, so a row
/// repeating the held NAME is refused about the name rather than about the instance.
const FREE_SSM_INSTANCE: &str = "i-abcdefghijklmnopq";
const OTHER_FREE_SSM_INSTANCE: &str = "mi-0123456789abcdefg";

/// The sentence this service words a missing resource of `kind` with, for the id a request asked
/// for: fixed text around the two values, which are the only variable parts.
fn missing_sentence(kind: &str, resource_id: &str) -> String {
    format!("{kind} with Id: '{resource_id}' was not found")
}

/// The sentence this service words "this API may not set that replication type" with: fixed
/// text whose only variable part is the API the caller named by calling it.
fn replication_type_sentence(api: &str) -> String {
    format!(
        "API {api} not executed because server replication type is not valid for this API - see \
         API documentation for details"
    )
}

/// The sentence and the `code` a create under a name the account's connectors already hold is
/// refused with: wholly fixed text naming neither the name requested nor the connector holding
/// it, and the discriminator a client branches on to tell this conflict from the others this
/// service answers 409 for.
const CONNECTOR_NAME_TAKEN_MESSAGE: &str = "Connector with the same name already exists.";
const CONNECTOR_NAME_TAKEN_CODE: &str = "ConnectorNameAlreadyExists";

/// What a row's emulator holds before its request: the records the refusal is read against.
#[derive(Clone, Copy, Debug)]
enum Holding {
    /// Nothing but the client's onboarding call.
    Nothing,
    /// One source server of the served account, under `server_id(0)`.
    OneSourceServer,
    /// One connector of the served account, under [`HELD_CONNECTOR_NAME`] on
    /// [`HELD_SSM_INSTANCE`].
    OneConnector,
}

/// The answer a row is owed, as the refusal CLASS it belongs to.
enum Owed {
    /// The 409 a bulk start answers a batch it could not resolve: one `errors` entry per
    /// offending id, in the order the request named them, and a top-level sentence naming none
    /// of them.
    UnresolvedServers(Vec<String>),
    /// The 409 a conflicting request is answered with: a fixed sentence, and the condition's own
    /// `code` where it has one.
    Conflict {
        message: String,
        code: Option<&'static str>,
    },
    /// The 404 an addressed id the account holds no resource under is answered with.
    NotFound { kind: &'static str, id: String },
}

/// One row: the case, the operation, what the account holds, the request and the answer owed.
struct Row {
    case: String,
    operation: &'static str,
    holding: Holding,
    body: Value,
    owed: Owed,
}

/// An initialized emulator holding what `holding` names.
async fn emulator(holding: Holding) -> Mgn {
    let mgn = Mgn::new();
    mgn.initialize().await;
    match holding {
        Holding::Nothing => {}
        Holding::OneSourceServer => {
            seed_source_servers(&mgn, EMULATOR_ACCOUNT, 1);
        }
        Holding::OneConnector => {
            let (status, created) = mgn
                .call(
                    "CreateConnector",
                    &json!({"name": HELD_CONNECTOR_NAME, "ssmInstanceID": HELD_SSM_INSTANCE}),
                )
                .await;
            assert_eq!(
                status, CREATE_STATUS,
                "seeding the held connector expected {CREATE_STATUS}, got {status} with \
                 {created:?}"
            );
        }
    }
    mgn
}

/// The `errors` entries an answer reports, as the members a per-id entry must carry.
fn reported_entries(answer: &Value) -> Vec<(String, String, String, String)> {
    answer["errors"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|entry| {
            let member = |name: &str| entry[name].as_str().unwrap_or_default().to_string();
            (
                member("resourceId"),
                member("resourceType"),
                member("code"),
                member("message"),
            )
        })
        .collect()
}

/// The entries the refusal of `unresolved` owes, in the order the request named them.
fn expected_entries(unresolved: &[String]) -> Vec<(String, String, String, String)> {
    unresolved
        .iter()
        .map(|id| {
            (
                id.clone(),
                SOURCE_SERVER_KIND.to_string(),
                NOT_FOUND.to_string(),
                missing_sentence(SOURCE_SERVER_KIND, id),
            )
        })
        .collect()
}

/// The error SHAPE an answer names: the bare name in the `x-amzn-errortype` header a client
/// resolves the shape from, and the same name fully qualified in the body's `__type`.
fn assert_error_shape(case: &str, error_type: Option<&str>, body: &Value, expected: &str) {
    assert_eq!(
        error_type,
        Some(expected),
        "case {case:?}: expected the x-amzn-errortype header to name {expected:?}, got \
         {error_type:?} with {body:?}"
    );
    let qualified = format!("{WIRE_NAMESPACE}#{expected}");
    assert_eq!(
        body["__type"].as_str(),
        Some(qualified.as_str()),
        "case {case:?}: expected the discriminator {qualified:?}, got {:?}",
        body["__type"]
    );
    assert_eq!(
        error_code(body),
        expected,
        "case {case:?}: expected the shape {expected:?} in the body, got {body:?}"
    );
}

/// Assert an answer is the refusal `owed`: its status, its shape in both places, and the members
/// that refusal class carries.
fn assert_owed(case: &str, status: u16, error_type: Option<&str>, body: &Value, owed: &Owed) {
    match owed {
        Owed::UnresolvedServers(unresolved) => {
            assert_eq!(
                status, CONFLICT_STATUS,
                "case {case:?}: expected {CONFLICT_STATUS}, got {status} with {body:?}"
            );
            assert_error_shape(case, error_type, body, CONFLICT);
            assert_eq!(
                reported_entries(body),
                expected_entries(unresolved),
                "case {case:?}: expected one entry per unresolved id naming it, got {body:?}"
            );
            // The per-id breakdown is where the ids live: the top-level sentence is the fixed
            // one this start words a batch with and quotes none of them.
            for id in unresolved {
                assert!(
                    !body["message"]
                        .as_str()
                        .unwrap_or_default()
                        .contains(id.as_str()),
                    "case {case:?}: the top-level sentence names no id, got {:?}",
                    body["message"]
                );
            }
        }
        Owed::Conflict { message, code } => {
            assert_eq!(
                status, CONFLICT_STATUS,
                "case {case:?}: expected {CONFLICT_STATUS}, got {status} with {body:?}"
            );
            assert_error_shape(case, error_type, body, CONFLICT);
            assert_eq!(
                (body["message"].as_str(), body["code"].as_str()),
                (Some(message.as_str()), *code),
                "case {case:?}: expected the sentence {message:?} and code {code:?}, got {body:?}"
            );
        }
        Owed::NotFound { kind, id } => {
            assert_eq!(
                status, NOT_FOUND_STATUS,
                "case {case:?}: expected {NOT_FOUND_STATUS}, got {status} with {body:?}"
            );
            assert_error_shape(case, error_type, body, NOT_FOUND);
            let sentence = missing_sentence(kind, id);
            assert_eq!(
                (
                    body["message"].as_str(),
                    body["resourceId"].as_str(),
                    body["resourceType"].as_str(),
                ),
                (Some(sentence.as_str()), Some(id.as_str()), Some(*kind)),
                "case {case:?}: the refusal must report what was missing and which one, got \
                 {body:?}"
            );
        }
    }
}

/// The batches the bulk starts are refused for: how many ids the request carries, how many
/// resolve to nothing, where those sit in the list, and the alphabet of each.
fn bulk_rows() -> Vec<Row> {
    let held = server_id(0);
    let batches: Vec<(&str, Holding, Vec<String>, Vec<String>)> = vec![
        (
            "only an unheld all-digit id",
            Holding::Nothing,
            vec![UNHELD_SERVER_DIGITS.to_string()],
            vec![UNHELD_SERVER_DIGITS.to_string()],
        ),
        (
            "an unheld all-letter id after the held one",
            Holding::OneSourceServer,
            vec![held.clone(), UNHELD_SERVER_LETTERS.to_string()],
            vec![UNHELD_SERVER_LETTERS.to_string()],
        ),
        (
            "two unheld ids of different alphabets around the held one",
            Holding::OneSourceServer,
            vec![
                UNHELD_SERVER_MIXED.to_string(),
                held,
                UNHELD_SERVER_DIGITS.to_string(),
            ],
            vec![
                UNHELD_SERVER_MIXED.to_string(),
                UNHELD_SERVER_DIGITS.to_string(),
            ],
        ),
    ];
    let mut rows = Vec::new();
    for operation in BULK_STARTS {
        for (case, holding, requested, unresolved) in &batches {
            rows.push(Row {
                case: format!("{operation}: {case}"),
                operation,
                holding: *holding,
                body: json!({"sourceServerIDs": requested}),
                owed: Owed::UnresolvedServers(unresolved.clone()),
            });
            // The same batch with the optional members the start's model carries beside the
            // required list: what decides the answer is the ids, never the form.
            rows.push(Row {
                case: format!("{operation}: {case}, with the account and tags named"),
                operation,
                holding: *holding,
                body: json!({
                    "sourceServerIDs": requested,
                    "accountID": EMULATOR_ACCOUNT,
                    "tags": {"wave": "1"},
                }),
                owed: Owed::UnresolvedServers(unresolved.clone()),
            });
        }
    }
    rows
}

/// The rows for the refusal each of the remaining seven entry points answers.
fn addressed_rows() -> Vec<Row> {
    let held = server_id(0);
    let mut rows = vec![
        Row {
            case: format!("UpdateSourceServerReplicationType: {AGENT_BASED} on an unheld server"),
            operation: "UpdateSourceServerReplicationType",
            holding: Holding::Nothing,
            body: json!({
                "sourceServerID": UNHELD_SERVER_DIGITS,
                "replicationType": AGENT_BASED,
            }),
            owed: Owed::Conflict {
                message: replication_type_sentence("UpdateSourceServerReplicationType"),
                code: None,
            },
        },
        Row {
            case: format!("UpdateSourceServerReplicationType: {AGENT_BASED} on a held server"),
            operation: "UpdateSourceServerReplicationType",
            holding: Holding::OneSourceServer,
            body: json!({"sourceServerID": held, "replicationType": AGENT_BASED}),
            owed: Owed::Conflict {
                message: replication_type_sentence("UpdateSourceServerReplicationType"),
                code: None,
            },
        },
        Row {
            case: format!(
                "UpdateSourceServerReplicationType: {AGENT_BASED} with the account named"
            ),
            operation: "UpdateSourceServerReplicationType",
            holding: Holding::OneSourceServer,
            body: json!({
                "sourceServerID": held,
                "replicationType": AGENT_BASED,
                "accountID": EMULATOR_ACCOUNT,
            }),
            owed: Owed::Conflict {
                message: replication_type_sentence("UpdateSourceServerReplicationType"),
                code: None,
            },
        },
        Row {
            case: "CreateConnector: the held name on a free instance".to_string(),
            operation: "CreateConnector",
            holding: Holding::OneConnector,
            body: json!({"name": HELD_CONNECTOR_NAME, "ssmInstanceID": FREE_SSM_INSTANCE}),
            owed: Owed::Conflict {
                message: CONNECTOR_NAME_TAKEN_MESSAGE.to_string(),
                code: Some(CONNECTOR_NAME_TAKEN_CODE),
            },
        },
        Row {
            case: "CreateConnector: the held name with tags, on another free instance".to_string(),
            operation: "CreateConnector",
            holding: Holding::OneConnector,
            body: json!({
                "name": HELD_CONNECTOR_NAME,
                "ssmInstanceID": OTHER_FREE_SSM_INSTANCE,
                "tags": {"env": "dev"},
            }),
            owed: Owed::Conflict {
                message: CONNECTOR_NAME_TAKEN_MESSAGE.to_string(),
                code: Some(CONNECTOR_NAME_TAKEN_CODE),
            },
        },
    ];

    // The operations that ADDRESS one resource by its typed id, each read over every alphabet
    // the id body admits: the job a polling client names, the template a cleanup deletes, and
    // the three source-server entry points.
    for (alphabet, body) in ID_BODIES {
        let job_id = format!("rsajob-{body}");
        rows.push(Row {
            case: format!("ListRemoteSourceActionInvocations: {alphabet}"),
            operation: "ListRemoteSourceActionInvocations",
            holding: Holding::Nothing,
            body: json!({"remoteSourceActionJobID": job_id}),
            owed: Owed::NotFound {
                kind: JOB_KIND,
                id: job_id.clone(),
            },
        });
        rows.push(Row {
            case: format!("ListRemoteSourceActionInvocations: {alphabet}, paged and accounted"),
            operation: "ListRemoteSourceActionInvocations",
            holding: Holding::Nothing,
            body: json!({
                "remoteSourceActionJobID": job_id,
                "maxResults": 10,
                "accountID": EMULATOR_ACCOUNT,
            }),
            owed: Owed::NotFound {
                kind: JOB_KIND,
                id: job_id,
            },
        });

        let template_id = format!("rct-{body}");
        rows.push(Row {
            case: format!("DeleteReplicationConfigurationTemplate: {alphabet}"),
            operation: "DeleteReplicationConfigurationTemplate",
            holding: Holding::Nothing,
            body: json!({"replicationConfigurationTemplateID": template_id}),
            owed: Owed::NotFound {
                kind: TEMPLATE_KIND,
                id: template_id,
            },
        });

        // The source-server entry points are read both on an account holding no server at all
        // and on one holding another server, so the refusal is shown to follow the lookup of
        // the id asked for rather than the store being empty.
        let unheld_server = format!("s-9{}", &body[1..]);
        for holding in [Holding::Nothing, Holding::OneSourceServer] {
            rows.push(Row {
                case: format!("ListSourceServerActions: {alphabet} ({holding:?})"),
                operation: "ListSourceServerActions",
                holding,
                body: json!({"sourceServerID": unheld_server, "maxResults": 10}),
                owed: Owed::NotFound {
                    kind: SOURCE_SERVER_KIND,
                    id: unheld_server.clone(),
                },
            });
            rows.push(Row {
                case: format!("PutSourceServerAction: {alphabet} ({holding:?})"),
                operation: "PutSourceServerAction",
                holding,
                body: action_request(&unheld_server),
                owed: Owed::NotFound {
                    kind: SOURCE_SERVER_KIND,
                    id: unheld_server.clone(),
                },
            });
            rows.push(Row {
                case: format!("RemoveSourceServerAction: {alphabet} ({holding:?})"),
                operation: "RemoveSourceServerAction",
                holding,
                body: json!({"sourceServerID": unheld_server, "actionID": "a1"}),
                owed: Owed::NotFound {
                    kind: SOURCE_SERVER_KIND,
                    id: unheld_server.clone(),
                },
            });
        }
    }
    rows
}

/// A `PutSourceServerAction` body carrying the members the model requires beside the server it
/// writes the action on (`smithy_query(query="operation",operation="PutSourceServerAction")`:
/// `actionID`, `actionName`, `documentIdentifier`, `order` with `OrderType` range 1001..10000).
fn action_request(source_server_id: &str) -> Value {
    json!({
        "sourceServerID": source_server_id,
        "actionID": "validate-connectivity",
        "actionName": "validate connectivity",
        "documentIdentifier": "AWSMigration-ValidateNetworkConnectivity",
        "order": 1001,
    })
}

/// Every row this suite spans.
fn rows() -> Vec<Row> {
    let mut rows = bulk_rows();
    rows.extend(addressed_rows());
    rows
}

/// RULE: on an account this service is initialized in, each of these operations answers the
/// refusal its own contract states for the condition the request met — the conflict with the
/// account's records or the resource the account does not hold — with its shape in the
/// `x-amzn-errortype` header and in the body's `__type`, and never the account precondition.
#[tokio::test]
async fn a_conflicting_or_unheld_request_is_refused_by_the_operations_own_contract() {
    for Row {
        case,
        operation,
        holding,
        body,
        owed,
    } in rows()
    {
        let mgn = emulator(holding).await;
        let (status, error_type, answer) = mgn.call_reporting_error_type(operation, &body).await;
        assert_ne!(
            error_type.as_deref(),
            Some(UNINITIALIZED),
            "case {case:?}: the account precondition must not stand in for this refusal, got \
             {status} with {answer:?}"
        );
        assert_owed(&case, status, error_type.as_deref(), &answer, &owed);
    }
}

/// RULE: the account precondition stays answerable — the same requests are refused about the
/// ACCOUNT, with the modelled shape in both the header and the body and the fixed sentence, on an
/// account this service holds no initialization of. So the answers above are the operations' own
/// contracts being reached, not the precondition being gone.
#[tokio::test]
async fn the_same_requests_are_the_account_refusal_once_no_initialization_is_held() {
    for Row {
        case,
        operation,
        body,
        ..
    } in rows()
    {
        let mgn = Mgn::new();
        mgn.withdraw_initialization();
        let (status, error_type, refused) = mgn.call_reporting_error_type(operation, &body).await;
        assert_eq!(
            (status, error_code(&refused), error_type.as_deref()),
            (UNINITIALIZED_STATUS, UNINITIALIZED, Some(UNINITIALIZED)),
            "case {case:?}: an account holding no initialization must be refused about the \
             account, got {status} with {refused:?} and {error_type:?}"
        );
        assert_eq!(
            refused["message"].as_str(),
            Some(UNINITIALIZED_MESSAGE),
            "case {case:?}: expected the fixed sentence {UNINITIALIZED_MESSAGE:?}, got {:?}",
            refused["message"]
        );
    }
}

/// RULE: every refusal above follows a LOOKUP or a state test, not a blanket answer — the same
/// operations are SERVED on the records the account does hold and on the request each of them
/// accepts, and a refused request leaves nothing behind.
#[tokio::test]
async fn the_same_operations_are_served_on_the_records_the_account_holds() {
    let mgn = emulator(Holding::OneSourceServer).await;
    let held = server_id(0);

    // The state change this API does serve, on the server the account holds.
    let (status, updated) = mgn
        .call(
            "UpdateSourceServerReplicationType",
            &json!({"sourceServerID": held, "replicationType": SNAPSHOT_SHIPPING}),
        )
        .await;
    assert_eq!(
        (status, updated["replicationType"].as_str()),
        (SERVED_STATUS, Some(SNAPSHOT_SHIPPING)),
        "the accepted replication type is served, got {status} with {updated:?}"
    );

    // The action write, the listing that reports it, and the removal that clears it.
    let (status, written) = mgn
        .call("PutSourceServerAction", &action_request(&held))
        .await;
    assert_eq!(
        (status, written["actionID"].as_str()),
        (SERVED_STATUS, Some("validate-connectivity")),
        "an action write on a held source server is served, got {status} with {written:?}"
    );
    let (status, listed) = mgn
        .call("ListSourceServerActions", &json!({"sourceServerID": held}))
        .await;
    assert_eq!(
        (
            status,
            listed["items"]
                .as_array()
                .map(|items| items
                    .iter()
                    .filter_map(|item| item["actionID"].as_str())
                    .collect::<Vec<_>>())
        ),
        (SERVED_STATUS, Some(vec!["validate-connectivity"])),
        "the listing reports the action that was written, got {status} with {listed:?}"
    );
    let (status, removed) = mgn
        .call(
            "RemoveSourceServerAction",
            &json!({"sourceServerID": held, "actionID": "validate-connectivity"}),
        )
        .await;
    assert_eq!(
        status, NO_CONTENT_STATUS,
        "a removal on a held source server is served, got {status} with {removed:?}"
    );

    // The bulk start, on the server the account holds.
    let (status, started) = mgn
        .call("StartCutover", &json!({"sourceServerIDs": [held]}))
        .await;
    assert_eq!(
        status, ACCEPTED_STATUS,
        "a bulk start naming a held source server is served, got {status} with {started:?}"
    );

    // The create, under a name no connector of the account holds — and the refused repeat
    // above recorded nothing, so the name stays free for exactly one connector.
    let mgn = emulator(Holding::OneConnector).await;
    let (status, refused) = mgn
        .call(
            "CreateConnector",
            &json!({"name": HELD_CONNECTOR_NAME, "ssmInstanceID": FREE_SSM_INSTANCE}),
        )
        .await;
    assert_eq!(
        status, CONFLICT_STATUS,
        "the repeat under the held name is refused, got {status} with {refused:?}"
    );
    let (status, created) = mgn
        .call(
            "CreateConnector",
            &json!({"name": "another-connector", "ssmInstanceID": FREE_SSM_INSTANCE}),
        )
        .await;
    assert_eq!(
        status, CREATE_STATUS,
        "a create under a free name is served, got {status} with {created:?}"
    );
    let (status, connectors) = mgn.call("ListConnectors", &json!({})).await;
    let mut names: Vec<&str> = connectors["items"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item["name"].as_str())
                .collect()
        })
        .unwrap_or_default();
    names.sort_unstable();
    assert_eq!(
        (status, names),
        (SERVED_STATUS, vec!["another-connector", HELD_CONNECTOR_NAME]),
        "the refused repeat recorded nothing: the account holds the two created connectors, got \
         {connectors:?}"
    );

    // The delete, on a template the account holds.
    let mgn = emulator(Holding::Nothing).await;
    let (status, template) = mgn
        .call(
            "CreateReplicationConfigurationTemplate",
            &minimal_request("subnet-0123456789abcdef"),
        )
        .await;
    assert_eq!(
        status, CREATE_STATUS,
        "the template create expected {CREATE_STATUS}, got {status} with {template:?}"
    );
    let template_id = template["replicationConfigurationTemplateID"]
        .as_str()
        .unwrap_or_else(|| panic!("no replicationConfigurationTemplateID in {template:?}"))
        .to_string();
    let (status, deleted) = mgn
        .call(
            "DeleteReplicationConfigurationTemplate",
            &json!({"replicationConfigurationTemplateID": template_id}),
        )
        .await;
    assert_eq!(
        status, NO_CONTENT_STATUS,
        "a delete of a held template is served, got {status} with {deleted:?}"
    );
}
