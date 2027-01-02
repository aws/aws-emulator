// SPDX-License-Identifier: CC0-1.0

//! What an entity-set delete LEAVES on the id it named, end to end over
//! the wire on both entity-set families: `DeleteThreatEntitySet` /
//! `DeleteTrustedEntitySet` followed by `GetThreatEntitySet` / `GetTrustedEntitySet`.
//!
//! Every request goes through [`smithy_server_runtime::MultiServiceRouter::dispatch`]
//! (the harness lives in the `detector_lifecycle` suite), so routing, restJson1
//! (de)serialization and the handlers are exercised together.
//!
//! The rule under test, asserted over a TABLE rather than over one call: a delete of a
//! detector's entity set takes the set out of the detector's HOLDINGS when the call is
//! served and takes the record with it, so the id it named resolves to nothing: the read
//! of that id is the family's absence refusal, and no later read walks the set back into
//! any status at all. The listing stops naming the set
//! at once and a live sibling of the same family is untouched.
//!
//! The rows differ along everything the rule generalises over: the family, the status
//! the set held when the delete arrived (settled in use, settled unused, and both
//! transitional statuses — mid-activation and mid-deactivation), the
//! `*EntitySetFormat` the create stored, the S3 URL form of the `Location`, whether the
//! set carried an `ExpectedBucketOwner`, the number of tags, the size of the `Name`
//! (both ends of the modelled `len 1..300`), and whether the detector still holds a
//! live sibling of the same family.
//!
//! `entity_set_delete_is_immediate.rs` owns what the delete takes away at once from the
//! detector's holdings, its slot and every write, `entity_set_delete_progression.rs`
//! the sequence one id answers, and `set_delete_terminality.rs` how the four
//! detector-scoped set families each report what a delete leaves behind.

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

/// How many reads are taken after the delete, so what they report is shown to be the
/// state the store is in and not one answer.
const REPEATED_READS: usize = 3;

/// One entity-set family: the collection segment under `/detector/{DetectorId}` and the
/// member its create reports the minted id in
/// (`smithy_query(operation="CreateThreatEntitySet,CreateTrustedEntitySet")`).
///
/// `pub(crate)` because it is the entity-set families' one wire harness: a sibling
/// suite drives the same two collections through it rather than keeping a copy
/// (`entity_set_read_after_delete.rs`).
pub(crate) struct Family {
    pub(crate) case: &'static str,
    pub(crate) segment: &'static str,
    pub(crate) id_member: &'static str,
}

/// Both families, so neither can drift from the shared removal rule. A `static`, so
/// one row's store can be carried between the phases below alongside the family it
/// belongs to.
pub(crate) static FAMILIES: [Family; 2] = [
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
                "name": "delete_window-1",
                "format": "TXT",
                "location": "s3://guardduty-lists/window/list.txt",
                "activate": true,
                "tags": {"team": "secops"},
            }),
            before_delete: BeforeDelete::Settled,
            with_live_sibling: false,
        },
        Row {
            case: "a set stored unused, with a bucket owner and two tags",
            create: json!({
                "name": "w".repeat(300),
                "format": "ALIEN_VAULT",
                "location": "https://guardduty-lists.s3.us-west-2.amazonaws.com/window/a.csv",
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
                "name": "w",
                "format": "PROOF_POINT",
                "location": "https://s3.amazonaws.com/guardduty-lists/window/deep/p.txt",
                "activate": true,
            }),
            before_delete: BeforeDelete::CreateTransition,
            with_live_sibling: false,
        },
        Row {
            case: "a set deleted mid-deactivation",
            create: json!({
                "name": "delete_window-4",
                "format": "STIX",
                "location": "s3://guardduty-lists/window/t.stix",
                "activate": true,
            }),
            before_delete: BeforeDelete::UpdateTransition,
            with_live_sibling: false,
        },
        Row {
            case: "a set deleted out from under a live sibling",
            create: json!({
                "name": "delete_window-5",
                "format": "FIRE_EYE",
                "location": "s3://guardduty-lists/window/f.txt",
                "activate": false,
            }),
            before_delete: BeforeDelete::Settled,
            with_live_sibling: true,
        },
    ]
}

/// The name the sibling row's live set carries, so a read of it is recognisable.
const SIBLING_NAME: &str = "delete_window-sibling";

impl Family {
    pub(crate) fn collection(&self, detector_id: &str) -> String {
        format!("/detector/{detector_id}/{}", self.segment)
    }

    pub(crate) fn resource(&self, detector_id: &str, set_id: &str) -> String {
        format!("{}/{set_id}", self.collection(detector_id))
    }

