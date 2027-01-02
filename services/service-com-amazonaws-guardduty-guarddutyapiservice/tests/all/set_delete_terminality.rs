// SPDX-License-Identifier: CC0-1.0

//! What a delete LEAVES BEHIND on the four detector-scoped set families — an
//! `IPSet`, a `ThreatIntelSet`, a `ThreatEntitySet` and a `TrustedEntitySet` — end to
//! end over the wire.
//!
//! Every request goes through [`smithy_server_runtime::MultiServiceRouter::dispatch`]
//! (the harness lives in the `detector_lifecycle` suite), so routing, restJson1
//! (de)serialization, modelled-constraint validation and the handlers are exercised
//! together.
//!
//! The rules under test, each asserted over a TABLE spanning the four families and
//! the status the set was in when the delete arrived, rather than over one call:
//!
//! 1. A delete takes the set off the detector the instant the call is served, and what
//!    it LEAVES on the id it deleted is the family's own: the two uploaded lists RETAIN
//!    a readable record there, reporting the delete members of their status enums
//!    (`smithy_query(shape="IpSetStatus")` carries `DELETE_PENDING` and `DELETED`) and
//!    still reporting what the create stored, while the two ENTITY-SET families REMOVE
//!    the record, so the id's own read is their absence refusal from that instant. A
//!    second delete and an update of the deleted id are the family's absence refusal on
//!    every one of the four, because the set is one the detector holds no more.
//! 2. An id the detector holds no record for is refused with its family's own
//!    absence refusal, and the SAME one whatever put the id out of reach — a value
//!    no create ever minted, or one whose set a delete has taken away.
//!    The uploaded lists word it as the client rejection this service answers under
//!    HTTP 400 in the modelled `BadRequestException` envelope, and the entity sets as
//!    the MISSING RESOURCE it is — HTTP 404 in the `ResourceNotFoundException` class
//!    ([`assert_absence_refusal`], [`assert_entity_set_absent`]) — except that an id
//!    outside the alphabet an
//!    entity-set id is constrained to is refused as a CONSTRAINT violation there,
//!    before anything is resolved.
//! 3. A SECOND delete is that same refusal, and writes nothing: the detector's own
//!    `UpdatedAt` moved on the first delete and does not move again.
//! 4. The collection stops naming a deleted set, and the name it held is free: a
//!    create that reuses it is served and mints a different id, so a client that
//!    deletes and re-creates never collides with a ghost.

use serde_json::{json, Value};

use crate::detector_lifecycle::{call, enabled_detector, error_code, error_shape, new_router, Router};
use crate::entity_set_id_refusal_classes::assert_entity_set_id_constraint_violation;
use service_com_amazonaws_guardduty_guarddutyapiservice::scaffolded::{
    BAD_REQUEST_EXCEPTION, ENTITY_SET_NOT_FOUND_MESSAGE, INVALID_INPUT_EXCEPTION,
    RESOURCE_NOT_FOUND_EXCEPTION,
};
use service_com_amazonaws_guardduty_guarddutyapiservice::state::{
    ENTITY_SET_ACTIVE, ENTITY_SET_INACTIVE,
    IP_SET_ACTIVE, IP_SET_DELETED, IP_SET_INACTIVE, NO_SUCH_RESOURCE_MESSAGE,
    THREAT_INTEL_SET_ACTIVE, THREAT_INTEL_SET_DELETED, THREAT_INTEL_SET_INACTIVE,
};

/// A well-formed set id (32 lowercase hex characters, the form this service mints)
/// that no create ever minted.
pub(crate) const ABSENT_SET_ID: &str = "0123456789abcdef0123456789abcdef";

/// How long a poll may wait for a status the clock owes before the test gives up.
/// Generous on purpose: every wait below ends on the CONDITION it is waiting for, and
/// this is only the deadline past which the emulator is considered broken.
const SETTLE_DEADLINE: std::time::Duration = std::time::Duration::from_secs(30);

/// The gap between two reads of a poll. Only the pause between attempts; no loop
/// below ever ends on it.
const POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(25);

