// SPDX-License-Identifier: CC0-1.0

//! Which paths write the store of application associations, and which leave it exactly as
//! they found it.
//!
//! The RULE under test: an application association is written only by the client side that
//! associates the application — AppIntegrations publishes no create for one
//! (`smithy_query(query="digest")` binds a create for every other resource of this service
//! and none for this one) — and the only request of this API that writes the store is a
//! `DeleteApplication` that REMOVES the application the records belong to, which drops
//! exactly that application's and so only ever shrinks the map. Every other operation the
//! service publishes reports or changes something else and leaves the map untouched,
//! including a delete the request does not force, which is refused while an association
//! stands, and `DeleteEventIntegration`, which refuses such a delete instead of dropping
//! anything.
//!
//! That is the census `src/state.rs` prints over the field, so this suite holds it: the
//! first table runs EVERY published operation against a store holding associations and
//! compares the whole map before and after, and the second drives the two paths that do
//! write it — a client's associate and disassociate, then the delete of the application —
//! with every visible half read back off the wire.
//!
//! Rows span what the rule generalises over: which operation is called and on what kind of
//! resource (an application, an event integration, a data integration, a tag), how many
//! clients hold the application, how many of them give the association back before the
//! delete, and what the request says about `Force`.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use service_com_amazonaws_appintegrations_amazonappintegrationservice::state::client_application_associations::{
    associate_application, disassociate_application, ApplicationAssociateOutcome,
};
use service_com_amazonaws_appintegrations_amazonappintegrationservice::state::ApplicationAssociationRecord;

use super::harness::{encode_label, Emulator, Reply, REGION};

/// What a successful tagging mutation of this service answers: 204 No Content, since
/// `TagResource` and `UntagResource` model an output with no members (see
/// `src/ops/tag_resource.rs`).
const TAGGING_SUCCESS_STATUS: u16 = 204;

/// Every association the store holds, keyed by id: the WHOLE map, so a row that added,
/// dropped or rewrote a record is visible whichever application it belonged to.
///
/// Reached through the store because no wire read can cover it: the listing reports the
/// associations of ONE application the service still holds, so an association dropped with
/// its application, or one stored for an application a row deleted, is reachable nowhere
/// else.
fn stored_associations(emulator: &Emulator) -> BTreeMap<String, ApplicationAssociationRecord> {
    let state = emulator.appintegrations_state();
    let guard = state.lock();
    guard.application_associations.clone()
}

/// `POST /applications`, answering the `(Id, Arn)` it minted.
async fn create_application(emulator: &Emulator, name: &str) -> (String, String) {
    let reply = emulator
        .send(
            "POST",
            "/applications",
            REGION,
            Some(json!({
                "Name": name,
                "Namespace": name,
                "ApplicationSourceConfig": {
                    "ExternalUrlConfig": { "AccessUrl": "https://example.com/app" }
                },
            })),
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "CreateApplication must succeed so a case has an application, got {} / {}",
        reply.status, reply.body
    );
    (
        reply.string("Id").expect("the create reported an Id"),
        reply.string("Arn").expect("the create reported an ARN"),
    )
}

/// `POST /eventIntegrations` under `name`.
async fn create_event_integration(emulator: &Emulator, name: &str) {
    let reply = emulator
        .send(
            "POST",
            "/eventIntegrations",
            REGION,
            Some(json!({
                "Name": name,
                "EventBridgeBus": "default",
                "EventFilter": { "Source": "aws.partner/demo" },
            })),
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "CreateEventIntegration must succeed so a case has an integration, got {} / {}",
        reply.status, reply.body
    );
}

/// `POST /dataIntegrations` under `name`, answering the `Id` it minted.
async fn create_data_integration(emulator: &Emulator, kms_key: &str, name: &str) -> String {
    let reply = emulator
        .send(
            "POST",
            "/dataIntegrations",
            REGION,
            Some(json!({
                "Name": name,
                "KmsKey": kms_key,
                "SourceURI": "s3://feed-bucket",
            })),
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "CreateDataIntegration must succeed so a case has an integration, got {} / {}",
        reply.status, reply.body
    );
    reply.string("Id").expect("the create reported an Id")
}