    /// Create one set of this family, answering the id the create minted.
    pub(crate) async fn create(
        &self,
        router: &Router,
        detector_id: &str,
        body: Value,
        case: &str,
    ) -> String {
        let (status, got) = call(router, "POST", &self.collection(detector_id), Some(body)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the create to answer 200, got {status} {got:?}"
        );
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

    pub(crate) async fn get(
        &self,
        router: &Router,
        detector_id: &str,
        set_id: &str,
    ) -> (u16, Value) {
        call(router, "GET", &self.resource(detector_id, set_id), None).await
    }

    /// Read a set back, failing the test if the read did not answer 200.
    pub(crate) async fn read(
        &self,
        router: &Router,
        detector_id: &str,
        set_id: &str,
        case: &str,
    ) -> Value {
        let (status, body) = self.get(router, detector_id, set_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the read to answer 200, got {status} {body:?}"
        );
        body
    }

    /// Read `set_id` until it reports `want`, or until [`SETTLE_DEADLINE`] has passed —
    /// the CONDITION ends the wait, never a fixed pause. Answers the body of the read
    /// that saw it.
    pub(crate) async fn read_until_status(
        &self,
        router: &Router,
        detector_id: &str,
        set_id: &str,
        want: &str,
        case: &str,
    ) -> Value {
        let deadline = std::time::Instant::now() + SETTLE_DEADLINE;
        loop {
            let body = self.read(router, detector_id, set_id, case).await;
            if body["status"].as_str() == Some(want) {
                return body;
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

/// The status the set is in when the delete arrives.
fn status_at_delete(row: &Row) -> &'static str {
    match row.before_delete {
        BeforeDelete::CreateTransition => ENTITY_SET_ACTIVATING,
        BeforeDelete::UpdateTransition => ENTITY_SET_DEACTIVATING,
        BeforeDelete::Settled => settled_status(&row.create),
    }
}

/// One row under test: its own store, the id its delete names and the live sibling
/// that must be untouched by the removal. The same value carries a row through every
/// phase below.
struct Prepared {
    case: String,
    family: &'static Family,
    router: Router,
    detector_id: String,
    set_id: String,
    sibling: Option<String>,
}

// ---------------------------------------------------------------------------
// The rule: the delete takes the set away when it is served, and every later call
// on the id it named answers the family's absence.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn an_entity_set_delete_leaves_the_id_refused_for_good() {
    // Phase 1: bring every row to the status its delete is to arrive at. Nothing is
    // deleted yet, so the spans the clock owes the deletions have not started.
    let mut prepared: Vec<Prepared> = Vec::new();
    for family in FAMILIES.iter() {
        for row in rows() {
            if row.with_live_sibling && family.segment == "trustedentityset" {
                // The trusted family holds one set at a time, so it has no sibling row.
                continue;
            }
            let case = format!("{}: {}", family.case, row.case);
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
                                "name": SIBLING_NAME,
                                "format": "TXT",
                                "location": "s3://guardduty-lists/window/sibling.txt",
                                "activate": false,
                            }),
                            &case,
                        )
                        .await,
                )
            } else {
                None
            };

            let set_id = family
                .create(&router, &detector_id, row.create.clone(), &case)
                .await;
            if row.before_delete == BeforeDelete::Settled {
                family
                    .read_until_status(
                        &router,
                        &detector_id,
                        &set_id,
                        settled_status(&row.create),
                        &case,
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

            // The set really is there, in the status this row drives it to, so what the
            // window reports below is about the removal and not about a create that
            // never landed.
            let before = family.read(&router, &detector_id, &set_id, &case).await;
            let want = status_at_delete(&row);
            assert_eq!(
                before["status"].as_str().unwrap_or_default(),
                want,
                "case {case:?}: expected the delete to arrive at {want}, got {before:?}"
            );
            prepared.push(Prepared {
                case,
                family,
                router,
                detector_id,
                set_id,
                sibling,
            });
        }
    }

    // Phase 2: serve every row's delete, and read each id straight afterwards. The
    // very next read REPORTS the deletion: the record is kept to report it rather than
    // the id becoming an absence the instant the delete is served.
    for row in &prepared {
        let Prepared {
            case,
            family,
            router,
            detector_id,
            set_id,
            ..
        } = row;
        let (status, body) = call(
            router,
            "DELETE",
            &family.resource(detector_id, set_id),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the delete to answer 200, got {status} {body:?}"
        );

        let (status, body) = family.get(router, detector_id, set_id).await;
        assert_entity_set_read_after_delete(
            &format!("{case}: the read straight after the delete"),
            status,
            &body,
        );
    }

    // Phase 3: every later read agrees — the id reports its deletion, or the absence
    // once the clock has retired the record, and nothing walks the set
    // back — while the listing names the set no more and a live sibling
    // of the same family is untouched.
    for row in &prepared {
        for attempt in 1..=REPEATED_READS {
            let (status, body) = row
                .family
                .get(&row.router, &row.detector_id, &row.set_id)
                .await;
            let case = format!("{}: read {attempt} after the delete", row.case);
            if status == 200 {
                assert_entity_set_read_after_delete(&case, status, &body);
            } else {
                assert_entity_set_absent(&case, status, &body, &row.set_id);
            }
        }

        // The listing agreed with the read from the instant the delete was served:
        // the deleted id is named no more, while a live sibling still is and still
        // reads back with what its own create stored.
        let listing = row
            .family
            .listed(&row.router, &row.detector_id, &row.case)
            .await;
        assert!(
            !listing.contains(&row.set_id),
            "case {:?}: the listing must stop naming the deleted set, got {listing:?}",
            row.case
        );
        if let Some(sibling) = &row.sibling {
            let body = row
                .family
                .read(&row.router, &row.detector_id, sibling, &row.case)
                .await;
            assert_eq!(
                body["name"].as_str().unwrap_or_default(),
                SIBLING_NAME,
                "case {:?}: the live sibling must still report its stored name, got {body:?}",
                row.case
            );
            assert!(
                listing.contains(sibling),
                "case {:?}: the listing must still name the live sibling, got {listing:?}",
                row.case
            );
        }
    }
}
