// SPDX-License-Identifier: CC0-1.0

//! WHO may manage a service-linked configuration recorder, and what a `ServicePrincipal`
//! that names no recorder of this account resolves to — end to end over the wire.
//!
//! Two rules, each pinned over a TABLE of inputs rather than one case.
//!
//! 1. A service-linked configuration recorder belongs to the Amazon Web Services service
//!    it is linked to, so the operations that create, update or delete one can only be
//!    called BY that service: "This operation can only be called by the Amazon Web
//!    Services service linked to the configuration recorder. Customers cannot call this
//!    operation directly"
//!    (`smithy_query(query="doc", shape="PutThirdPartyServiceLinkedConfigurationRecorder")`).
//!    A request a client made itself, and one another service made, are each refused HTTP
//!    400 `AccessDeniedException` with the fixed sentence [`MANAGED_BY_A_SERVICE_MESSAGE`],
//!    with nothing created and nothing removed; the same call made by the linked service
//!    is served.
//! 2. An operation that resolves a configuration recorder FROM a `ServicePrincipal`
//!    resolves exactly one, so a principal this account holds no service-linked recorder
//!    for is not a successful read of nothing: the recorder reads answer HTTP 400
//!    `NoSuchConfigurationRecorderException` with the fixed sentence
//!    [`PRINCIPAL_NOT_FOUND_MESSAGE`], and a principal Config links no recorder to AT ALL
//!    — which names no recorder anybody could hold — is the modelled `ValidationException`
//!    carrying that same sentence, never a complaint about the value, whose form the
//!    member's own constraints (`@length(1, 128)`, `@pattern ^[\w+=,.@-]+$`) have already
//!    judged.

use serde_json::{json, Value};
use service_com_amazonaws_configservice_starlingdoveservice::state::{
    service_state, RecorderEntry, RecorderStatusEntry, TagSet, RECORDING_SCOPE_INTERNAL,
    SERVICE_LINKED_PRINCIPALS, THIRD_PARTY_SERVICE_LINKED_PRINCIPALS,
};

use crate::config_setup_and_rule_loop::Emulator;

/// The operations under rule 1.
const PUT: &str = "PutServiceLinkedConfigurationRecorder";
const PUT_THIRD_PARTY: &str = "PutThirdPartyServiceLinkedConfigurationRecorder";
const DELETE: &str = "DeleteServiceLinkedConfigurationRecorder";

/// The reads under rule 2.
const DESCRIBE: &str = "DescribeConfigurationRecorders";
const DESCRIBE_STATUS: &str = "DescribeConfigurationRecorderStatus";

/// The sentence Config refuses a call on the service-linked configuration recorder
/// surface made by anyone but the linked service with, spelled out here rather than read
/// from the handler's own constant so this suite PINS the text instead of restating it.
const MANAGED_BY_A_SERVICE_MESSAGE: &str =
    "The service-linked configuration recorder can only be managed by an authorized AWS service.";

/// The sentence Config refuses a `ServicePrincipal` it resolves no configuration recorder
/// from with, spelled out here for the same reason.
const PRINCIPAL_NOT_FOUND_MESSAGE: &str =
    "The service principal of the configuration recorder you entered cannot be found. \
     Verify the configuration recorder service principal, and try again.";

/// A service of this emulator that is NOT the one a recorder is linked to, used to show
/// the gate is about WHICH service made the call rather than about it being a service.
const ANOTHER_SERVICE: &str = "cloudformation.amazonaws.com";

/// The error code and message a response carries, under either spelling the wire may use
/// for the message member.
fn code_and_message(body: &Value) -> (String, String) {
    let code = body
        .get("__type")
        .and_then(Value::as_str)
        .map(|wire| wire.rsplit('#').next().unwrap_or(wire).to_string())
        .unwrap_or_else(|| format!("<no __type in {body}>"));
    let message = ["message", "Message"]
        .into_iter()
        .find_map(|key| body.get(key).and_then(Value::as_str))
        .map(str::to_string)
        .unwrap_or_else(|| format!("<no message in {body}>"));
    (code, message)
}

