// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH identifier a call addressed at a method's integration
//! reports as unresolvable.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees, not what a handler returns. The emulator, the request builder, the
//! `CreateRestApi`/`CreateResource`/`PutMethod`/`PutIntegration` helpers and the refusal
//! assertion are this crate's existing harness, reused from `rest_api_lifecycle`,
//! `method_integration` and `base_path_mapping`.
//!
//! The RULE under test: the `NotFoundException` names the RECORD THE CALL ITSELF HAD TO FIND.
//! A method's integration is keyed by the HTTP METHOD it serves, so a call that needs the
//! integration to stand — the integration's own read and patch, and every call on one of its
//! integration responses — addressed by an HTTP verb is refused with the integration
//! ("Invalid Integration identifier specified") whenever no integration stands at the address,
//! whether the method's slot is empty or the resource holds no method under that verb; an
//! address spelled with `ANY`, API Gateway's catch-all, keys no integration of its own and so
//! reaches one only through the catch-all METHOD, which is the record reported
//! ("Invalid Method identifier specified") where none stands. That same method sentence is what
//! the calls needing the METHOD report — the ones whose own target IS the method, and the two
//! that write the method's integration slot (`PutIntegration` attaches one,
//! `DeleteIntegration` clears it).
//!
//! The rows span every operation whose URI carries the verb below the integration — the
//! integration's own read, patch and delete, and all four calls on an integration
//! RESPONSE — rather than the one recorded call, and each is sent against both conditions.
//! The sibling `integration_address_resolution` suite tables the rest of that address: the
//! status code a response is keyed by, the resource half, and what the delete does with a
//! method that carries no integration.

use serde_json::{json, Value};

use crate::base_path_mapping::assert_refusal;
use crate::method_integration::{put_integration, resource_with_a_method};
use crate::rest_api_lifecycle::{create_api, Gateway};

/// The sentence a call that needs the METHOD earns when the verb names none of the resource,
/// written out here rather than imported from the crate so a change of wording is
/// caught rather than followed. Source: API Gateway's recorded refusal of a `PutIntegration`
/// whose verb names no method of the addressed resource.
const NO_SUCH_METHOD: &str = "Invalid Method identifier specified";

/// The sentence a call that needs the INTEGRATION earns when none stands at the address; see
/// [`NO_SUCH_METHOD`]. Source: API Gateway's recorded refusals of `GetIntegration` on a method
/// whose integration had been deleted, on a method removed by `DeleteMethod`, and on a
/// resource that never carried a method.
const NO_SUCH_INTEGRATION: &str = "Invalid Integration identifier specified";

/// The modelled failure both conditions are answered with.
const NOT_FOUND: (u16, &str) = (404, "NotFoundException");

/// One row: the operation, its HTTP method, the part of the URI below the method's verb,
/// and the request body it carries.
///
/// `pub(crate)` so a sibling suite tables the same calls from one list.
pub(crate) type AddressedCall<'a> = (&'a str, &'a str, &'a str, Option<Value>);

/// Every call that needs the integration record to BE THERE: the integration's own read
/// and patch, and all four calls on one of its integration responses.
///
/// `pub(crate)` because the sibling suites that sweep the same set of calls over other
/// conditions — a method removed with its integration, an imported API's addresses — table
/// one list rather than a copy each.
pub(crate) fn calls_needing_the_integration() -> Vec<AddressedCall<'static>> {
    vec![
        ("GetIntegration", "GET", "/integration", None),
        (
            "UpdateIntegration",
            "PATCH",
            "/integration",
            Some(json!({ "patchOperations": [] })),
        ),
        (
            "GetIntegrationResponse",
            "GET",
            "/integration/responses/200",
            None,
        ),
        (
            "PutIntegrationResponse",
            "PUT",
            "/integration/responses/200",
            Some(json!({})),
        ),
        (
            "UpdateIntegrationResponse",
            "PATCH",
            "/integration/responses/200",
            Some(json!({ "patchOperations": [] })),
        ),
        (
            "DeleteIntegrationResponse",
            "DELETE",
            "/integration/responses/200",
            None,
        ),
    ]
}

