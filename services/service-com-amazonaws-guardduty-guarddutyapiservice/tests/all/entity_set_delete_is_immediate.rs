// SPDX-License-Identifier: CC0-1.0

//! What an entity-set delete takes away AT ONCE, end to end over the wire, on both
//! entity-set families: `DeleteThreatEntitySet` / `DeleteTrustedEntitySet` followed
//! straight away by the calls that ask what the detector still holds.
//!
//! Every request goes through [`smithy_server_runtime::MultiServiceRouter::dispatch`]
//! (the harness lives in the `detector_lifecycle` suite), so routing, restJson1
//! (de)serialization and the handlers are exercised together.
//!
//! The rule under test, asserted over a TABLE rather than over one call: the delete of
//! an entity set takes the set out of the detector's HOLDINGS when the call is served,
//! so the detector holds it no more the instant the delete answers. From that instant —
//! with no wait and no second call — the listing stops naming it, the slot it occupied
//! among the detector's sets is free so a create of the same name is served, a replayed
//! `ClientToken` mints a new set instead of handing the deleted one back, and the WRITES
//! that carry its id — an update, a second delete — are refused exactly as an id no
//! create ever minted is: the absence refusal both families word
//! an absence with ([`crate::set_delete_terminality::assert_entity_set_absent`]). Its own
//! READ is that same absence, because the delete takes the record away with the set
//! ([`crate::set_delete_terminality::assert_entity_set_read_after_delete`]),
//! and nothing a refused call does brings the set back into service.
//!
//! The rows differ along everything the rule generalises over: the family, the status
//! the set held when the delete arrived (settled in use, settled unused, and both
//! transitional statuses — mid-activation and mid-deactivation), the `*EntitySetFormat`
//! the create stored, the S3 URL form of the `Location`, whether the set carried an
//! `ExpectedBucketOwner`, the number of tags, the size of the `Name` (both ends of the
//! modelled `len 1..300`), and whether the detector still holds a live sibling of the
//! same family.
//!
//! `entity_set_delete_progression.rs` owns the sequence a deleted id answers,
//! `entity_set_absence_is_a_missing_resource.rs` which refusal an id that resolves to
//! nothing earns, and `set_delete_terminality.rs` how the four detector-scoped set
//! families differ in what a delete leaves behind.

use serde_json::{json, Value};

use crate::detector_lifecycle::{call, enabled_detector, new_router, Router};
use crate::set_delete_terminality::{assert_entity_set_absent, assert_entity_set_read_after_delete};
use service_com_amazonaws_guardduty_guarddutyapiservice::state::{
    ENTITY_SET_ACTIVATING, ENTITY_SET_ACTIVE, ENTITY_SET_DEACTIVATING, ENTITY_SET_INACTIVE,
};

/// How long a poll may wait for a status the clock owes before the test gives up.
/// Generous on purpose: every wait below ends on the CONDITION it is waiting for, and
/// this is only the deadline past which the emulator is considered broken.
const SETTLE_DEADLINE: std::time::Duration = std::time::Duration::from_secs(60);

/// The gap between two reads of a poll. Only the pause between attempts; no loop below
/// ever ends on it.
const POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(25);

/// How many times each refused write is repeated, so the refusal is shown to be the
/// state the store is in and not one answer.
const REPEATED_WRITES: usize = 3;

/// One entity-set family: the collection segment under `/detector/{DetectorId}` and the
/// member its create reports the minted id in
/// (`smithy_query(operation="CreateThreatEntitySet,CreateTrustedEntitySet")`).
struct Family {
    case: &'static str,
    segment: &'static str,
    id_member: &'static str,
}

/// Both families, so neither can drift from the shared removal rule.
const FAMILIES: [Family; 2] = [
    Family {
        case: "threat entity set",
        segment: "threatentityset",
        id_member: "threatEntitySetId",
    },
    Family {
        case: "trusted entity set",
        segment: "trustedentityset",
        id_member: "trustedEntitySetId",
    },
];

/// What the set is driven to before the delete arrives.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum BeforeDelete {
    /// Nothing: the delete arrives while the create's own transition is still
    /// running, so the set is in the transitional status its create opened.
    CreateTransition,
    /// The status the create settles on is waited out first.
    Settled,
    /// An update reverses the activation and the delete arrives while THAT transition
    /// is still running, so the set is in the other transitional status.
    UpdateTransition,
}

