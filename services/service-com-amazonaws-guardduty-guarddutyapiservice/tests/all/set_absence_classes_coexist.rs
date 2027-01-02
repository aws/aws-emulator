// SPDX-License-Identifier: CC0-1.0

//! What a delete of ONE set family leaves on the OTHER families of the SAME detector,
//! end to end over the wire, and which refusal each of them answers an id it holds no
//! record for with while they all hang off that one detector.
//!
//! Every request goes through [`smithy_server_runtime::MultiServiceRouter::dispatch`]
//! (the harness lives in the `detector_lifecycle` suite), so routing, restJson1
//! (de)serialization and the handlers are exercised together.
//!
//! `set_delete_terminality` owns what a delete leaves on the id it NAMED, one family
//! to a detector; this suite owns the detector that holds a set of EVERY family at
//! once — an `IPSet`, a `ThreatIntelSet`, a `ThreatEntitySet` and a
//! `TrustedEntitySet` — which is where an eviction wider than the record it was asked
//! to take away, or one family borrowing another's absence class, would show.
//!
//! The rules under test, each asserted over a TABLE spanning the four families rather
//! than over one call:
//!
//! 1. A delete takes away EXACTLY the record its own identifier names: the sets of the
//!    sibling families are still readable afterwards, still report what their creates
//!    stored, and are still named by their own listings.
//! 2. What the delete leaves on the id it named is what its own family keeps: the two
//!    uploaded lists retain a readable record reporting the delete members of their own
//!    status enums, still reporting what the create stored, while the two entity-set
//!    families keep no record at all, so their read of that id is their absence refusal
//!    — and on every
//!    family a second delete of that id is the family's absence refusal, because the
//!    set is one the detector holds no more.
//! 3. Each family answers an id it holds no record for with ITS OWN fixed sentence and
//!    its own class, on
//!    the same detector, in the same Region and for ids of the same form: the uploaded
//!    lists as this service's client rejection (HTTP 400 `BadRequestException`), the
//!    entity sets as the missing resource (HTTP 404 `ResourceNotFoundException`). A
//!    client reading the sentence therefore learns which
//!    resource family it addressed, and an SDK can unmarshal every one of them.

use serde_json::{json, Value};

use crate::detector_lifecycle::{call, enabled_detector, new_router, Router};
use crate::set_delete_terminality::{assert_absence_refusal, assert_entity_set_absent, ABSENT_SET_ID};
use service_com_amazonaws_guardduty_guarddutyapiservice::scaffolded::ENTITY_SET_NOT_FOUND_MESSAGE;
use service_com_amazonaws_guardduty_guarddutyapiservice::state::{
    IP_SET_DELETED, NO_SUCH_RESOURCE_MESSAGE,
    THREAT_INTEL_SET_DELETED,
};

/// A second well-formed set id (32 lowercase hex characters, the form every id this
/// service mints takes) that no create here ever minted, so rule 3 is asserted on more
/// than one unminted value.
const UNMINTED_SET_ID: &str = "f0e1d2c3b4a5968778695a4b3c2d1e0f";

/// What a family's own read answers on the id its delete has just taken: a RETAINED,
/// readable record reporting one of these members of the family's own status enum, and
/// still reporting what the create stored. EMPTY for a family whose delete removes the
/// record, whose read of that id is its absence refusal instead.
#[derive(Clone, Copy)]
struct AfterDelete(&'static [&'static str]);

/// One detector-scoped set family: the collection segment of its URI under
/// `/detector/{DetectorId}`, the members its create and its listing report the id in,
/// a member of its own `*Format` enum, what its delete leaves readable and how it
/// refuses an id it holds no record for.
struct Family {
    case: &'static str,
    segment: &'static str,
    id_member: &'static str,
    ids_member: &'static str,
    format: &'static str,
    after_delete: AfterDelete,
    /// The one fixed sentence this family refuses an identifier it holds no record for
    /// with.
    absence_message: &'static str,
    /// Whether this family reports that absence as the MISSING RESOURCE it is (HTTP 404
    /// in the `ResourceNotFoundException` class) rather than as this service's client
    /// rejection (HTTP 400).
    absence_is_missing_resource: bool,
}