/// Assert `status`/`body` is what BOTH ENTITY-SET families answer on an id whose delete
/// has been SERVED: their absence refusal, because the delete REMOVES the record — there
/// is nothing left to report the deletion with, so the read of that id is the same
/// absence an id no create ever minted earns ([`assert_entity_set_absent`]), never a set
/// in service and never a status.
pub(crate) fn assert_entity_set_read_after_delete(case: &str, status: u16, body: &Value) {
    assert_refusal(
        case,
        status,
        body,
        None,
        404,
        RESOURCE_NOT_FOUND_EXCEPTION,
        RESOURCE_NOT_FOUND_EXCEPTION,
        ENTITY_SET_NOT_FOUND_MESSAGE,
    );
}

/// Assert `status`/`body` is the absence refusal BOTH ENTITY-SET families answer an
/// id they hold no set for with: the MISSING-RESOURCE class — HTTP 404 with
/// `ResourceNotFoundException` in the body's `__type`, in its `type` member and in
/// the `x-amzn-errortype` header — carrying the entity sets' one fixed sentence.
///
/// It is the answer every id that names no record at all earns, an id whose set a delete
/// has taken away included: an entity-set delete removes the record, so there is nothing
/// left for the read to report the deletion with.
pub(crate) fn assert_entity_set_absent(case: &str, status: u16, body: &Value, id: &str) {
    assert_refusal(
        case,
        status,
        body,
        Some(id),
        404,
        RESOURCE_NOT_FOUND_EXCEPTION,
        RESOURCE_NOT_FOUND_EXCEPTION,
        ENTITY_SET_NOT_FOUND_MESSAGE,
    );
}

/// Assert `status`/`body` is the one client rejection this service answers an
/// identifier it holds no resource for with, carrying `expected_message`: HTTP 400,
/// the `InvalidInputException` class in the body's `__type` and its `type` member,
/// the modelled `BadRequestException` envelope in `x-amzn-errortype`, and a fixed
/// sentence that names neither the member nor the caller's value.
pub(crate) fn assert_absence_refusal(
    case: &str,
    status: u16,
    body: &Value,
    id: &str,
    expected_message: &str,
) {
    assert_refusal(
        case,
        status,
        body,
        Some(id),
        400,
        INVALID_INPUT_EXCEPTION,
        BAD_REQUEST_EXCEPTION,
        expected_message,
    );
}

/// Assert `status`/`body` is a refusal of `want_status` carrying `class` in the body's
/// `__type` and its `type` member, `shape` in `x-amzn-errortype` (the name a restJson1
/// SDK resolves the error shape from) and `expected_message` — a fixed sentence that
/// names neither the member nor the caller's value. `id`, when the caller has one, is the
/// value the sentence must not echo.
///
/// The one assertion both absence refusals above are built from, so the two cannot
/// drift on anything but the class, the status and the sentence.
#[allow(clippy::too_many_arguments)]
fn assert_refusal(
    case: &str,
    status: u16,
    body: &Value,
    id: Option<&str>,
    want_status: u16,
    class: &str,
    shape: &str,
    expected_message: &str,
) {
    assert_eq!(
        status, want_status,
        "case {case:?}: expected {want_status}, got {status} {body:?}"
    );
    let reported_class = error_code(body);
    assert_eq!(
        reported_class, class,
        "case {case:?}: expected the {class} class, got {reported_class:?} {body:?}"
    );
    assert_eq!(
        body["type"].as_str().unwrap_or_default(),
        class,
        "case {case:?}: expected the class in the body's type member, got {body:?}"
    );
    let reported_shape = error_shape(body);
    assert_eq!(
        reported_shape, shape,
        "case {case:?}: expected the {shape} shape in x-amzn-errortype, got \
         {reported_shape:?} {body:?}"
    );
    let message = body["message"].as_str().unwrap_or_default();
    assert_eq!(
        message, expected_message,
        "case {case:?}: expected {expected_message:?}, got {message:?}"
    );
    assert!(
        id.is_none_or(|id| !message.contains(id)),
        "case {case:?}: the refusal must not echo the id {id:?}, got {message:?}"
    );
}

