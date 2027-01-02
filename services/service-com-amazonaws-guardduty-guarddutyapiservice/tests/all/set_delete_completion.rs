// SPDX-License-Identifier: CC0-1.0

//! That an accepted delete of a detector-scoped set ENDS, end to end over the wire,
//! on all four families — `IPSet`, `ThreatIntelSet`, `ThreatEntitySet` and
//! `TrustedEntitySet`.
//!
//! Every request goes through [`smithy_server_runtime::MultiServiceRouter::dispatch`]
//! (the harness lives in the `detector_lifecycle` suite), so routing, restJson1
//! (de)serialization and the handlers are exercised together.
//!
//! The rule under test, asserted over a TABLE rather than over one call: a delete the
//! service ACCEPTS runs to an end a reader can see. The two uploaded lists keep a
//! readable record on the id they deleted, reporting the delete members of their own
//! status enums, and keep it only while the CLOCK still owes it, while the two
//! entity-set families keep none at all — so either way a
//! caller polling the read to confirm its delete reaches the family's absence refusal
//! instead of reading one answer for as long as it cares to ask. Nothing a caller does
//! retires a kept record: the span alone does, so a single delete finishes without a
//! second one.
//!
//! `set_delete_terminality.rs` owns what each family leaves behind at the instant the
//! delete is served and which refusal an id that resolves to nothing earns; this suite
//! owns the END of the deletion, and that the wait for it terminates.
//!
//! The rows differ along everything the rule generalises over: the family, whether the
//! caller asked GuardDuty to use the set, the `*Format` the create stored, the S3 URL
//! form of the `Location`, and the tags.

use serde_json::{json, Value};

use crate::detector_lifecycle::{call, enabled_detector, new_router, Router};
use crate::set_delete_terminality::{assert_absence_refusal, assert_entity_set_absent};
use service_com_amazonaws_guardduty_guarddutyapiservice::scaffolded::ENTITY_SET_NOT_FOUND_MESSAGE;
use service_com_amazonaws_guardduty_guarddutyapiservice::state::{
    IP_SET_DELETED, IP_SET_DELETE_PENDING,
    NO_SUCH_RESOURCE_MESSAGE, THREAT_INTEL_SET_DELETED, THREAT_INTEL_SET_DELETE_PENDING,
};

/// How long a confirm-delete poll may run before the test gives up. Generous on
/// purpose: the wait below ends on the CONDITION it is waiting for — the family's
/// absence refusal — and this is only the deadline past which the emulator is
/// considered broken. It is many times the span the store keeps a deleted record for,
/// so a loaded host never fails this suite.
const CONFIRM_DELETE_DEADLINE: std::time::Duration = std::time::Duration::from_secs(60);

/// The gap between two reads of the confirm-delete poll. Only the pause between
/// attempts; no loop below ever ends on it.
const POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(25);

/// One set family: the collection it hangs off a detector, the member its create
/// reports the minted id in, the members of its own status enum a delete can put it
/// in, and how it refuses an id it holds no record for.
struct Family {
    case: &'static str,
    segment: &'static str,
    id_member: &'static str,
    ids_member: &'static str,
    /// The members of this family's status enum a read may report while the deletion
    /// is still being kept — EMPTY for a family whose delete removes the record, whose
    /// read is its absence refusal from that instant.
    deleting_statuses: &'static [&'static str],
    /// The one fixed sentence this family refuses an id it holds no record for with,
    /// under the class that family words an absence in.
    absence_message: &'static str,
    /// Whether this family reports that absence as the MISSING RESOURCE it is (HTTP 404
    /// in the `ResourceNotFoundException` class) rather than as this service's client
    /// rejection (HTTP 400).
    absence_is_missing_resource: bool,
}