/// Place the service-linked configuration recorder of `service_principal` in the store,
/// reaching it the way a handler does: the create is reserved to the linked service, so a
/// case about the DELETE gate seeds the recorder it acts on rather than asking for one.
fn seed_service_linked(emulator: &Emulator, service_principal: &str) -> String {
    use service_com_amazonaws_configservice_starlingdoveservice::state::{
        mint_recorder_id, recorder_arn, service_linked_recorder_name,
    };
    let name = service_linked_recorder_name(service_principal)
        .expect("a supported service principal names a recorder");
    let state = service_state(&*emulator.engine).expect("the test engine is the shared engine");
    let mut store = state.lock();
    let id = mint_recorder_id();
    let arn = recorder_arn(&emulator.region, &name, &id);
    store.recorder_status.insert(
        name.clone(),
        RecorderStatusEntry::started(
            &name,
            &arn,
            service_principal,
            ::std::time::SystemTime::now(),
        ),
    );
    store.recorders.insert(
        name.clone(),
        RecorderEntry {
            name,
            id,
            arn: arn.clone(),
            recording_scope: Some(RECORDING_SCOPE_INTERNAL.to_string()),
            service_principal: Some(service_principal.to_string()),
            tags: TagSet::new(),
            ..Default::default()
        },
    );
    arn
}

#[tokio::test]
async fn creating_a_service_linked_recorder_is_reserved_to_the_linked_service() {
    // The rows differ along the service the recorder would be linked to: every service
    // Config creates a service-linked recorder of this account's own resources for
    // (`state::SERVICE_LINKED_PRINCIPALS`), so the gate is shown to be about who called
    // rather than about which service was named.
    for service_principal in SERVICE_LINKED_PRINCIPALS {
        // The rows differ along WHO made the call: a client calling the API itself, and
        // another service of this emulator making it for a caller.
        for (case, caller) in [
            ("a client calling the API itself", None),
            ("another service of this emulator", Some(ANOTHER_SERVICE)),
        ] {
            let emulator = Emulator::new();
            let body = json!({ "ServicePrincipal": service_principal });
            let (status, parsed) = match caller {
                None => emulator.call(PUT, &body).await,
                Some(principal) => emulator.call_as_service(principal, PUT, &body).await,
            };
            let (code, message) = code_and_message(&parsed);
            assert_eq!(
                (status, code.as_str(), message.as_str()),
                (400, "AccessDeniedException", MANAGED_BY_A_SERVICE_MESSAGE),
                "case {case:?} ({service_principal:?}): expected the create to be refused to \
                 a caller that is not the linked service, got {status} with {parsed}"
            );

            // The refusal created nothing: the service still has no recorder, which the
            // read surface answers as the recorder it cannot find.
            let (read_status, read_body) = emulator
                .call(DESCRIBE, &json!({ "ServicePrincipal": service_principal }))
                .await;
            let (read_code, _) = code_and_message(&read_body);
            assert_eq!(
                (read_status, read_code.as_str()),
                (400, "NoSuchConfigurationRecorderException"),
                "case {case:?} ({service_principal:?}): the refused create must persist \
                 nothing, got {read_status} with {read_body}"
            );
        }

        // The same call made BY the service the recorder is linked to is served, and the
        // recorder it created reads back for that service.
        let emulator = Emulator::new();
        let created = emulator
            .ok_as_service(
                service_principal,
                PUT,
                &json!({ "ServicePrincipal": service_principal }),
            )
            .await;
        let name = created["Name"]
            .as_str()
            .unwrap_or_else(|| panic!("{service_principal:?}: expected an assigned Name, got {created}"))
            .to_string();
        let described = emulator
            .ok(DESCRIBE, &json!({ "ServicePrincipal": service_principal }))
            .await;
        assert_eq!(
            described["ConfigurationRecorders"][0]["name"],
            json!(name),
            "{service_principal:?}: the recorder its own service created must read back, \
             got {described}"
        );
    }
}