/// What a family's own read answers on an id its delete has just taken: a RETAINED,
/// readable record, answering 200 with one of `accepted`, with the deletion ending on
/// `settled`. A family whose delete REMOVES the record has none of this ([`Family`]'s
/// `after_delete` is `None` for it) and answers its absence refusal instead.
#[derive(Clone, Copy)]
struct AfterDelete {
    accepted: &'static [&'static str],
    settled: &'static str,
}

/// One set family: the route it hangs off a detector, the members its create and its
/// listing report, and what its delete leaves readable.
struct Family {
    case: &'static str,
    /// The URI segment naming the family's collection under
    /// `/detector/{DetectorId}`.
    segment: &'static str,
    /// The response member the create reports the minted id in.
    id_member: &'static str,
    /// The response member the listing reports the family's ids in.
    ids_member: &'static str,
    /// A member of this family's `*Format` enum — each family models the same six
    /// (`smithy_query(shape="IpSetFormat")`), so the row varies it to show the rule
    /// does not depend on the format a set was created with.
    format: &'static str,
    /// The member of this family's own status enum a set GuardDuty is using settles
    /// on.
    active_status: &'static str,
    /// The member of this family's own status enum a set GuardDuty is not using
    /// settles on.
    inactive_status: &'static str,
    /// What this family's read answers on the id its delete took: the retained record
    /// the uploaded lists keep, or `None` for a family whose delete REMOVES the record,
    /// whose read is then that family's absence refusal.
    after_delete: Option<AfterDelete>,
    /// Whether this family enforces the entity-set id alphabet on the identifier
    /// before resolving it, so a value outside that alphabet is a constraint
    /// violation rather than an absence.
    constrains_id_form: bool,
    /// The one fixed sentence this family refuses an identifier it holds no record for
    /// with, under the refusal class that family words an absence in.
    absence_message: &'static str,
    /// Whether this family reports an absence as the MISSING RESOURCE it is (HTTP 404
    /// in the `ResourceNotFoundException` class, which is what the entity sets answer)
    /// rather than as this service's client rejection (HTTP 400).
    absence_is_missing_resource: bool,
}

/// Every detector-scoped set family. The two uploaded lists retain a readable record
/// when a delete is served, reporting the delete members of their own status enums and
/// settling on the terminal one; the two entity-set families remove the record instead,
/// so the id they deleted resolves to nothing. They differ as well in the sentence and the
/// class an id they hold no record for earns, and in whether that id's form is
/// constrained.
fn families() -> Vec<Family> {
    vec![
        Family {
            case: "ipset",
            segment: "ipset",
            id_member: "ipSetId",
            ids_member: "ipSetIds",
            format: "TXT",
            active_status: IP_SET_ACTIVE,
            inactive_status: IP_SET_INACTIVE,
            after_delete: Some(AfterDelete {
                accepted: &[IP_SET_DELETED],
                settled: IP_SET_DELETED,
            }),
            constrains_id_form: false,
            absence_message: NO_SUCH_RESOURCE_MESSAGE,
            absence_is_missing_resource: false,
        },
        Family {
            case: "threatintelset",
            segment: "threatintelset",
            id_member: "threatIntelSetId",
            ids_member: "threatIntelSetIds",
            format: "STIX",
            active_status: THREAT_INTEL_SET_ACTIVE,
            inactive_status: THREAT_INTEL_SET_INACTIVE,
            after_delete: Some(AfterDelete {
                accepted: &[THREAT_INTEL_SET_DELETED],
                settled: THREAT_INTEL_SET_DELETED,
            }),
            constrains_id_form: false,
            absence_message: NO_SUCH_RESOURCE_MESSAGE,
            absence_is_missing_resource: false,
        },
        Family {
            case: "threatentityset",
            segment: "threatentityset",
            id_member: "threatEntitySetId",
            ids_member: "threatEntitySetIds",
            // A format no cited case used, to show the rule is indifferent to it.
            format: "ALIEN_VAULT",
            active_status: ENTITY_SET_ACTIVE,
            inactive_status: ENTITY_SET_INACTIVE,
            // The entity-set families keep no record of a deletion: the delete removes
            // the set, so the read of that id is the family's absence refusal.
            after_delete: None,
            constrains_id_form: true,
            absence_message: ENTITY_SET_NOT_FOUND_MESSAGE,
            absence_is_missing_resource: true,
        },
        Family {
            case: "trustedentityset",
            segment: "trustedentityset",
            id_member: "trustedEntitySetId",
            ids_member: "trustedEntitySetIds",
            format: "PROOF_POINT",
            active_status: ENTITY_SET_ACTIVE,
            inactive_status: ENTITY_SET_INACTIVE,
            after_delete: None,
            constrains_id_form: true,
            absence_message: ENTITY_SET_NOT_FOUND_MESSAGE,
            absence_is_missing_resource: true,
        },
    ]
}