/// Every detector-scoped set family, so none can drift from the shared rule.
fn families() -> Vec<Family> {
    vec![
        Family {
            case: "ipset",
            segment: "ipset",
            id_member: "ipSetId",
            ids_member: "ipSetIds",
            deleting_statuses: &[IP_SET_DELETE_PENDING, IP_SET_DELETED],
            absence_message: NO_SUCH_RESOURCE_MESSAGE,
            absence_is_missing_resource: false,
        },
        Family {
            case: "threatintelset",
            segment: "threatintelset",
            id_member: "threatIntelSetId",
            ids_member: "threatIntelSetIds",
            deleting_statuses: &[THREAT_INTEL_SET_DELETE_PENDING, THREAT_INTEL_SET_DELETED],
            absence_message: NO_SUCH_RESOURCE_MESSAGE,
            absence_is_missing_resource: false,
        },
        Family {
            case: "threatentityset",
            segment: "threatentityset",
            id_member: "threatEntitySetId",
            ids_member: "threatEntitySetIds",
            // The entity-set delete removes the record, so no read of a deleted set
            // reports any status at all.
            deleting_statuses: &[],
            absence_message: ENTITY_SET_NOT_FOUND_MESSAGE,
            absence_is_missing_resource: true,
        },
        Family {
            case: "trustedentityset",
            segment: "trustedentityset",
            id_member: "trustedEntitySetId",
            ids_member: "trustedEntitySetIds",
            deleting_statuses: &[],
            absence_message: ENTITY_SET_NOT_FOUND_MESSAGE,
            absence_is_missing_resource: true,
        },
    ]
}