#[tokio::test]
async fn deleting_a_service_linked_recorder_is_reserved_to_the_linked_service() {
    // The rows differ along how the request NAMES the recorder — by the service principal
    // it is linked to, and by the ARN Config minted for it — and along the service it
    // belongs to.
    for service_principal in SERVICE_LINKED_PRINCIPALS {
        for (case, by_arn) in [("by service principal", false), ("by arn", true)] {
            let emulator = Emulator::new();
            let arn = seed_service_linked(&emulator, service_principal);
            let body = if by_arn {
                json!({ "Arn": arn })
            } else {
                json!({ "ServicePrincipal": service_principal })
            };

            for (caller_case, caller) in [
                ("a client calling the API itself", None),
                ("another service of this emulator", Some(ANOTHER_SERVICE)),
            ] {
                let (status, parsed) = match caller {
                    None => emulator.call(DELETE, &body).await,
                    Some(principal) => emulator.call_as_service(principal, DELETE, &body).await,
                };
                let (code, message) = code_and_message(&parsed);
                assert_eq!(
                    (status, code.as_str(), message.as_str()),
                    (400, "AccessDeniedException", MANAGED_BY_A_SERVICE_MESSAGE),
                    "case {case:?}/{caller_case:?} ({service_principal:?}): expected the \
                     delete to be refused, got {status} with {parsed}"
                );
            }

            // Every refusal left the recorder where it was.
            let described = emulator
                .ok(DESCRIBE, &json!({ "ServicePrincipal": service_principal }))
                .await;
            assert_eq!(
                described["ConfigurationRecorders"][0]["arn"],
                json!(arn),
                "case {case:?} ({service_principal:?}): the refused delete must leave the \
                 recorder alone, got {described}"
            );

            // The linked service's own delete is served, and removes it.
            let deleted = emulator
                .ok_as_service(service_principal, DELETE, &body)
                .await;
            assert_eq!(
                deleted["Arn"],
                json!(arn),
                "case {case:?} ({service_principal:?}): the delete answers the recorder it \
                 removed, got {deleted}"
            );
            let (status, after) = emulator
                .call(DESCRIBE, &json!({ "ServicePrincipal": service_principal }))
                .await;
            let (code, _) = code_and_message(&after);
            assert_eq!(
                (status, code.as_str()),
                (400, "NoSuchConfigurationRecorderException"),
                "case {case:?} ({service_principal:?}): the deleted recorder is gone, \
                 got {status} with {after}"
            );
        }
    }
}

#[tokio::test]
async fn the_third_party_recorder_create_is_reserved_to_the_linked_service_too() {
    // The service Config records a third-party cloud service provider's resources for
    // (`state::THIRD_PARTY_SERVICE_LINKED_PRINCIPALS`), whose create states the rule in
    // its own documentation.
    for service_principal in THIRD_PARTY_SERVICE_LINKED_PRINCIPALS {
        let emulator = Emulator::new();
        let connector_arn = crate::config_connectors::seed_connector(
            &emulator,
            "00000000-0000-0000-0000-000000000001",
            "client-one",
        );
        let body = json!({
            "ServicePrincipal": service_principal,
            "ConnectorArn": connector_arn,
            "ScopeConfiguration": { "scopeType": "tenant", "allRegions": true },
        });

        for (case, caller) in [
            ("a client calling the API itself", None),
            ("another service of this emulator", Some(ANOTHER_SERVICE)),
        ] {
            let (status, parsed) = match caller {
                None => emulator.call(PUT_THIRD_PARTY, &body).await,
                Some(principal) => {
                    emulator
                        .call_as_service(principal, PUT_THIRD_PARTY, &body)
                        .await
                }
            };
            let (code, message) = code_and_message(&parsed);
            assert_eq!(
                (status, code.as_str(), message.as_str()),
                (400, "AccessDeniedException", MANAGED_BY_A_SERVICE_MESSAGE),
                "case {case:?} ({service_principal:?}): expected the third-party create to \
                 be refused, got {status} with {parsed}"
            );
        }

        // The linked service's own create is served.
        let created = emulator
            .ok_as_service(service_principal, PUT_THIRD_PARTY, &body)
            .await;
        assert!(
            created["Arn"].as_str().is_some_and(|arn| !arn.is_empty()),
            "{service_principal:?}: the linked service's own create must be served, \
             got {created}"
        );
    }
}