impl Family {
    /// The settled member of this family's status enum a create that did or did not
    /// ask GuardDuty to use the set ends up on.
    fn settled_status(&self, activate: bool) -> &'static str {
        if activate {
            self.active_status
        } else {
            self.inactive_status
        }
    }

    /// Read `set_id` until its reported `Status` is `want`, or until
    /// [`SETTLE_DEADLINE`] has passed — the CONDITION ends the wait, never a fixed
    /// pause. Answers the body of the read that saw it, or `None` once the service
    /// has stopped holding the record: that read is the family's absence refusal, so
    /// a wait cannot outlive the record it is waiting on.
    async fn read_until_status(
        &self,
        router: &Router,
        detector_id: &str,
        set_id: &str,
        want: &str,
        case: &str,
    ) -> Option<Value> {
        let deadline = std::time::Instant::now() + SETTLE_DEADLINE;
        loop {
            let (status, body) = self.get(router, detector_id, set_id).await;
            if status != 200 {
                self.assert_absent(case, status, &body, set_id);
                return None;
            }
            if body["status"].as_str() == Some(want) {
                return Some(body);
            }
            assert!(
                std::time::Instant::now() < deadline,
                "case {case:?}: {set_id} never reached {want}, last read {body:?}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    fn assert_absent(&self, case: &str, status: u16, body: &Value, id: &str) {
        if self.absence_is_missing_resource {
            assert_entity_set_absent(case, status, body, id);
        } else {
            assert_absence_refusal(case, status, body, id, self.absence_message);
        }
    }

    /// Assert how this family refuses `id`. An id outside the alphabet an entity-set
    /// id is constrained to is a CONSTRAINT violation on the two entity-set
    /// families, decided from the request before anything is resolved; everything
    /// else, and every form on the uploaded lists, is the family's own absence
    /// refusal.
    fn assert_refused(&self, case: &str, status: u16, body: &Value, id: &str, well_formed: bool) {
        if self.constrains_id_form && !well_formed {
            assert_entity_set_id_constraint_violation(case, status, body, self.id_member, id);
        } else {
            self.assert_absent(case, status, body, id);
        }
    }

    async fn create(&self, router: &Router, detector_id: &str, name: &str, activate: bool) -> (u16, Value) {
        call(
            router,
            "POST",
            &format!("/detector/{detector_id}/{}", self.segment),
            Some(json!({
                "name": name,
                "format": self.format,
                "location": "s3://guardduty-lists/set.txt",
                "activate": activate,
            })),
        )
        .await
    }

    async fn created(&self, router: &Router, detector_id: &str, name: &str, activate: bool) -> String {
        let (status, body) = self.create(router, detector_id, name, activate).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected the create to answer 200, got {status} {body:?}",
            self.case
        );
        body[self.id_member]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: expected a {} in {body:?}",
                    self.case, self.id_member
                )
            })
            .to_string()
    }

    async fn get(&self, router: &Router, detector_id: &str, set_id: &str) -> (u16, Value) {
        call(
            router,
            "GET",
            &format!("/detector/{detector_id}/{}/{set_id}", self.segment),
            None,
        )
        .await
    }

    async fn delete(&self, router: &Router, detector_id: &str, set_id: &str) -> (u16, Value) {
        call(
            router,
            "DELETE",
            &format!("/detector/{detector_id}/{}/{set_id}", self.segment),
            None,
        )
        .await
    }

    async fn list(&self, router: &Router, detector_id: &str) -> Vec<String> {
        let (status, body) = call(
            router,
            "GET",
            &format!("/detector/{detector_id}/{}", self.segment),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: expected the listing to answer 200, got {status} {body:?}",
            self.case
        );
        body[self.ids_member]
            .as_array()
            .map(|ids| {
                ids.iter()
                    .map(|id| id.as_str().unwrap_or_default().to_string())
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// The detector's own `UpdatedAt`, as `GetDetector` reports it.
async fn detector_updated_at(router: &Router, detector_id: &str, case: &str) -> Value {
    let (status, body) = call(router, "GET", &format!("/detector/{detector_id}"), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected get-detector to answer 200, got {status} {body:?}"
    );
    body["updatedAt"].clone()
}

/// The statuses a set can be in when the delete arrives. The delete's answer, and
/// what it leaves behind, must not depend on which.
fn arrival_rows() -> Vec<(&'static str, bool, bool)> {
    vec![
        ("a set in use", true, true),
        ("a set stored unused", false, true),
        ("a set still in its create's transition", true, false),
    ]
}

// ---------------------------------------------------------------------------
// Rules 1-3: a delete completes, and the id it deleted is afterwards refused.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_delete_completes_and_the_deleted_id_is_refused_afterwards() {
    for family in families() {
        for (arrival, activate, settle_first) in arrival_rows() {
            let case = format!("{} {arrival}", family.case);
            let router = new_router();
            let detector_id = enabled_detector(&router).await;
            let set_id = family
                .created(&router, &detector_id, "deleted_set-1", activate)
                .await;
            if settle_first {
                let settled = family
                    .read_until_status(
                        &router,
                        &detector_id,
                        &set_id,
                        family.settled_status(activate),
                        &case,
                    )
                    .await;
                assert!(
                    settled.is_some(),
                    "case {case:?}: a set nothing deleted must stay readable until it settles"
                );
            }

            let (status, body) = family.delete(&router, &detector_id, &set_id).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the delete to answer the modelled 200, got {status} \
                 {body:?}"
            );
            let after_first_delete = detector_updated_at(&router, &detector_id, &case).await;

            // Rule 1: what the family leaves on the id it deleted — a retained,
            // readable record reporting the deletion it is in, or no record at all.
            let (status, body) = family.get(&router, &detector_id, &set_id).await;
            if let Some(AfterDelete { accepted, settled }) = family.after_delete {
                assert_eq!(
                    status, 200,
                    "case {case:?}: a deleted set stays readable while its record is held, \
                     got {status} {body:?}"
                );
                let reported = body["status"].as_str().unwrap_or_default().to_string();
                assert!(
                    accepted.contains(&reported.as_str()),
                    "case {case:?}: expected one of {accepted:?} straight after the delete, \
                     got {body:?}"
                );
                // The read reports what the create stored: the delete moved the
                // status and nothing else.
                assert_eq!(
                    body["name"].as_str().unwrap_or_default(),
                    "deleted_set-1",
                    "case {case:?}: a deleted record must still report the stored name, got \
                     {body:?}"
                );

                // Rule 3: a second delete is the family's absence refusal.
                let (status, body) = family.delete(&router, &detector_id, &set_id).await;
                family.assert_absent(&case, status, &body, &set_id);

                // The record settles on the terminal member of its status enum
                // and stays there, still reporting what the create stored — so a
                // later read agrees with the first and nothing walks a deleted
                // set back.
                let body = family
                    .read_until_status(&router, &detector_id, &set_id, settled, &case)
                    .await
                    .unwrap_or_else(|| {
                        panic!(
                            "case {case:?}: a deleted set must settle on {settled} while its \
                             record is held"
                        )
                    });
                assert_eq!(
                    body["name"].as_str().unwrap_or_default(),
                    "deleted_set-1",
                    "case {case:?}: a settled deletion still reports the stored name, got \
                     {body:?}"
                );
                // A later read either still reports that terminal status or, in a
                // family that lets the clock take the retained record away, is the
                // family's absence refusal. What it must never be is anything
                // else: nothing walks a deleted set back into another status.
                let (status, body) = family.get(&router, &detector_id, &set_id).await;
                if status == 200 {
                    assert_eq!(
                        body["status"].as_str().unwrap_or_default(),
                        settled,
                        "case {case:?}: {settled} is terminal, got {body:?}"
                    );
                } else {
                    family.assert_absent(&case, status, &body, &set_id);
                }
            } else {
                // The families whose delete REMOVES the record: the read of the id it
                // deleted is the family's absence refusal from the call right after the
                // delete, and so is a second delete.
                family.assert_absent(&case, status, &body, &set_id);
                let (status, body) = family.delete(&router, &detector_id, &set_id).await;
                family.assert_absent(&case, status, &body, &set_id);
                // And it stays that absence: nothing brings the record back.
                let (status, body) = family.get(&router, &detector_id, &set_id).await;
                family.assert_absent(&case, status, &body, &set_id);
            }

            // Rule 3: neither the refused read nor the refused delete moved the
            // detector's own `UpdatedAt`.
            let after_second_delete = detector_updated_at(&router, &detector_id, &case).await;
            assert_eq!(
                after_second_delete, after_first_delete,
                "case {case:?}: a refused second delete must not move the detector's updatedAt, \
                 expected {after_first_delete:?}, got {after_second_delete:?}"
            );

            // Rule 4: the collection stops naming it.
            let listed = family.list(&router, &detector_id).await;
            assert!(
                !listed.contains(&set_id),
                "case {case:?}: the listing must stop naming the deleted set, got {listed:?}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Rule 2: an id no create ever minted gets the same refusal as a deleted one.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn an_id_the_detector_never_held_is_refused_the_same_way() {
    for family in families() {
        let case = family.case.to_string();
        let router = new_router();
        let detector_id = enabled_detector(&router).await;
        // A live set of the same family, so the refusals below are about the id in
        // the request and not about an empty collection.
        let live = family
            .created(&router, &detector_id, "live_set-1", false)
            .await;

        // The rows differ along the FORM of the id: one this service could have
        // minted, one that is far too short to be one, and one with characters a
        // minted id never carries. The last is outside the alphabet an ENTITY-SET id
        // is constrained to, so those two families answer it with the constraint
        // violation their own suite pins rather than with an absence; the uploaded
        // lists answer their one absence sentence whatever the form.
        for (form, absent, well_formed) in [
            ("well-formed but never minted", ABSENT_SET_ID, true),
            ("too short to be an id", "abc", true),
            ("characters an id never carries", "not-a-set-id!", false),
        ] {
            let row = format!("{case}: {form}");
            let (status, body) = family.get(&router, &detector_id, absent).await;
            family.assert_refused(&row, status, &body, absent, well_formed);

            let (status, body) = family.delete(&router, &detector_id, absent).await;
            family.assert_refused(&row, status, &body, absent, well_formed);

            // The refusals touched nothing: the live set is still there.
            let (status, body) = family.get(&router, &detector_id, &live).await;
            assert_eq!(
                status, 200,
                "case {row:?}: the live set must be untouched, got {status} {body:?}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Rule 4: the name a deleted set held is free again.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_deleted_sets_name_can_be_created_again() {
    for family in families() {
        let case = family.case.to_string();
        let router = new_router();
        let detector_id = enabled_detector(&router).await;
        let name = "recreated_set-1";

        let first = family.created(&router, &detector_id, name, true).await;
        let (status, body) = family.delete(&router, &detector_id, &first).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the delete to answer 200, got {status} {body:?}"
        );

        // The slot the deleted set held is free, so the same name is accepted again —
        // and it is a DIFFERENT resource, with an id of its own.
        let second = family.created(&router, &detector_id, name, true).await;
        assert_ne!(
            second, first,
            "case {case:?}: a re-create must mint a new id, got {second:?} twice"
        );
        let listed = family.list(&router, &detector_id).await;
        assert!(
            listed.contains(&second) && !listed.contains(&first),
            "case {case:?}: the listing must name only the live set, got {listed:?}"
        );

        let (status, body) = family.get(&router, &detector_id, &second).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the re-created set must be readable, got {status} {body:?}"
        );
        assert_eq!(
            body["name"].as_str().unwrap_or_default(),
            name,
            "case {case:?}: the re-created set must report the name it was created with, got \
             {body:?}"
        );
    }
}
