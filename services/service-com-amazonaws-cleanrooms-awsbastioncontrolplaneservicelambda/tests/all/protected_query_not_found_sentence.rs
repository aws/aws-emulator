// SPDX-License-Identifier: CC0-1.0

//! How this API words a protected query an identifier does not address.
//!
//! RULE: every operation that addresses a stored protected query by identifier answers the
//! modelled 404 `ResourceNotFoundException` with ONE sentence — `No such protected query:
//! <identifier>`, the frame this service states a missing addressed resource in — whose only
//! variable part is the identifier the request carried, verbatim. The membership the lookup
//! was scoped to is no part of it.
//!
//! The rows differ along what the rule generalises over: the operation that addressed the
//! query (the read, the update and the log export), and the way the identifier fails to
//! address one (an identifier no query was ever minted for, and the identifier of a query
//! ANOTHER membership started, which is not addressable under this one). Every request goes
//! over the wire through the same `MultiServiceRouter` the production router uses.

use serde_json::{json, Value};
use service_com_amazonaws_cleanrooms_awsbastioncontrolplaneservicelambda::state as cleanrooms_state;

use super::cleanrooms_collaboration_lifecycle::{error_code, error_message, Emulator};

/// A UUID in the form the model declares for a protected query identifier, which no start
/// here mints.
const NEVER_MINTED: &str = "5c0ffee0-0000-4000-8000-00000000000b";

/// The bucket a log export writes to, inside the bucket expression every S3 member of this
/// model declares.
const BUCKET: &str = "analysis-log-exports";

/// A membership of the caller's in a fresh collaboration that granted it the abilities these
/// rows need — running a query, and exporting its analysis logs, from the model's
/// `MemberAbility` catalog.
async fn membership(emulator: &Emulator, name: &str) -> String {
    let (status, created) = emulator
        .create_collaboration(json!({
            "name": name,
            "creatorDisplayName": "not-found-sentence",
            "creatorMemberAbilities": ["CAN_QUERY", "CAN_EXPORT_QUERY_ANALYSIS_LOG"],
            "members": [],
            "queryLogStatus": "ENABLED",
        }))
        .await;
    assert_eq!(
        status, 200,
        "setup {name:?}: expected CreateCollaboration 200, got {status} with {created}"
    );
    let collaboration_id = created["collaboration"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("setup {name:?}: no collaboration.id in {created}"))
        .to_string();

    let (status, joined) = emulator
        .create_membership(json!({
            "collaborationIdentifier": collaboration_id,
            "queryLogStatus": "ENABLED",
        }))
        .await;
    assert_eq!(
        status, 200,
        "setup {name:?}: expected CreateMembership 200, got {status} with {joined}"
    );
    joined["membership"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("setup {name:?}: no membership.id in {joined}"))
        .to_string()
}

/// Start one protected query under `membership_id` and answer its identifier.
async fn started_query(emulator: &Emulator, membership_id: &str) -> String {
    let (status, started) = emulator
        .call(
            "POST",
            &format!("/memberships/{membership_id}/protectedQueries"),
            Some(json!({
                "type": "SQL",
                "sqlParameters": { "queryString": "SELECT 1" },
            })),
        )
        .await;
    assert_eq!(
        status, 200,
        "setup: expected StartProtectedQuery 200, got {status} with {started}"
    );
    started["protectedQuery"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: no protectedQuery.id in {started}"))
        .to_string()
}

/// RULE: the sentence names the resource class and the identifier the request carried, and
/// nothing else — whichever operation addressed the query, and however the identifier failed
/// to address one.
#[tokio::test]
async fn every_protected_query_lookup_states_the_requested_identifier() {
    let emulator = Emulator::new();
    let membership_id = membership(&emulator, "query-not-found-sentence").await;
    let elsewhere_id = membership(&emulator, "query-not-found-sentence-other").await;
    // A query ANOTHER membership started: a protected query is addressed under the membership
    // that ran it, so this identifier addresses none under the membership in the path.
    let elsewhere_query = started_query(&emulator, &elsewhere_id).await;

    // (case, the identifier the request addresses)
    let addressed: [(&str, &str); 2] = [
        ("an identifier no query was minted for", NEVER_MINTED),
        (
            "the identifier of a query another membership started",
            &elsewhere_query,
        ),
    ];

    for (why, query_id) in addressed {
        // (case, method, path, body)
        let calls: [(&str, &str, String, Option<Value>); 3] = [
            (
                "GetProtectedQuery",
                "GET",
                format!("/memberships/{membership_id}/protectedQueries/{query_id}"),
                None,
            ),
            (
                "UpdateProtectedQuery",
                "PATCH",
                format!("/memberships/{membership_id}/protectedQueries/{query_id}"),
                Some(json!({ "targetStatus": "CANCELLED" })),
            ),
            (
                "StartAnalysisLogExport",
                "POST",
                format!("/memberships/{membership_id}/analysislogexports"),
                Some(json!({
                    "analysisId": query_id,
                    "analysisType": "PROTECTED_QUERY",
                    "resultConfiguration": {
                        "outputConfiguration": {
                            "s3": { "bucket": BUCKET, "keyPrefix": "spark" }
                        }
                    },
                })),
            ),
        ];

        for (operation, method, path, body) in calls {
            let case = format!("{operation} for {why}");
            let (status, answer) = emulator.call(method, &path, body).await;
            assert_eq!(
                status, 404,
                "case {case:?}: expected 404, got {status} with {answer}"
            );
            assert_eq!(
                error_code(&answer),
                "ResourceNotFoundException",
                "case {case:?}: expected ResourceNotFoundException, got {answer}"
            );
            assert_eq!(
                error_message(&answer),
                format!("No such protected query: {query_id}"),
                "case {case:?}: expected the lookup sentence, got {answer}"
            );
            // The one sentence this service states for the class, read off the service's own
            // wording rather than restated a second time.
            assert_eq!(
                error_message(&answer),
                cleanrooms_state::protected_query_not_found_message(query_id),
                "case {case:?}: expected the service's own sentence, got {answer}"
            );
            assert!(
                !error_message(&answer).contains(membership_id.as_str()),
                "case {case:?}: the sentence states no membership, got {answer}"
            );
        }
    }
}
