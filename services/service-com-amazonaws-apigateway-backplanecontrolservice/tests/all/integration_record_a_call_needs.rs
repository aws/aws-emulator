// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH RECORD a refusal names when a call addressed at a method's
//! integration, or at one of that integration's responses, finds no integration standing.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees, not what a handler returns. The emulator, the request builder, the
//! `CreateRestApi` / `CreateResource` / `PutMethod` / `PutIntegration` /
//! `PutIntegrationResponse` helpers, the wired-resource and `DeleteMethod` helpers, the
//! per-call table and the refusal assertion are this crate's existing harness, reused from
//! `rest_api_lifecycle`, `method_integration`, `integration_response`,
//! `absent_integration_read_refusal`, `integration_address_refusals` and `base_path_mapping`.
//!
//! THE RULE UNDER TEST: a `NotFoundException` names THE RECORD THE CALL ITSELF HAD TO FIND. A
//! method's integration is keyed by the HTTP METHOD it serves, so a call that needs the
//! INTEGRATION to stand is refused with the integration whenever none stands at an address an
//! HTTP verb keys — the method's slot being empty and the resource holding no method under
//! that verb leave the caller the same record to create. A spelling that is not an HTTP method
//! (API Gateway's `ANY` catch-all, a verb outside the catalog or one of them in another letter
//! case) keys no integration of its own, so where it names no standing method the METHOD is
//! the record reported, as it is to the calls that need the method itself (the method's own
//! read, and the two that write its integration slot); and a `statusCode` naming no response
//! of an integration that DOES stand reports the status code.
//!
//! The rows span what the rule generalises over: the way the address comes to carry no
//! integration (a resource with no method at all, a catalog verb the resource holds no method
//! under, the `ANY` catch-all, a verb spelled outside the catalog, a method removed with its
//! integration, a method that never carried one, an integration cleared by
//! `DeleteIntegration`), the verb the address carries, and every operation whose URI reaches
//! through the integration.

use serde_json::json;

use crate::absent_integration_read_refusal::{delete_method, wired_resource, STORED_CODE};
use crate::base_path_mapping::assert_refusal;
use crate::integration_address_refusals::calls_needing_the_integration;
use crate::integration_response::{get_integration_response, put_integration_response};
use crate::method_integration::{
    delete_integration, get_integration, get_method, put_integration, put_method,
    resource_with_a_method,
};
use crate::rest_api_lifecycle::{create_api, create_resource, string_member, Gateway};

/// The sentence a call that needs the INTEGRATION earns when none stands at the address,
/// spelled out here rather than imported from the crate so a change of wording is caught
/// rather than followed. Source: API Gateway's recorded refusals of `GetIntegration` after
/// `DeleteMethod`, of `GetIntegration` on a resource that never carried a method, and of
/// `GetIntegrationResponse` for a verb no method was ever defined under.
const NO_SUCH_INTEGRATION: &str = "Invalid Integration identifier specified";

/// The sentence a call that needs the METHOD earns when the verb names none of the resource;
/// see [`NO_SUCH_INTEGRATION`]. Source: API Gateway's recorded refusal of `PutIntegration` on a
/// resource with no method under the addressed verb.
const NO_SUCH_METHOD: &str = "Invalid Method identifier specified";

/// The sentence a `statusCode` naming no response of an integration that STANDS earns; see
/// [`NO_SUCH_INTEGRATION`]. Source: API Gateway's recorded refusal of `GetIntegrationResponse`
/// for a status code the addressed integration holds no response under.
const NO_SUCH_RESPONSE_CODE: &str = "Invalid Response status code specified";

/// The modelled failure every row is answered with.
const NOT_FOUND: (u16, &str) = (404, "NotFoundException");