/// One case: the create body, what the set is driven to before the delete, and whether
/// the detector keeps a live sibling of the same family.
struct Row {
    case: &'static str,
    create: Value,
    before_delete: BeforeDelete,
    /// Only the threat family may hold a sibling: "at any given time, you can have
    /// only one trusted entity set"
    /// (`smithy_query(query="doc",shape="CreateTrustedEntitySet")`).
    with_live_sibling: bool,
}

/// The rows: each one differs from the others in the status the delete arrives at, the
/// format, the location form, the tag count, the name length and whether a live sibling
/// shares the detector. The formats are members of `ThreatEntitySetFormat`, which the
/// trusted family models identically (`smithy_query(shape="ThreatEntitySetFormat")`
/// lists TXT, STIX, OTX_CSV, ALIEN_VAULT, PROOF_POINT and FIRE_EYE).
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a set in use, deleted once its create settled",
            create: json!({
                "name": "immediate_removal-1",
                "format": "TXT",
                "location": "s3://guardduty-lists/immediate/list.txt",
                "activate": true,
                "tags": {"team": "secops"},
            }),
            before_delete: BeforeDelete::Settled,
            with_live_sibling: false,
        },
        Row {
            case: "a set stored unused, with a bucket owner and two tags",
            create: json!({
                "name": "i".repeat(300),
                "format": "ALIEN_VAULT",
                "location": "https://guardduty-lists.s3.us-west-2.amazonaws.com/immediate/a.csv",
                "activate": false,
                "expectedBucketOwner": "123456789012",
                "tags": {"team": "secops", "env": "test"},
            }),
            before_delete: BeforeDelete::Settled,
            with_live_sibling: false,
        },
        Row {
            case: "a set deleted mid-activation",
            create: json!({
                "name": "i",
                "format": "PROOF_POINT",
                "location": "https://s3.amazonaws.com/guardduty-lists/immediate/deep/p.txt",
                "activate": true,
            }),
            before_delete: BeforeDelete::CreateTransition,
            with_live_sibling: false,
        },
        Row {
            case: "a set deleted mid-deactivation",
            create: json!({
                "name": "immediate_removal-4",
                "format": "STIX",
                "location": "s3://guardduty-lists/immediate/t.stix",
                "activate": true,
            }),
            before_delete: BeforeDelete::UpdateTransition,
            with_live_sibling: false,
        },
        Row {
            case: "a set deleted out from under a live sibling",
            create: json!({
                "name": "immediate_removal-5",
                "format": "FIRE_EYE",
                "location": "s3://guardduty-lists/immediate/f.txt",
                "activate": false,
            }),
            before_delete: BeforeDelete::Settled,
            with_live_sibling: true,
        },
    ]
}

impl Family {
    fn collection(&self, detector_id: &str) -> String {
        format!("/detector/{detector_id}/{}", self.segment)
    }

    fn resource(&self, detector_id: &str, set_id: &str) -> String {
        format!("{}/{set_id}", self.collection(detector_id))
    }

    /// Create one set of this family, answering the create's status and body.
    async fn create_raw(&self, router: &Router, detector_id: &str, body: Value) -> (u16, Value) {
        call(router, "POST", &self.collection(detector_id), Some(body)).await
    }

    /// Create one set of this family, answering the id the create minted.
    async fn create(&self, router: &Router, detector_id: &str, body: Value, case: &str) -> String {
        let (status, got) = self.create_raw(router, detector_id, body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the create to answer 200, got {status} {got:?}"
        );
        self.minted_id(&got, case)
    }