#[tokio::test]
async fn a_service_principal_this_account_holds_no_recorder_for_is_refused_about_the_principal() {
    // Rows differ along the FORM of a `ServicePrincipal` the modelled constraints admit
    // (`@length(1, 128)`, `@pattern ^[\w+=,.@-]+$`, from
    // `smithy_query(query="operation", operation="DeleteServiceLinkedConfigurationRecorder")`)
    // and that names no service-linked configuration recorder of this account: a bare
    // label, another DNS suffix, a value built only from the pattern's other character
    // classes, an IAM-style principal, a hyphen-bounded label, the supported service
    // mis-cased, and the longest value the model allows.
    let longest = format!("{}.amazonaws.com", "x".repeat(114));
    let unresolvable: Vec<(&str, String)> = vec![
        ("a bare service label", "ssm".to_string()),
        ("another DNS suffix", "ssm.amazon.com".to_string()),
        ("only the pattern's other classes", "a+b=c,d@e-f".to_string()),
        ("an IAM-style principal", "config@amazonaws.com".to_string()),
        ("a hyphen-bounded label", "-ssm.amazonaws.com".to_string()),
        (
            "the supported service mis-cased",
            SERVICE_LINKED_PRINCIPALS[0].to_uppercase(),
        ),
        ("the longest the model allows", longest),
    ];

    let emulator = Emulator::new();
    for (case, service_principal) in &unresolvable {
        assert!(
            !service_principal.is_empty() && service_principal.len() <= 128,
            "case {case:?}: the row must satisfy the modelled length, got {} characters",
            service_principal.len()
        );
        let (status, parsed) = emulator
            .call(DELETE, &json!({ "ServicePrincipal": service_principal }))
            .await;
        let (code, message) = code_and_message(&parsed);
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (400, "ValidationException", PRINCIPAL_NOT_FOUND_MESSAGE),
            "case {case:?} ({service_principal:?}): expected the refusal to state the \
             service principal it resolved no recorder from, got {status} with {parsed}"
        );
        assert!(
            !message.contains(service_principal.as_str()),
            "case {case:?}: the refusal quotes nothing of the value, got {message:?}"
        );
    }

    // And the reads resolve a recorder from the same member, so a service this account
    // holds no recorder for is not found there either — rather than answered with an
    // empty list. Rows differ along the read and along the service named: one Config
    // creates a recorder for and one it does not.
    for read in [DESCRIBE, DESCRIBE_STATUS] {
        for service_principal in SERVICE_LINKED_PRINCIPALS {
            let (status, parsed) = emulator
                .call(read, &json!({ "ServicePrincipal": service_principal }))
                .await;
            let (code, message) = code_and_message(&parsed);
            assert_eq!(
                (status, code.as_str(), message.as_str()),
                (
                    400,
                    "NoSuchConfigurationRecorderException",
                    PRINCIPAL_NOT_FOUND_MESSAGE
                ),
                "case {read}/{service_principal:?}: expected the recorder Config cannot \
                 find, got {status} with {parsed}"
            );
        }
    }

    // The control: once the linked service's recorder IS there, the same reads answer it.
    for service_principal in SERVICE_LINKED_PRINCIPALS {
        let arn = seed_service_linked(&emulator, service_principal);
        let described = emulator
            .ok(DESCRIBE, &json!({ "ServicePrincipal": service_principal }))
            .await;
        assert_eq!(
            described["ConfigurationRecorders"][0]["arn"],
            json!(arn),
            "{service_principal:?}: the recorder this account holds must be reported, \
             got {described}"
        );
        let status = emulator
            .ok(
                DESCRIBE_STATUS,
                &json!({ "ServicePrincipal": service_principal }),
            )
            .await;
        assert_eq!(
            status["ConfigurationRecordersStatus"][0]["arn"],
            json!(arn),
            "{service_principal:?}: the status of the recorder this account holds must be \
             reported, got {status}"
        );
    }
}