#[tokio::test]
async fn a_call_that_needs_the_integration_reports_the_record_the_verb_left_unresolvable() {
    let gateway = Gateway::new();
    let (api, root) = create_api(&gateway, "integration-record-needed").await;

    // One resource per way an address comes to carry no integration, each addressed by its
    // own verb so no row rests on another's records.
    //
    // A resource that never carried a method at all.
    let orphan = string_member(
        &create_resource(&gateway, &api, &root, "orphan").await,
        "id",
        "orphan",
    );
    // A resource carrying another method, addressed by a catalog verb and by the `ANY`
    // catch-all, neither of which names a method of it.
    let other_verb = wired_resource(&gateway, &api, &root, "other-verb", "GET").await;
    // A method stood up with its integration and then REMOVED, which takes the integration
    // with it.
    let removed = wired_resource(&gateway, &api, &root, "removed", "POST").await;
    let gone = delete_method(&gateway, &api, &removed, "POST").await;
    assert_eq!(
        gone.status, 204,
        "case DeleteMethod(removed/POST): expected the modelled 204, got {} with {:?}",
        gone.status, gone.body
    );
    // A method standing with an empty slot: one that never carried an integration ...
    let bare = resource_with_a_method(&gateway, &api, &root, "bare", "PUT", json!({})).await;
    // ... and one whose integration was cleared by `DeleteIntegration`.
    let cleared = wired_resource(&gateway, &api, &root, "cleared", "DELETE").await;
    let dropped = delete_integration(&gateway, &api, &cleared, "DELETE").await;
    assert_eq!(
        dropped.status, 204,
        "case DeleteIntegration(cleared/DELETE): expected the modelled 204, got {} with {:?}",
        dropped.status, dropped.body
    );

    // (the condition, the resource, the verb, whether a method stands at that address, the
    // record a call needing the integration could not produce there)
    let conditions: Vec<(&str, &str, &str, bool, &str)> = vec![
        (
            "a resource that carries no method at all",
            orphan.as_str(),
            "GET",
            false,
            NO_SUCH_INTEGRATION,
        ),
        (
            "a catalog verb the resource holds no method under",
            other_verb.as_str(),
            "PATCH",
            false,
            NO_SUCH_INTEGRATION,
        ),
        (
            "the ANY catch-all, which names no method of the resource",
            other_verb.as_str(),
            "ANY",
            false,
            NO_SUCH_METHOD,
        ),
        (
            "a standing method addressed outside the catalog spelling",
            other_verb.as_str(),
            "get",
            false,
            NO_SUCH_METHOD,
        ),
        (
            "a method removed with the integration it carried",
            removed.as_str(),
            "POST",
            false,
            NO_SUCH_INTEGRATION,
        ),
        (
            "a method that never carried an integration",
            bare.as_str(),
            "PUT",
            true,
            NO_SUCH_INTEGRATION,
        ),
        (
            "a method whose integration was cleared",
            cleared.as_str(),
            "DELETE",
            true,
            NO_SUCH_INTEGRATION,
        ),
    ];

    for (condition, resource, verb, method_stands, expected) in &conditions {
        // Every call that needs the integration record states the SAME sentence for one of
        // these conditions: the record it had to find and could not — the integration wherever
        // the verb keys one, and the method where the verb can only name a method record.
        for (operation, http_method, suffix, body) in calls_needing_the_integration() {
            let case = format!("{operation} on {condition}");
            let answer = gateway
                .call(
                    http_method,
                    &format!("/restapis/{api}/resources/{resource}/methods/{verb}{suffix}"),
                    body,
                )
                .await;
            assert_refusal(&answer, NOT_FOUND, expected, &case);
        }

        // The contrast on the SAME address: the method's own read and the two calls that
        // write the method's integration slot need the METHOD, so where no method stands they
        // report that record, and where one does they are served.
        let case = format!("GetMethod on {condition}");
        let read = get_method(&gateway, &api, resource, verb).await;
        if *method_stands {
            assert_eq!(
                read.status, 200,
                "case {case}: expected 200 for a method that stands, got {} with {:?}",
                read.status, read.body
            );
        } else {
            assert_refusal(&read, NOT_FOUND, NO_SUCH_METHOD, &case);
        }

        let case = format!("DeleteIntegration on {condition}");
        let cleared_again = delete_integration(&gateway, &api, resource, verb).await;
        if *method_stands {
            assert_eq!(
                cleared_again.status, 204,
                "case {case}: expected the modelled 204 for a method that stands, got {} with \
                 {:?}",
                cleared_again.status, cleared_again.body
            );
        } else {
            assert_refusal(&cleared_again, NOT_FOUND, NO_SUCH_METHOD, &case);
        }

        // `PutIntegration` is last for the row: where the method stands it ATTACHES the
        // integration the rows above found none of, which is what makes those refusals about
        // the state of the address and not a latch.
        let case = format!("PutIntegration on {condition}");
        let attached =
            put_integration(&gateway, &api, resource, verb, json!({ "type": "MOCK" })).await;
        if *method_stands {
            assert_eq!(
                attached.status, 201,
                "case {case}: expected 201 for a method that stands, got {} with {:?}",
                attached.status, attached.body
            );
            let served = get_integration(&gateway, &api, resource, verb).await;
            assert_eq!(
                served.status, 200,
                "case GetIntegration once {condition} carries one: expected 200, got {} with \
                 {:?}",
                served.status, served.body
            );
        } else {
            assert_refusal(&attached, NOT_FOUND, NO_SUCH_METHOD, &case);
        }
    }
}