/// `POST /dataIntegrations/{id}/associations`, answering the association id it minted.
async fn associate_data_integration(emulator: &Emulator, integration_id: &str) -> String {
    let reply = emulator
        .send(
            "POST",
            &format!(
                "/dataIntegrations/{}/associations",
                encode_label(integration_id)
            ),
            REGION,
            Some(json!({ "ClientId": "connect-instance-1" })),
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "CreateDataIntegrationAssociation must succeed so a case has an association, got {} / {}",
        reply.status, reply.body
    );
    reply
        .string("DataIntegrationAssociationId")
        .expect("the create reported the association id")
}

/// `GET /applications/{Arn}`.
async fn get_application(emulator: &Emulator, identifier: &str) -> Reply {
    emulator
        .send(
            "GET",
            &format!("/applications/{}", encode_label(identifier)),
            REGION,
            None,
        )
        .await
}

/// `GET /applications/{ApplicationId}/associations`.
async fn list_application_associations(emulator: &Emulator, identifier: &str) -> Reply {
    emulator
        .send(
            "GET",
            &format!("/applications/{}/associations", encode_label(identifier)),
            REGION,
            None,
        )
        .await
}

/// `DELETE /applications/{Arn}`, with `Force` as the query member the model binds it to.
async fn delete_application(emulator: &Emulator, identifier: &str, force: Option<bool>) -> Reply {
    let path = format!("/applications/{}", encode_label(identifier));
    let uri = match force {
        None => path,
        Some(force) => format!("{path}?force={force}"),
    };
    emulator.send("DELETE", &uri, REGION, None).await
}