/// Every detector-scoped set family, so none of them can drift from the two rules
/// above. The formats differ per row to show neither rule depends on the format a set
/// was created with (`smithy_query(shape="IpSetFormat,ThreatIntelSetFormat")`,
/// `smithy_query(shape="ThreatEntitySetFormat,TrustedEntitySetFormat")`).
const FAMILIES: [Family; 4] = [
    Family {
        case: "ipset",
        segment: "ipset",
        id_member: "ipSetId",
        ids_member: "ipSetIds",
        format: "TXT",
        after_delete: AfterDelete(&[IP_SET_DELETED]),
        absence_message: NO_SUCH_RESOURCE_MESSAGE,
        absence_is_missing_resource: false,
    },
    Family {
        case: "threatintelset",
        segment: "threatintelset",
        id_member: "threatIntelSetId",
        ids_member: "threatIntelSetIds",
        format: "STIX",
        after_delete: AfterDelete(&[THREAT_INTEL_SET_DELETED]),
        absence_message: NO_SUCH_RESOURCE_MESSAGE,
        absence_is_missing_resource: false,
    },
    Family {
        case: "threatentityset",
        segment: "threatentityset",
        id_member: "threatEntitySetId",
        ids_member: "threatEntitySetIds",
        format: "PROOF_POINT",
        // The entity-set delete removes the record, so the id it took reports nothing.
        after_delete: AfterDelete(&[]),
        absence_message: ENTITY_SET_NOT_FOUND_MESSAGE,
        absence_is_missing_resource: true,
    },
    Family {
        case: "trustedentityset",
        segment: "trustedentityset",
        id_member: "trustedEntitySetId",
        ids_member: "trustedEntitySetIds",
        format: "FIRE_EYE",
        after_delete: AfterDelete(&[]),
        absence_message: ENTITY_SET_NOT_FOUND_MESSAGE,
        absence_is_missing_resource: true,
    },
];

impl Family {
    /// The name this family's set is created with on the shared detector — one per
    /// family, so a read that answers another family's record is caught.
    fn stored_name(&self) -> String {
        format!("coexist-{}", self.segment)
    }

    fn collection(&self, detector_id: &str) -> String {
        format!("/detector/{detector_id}/{}", self.segment)
    }

    fn resource(&self, detector_id: &str, set_id: &str) -> String {
        format!("{}/{set_id}", self.collection(detector_id))
    }

    /// Create this family's set on `detector_id`, answering the id the create minted.
    /// Nothing here asks GuardDuty to use the list, so no row depends on a status the
    /// clock still owes.
    async fn created(&self, router: &Router, detector_id: &str) -> String {
        let case = self.case;
        let (status, body) = call(
            router,
            "POST",
            &self.collection(detector_id),
            Some(json!({
                "name": self.stored_name(),
                "format": self.format,
                "location": format!("s3://guardduty-lists/coexist/{}.txt", self.segment),
                "activate": false,
            })),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the create to answer 200, got {status} {body:?}"
        );
        body[self.id_member]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected a {} from the create, got {body:?}",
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

    /// The ids this family's listing names for `detector_id`. Each collection here
    /// holds at most one set, well under the modelled page size, so it arrives in one
    /// page.
    async fn listed(&self, router: &Router, detector_id: &str, case: &str) -> Vec<String> {
        let (status, body) = call(router, "GET", &self.collection(detector_id), None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the listing to answer 200, got {status} {body:?}"
        );
        // The member must BE there: a listing missing it altogether would otherwise read as
        // an empty collection, and "the listing stops naming the deleted set" would hold
        // vacuously.
        body[self.ids_member]
            .as_array()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected {} as an array in {body:?}",
                    self.ids_member
                )
            })
            .iter()
            .map(|id| id.as_str().unwrap_or_default().to_string())
            .collect()
    }

    /// Assert `status`/`body` is this family's own refusal of an id it holds no record
    /// for (rule 3).
    fn assert_absent(&self, case: &str, status: u16, body: &Value, id: &str) {
        if self.absence_is_missing_resource {
            assert_entity_set_absent(case, status, body, id);
        } else {
            assert_absence_refusal(case, status, body, id, self.absence_message);
        }
    }

    /// Assert this family's set is still the one its create stored (rule 1).
    async fn assert_still_stored(
        &self,
        router: &Router,
        detector_id: &str,
        set_id: &str,
        case: &str,
    ) {
        let (status, body) = self.get(router, detector_id, set_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected {} to still resolve, got {status} {body:?}",
            self.case
        );
        assert_eq!(
            body["name"].as_str(),
            Some(self.stored_name().as_str()),
            "case {case:?}: expected the name {:?} the create stored, got {body:?}",
            self.stored_name()
        );
        let listing = self.listed(router, detector_id, case).await;
        assert!(
            listing.contains(&set_id.to_string()),
            "case {case:?}: expected {}'s listing to still name {set_id}, got {listing:?}",
            self.case
        );
    }
}