#[tokio::test]
async fn an_integration_that_stands_reports_the_caller_s_status_code() {
    let gateway = Gateway::new();
    let (api, root) = create_api(&gateway, "integration-record-codes").await;
    let resource = wired_resource(&gateway, &api, &root, "pets", "GET").await;

    // With the integration standing, the record the read could not produce is the response
    // the CALLER keyed: rows differ in the code, over the classes a modelled `statusCode`
    // takes (success, redirection, client error, server error).
    for code in ["201", "302", "404", "500"] {
        let case = format!("GetIntegrationResponse({code}) on an integration that stands");
        assert_refusal(
            &get_integration_response(&gateway, &api, &resource, "GET", code).await,
            NOT_FOUND,
            NO_SUCH_RESPONSE_CODE,
            &case,
        );
    }

    // Remove the METHOD and the same codes report the integration instead: with no integration
    // standing, the caller's key is never reached, and the three sentences of this address
    // stay distinct from one another.
    let gone = delete_method(&gateway, &api, &resource, "GET").await;
    assert_eq!(
        gone.status, 204,
        "case DeleteMethod(pets/GET): expected the modelled 204, got {} with {:?}",
        gone.status, gone.body
    );
    for code in [STORED_CODE, "404"] {
        let case = format!("GetIntegrationResponse({code}) once the method is gone");
        assert_refusal(
            &get_integration_response(&gateway, &api, &resource, "GET", code).await,
            NOT_FOUND,
            NO_SUCH_INTEGRATION,
            &case,
        );
    }
    assert_refusal(
        &get_method(&gateway, &api, &resource, "GET").await,
        NOT_FOUND,
        NO_SUCH_METHOD,
        "GetMethod once the method is gone",
    );

    // And standing the method and its integration up again makes the stored code resolvable
    // once more, so each refusal above reported state.
    put_method(&gateway, &api, &resource, "GET").await;
    let created = put_integration(&gateway, &api, &resource, "GET", json!({ "type": "MOCK" })).await;
    assert_eq!(
        created.status, 201,
        "case PutIntegration after the method was recreated: expected 201, got {} with {:?}",
        created.status, created.body
    );
    let response =
        put_integration_response(&gateway, &api, &resource, "GET", STORED_CODE, json!({})).await;
    assert_eq!(
        response.status, 201,
        "case PutIntegrationResponse after the method was recreated: expected 201, got {} with \
         {:?}",
        response.status, response.body
    );
    let served = get_integration_response(&gateway, &api, &resource, "GET", STORED_CODE).await;
    assert_eq!(
        served.status, 200,
        "case GetIntegrationResponse({STORED_CODE}) on the recreated integration: expected 200, \
         got {} with {:?}",
        served.status, served.body
    );
}
