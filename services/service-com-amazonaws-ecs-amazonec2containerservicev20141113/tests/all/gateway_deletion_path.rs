// SPDX-License-Identifier: CC0-1.0

//! The gateway DELETION PATH, driven end to end over HTTP: what deletion protection does to a
//! delete, and how the two delete-time refusals of a gateway that is not there are told apart.
//!
//! The rules under test, each asserted over a table that spans its class rather than over the
//! one request that exposed it:
//!
//! 1. `Gateway$deletionProtection` ("Specifies whether deletion protection is enabled for the
//!    gateway") is a GUARD: while it is on for the addressed gateway, `DeleteGateway` refuses —
//!    `ClientException`, the sentence of that refusal — and the gateway SURVIVES, however the
//!    flag came to be on (the create's documented default, a value the create named, a value
//!    `UpdateGateway` wrote) and whichever of the two documented forms addresses it.
//! 2. `UpdateGateway` writes `deletionProtection` onto the stored gateway and the update
//!    SETTLES: "UpdateGateway is an asynchronous operation ... the gateway reports a status of
//!    UPDATE_IN_PROGRESS until the update completes", so the call answers
//!    `UPDATE_IN_PROGRESS` and a `DescribeGateway` poll reaches the terminal `UPDATE_COMPLETE`
//!    the enum documents, reporting the value the update asked for. With protection cleared the
//!    same delete is carried out and reports the gateway it removed — its own ARN, its own name
//!    and `DELETED`.
//! 3. A delete of a gateway that is not there is refused by PROVENANCE: a gateway this account
//!    held and deleted earns `GatewayNotFoundException` naming the identifier the request
//!    addressed ("After you delete a gateway, subsequent requests for it return a
//!    GatewayNotFoundException"), while a reference this account resolves no gateway of its own
//!    for earns the one sentence this surface publishes for a gateway it will not act on, which
//!    conflates "you may not" with "there is none" so a caller cannot probe for gateways it
//!    cannot see — the one sentence a READ of either is refused with.
//!
//! Every case goes through the shared wire harness in [`crate::ecs_wire`], the same front door
//! a client uses, so nothing reaches into the state struct and a response that is not computed
//! from persisted state cannot pass.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    answered, gateway_arn_of, list, ok, poll_until, refusal, service, string,
};
use crate::express_gateway_services::infrastructure_role;

/// `GatewayStatus` of a gateway a create left — `CreateGateway`: "the gateway is returned with
/// a status of ACTIVE".
const ACTIVE: &str = "ACTIVE";

/// `GatewayStatus` an accepted update leaves the gateway in —
/// `UpdateGatewayResponse$status`: "After a successful update request, the status is
/// UPDATE_IN_PROGRESS."
const UPDATE_IN_PROGRESS: &str = "UPDATE_IN_PROGRESS";

/// `GatewayStatus` of a gateway whose update has been applied —
/// `GatewayStatus$UPDATE_COMPLETE`: "The update to the gateway completed successfully."
const UPDATE_COMPLETE: &str = "UPDATE_COMPLETE";

/// `GatewayStatus` a carried-out delete reports — `DeleteGatewayResponse$status`: "After a
/// successful delete, the status is DELETED."
const DELETED: &str = "DELETED";

/// The error code a client action this service will not carry out earns.
const CLIENT_EXCEPTION: &str = "ClientException";

/// The error code a gateway of this account that was deleted earns.
const GATEWAY_NOT_FOUND_CODE: &str = "GatewayNotFoundException";

/// The error code a gateway reference this account resolves nothing for earns.
const ACCESS_DENIED_CODE: &str = "AccessDeniedException";

/// The sentence a delete of a gateway whose deletion protection is still on is refused with.
const DELETION_PROTECTED: &str = "Gateway has deletion protection enabled. Disable it before \
                                  deleting.";

/// The sentence a gateway reference this account resolves nothing for is refused with: ONE
/// sentence for a caller that may not act on the gateway and for a gateway that is not there.
const REFERENCE_DENIED: &str = "You are not authorized to perform this operation on the \
                                specified gateway, or it does not exist.";

/// How long a gateway name may be — `CreateGatewayRequest$name`: "The name must be unique
/// within your account and can be up to 255 characters."
const MAX_NAME_LENGTH: usize = 255;

