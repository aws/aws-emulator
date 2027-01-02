// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH record a call that needs a method's integration reports when
//! none stands at the address — the half of that refusal the VERB in the URI decides.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees, not what a handler returns. The emulator, the request builder, the
//! `CreateRestApi` / `CreateResource` / `PutMethod` / `PutIntegration` helpers, the
//! per-call table and the refusal assertion are this crate's existing harness, reused from
//! `rest_api_lifecycle`, `method_integration`, `integration_address_refusals` and
//! `base_path_mapping`.
//!
//! THE RULE UNDER TEST: a `NotFoundException` names the RECORD THE CALL ITSELF HAD TO FIND,
//! and for a call that needs a method's INTEGRATION — the integration's own read and patch,
//! and every call on one of its integration responses — which record that is turns on what the
//! addressed verb can key. An integration is the record a method holds for the HTTP method it
//! serves, so an address spelled with a verb of the method catalog keys one whether or not a
//! method stands under it, and the INTEGRATION is what such a call could not produce. API
//! Gateway's `ANY` catch-all is not an HTTP method but the name of a resource's catch-all
//! method, and a spelling no method can be stored under is no HTTP method either: neither keys
//! an integration on its own, so each reaches one only through the method record it names, and
//! where no method stands under it the METHOD is the record reported — the same record the
//! calls whose own target IS the method, and the two that write the method's integration slot,
//! report for that address.
//!
//! The rows span what the rule generalises over: the verb the address carries (EVERY member of
//! the service's method catalog, the catch-all among them, plus spellings outside it — another
//! letter case of a catalog verb and an HTTP method API Gateway does not configure a method
//! under), whether a method stands under that verb and whether it carries an integration, and
//! every operation whose URI reaches through the integration.

use serde_json::json;
use service_com_amazonaws_apigateway_backplanecontrolservice::ops::put_method::HTTP_METHODS;

use crate::base_path_mapping::assert_refusal;
use crate::integration_address_refusals::calls_needing_the_integration;
use crate::method_integration::{
    delete_integration, get_integration, get_method, put_integration, put_method,
    resource_with_a_method,
};
use crate::rest_api_lifecycle::{create_api, create_resource, string_member, Gateway};

/// The sentence a call that needs the INTEGRATION earns when none stands at an address its
/// verb keys, spelled out here rather than imported from the crate so a change of wording is
/// caught rather than followed. Source: API Gateway's recorded refusals of `GetIntegration` on
/// a resource that never carried a method under the addressed verb and on a method removed by
/// `DeleteMethod`.
const NO_SUCH_INTEGRATION: &str = "Invalid Integration identifier specified";

/// The sentence a refusal that names the METHOD carries; see [`NO_SUCH_INTEGRATION`]. Source:
/// API Gateway's recorded refusals of `PutIntegration` addressed at a verb no method of the
/// resource stands under, and of a `GetIntegration` reading the integration of an `ANY` method
/// no resource of the API carried.
const NO_SUCH_METHOD: &str = "Invalid Method identifier specified";

/// The modelled failure every row is answered with.
const NOT_FOUND: (u16, &str) = (404, "NotFoundException");

/// The catch-all member of the method catalog: the one entry that is not an HTTP method but
/// the name API Gateway configures a resource's catch-all method under. Source:
/// `crate::ops::put_method::HTTP_METHODS`, the catalog the API Gateway developer guide lists
/// for a method's HTTP verb.
const CATCH_ALL: &str = "ANY";

/// One row of the catalog sweep: the verb an address carries and the record a call needing its
/// integration is refused with where NO method stands under it.
///
/// Written out rather than computed, so the expectation is the rule and not the
/// implementation's own predicate: every HTTP verb of the catalog keys an integration, the
/// catch-all does not.
fn catalog_rows() -> Vec<(&'static str, &'static str)> {
    vec![
        ("DELETE", NO_SUCH_INTEGRATION),
        ("GET", NO_SUCH_INTEGRATION),
        ("HEAD", NO_SUCH_INTEGRATION),
        ("OPTIONS", NO_SUCH_INTEGRATION),
        ("PATCH", NO_SUCH_INTEGRATION),
        ("POST", NO_SUCH_INTEGRATION),
        ("PUT", NO_SUCH_INTEGRATION),
        (CATCH_ALL, NO_SUCH_METHOD),
    ]
}

/// Spellings NO method can be stored under, every one of which an integration-needing call
/// reports the METHOD for: none of them is an HTTP method the service keys a method's
/// integration by, so each can only name a method record, and there is none.
///
/// `TRACE` and `CONNECT` are HTTP methods the catalog does NOT list, and the letter-case rows
/// are catalog verbs a method is not addressed by (a verb is resolved exactly as the request
/// spelled it).
fn rows_outside_the_catalog() -> Vec<&'static str> {
    vec!["any", "Any", "get", "TRACE", "CONNECT"]
}