/// The client ids the listing reports for an application, in the order it reports them.
fn listed_client_ids(reply: &Reply) -> Vec<String> {
    reply
        .field("ApplicationAssociations")
        .and_then(Value::as_array)
        .map(|page| {
            page.iter()
                .filter_map(|summary| summary.get("ClientId").and_then(Value::as_str))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// One request of the census: how a failure names it, the call itself, and the status the
/// service answers it with — a row answered with something else (a 404 for a fixture that
/// was not built, a 501 for an operation nobody implemented) proves nothing about the
/// store, so every row pins its status.
struct Call {
    label: String,
    method: &'static str,
    uri: String,
    body: Option<Value>,
    status: u16,
}

fn call(label: &str, method: &'static str, uri: String, body: Option<Value>, status: u16) -> Call {
    Call {
        label: label.to_string(),
        method,
        uri,
        body,
        status,
    }
}

#[tokio::test]
async fn no_operation_of_this_api_but_a_delete_of_the_application_writes_the_association_store() {
    let emulator = Emulator::new();
    let kms_key = emulator.create_kms_key(REGION).await;

    // The fixture: an application two clients hold, a neighbour one client holds, a spare
    // application nobody holds (so a delete that APPLIES is in the table too), an event
    // integration a client holds and a spare one, and a data integration with an
    // association plus a spare one.
    let (held_id, held_arn) = create_application(&emulator, "held-application").await;
    let (neighbour_id, neighbour_arn) = create_application(&emulator, "neighbour-application").await;
    let (spare_id, _spare_arn) = create_application(&emulator, "spare-application").await;
    emulator.seed_application_associations(&held_id, &held_arn, &["c-1", "c-2"]);
    emulator.seed_application_associations(&neighbour_id, &neighbour_arn, &["c-3"]);
    create_event_integration(&emulator, "held.event.integration").await;
    create_event_integration(&emulator, "spare.event.integration").await;
    emulator.seed_event_integration_associations(
        "held.event.integration",
        &[(
            Some("connect-instance-1".to_string()),
            Some("rule-1".to_string()),
            BTreeMap::new(),
        )],
    );
    let held_integration = create_data_integration(&emulator, &kms_key, "held.data.integration").await;
    let spare_integration =
        create_data_integration(&emulator, &kms_key, "spare.data.integration").await;
    let fresh_integration =
        create_data_integration(&emulator, &kms_key, "fresh.data.integration").await;
    let held_integration_association = associate_data_integration(&emulator, &held_integration).await;

    // Every operation the service publishes (`smithy_query(query="digest")`: 23 of them),
    // each addressed at a resource the fixture holds, so each one really runs.
    let application_tags = format!("/tags/{}", encode_label(&held_arn));
    let calls = vec![
        call(
            "CreateApplication",
            "POST",
            "/applications".to_string(),
            Some(json!({
                "Name": "census-application",
                "Namespace": "census-namespace",
                "ApplicationSourceConfig": {
                    "ExternalUrlConfig": { "AccessUrl": "https://example.com/app" }
                },
            })),
            200,
        ),
        call(
            "GetApplication",
            "GET",
            format!("/applications/{}", encode_label(&held_id)),
            None,
            200,
        ),
        call(
            "UpdateApplication",
            "PATCH",
            format!("/applications/{}", encode_label(&held_id)),
            Some(json!({ "Description": "the update writes the application, not its associations" })),
            200,
        ),
        call("ListApplications", "GET", "/applications".to_string(), None, 200),
        call(
            "ListApplicationAssociations",
            "GET",
            format!("/applications/{}/associations", encode_label(&held_id)),
            None,
            200,
        ),
        call(
            "DeleteApplication, unforced, of the application two clients hold",
            "DELETE",
            format!("/applications/{}", encode_label(&held_id)),
            None,
            400,
        ),
        call(
            "DeleteApplication of an application nobody holds",
            "DELETE",
            format!("/applications/{}", encode_label(&spare_id)),
            None,
            200,
        ),
        call(
            "CreateEventIntegration",
            "POST",
            "/eventIntegrations".to_string(),
            Some(json!({
                "Name": "census.event.integration",
                "EventBridgeBus": "default",
                "EventFilter": { "Source": "aws.partner/demo" },
            })),
            200,
        ),
        call(
            "GetEventIntegration",
            "GET",
            "/eventIntegrations/held.event.integration".to_string(),
            None,
            200,
        ),
        call(
            "UpdateEventIntegration",
            "PATCH",
            "/eventIntegrations/held.event.integration".to_string(),
            Some(json!({ "Description": "updated" })),
            200,
        ),
        call(
            "ListEventIntegrations",
            "GET",
            "/eventIntegrations".to_string(),
            None,
            200,
        ),
        call(
            "ListEventIntegrationAssociations",
            "GET",
            "/eventIntegrations/held.event.integration/associations".to_string(),
            None,
            200,
        ),
        call(
            "DeleteEventIntegration of an integration a client holds",
            "DELETE",
            "/eventIntegrations/held.event.integration".to_string(),
            None,
            400,
        ),
        call(
            "DeleteEventIntegration of an integration nobody holds",
            "DELETE",
            "/eventIntegrations/spare.event.integration".to_string(),
            None,
            200,
        ),
        call(
            "CreateDataIntegration",
            "POST",
            "/dataIntegrations".to_string(),
            Some(json!({
                "Name": "census.data.integration",
                "KmsKey": kms_key.clone(),
                "SourceURI": "s3://feed-bucket",
            })),
            200,
        ),
        call(
            "GetDataIntegration",
            "GET",
            format!("/dataIntegrations/{}", encode_label(&held_integration)),
            None,
            200,
        ),
        call(
            "UpdateDataIntegration",
            "PATCH",
            format!("/dataIntegrations/{}", encode_label(&held_integration)),
            Some(json!({ "Description": "updated" })),
            200,
        ),
        call(
            "ListDataIntegrations",
            "GET",
            "/dataIntegrations".to_string(),
            None,
            200,
        ),
        call(
            "CreateDataIntegrationAssociation",
            "POST",
            format!(
                "/dataIntegrations/{}/associations",
                encode_label(&fresh_integration)
            ),
            Some(json!({ "ClientId": "connect-instance-2" })),
            200,
        ),
        call(
            "ListDataIntegrationAssociations",
            "GET",
            format!(
                "/dataIntegrations/{}/associations",
                encode_label(&held_integration)
            ),
            None,
            200,
        ),
        call(
            "UpdateDataIntegrationAssociation",
            "PATCH",
            format!(
                "/dataIntegrations/{}/associations/{}",
                encode_label(&held_integration),
                encode_label(&held_integration_association)
            ),
            Some(json!({
                "ExecutionConfiguration": {
                    "ExecutionMode": "ON_DEMAND",
                    "OnDemandConfiguration": { "StartTime": "1685400000000" },
                }
            })),
            200,
        ),
        call(
            "DeleteDataIntegration of an integration nothing is associated with",
            "DELETE",
            format!("/dataIntegrations/{}", encode_label(&spare_integration)),
            None,
            200,
        ),
        call(
            "TagResource on the application",
            "POST",
            application_tags.clone(),
            Some(json!({ "tags": { "owner": "team-a" } })),
            TAGGING_SUCCESS_STATUS,
        ),
        call(
            "UntagResource on the application",
            "DELETE",
            format!("{application_tags}?tagKeys=owner"),
            None,
            TAGGING_SUCCESS_STATUS,
        ),
        call(
            "ListTagsForResource on the application",
            "GET",
            application_tags.clone(),
            None,
            200,
        ),
    ];

    let before = stored_associations(&emulator);
    assert_eq!(
        before.len(),
        3,
        "the fixture must hold the seeded associations, got {before:?}"
    );

    for case in calls {
        let Call {
            label,
            method,
            uri,
            body,
            status,
        } = case;
        let reply = emulator.send(method, &uri, REGION, body).await;
        assert_eq!(
            reply.status, status,
            "case {label:?}: expected HTTP {status} so the call really runs, got {} / {}",
            reply.status, reply.body
        );
        let after = stored_associations(&emulator);
        assert_eq!(
            after, before,
            "case {label:?}: expected the application-association store to be left exactly \
             as it was ({before:?}), got {after:?}"
        );
    }

    // And the one request path that DOES write it, run last on the same store: the forced
    // delete of the application two clients hold takes exactly its records with it.
    let forced = delete_application(&emulator, &held_id, Some(true)).await;
    assert_eq!(
        forced.status, 200,
        "case {:?}: expected HTTP 200, got {} / {}",
        "DeleteApplication, forced, of the application two clients hold", forced.status, forced.body
    );
    let after: Vec<String> = stored_associations(&emulator)
        .into_values()
        .map(|record| record.application_id)
        .collect();
    assert_eq!(
        after,
        vec![neighbour_id.clone()],
        "case {:?}: expected only the neighbour's association to be left, got {after:?}",
        "DeleteApplication, forced, of the application two clients hold"
    );
}

#[tokio::test]
async fn a_clients_associate_grows_the_store_and_the_application_delete_drops_what_is_left() {
    // Rows differ in how many clients hold the application and in how many of them give
    // the association back before the delete: the delete drops whatever is LEFT, and is
    // refused without `Force` while anything is.
    let rows: Vec<(&str, Vec<&str>, usize, Option<bool>)> = vec![
        ("one client, it disassociates, Force absent", vec!["connect.amazonaws.com"], 1, None),
        (
            "two clients, both disassociate, Force false",
            vec!["connect.amazonaws.com", "wisdom.amazonaws.com"],
            2,
            Some(false),
        ),
        (
            "two clients, one disassociates, Force false",
            vec!["connect.amazonaws.com", "wisdom.amazonaws.com"],
            1,
            Some(false),
        ),
        (
            "three clients, none disassociates, Force true",
            vec!["connect.amazonaws.com", "connect.amazonaws.com", "wisdom.amazonaws.com"],
            0,
            Some(true),
        ),
    ];

    for (label, clients, given_back, force) in rows {
        let emulator = Emulator::new();
        let (id, arn) = create_application(&emulator, "held-application").await;
        let (neighbour_id, neighbour_arn) =
            create_application(&emulator, "neighbour-application").await;
        let neighbour_records =
            emulator.seed_application_associations(&neighbour_id, &neighbour_arn, &["c-1"]);

        // A client's associate is the one path that GROWS the store: one record per call,
        // reported over the wire under the associating client's own id.
        let mut minted: Vec<String> = Vec::new();
        for (index, client) in clients.iter().enumerate() {
            let held = stored_associations(&emulator).len();
            let outcome = associate_application(emulator.engine(), &arn, client);
            let ApplicationAssociateOutcome::Associated(association) = outcome else {
                panic!("case {label:?} / associate {index}: expected the association, got {outcome:?}");
            };
            minted.push(association.id);
            let grown = stored_associations(&emulator).len();
            assert_eq!(
                grown,
                held + 1,
                "case {label:?} / associate {index}: expected exactly one more stored \
                 association, got {grown} after {held}"
            );
        }
        let listed = listed_client_ids(&list_application_associations(&emulator, &id).await);
        let mut expected_clients: Vec<String> =
            clients.iter().map(|client| (*client).to_string()).collect();
        expected_clients.sort();
        let mut reported = listed.clone();
        reported.sort();
        assert_eq!(
            reported, expected_clients,
            "case {label:?}: expected the listing to report one association per associate, got \
             {listed:?}"
        );

        // A client's disassociate takes exactly its own record back out again.
        for (index, association) in minted.iter().take(given_back).enumerate() {
            let held = stored_associations(&emulator).len();
            assert!(
                disassociate_application(emulator.engine(), association),
                "case {label:?} / disassociate {index}: expected the held association to be \
                 removed"
            );
            let shrunk = stored_associations(&emulator).len();
            assert_eq!(
                shrunk,
                held - 1,
                "case {label:?} / disassociate {index}: expected exactly one fewer stored \
                 association, got {shrunk} after {held}"
            );
        }

        let still_held = clients.len() - given_back;
        let reply = delete_application(&emulator, &id, force).await;
        if still_held > 0 && force != Some(true) {
            assert_eq!(
                reply.status, 400,
                "case {label:?}: expected HTTP 400 while {still_held} association(s) stand, got \
                 {} / {}",
                reply.status, reply.body
            );
            let survived = listed_client_ids(&list_application_associations(&emulator, &id).await);
            assert_eq!(
                survived.len(),
                still_held,
                "case {label:?}: expected the refused delete to drop nothing, got {survived:?}"
            );
            // Forcing it is what removes the application and the records that stand.
            let forced = delete_application(&emulator, &id, Some(true)).await;
            assert_eq!(
                forced.status, 200,
                "case {label:?}: expected HTTP 200 for the forced delete, got {} / {}",
                forced.status, forced.body
            );
        } else {
            assert_eq!(
                reply.status, 200,
                "case {label:?}: expected HTTP 200 from DeleteApplication, got {} / {}",
                reply.status, reply.body
            );
        }

        let gone = get_application(&emulator, &id).await;
        assert_eq!(
            gone.status, 404,
            "case {label:?}: expected the deleted application to read as not found, got {} / {}",
            gone.status, gone.body
        );
        // What the delete dropped: every record of THIS application and nothing else —
        // the neighbour's record is still there, value for value.
        let left = stored_associations(&emulator);
        let expected: BTreeMap<String, ApplicationAssociationRecord> = neighbour_records
            .iter()
            .map(|record| (record.id.clone(), record.clone()))
            .collect();
        assert_eq!(
            left, expected,
            "case {label:?}: expected only the neighbour's association to be left ({expected:?}), \
             got {left:?}"
        );
    }
}