/// Create one gateway of `name`, stating `deletion_protection` when the row names one, and
/// hand back the ARN the create answered — the gateway's own name and minted id both.
async fn create_gateway(
    router: &MultiServiceRouter,
    name: &str,
    deletion_protection: Option<bool>,
    case: &str,
) -> String {
    let mut request = json!({
        "name": name,
        "infrastructureRoleArn": infrastructure_role(),
        "configuration": { "hostSharedAlb": {} },
    });
    if let Some(protection) = deletion_protection {
        request["deletionProtection"] = json!(protection);
    }
    let created = ok(router, "CreateGateway", request, case).await;
    gateway_arn_of(&created, name, case)
}

/// The stored gateway as `DescribeGateway` reports it, and `None` when the read is refused
/// instead — so a case can assert either without panicking on the other.
///
/// A read that resolves no gateway is refused the ONE sentence this surface publishes for a
/// gateway it will not act on, whichever provenance the identifier has: it is the DELETE that
/// tells a gateway this account deleted from one it never held.
async fn described(router: &MultiServiceRouter, reference: &str, case: &str) -> Option<Value> {
    let (status, body) = answered(router, "DescribeGateway", json!({ "gateway": reference })).await;
    if status == 200 {
        return Some(body["gateway"].clone());
    }
    assert_eq!(
        (
            body["__type"].as_str().unwrap_or_default(),
            body["message"].as_str().unwrap_or_default()
        ),
        (ACCESS_DENIED_CODE, REFERENCE_DENIED),
        "case {case:?}: expected the conflated refusal from the read, got {status} with \
         {body}"
    );
    None
}

/// Ask for `deletion_protection` on the gateway `reference` names, and assert the call reports
/// the update as still being applied — the status the model says a successful update request
/// leaves.
async fn update_deletion_protection(
    router: &MultiServiceRouter,
    reference: &str,
    deletion_protection: bool,
    case: &str,
) {
    let updated = ok(
        router,
        "UpdateGateway",
        json!({ "gateway": reference, "deletionProtection": deletion_protection }),
        case,
    )
    .await;
    assert_eq!(
        string(&updated, "status", case),
        UPDATE_IN_PROGRESS,
        "case {case:?}: expected an accepted update to report {UPDATE_IN_PROGRESS}, got {updated}"
    );
}

/// The gateway once its update has been applied: the CLOCK owes that transition, so this waits
/// for the terminal status the enum documents rather than for a span.
async fn poll_update_complete(
    router: &MultiServiceRouter,
    reference: &str,
    case: &str,
) -> Value {
    poll_until(
        case,
        &format!("the gateway to reach {UPDATE_COMPLETE:?}"),
        || async {
            described(router, reference, case)
                .await
                .unwrap_or_else(|| panic!("case {case:?}: expected the gateway to still be there"))
        },
        |gateway| gateway["status"] == json!(UPDATE_COMPLETE),
    )
    .await
}

/// One row of the protection table: how the gateway's `deletionProtection` came to be on, and
/// which of the two documented forms the delete addresses it by.
struct ProtectedRow {
    case: &'static str,
    name: &'static str,
    /// What the create named for `deletionProtection`, `None` leaving it to its documented
    /// default ("The default is true").
    created_with: Option<bool>,
    /// Whether an `UpdateGateway` turns protection on before the delete is tried.
    protected_by_update: bool,
    by_arn: bool,
}