    /// The id a create reported.
    fn minted_id(&self, got: &Value, case: &str) -> String {
        got[self.id_member]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected a {} from the create, got {got:?}",
                    self.id_member
                )
            })
            .to_string()
    }

    async fn get(&self, router: &Router, detector_id: &str, set_id: &str) -> (u16, Value) {
        call(router, "GET", &self.resource(detector_id, set_id), None).await
    }

    /// Read a set back, failing the test if the read did not answer 200.
    async fn read(&self, router: &Router, detector_id: &str, set_id: &str, case: &str) -> Value {
        let (status, body) = self.get(router, detector_id, set_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the read to answer 200, got {status} {body:?}"
        );
        body
    }

    async fn delete(&self, router: &Router, detector_id: &str, set_id: &str) -> (u16, Value) {
        call(router, "DELETE", &self.resource(detector_id, set_id), None).await
    }

    /// An update naming only the set's `Name`, so a refusal cannot be mistaken for a
    /// rejection of what it would have written.
    async fn update(&self, router: &Router, detector_id: &str, set_id: &str) -> (u16, Value) {
        call(
            router,
            "POST",
            &self.resource(detector_id, set_id),
            Some(json!({"name": "must-not-land"})),
        )
        .await
    }

    /// Read `set_id` until it reports `want`, or until [`SETTLE_DEADLINE`] has passed —
    /// the CONDITION ends the wait, never a fixed pause. The record waited on here is
    /// one nothing has deleted, so a read that does not answer 200 fails the wait.
    async fn read_until_status(
        &self,
        router: &Router,
        detector_id: &str,
        set_id: &str,
        want: &str,
        case: &str,
    ) {
        let deadline = std::time::Instant::now() + SETTLE_DEADLINE;
        loop {
            let body = self.read(router, detector_id, set_id, case).await;
            if body["status"].as_str() == Some(want) {
                return;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "case {case:?}: {set_id} never reached {want}, last read {body:?}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    /// The ids this family's listing names. The collections here hold at most two sets,
    /// well under the modelled page size, so one page holds them all.
    async fn listed(&self, router: &Router, detector_id: &str, case: &str) -> Vec<String> {
        let (status, got) = call(router, "GET", &self.collection(detector_id), None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the listing to answer 200, got {status} {got:?}"
        );
        got[format!("{}s", self.id_member)]
            .as_array()
            .map(|ids| {
                ids.iter()
                    .map(|id| id.as_str().unwrap_or_default().to_string())
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// The status a create's own transition settles on: a set the caller asked GuardDuty to
/// use ends in use, one it did not is stored unused.
fn settled_status(create: &Value) -> &'static str {
    if create["activate"] == json!(true) {
        ENTITY_SET_ACTIVE
    } else {
        ENTITY_SET_INACTIVE
    }
}

/// The status the set is in when the delete arrives, for a row that does not wait for a
/// settled one: the one its create opened, or the one an update's reversed activation
/// opened.
fn status_at_delete(row: &Row) -> &'static str {
    match row.before_delete {
        BeforeDelete::CreateTransition => ENTITY_SET_ACTIVATING,
        BeforeDelete::UpdateTransition => ENTITY_SET_DEACTIVATING,
        BeforeDelete::Settled => settled_status(&row.create),
    }
}

// ---------------------------------------------------------------------------
// The rule: the delete takes the set out of the detector's holdings at once.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn an_entity_set_delete_takes_the_set_out_of_the_detectors_holdings_at_once() {
    for family in &FAMILIES {
        for row in rows() {
            if row.with_live_sibling && family.segment == "trustedentityset" {
                // The trusted family holds one set at a time, so it has no sibling row.
                continue;
            }
            let case = format!("{}: {}", family.case, row.case);
            let case = case.as_str();
            // One store per row, so what a read reports is this row's work.
            let router = new_router();
            let detector_id = enabled_detector(&router).await;

            let sibling = if row.with_live_sibling {
                Some(
                    family
                        .create(
                            &router,
                            &detector_id,
                            json!({
                                "name": "immediate_removal-sibling",
                                "format": "TXT",
                                "location": "s3://guardduty-lists/immediate/sibling.txt",
                                "activate": false,
                            }),
                            case,
                        )
                        .await,
                )
            } else {
                None
            };

            let set_id = family
                .create(&router, &detector_id, row.create.clone(), case)
                .await;
            if row.before_delete == BeforeDelete::Settled {
                family
                    .read_until_status(
                        &router,
                        &detector_id,
                        &set_id,
                        settled_status(&row.create),
                        case,
                    )
                    .await;
            }
            if row.before_delete == BeforeDelete::UpdateTransition {
                // Reverse the activation the create asked for, so the delete arrives
                // while the set is on its way out of use.
                let (status, body) = call(
                    &router,
                    "POST",
                    &family.resource(&detector_id, &set_id),
                    Some(json!({"activate": false})),
                )
                .await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the update to answer 200, got {status} {body:?}"
                );
            }

            // The set is really there, in the status this row drives it to, so what the
            // calls below answer is about the delete and not about a create that never
            // landed.
            let before = family.read(&router, &detector_id, &set_id, case).await;
            let want = status_at_delete(&row);
            assert_eq!(
                before["status"].as_str().unwrap_or_default(),
                want,
                "case {case:?}: expected the delete to arrive at {want}, got {before:?}"
            );
            let listing = family.listed(&router, &detector_id, case).await;
            assert!(
                listing.contains(&set_id),
                "case {case:?}: the listing must name the set before its delete, got {listing:?}"
            );

            let (status, body) = family.delete(&router, &detector_id, &set_id).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the delete to answer 200, got {status} {body:?}"
            );

            // The listing stops naming it with the delete's own answer — no wait, no
            // second call — while a live sibling of the same family is named as before.
            let listing = family.listed(&router, &detector_id, case).await;
            assert!(
                !listing.contains(&set_id),
                "case {case:?}: the listing must stop naming the deleted set, got {listing:?}"
            );
            if let Some(sibling) = &sibling {
                assert!(
                    listing.contains(sibling),
                    "case {case:?}: the listing must still name the live sibling, got {listing:?}"
                );
            }

            // Every WRITE that carries the id is the absence refusal from that same
            // instant, repeated so it is the state the store is in rather than a phase a
            // caller can wait out, and the read is that same absence — no refused call
            // brought the set back into service.
            for attempt in 1..=REPEATED_WRITES {
                let (status, body) = family.update(&router, &detector_id, &set_id).await;
                assert_entity_set_absent(
                    &format!("{case}: update {attempt} after the delete"),
                    status,
                    &body,
                    &set_id,
                );
                let (status, body) = family.delete(&router, &detector_id, &set_id).await;
                assert_entity_set_absent(
                    &format!("{case}: delete {attempt} after the delete"),
                    status,
                    &body,
                    &set_id,
                );
                let (status, body) = family.get(&router, &detector_id, &set_id).await;
                assert_entity_set_read_after_delete(
                    &format!("{case}: read {attempt} after the delete"),
                    status,
                    &body,
                );
            }

            // The slot the deleted set held is free: a create carrying the very same
            // name is served straight away and mints a different id — the one-at-a-time
            // trusted set included, which is what makes a delete-then-recreate cycle
            // work without a wait.
            let (status, body) = family
                .create_raw(&router, &detector_id, row.create.clone())
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: a create after the delete must be served, got {status} {body:?}"
            );
            let recreated = family.minted_id(&body, case);
            assert_ne!(
                recreated, set_id,
                "case {case:?}: the create after the delete must mint a new id, got {recreated}"
            );
            let listing = family.listed(&router, &detector_id, case).await;
            assert!(
                listing.contains(&recreated) && !listing.contains(&set_id),
                "case {case:?}: the listing must name the new set and not the deleted one, got \
                 {listing:?}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// The same rule from the idempotency side: a replayed token does not hand the
// deleted set back.
// ---------------------------------------------------------------------------

/// `ClientToken` is `@idempotencyToken`, so a replayed create answers with the set the
/// first call minted — while that set is one the detector holds. Once it has been
/// deleted the token resolves to nothing, so the replay mints a NEW set instead of
/// handing back one the service no longer keeps.
#[tokio::test]
async fn a_replayed_client_token_does_not_hand_a_deleted_entity_set_back() {
    for family in &FAMILIES {
        // The rows differ along the status the set was driven to before its delete.
        for (phase, activate) in [("a set in use", true), ("a set stored unused", false)] {
            let case = format!("{}: {phase}", family.case);
            let case = case.as_str();
            let router = new_router();
            let detector_id = enabled_detector(&router).await;
            let token = format!("token-{}-{activate}", family.segment);
            let create = json!({
                "name": "token_probe-1",
                "format": "TXT",
                "location": "s3://guardduty-lists/immediate/token.txt",
                "activate": activate,
                "clientToken": token,
            });

            let first = family
                .create(&router, &detector_id, create.clone(), case)
                .await;
            // Replayed while the set is live: the same id comes back and nothing is
            // minted.
            let replayed = family
                .create(&router, &detector_id, create.clone(), case)
                .await;
            assert_eq!(
                replayed, first,
                "case {case:?}: a replayed token must answer with the set it minted"
            );

            let (status, body) = family.delete(&router, &detector_id, &first).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the delete to answer 200, got {status} {body:?}"
            );

            // Replayed after the delete: a new set, because the token no longer
            // resolves to one the detector holds.
            let after = family
                .create(&router, &detector_id, create.clone(), case)
                .await;
            assert_ne!(
                after, first,
                "case {case:?}: a replayed token must not hand the deleted set back"
            );
            let listing = family.listed(&router, &detector_id, case).await;
            assert_eq!(
                listing,
                vec![after.clone()],
                "case {case:?}: only the set the replay minted is held, got {listing:?}"
            );
        }
    }
}