#[tokio::test]
async fn a_verb_with_no_method_reports_the_integration_it_keys_or_the_method_it_names() {
    // The sweep below is the CATALOG's, so a verb added to the service's catalog is a row it
    // does not yet have rather than one it silently skips.
    let mut swept: Vec<&str> = catalog_rows().iter().map(|(verb, _)| *verb).collect();
    swept.sort_unstable();
    let mut catalog: Vec<&str> = HTTP_METHODS.to_vec();
    catalog.sort_unstable();
    assert_eq!(
        swept, catalog,
        "case the catalog sweep: expected a row per verb of the method catalog, got {swept:?} \
         against {catalog:?}"
    );

    let gateway = Gateway::new();
    let (api, root) = create_api(&gateway, "integration-address-verb-class").await;
    // A resource carrying NO method at all, so every verb below is addressed at an address
    // where nothing stands: the resource resolves and the method does not.
    let orphan = string_member(
        &create_resource(&gateway, &api, &root, "orphan").await,
        "id",
        "orphan",
    );

    let rows: Vec<(String, &str, &str)> = catalog_rows()
        .into_iter()
        .map(|(verb, expected)| {
            (
                format!("the catalog verb {verb}, which the resource holds no method under"),
                verb,
                expected,
            )
        })
        .chain(rows_outside_the_catalog().into_iter().map(|verb| {
            (
                format!("the spelling {verb:?}, which no method can be stored under"),
                verb,
                NO_SUCH_METHOD,
            )
        }))
        .collect();

    for (condition, verb, expected) in &rows {
        // EVERY call that needs the integration reports the same record for one address: what
        // it had to find and could not, not what hangs under it in the URI.
        for (operation, http_method, suffix, body) in calls_needing_the_integration() {
            let case = format!("{operation} on {condition}");
            let answer = gateway
                .call(
                    http_method,
                    &format!("/restapis/{api}/resources/{orphan}/methods/{verb}{suffix}"),
                    body,
                )
                .await;
            assert_refusal(&answer, NOT_FOUND, expected, &case);
        }

        // The contrast on the SAME address: the calls that need the METHOD report the method
        // for every verb, which is what the catch-all's rows above say as well — a client is
        // told the method is the record to create before an integration can be attached.
        for (operation, answer) in [
            ("GetMethod", get_method(&gateway, &api, &orphan, verb).await),
            (
                "PutIntegration",
                put_integration(&gateway, &api, &orphan, verb, json!({ "type": "MOCK" })).await,
            ),
            (
                "DeleteIntegration",
                delete_integration(&gateway, &api, &orphan, verb).await,
            ),
        ] {
            let case = format!("{operation} on {condition}");
            assert_refusal(&answer, NOT_FOUND, NO_SUCH_METHOD, &case);
        }
    }
}

#[tokio::test]
async fn a_method_that_stands_reports_its_empty_slot_whatever_verb_it_is_configured_under() {
    let gateway = Gateway::new();
    let (api, root) = create_api(&gateway, "integration-address-standing-method").await;

    // Rows differ in the verb the method is configured under — the catch-all and verbs of the
    // catalog — because with the method standing the verb no longer decides anything: the
    // record every such call had to find is the integration the slot does not hold.
    for verb in [CATCH_ALL, "GET", "POST"] {
        let resource = resource_with_a_method(
            &gateway,
            &api,
            &root,
            &format!("standing-{}", verb.to_ascii_lowercase()),
            verb,
            json!({}),
        )
        .await;

        for (operation, http_method, suffix, body) in calls_needing_the_integration() {
            let case = format!("{operation} on a standing {verb} method with an empty slot");
            let answer = gateway
                .call(
                    http_method,
                    &format!("/restapis/{api}/resources/{resource}/methods/{verb}{suffix}"),
                    body,
                )
                .await;
            assert_refusal(&answer, NOT_FOUND, NO_SUCH_INTEGRATION, &case);
        }

        // And the slot FILLS: the refusals above report the state of the address, so the same
        // read is served once an integration stands there — the catch-all included.
        let attached =
            put_integration(&gateway, &api, &resource, verb, json!({ "type": "MOCK" })).await;
        assert_eq!(
            attached.status, 201,
            "case PutIntegration on the standing {verb} method: expected 201, got {} with {:?}",
            attached.status, attached.body
        );
        let served = get_integration(&gateway, &api, &resource, verb).await;
        assert_eq!(
            served.status, 200,
            "case GetIntegration on the {verb} method once it carries one: expected 200, got {} \
             with {:?}",
            served.status, served.body
        );
        assert_eq!(
            served.body["type"].as_str(),
            Some("MOCK"),
            "case GetIntegration on the {verb} method once it carries one: expected the stored \
             type, got {:?}",
            served.body["type"]
        );

        // Removing the method takes the integration with it, which puts the address back in the
        // state the first test tables: the catch-all then names no method and reports the
        // method, while a catalog verb still keys the integration it could not produce.
        let removed = gateway
            .call(
                "DELETE",
                &format!("/restapis/{api}/resources/{resource}/methods/{verb}"),
                None,
            )
            .await;
        assert_eq!(
            removed.status, 204,
            "case DeleteMethod({verb}): expected the modelled 204, got {} with {:?}",
            removed.status, removed.body
        );
        let expected = if verb == CATCH_ALL {
            NO_SUCH_METHOD
        } else {
            NO_SUCH_INTEGRATION
        };
        assert_refusal(
            &get_integration(&gateway, &api, &resource, verb).await,
            NOT_FOUND,
            expected,
            &format!("GetIntegration once the {verb} method is gone"),
        );

        // Standing the method up again makes the address readable once more, so none of the
        // refusals above is a latch.
        put_method(&gateway, &api, &resource, verb).await;
        let again = put_integration(&gateway, &api, &resource, verb, json!({ "type": "MOCK" })).await;
        assert_eq!(
            again.status, 201,
            "case PutIntegration on the recreated {verb} method: expected 201, got {} with {:?}",
            again.status, again.body
        );
    }
}