#[tokio::test]
async fn deletion_protection_refuses_the_delete_and_the_gateway_survives() {
    // The rows differ along what the rule generalises over: WHERE the flag's value came from
    // (the create's documented default, a value the create named, a value an update wrote over
    // a create that cleared it) and the FORM the delete addresses the gateway by.
    let rows = [
        ProtectedRow {
            case: "protection left to the create's documented default, addressed by name",
            name: "edge",
            created_with: None,
            protected_by_update: false,
            by_arn: false,
        },
        ProtectedRow {
            case: "protection the create named, addressed by ARN",
            name: "store_front-1",
            created_with: Some(true),
            protected_by_update: false,
            by_arn: true,
        },
        ProtectedRow {
            case: "protection an update turned on, addressed by name",
            name: "20261201",
            created_with: Some(false),
            protected_by_update: true,
            by_arn: false,
        },
        ProtectedRow {
            case: "protection an update turned on, addressed by ARN",
            name: "edge-two",
            created_with: Some(false),
            protected_by_update: true,
            by_arn: true,
        },
    ];

    for row in rows {
        let case = row.case;
        let router = service();
        let arn = create_gateway(&router, row.name, row.created_with, case).await;
        if row.protected_by_update {
            update_deletion_protection(&router, row.name, true, case).await;
            let settled = poll_update_complete(&router, row.name, case).await;
            assert_eq!(
                settled["deletionProtection"],
                json!(true),
                "case {case:?}: expected the update to have turned protection on, got {settled}"
            );
        }
        let reference = if row.by_arn {
            arn
        } else {
            row.name.to_string()
        };

        let (code, message) = refusal(
            &router,
            "DeleteGateway",
            json!({ "gateway": reference }),
            case,
        )
        .await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (CLIENT_EXCEPTION, DELETION_PROTECTED),
            "case {case:?}: expected {CLIENT_EXCEPTION} with {DELETION_PROTECTED:?}, got {code} \
             with {message:?}"
        );

        // The gateway the refused delete named is still there, still protected, and still
        // listed: nothing of it was removed.
        let standing = described(&router, &reference, case)
            .await
            .unwrap_or_else(|| panic!("case {case:?}: expected the refused delete to leave the \
                                       gateway addressable"));
        assert_eq!(
            standing["deletionProtection"],
            json!(true),
            "case {case:?}: expected the gateway to still be protected, got {standing}"
        );
        let listed = ok(&router, "ListGateways", json!({}), case).await;
        let names: Vec<String> = list(&listed, "gateways", case)
            .iter()
            .map(|gateway| string(gateway, "name", case))
            .collect();
        assert_eq!(
            names,
            vec![row.name.to_string()],
            "case {case:?}: expected the refused delete to leave the listing as it was, got \
             {listed}"
        );
    }
}

#[tokio::test]
async fn clearing_deletion_protection_lets_the_same_delete_through() {
    // The rows differ along the FORM the calls address the gateway by and the shape of its name
    // (plain, the hyphen and underscore the name rule admits, one at the published length
    // bound).
    let rows: [(&str, String, bool); 3] = [
        ("by name", "edge".to_string(), false),
        ("by ARN", "store_front-1".to_string(), true),
        (
            "a name at the published length bound",
            "g".repeat(MAX_NAME_LENGTH),
            false,
        ),
    ];

    for (case, name, by_arn) in rows {
        let router = service();
        let arn = create_gateway(&router, &name, Some(true), case).await;
        let reference = if by_arn { arn.clone() } else { name.clone() };

        // Protected: the delete is refused and the gateway stands.
        let (code, _) = refusal(
            &router,
            "DeleteGateway",
            json!({ "gateway": reference.clone() }),
            case,
        )
        .await;
        assert_eq!(
            code, CLIENT_EXCEPTION,
            "case {case:?}: expected the protected gateway's delete to be refused, got {code}"
        );

        // Cleared, and the update settles at the terminal status a client polls for, reporting
        // the value the update asked for.
        update_deletion_protection(&router, &reference, false, case).await;
        let settled = poll_update_complete(&router, &reference, case).await;
        assert_eq!(
            settled["deletionProtection"],
            json!(false),
            "case {case:?}: expected the update to have cleared protection, got {settled}"
        );
        assert_eq!(
            string(&settled, "gatewayArn", case),
            arn,
            "case {case:?}: expected the update to have left the gateway's own ARN, got {settled}"
        );

        // The same delete is now carried out, and reports the gateway it removed.
        let deleted = ok(
            &router,
            "DeleteGateway",
            json!({ "gateway": reference.clone() }),
            case,
        )
        .await;
        assert_eq!(
            (
                string(&deleted, "gatewayArn", case),
                string(&deleted, "name", case),
                string(&deleted, "status", case)
            ),
            (arn.clone(), name.clone(), DELETED.to_string()),
            "case {case:?}: expected the delete to report the gateway it removed in {DELETED}, \
             got {deleted}"
        );
        assert!(
            described(&router, &reference, case).await.is_none(),
            "case {case:?}: expected the deleted gateway to be gone"
        );
    }
}

/// One row of the refusal table: what the delete addresses, and the error code and sentence the
/// identifier's provenance earns it.
struct ProvenanceRow {
    case: &'static str,
    /// The gateway name the row creates and deletes first, `None` when the row names a gateway
    /// this account never held.
    held: Option<&'static str>,
    /// What the second delete's `gateway` member carries, built from the ARN of the row's own
    /// gateway — the one it deleted, or, for a row that held none, the gateway beside it, so an
    /// ARN of the FORM this service hands out can still name a gateway this account never held.
    addressed: Box<dyn Fn(&str) -> String>,
    code: &'static str,
    /// The sentence the refusal states, built from what the request addressed.
    message: Box<dyn Fn(&str) -> String>,
}