/// One case: what the create stored, so the rule is shown not to depend on the
/// `*Format`, the S3 URL form, the tags or the activation the caller asked for. The
/// formats are members of each family's `*Format` enum, which all four model
/// identically (`smithy_query(shape="IpSetFormat,ThreatEntitySetFormat")` lists TXT,
/// STIX, OTX_CSV, ALIEN_VAULT, PROOF_POINT and FIRE_EYE).
struct Row {
    case: &'static str,
    format: &'static str,
    location: &'static str,
    activate: bool,
    tags: Value,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a set the caller asked GuardDuty to use",
            format: "TXT",
            location: "s3://guardduty-lists/completion/list.txt",
            activate: true,
            tags: json!({}),
        },
        Row {
            case: "a set stored unused, tagged, from a virtual-hosted object URL",
            format: "ALIEN_VAULT",
            location: "https://guardduty-lists.s3.us-west-2.amazonaws.com/completion/a.csv",
            activate: false,
            tags: json!({"team": "secops", "env": "test"}),
        },
        Row {
            case: "a set on a path-style object URL with a deep key",
            format: "PROOF_POINT",
            location: "https://s3.amazonaws.com/guardduty-lists/completion/deep/p.txt",
            activate: true,
            tags: json!({"team": "secops"}),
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

    /// Create one set of this family out of `row`, answering the id the create minted.
    async fn created(&self, router: &Router, detector_id: &str, row: &Row, case: &str) -> String {
        let mut body = json!({
            "name": "delete_completion-1",
            "format": row.format,
            "location": row.location,
            "activate": row.activate,
        });
        if row.tags != json!({}) {
            body["tags"] = row.tags.clone();
        }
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

    async fn get(&self, router: &Router, detector_id: &str, set_id: &str) -> (u16, Value) {
        call(router, "GET", &self.resource(detector_id, set_id), None).await
    }

    async fn delete(&self, router: &Router, detector_id: &str, set_id: &str) -> (u16, Value) {
        call(router, "DELETE", &self.resource(detector_id, set_id), None).await
    }

    /// The ids this family's listing names. Each detector below holds one set per
    /// family, well under the modelled page size, so one page holds them all.
    async fn listed(&self, router: &Router, detector_id: &str, case: &str) -> Vec<String> {
        let (status, got) = call(router, "GET", &self.collection(detector_id), None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the listing to answer 200, got {status} {got:?}"
        );
        got[self.ids_member]
            .as_array()
            .map(|ids| {
                ids.iter()
                    .map(|id| id.as_str().unwrap_or_default().to_string())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Assert `status`/`body` is this family's own refusal of an id it holds no record
    /// for.
    fn assert_absent(&self, case: &str, status: u16, body: &Value, id: &str) {
        if self.absence_is_missing_resource {
            assert_entity_set_absent(case, status, body, id);
        } else {
            assert_absence_refusal(case, status, body, id, self.absence_message);
        }
    }

    /// What this family's read answers on the id its delete has just taken: either the
    /// family's absence refusal already — which is the only answer a family that keeps no
    /// record has — or a record reporting one of the statuses a
    /// deletion puts a set in; never a set in service, and never anything else.
    fn assert_reports_the_deletion(&self, case: &str, status: u16, body: &Value, id: &str) {
        if status != 200 {
            self.assert_absent(case, status, body, id);
            return;
        }
        let reported = body["status"].as_str().unwrap_or_default();
        assert!(
            self.deleting_statuses.contains(&reported),
            "case {case:?}: a read of a deleted set must report one of \
             {:?} while its record is held, got {body:?}",
            self.deleting_statuses
        );
    }
}

/// Read `set_id` until the read is `family`'s absence refusal, answering how many
/// reads that took. The wait ends on the CONDITION — never on a fixed pause — and
/// [`CONFIRM_DELETE_DEADLINE`] is only the deadline past which the emulator is
/// considered broken. Every 200 along the way must still report the deletion, so a
/// deleted set cannot walk back into service while the poll runs.
async fn poll_until_refused(
    router: &Router,
    detector_id: &str,
    family: &Family,
    set_id: &str,
    case: &str,
) -> usize {
    let deadline = std::time::Instant::now() + CONFIRM_DELETE_DEADLINE;
    let mut reads = 0usize;
    loop {
        let (status, body) = family.get(router, detector_id, set_id).await;
        reads += 1;
        if status != 200 {
            family.assert_absent(case, status, &body, set_id);
            return reads;
        }
        family.assert_reports_the_deletion(case, status, &body, set_id);
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: the delete of {set_id} never ended — the read still answers \
             {body:?} after {reads} reads"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

// ---------------------------------------------------------------------------
// The rule: an accepted delete ends, so a confirm-delete poll terminates.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn an_accepted_set_delete_ends_in_the_familys_absence_refusal() {
    // The span the store keeps a deleted record for is the same for every family, so
    // one detector per row holds a set of each and the row's polls all run inside one
    // span rather than one after another.
    for row in rows() {
        let router = new_router();
        let detector_id = enabled_detector(&router).await;
        let mut deleted: Vec<(Family, String)> = Vec::new();

        for family in families() {
            let case = format!("{}: {}", family.case, row.case);
            let set_id = family.created(&router, &detector_id, &row, &case).await;

            // The set really is there before the delete, so what follows is about the
            // deletion and not about a create that never landed.
            let (status, body) = family.get(&router, &detector_id, &set_id).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the created set to read back 200, got {status} {body:?}"
            );
            let listing = family.listed(&router, &detector_id, &case).await;
            assert!(
                listing.contains(&set_id),
                "case {case:?}: the listing must name the set before its delete, got {listing:?}"
            );

            let (status, body) = family.delete(&router, &detector_id, &set_id).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the delete to answer the modelled 200, got {status} \
                 {body:?}"
            );

            // While it is being kept, the read reports the deletion itself rather than
            // a set in service.
            let (status, body) = family.get(&router, &detector_id, &set_id).await;
            family.assert_reports_the_deletion(&case, status, &body, &set_id);

            deleted.push((family, set_id));
        }

        // The END: the confirm-delete poll every family terminates in its own absence
        // refusal, and nothing but the clock retires the record.
        for (family, set_id) in &deleted {
            let case = format!("{}: {}", family.case, row.case);
            poll_until_refused(&router, &detector_id, family, set_id, &case).await;

            // The end is the state the store is in, not one answer: the read stays
            // refused, as do the writes that carry the id, and the listing names
            // nothing.
            for attempt in 1..=3 {
                let (status, body) = family.get(&router, &detector_id, set_id).await;
                family.assert_absent(
                    &format!("{case}: read {attempt} once the delete ended"),
                    status,
                    &body,
                    set_id,
                );
                let (status, body) = family.delete(&router, &detector_id, set_id).await;
                family.assert_absent(
                    &format!("{case}: delete {attempt} once the delete ended"),
                    status,
                    &body,
                    set_id,
                );
            }
            let listing = family.listed(&router, &detector_id, &case).await;
            assert!(
                !listing.contains(set_id),
                "case {case:?}: the listing must not name the deleted set, got {listing:?}"
            );
        }
    }
}