/// One set of every family on one detector, in the order of [`FAMILIES`].
async fn detector_holding_every_family(router: &Router) -> (String, Vec<String>) {
    let detector_id = enabled_detector(router).await;
    let mut ids = Vec::with_capacity(FAMILIES.len());
    for family in &FAMILIES {
        ids.push(family.created(router, &detector_id).await);
    }
    (detector_id, ids)
}

// ---------------------------------------------------------------------------
// Rules 1 and 2: a delete takes away exactly the record its identifier names.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_delete_takes_away_only_the_record_its_identifier_names() {
    // The rows differ along WHICH family is deleted from a detector holding one set of
    // each, so every family is both the deleted one and a bystander.
    for (index, family) in FAMILIES.iter().enumerate() {
        let router = new_router();
        let (detector_id, ids) = detector_holding_every_family(&router).await;
        let case = format!("{} deleted", family.case);
        let deleted = ids[index].clone();

        let (status, body) = family.delete(&router, &detector_id, &deleted).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the delete to answer the modelled 200, got {status} {body:?}"
        );

        // Rule 2: what the deleting family leaves on the id it named — a retained,
        // readable record reporting the deletion it is in, or no record at all.
        let AfterDelete(reported_statuses) = family.after_delete;
        let (status, body) = family.get(&router, &detector_id, &deleted).await;
        if reported_statuses.is_empty() {
            family.assert_absent(&case, status, &body, &deleted);
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: a deleted set stays readable while its record is held, got \
                 {status} {body:?}"
            );
            let reported = body["status"].as_str().unwrap_or_default();
            assert!(
                reported_statuses.contains(&reported),
                "case {case:?}: expected the deleted record to report one of \
                 {reported_statuses:?}, got {reported:?} {body:?}"
            );
            assert_eq!(
                body["name"].as_str(),
                Some(family.stored_name().as_str()),
                "case {case:?}: a retained record still reports what the create stored, got \
                 {body:?}"
            );
        }
        // A second delete is the family's own absence refusal: the set is no longer one
        // the detector holds, so there is no second deletion to perform.
        let (status, body) = family.delete(&router, &detector_id, &deleted).await;
        family.assert_absent(&case, status, &body, &deleted);

        // The deleted set is off the detector either way: its own collection stops
        // naming it.
        let listing = family.listed(&router, &detector_id, &case).await;
        assert!(
            !listing.contains(&deleted),
            "case {case:?}: the listing must stop naming the deleted set, got {listing:?}"
        );

        // Rule 1: every sibling family's set is untouched — readable, reporting what
        // its own create stored, and still listed.
        for (other_index, other) in FAMILIES.iter().enumerate() {
            if other_index == index {
                continue;
            }
            let row = format!("{case}: {} is a bystander", other.case);
            other
                .assert_still_stored(&router, &detector_id, &ids[other_index], &row)
                .await;
        }
    }
}

// ---------------------------------------------------------------------------
// Rule 3: every family answers its own absence sentence on one detector.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn each_family_answers_its_own_absence_sentence_on_one_detector() {
    let router = new_router();
    let (detector_id, ids) = detector_holding_every_family(&router).await;

    for (index, family) in FAMILIES.iter().enumerate() {
        // The rows are well-formed ids of the one form this service mints, so the
        // refusal differs by the FAMILY the request addressed and by nothing else.
        for (form, absent) in [
            ("a well-formed id no create minted", ABSENT_SET_ID),
            ("a second unminted value", UNMINTED_SET_ID),
        ] {
            let case = format!("{}: {form}", family.case);
            let (status, body) = family.get(&router, &detector_id, absent).await;
            family.assert_absent(&case, status, &body, absent);

            let (status, body) = family.delete(&router, &detector_id, absent).await;
            family.assert_absent(&case, status, &body, absent);
        }

        // Every refusal above was a lookup over the store: this family's own set is
        // still there, so none of them answered a constant.
        family
            .assert_still_stored(&router, &detector_id, &ids[index], family.case)
            .await;
    }
}