#[tokio::test]
async fn a_delete_of_a_gateway_that_is_not_there_is_refused_by_provenance() {
    const UNHELD: &str = "nothing-holds-this";
    // The gateway every row holds beside the one it addresses, so a row that names a gateway
    // this account never held is still asking an account that HOLDS gateways.
    const BESIDE: &str = "left-alone";
    // The rows differ along the PROVENANCE of the identifier (a gateway this account deleted, a
    // name it never held) and along the form and shape of the identifier itself — so the
    // variable part of the not-found sentence is shown to be the identifier the REQUEST carried
    // rather than anything the store holds.
    let rows = [
        ProvenanceRow {
            case: "a gateway this account deleted, addressed by its name",
            held: Some("edge"),
            addressed: Box::new(|_| "edge".to_string()),
            code: GATEWAY_NOT_FOUND_CODE,
            message: Box::new(|_| "Gateway not found: edge".to_string()),
        },
        ProvenanceRow {
            case: "the same deleted gateway, addressed by its ARN",
            held: Some("edge"),
            addressed: Box::new(|arn| arn.to_string()),
            code: GATEWAY_NOT_FOUND_CODE,
            message: Box::new(|arn| format!("Gateway not found: {arn}")),
        },
        ProvenanceRow {
            case: "a deleted gateway whose name carries the characters the name rule admits",
            held: Some("store_front-1"),
            addressed: Box::new(|_| "store_front-1".to_string()),
            code: GATEWAY_NOT_FOUND_CODE,
            message: Box::new(|_| "Gateway not found: store_front-1".to_string()),
        },
        ProvenanceRow {
            case: "a name this account never held",
            held: None,
            addressed: Box::new(|_| UNHELD.to_string()),
            code: ACCESS_DENIED_CODE,
            message: Box::new(|_| REFERENCE_DENIED.to_string()),
        },
        ProvenanceRow {
            case: "an ARN of this account and Region whose name it never held",
            held: None,
            addressed: Box::new(|arn| arn.replacen(BESIDE, UNHELD, 1)),
            code: ACCESS_DENIED_CODE,
            message: Box::new(|_| REFERENCE_DENIED.to_string()),
        },
        ProvenanceRow {
            case: "a name at the published length bound this account never held",
            held: None,
            addressed: Box::new(move |_| "g".repeat(MAX_NAME_LENGTH)),
            code: ACCESS_DENIED_CODE,
            message: Box::new(|_| REFERENCE_DENIED.to_string()),
        },
        ProvenanceRow {
            case: "a name of digits alone this account never held",
            held: None,
            addressed: Box::new(|_| "20261201".to_string()),
            code: ACCESS_DENIED_CODE,
            message: Box::new(|_| REFERENCE_DENIED.to_string()),
        },
    ];

    for row in rows {
        let case = row.case;
        let router = service();
        // A gateway beside the one each row addresses, so a row that names a gateway this
        // account never held is still asking an account that HOLDS gateways.
        let beside = create_gateway(&router, BESIDE, Some(false), case).await;
        let mut of_the_row = beside;
        if let Some(name) = row.held {
            of_the_row = create_gateway(&router, name, Some(false), case).await;
            ok(
                &router,
                "DeleteGateway",
                json!({ "gateway": name }),
                case,
            )
            .await;
        }
        let addressed = (row.addressed)(&of_the_row);
        let expected = (row.message)(&of_the_row);

        let (code, message) = refusal(
            &router,
            "DeleteGateway",
            json!({ "gateway": addressed.clone() }),
            case,
        )
        .await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (row.code, expected.as_str()),
            "case {case:?}: expected {} with {expected:?}, got {code} with {message:?}",
            row.code
        );

        // The gateway the row did not address is untouched by any of it.
        let standing = described(&router, BESIDE, case).await;
        assert_eq!(
            standing.as_ref().map(|gateway| string(gateway, "status", case)),
            Some(ACTIVE.to_string()),
            "case {case:?}: expected the gateway beside it to stand, got {standing:?}"
        );
    }
}