#[tokio::test]
async fn a_verb_the_resource_holds_no_method_under_reports_what_that_verb_could_key() {
    let gateway = Gateway::new();
    let (api, root) = create_api(&gateway, "integration-address-no-method").await;
    // The resource carries a GET method, so the rows address a verb of the catalog that
    // was never put on it: the resource resolves and no integration stands at the address.
    let resource =
        resource_with_a_method(&gateway, &api, &root, "pets", "GET", json!({})).await;
    let created = put_integration(&gateway, &api, &resource, "GET", json!({ "type": "MOCK" })).await;
    assert_eq!(
        created.status, 201,
        "case PutIntegration(GET): expected 201, got {} with {:?}",
        created.status, created.body
    );

    // Rows also differ in the unresolvable verb, so the refusal is shown to be the
    // identifier's and not one verb's: an HTTP verb keys the integration the call needed,
    // while the `ANY` catch-all keys none and names the method it could not find.
    for (verb, expected) in [
        ("POST", NO_SUCH_INTEGRATION),
        ("DELETE", NO_SUCH_INTEGRATION),
        ("ANY", NO_SUCH_METHOD),
    ] {
        for (operation, method, suffix, body) in calls_needing_the_integration() {
            let case = format!("{operation} on the {verb} method, which was never created");
            let answer = gateway
                .call(
                    method,
                    &format!("/restapis/{api}/resources/{resource}/methods/{verb}{suffix}"),
                    body,
                )
                .await;
            assert_refusal(&answer, NOT_FOUND, expected, &case);
        }

        // The two calls that WRITE the method's integration slot need the METHOD to attach
        // one to, or clear it on, so they report that record instead.
        let case = format!("PutIntegration on the {verb} method, which was never created");
        let answer = put_integration(&gateway, &api, &resource, verb, json!({ "type": "MOCK" })).await;
        assert_refusal(&answer, NOT_FOUND, NO_SUCH_METHOD, &case);
        let case = format!("DeleteIntegration on the {verb} method, which was never created");
        let answer = gateway
            .call(
                "DELETE",
                &format!("/restapis/{api}/resources/{resource}/methods/{verb}/integration"),
                None,
            )
            .await;
        assert_refusal(&answer, NOT_FOUND, NO_SUCH_METHOD, &case);
    }
}

#[tokio::test]
async fn a_method_that_carries_no_integration_reports_the_integration() {
    let gateway = Gateway::new();
    let (api, root) = create_api(&gateway, "integration-address-no-integration").await;

    // Rows differ in the verb the method was created under, and each gets its own
    // resource so no row's expectation rests on another's integration.
    for verb in ["GET", "POST", "ANY"] {
        let resource = resource_with_a_method(
            &gateway,
            &api,
            &root,
            &format!("pets-{verb}"),
            verb,
            json!({}),
        )
        .await;
        for (operation, method, suffix, body) in calls_needing_the_integration() {
            let case = format!("{operation} on the {verb} method, which carries no integration");
            let answer = gateway
                .call(
                    method,
                    &format!("/restapis/{api}/resources/{resource}/methods/{verb}{suffix}"),
                    body,
                )
                .await;
            assert_refusal(&answer, NOT_FOUND, NO_SUCH_INTEGRATION, &case);
        }

        // The integration is the ONE record that slot of the method holds, so a method
        // that already carries none is in the state `DeleteIntegration` asks for.
        let cleared = gateway
            .call(
                "DELETE",
                &format!("/restapis/{api}/resources/{resource}/methods/{verb}/integration"),
                None,
            )
            .await;
        assert_eq!(
            cleared.status, 204,
            "case DeleteIntegration on the {verb} method, which carries no integration: \
             expected the modelled 204, got {} with {:?}",
            cleared.status, cleared.body
        );

        // And the call that creates the integration is served: the method it attaches one
        // to is exactly the record the rows above found no integration under.
        let created =
            put_integration(&gateway, &api, &resource, verb, json!({ "type": "MOCK" })).await;
        assert_eq!(
            created.status, 201,
            "case PutIntegration({verb}): expected 201 on a method with no integration, got {} with {:?}",
            created.status, created.body
        );
    }
}

#[tokio::test]
async fn each_call_reports_the_record_it_had_to_find() {
    let gateway = Gateway::new();
    let (api, root) = create_api(&gateway, "integration-address-contrast").await;
    let resource =
        resource_with_a_method(&gateway, &api, &root, "pets", "GET", json!({})).await;

    let absent_method = gateway
        .call(
            "GET",
            &format!("/restapis/{api}/resources/{resource}/methods/POST/integration"),
            None,
        )
        .await;
    let no_integration = gateway
        .call(
            "GET",
            &format!("/restapis/{api}/resources/{resource}/methods/GET/integration"),
            None,
        )
        .await;

    assert_refusal(
        &absent_method,
        NOT_FOUND,
        NO_SUCH_INTEGRATION,
        "GetIntegration on a method that does not exist",
    );
    assert_refusal(
        &no_integration,
        NOT_FOUND,
        NO_SUCH_INTEGRATION,
        "GetIntegration on a method with no integration",
    );
    assert_eq!(
        absent_method.body["message"], no_integration.body["message"],
        "case the two ways the read finds no integration: expected one sentence, got {:?} \
         and {:?}",
        absent_method.body["message"], no_integration.body["message"]
    );

    // The call that WRITES the slot needs the method it attaches one to, so it reports a
    // different record for the same address: what the two sentences tell a client apart is
    // WHICH record the call it made had to find.
    let attached = put_integration(&gateway, &api, &resource, "POST", json!({ "type": "MOCK" })).await;
    assert_refusal(
        &attached,
        NOT_FOUND,
        NO_SUCH_METHOD,
        "PutIntegration on a method that does not exist",
    );
    assert_ne!(
        attached.body["message"], absent_method.body["message"],
        "case the absent method over both classes of call: expected a sentence each, got {:?} \
         for both",
        absent_method.body["message"]
    );
}
