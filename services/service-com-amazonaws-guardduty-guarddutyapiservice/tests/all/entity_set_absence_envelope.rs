// SPDX-License-Identifier: CC0-1.0

//! The WIRE ENVELOPE an entity-set id that resolves to no set the detector holds is
//! refused with, end to end over the wire, on both entity-set families and on every
//! operation that carries such an id: `Get`, `Update` and `Delete` of a
//! `ThreatEntitySet` and of a `TrustedEntitySet`.
//!
//! Every request goes through [`smithy_server_runtime::MultiServiceRouter::dispatch`]
//! (the harness lives in the `detector_lifecycle` suite), so routing, restJson1
//! (de)serialization and the handlers are exercised together.
//!
//! The rule under test, asserted over a TABLE rather than over one call: an entity-set
//! identifier that names no set the detector CURRENTLY holds is refused as the missing
//! resource it is — HTTP 404 carrying `ResourceNotFoundException` in the body's
//! `__type`, in its `type` member and in the `x-amzn-errortype` header a restJson1 SDK
//! resolves the error shape from (`smithy_query(shape="ResourceNotFoundException")`
//! gives that shape `httpError` 404 and the members `message`/`type`) — with the
//! family's one fixed sentence and no member of the entity set at all. It is the same
//! answer whatever put the id out of reach and whichever of the three operations
//! carries it, so a caller's not-found branch fires wherever it looks.
//!
//! The rows differ along everything the rule generalises over: the family, the
//! operation, why the id names no set the detector holds (a value no create minted, a
//! set whose delete has been served, the sibling family's id and an id another
//! endpoint's detector minted), and — for the deleted rows — the `*EntitySetFormat`,
//! the S3 URL form, the activation, the tags and the `Name` the create stored. A set
//! whose delete has been served is held no more and its record is gone with it, so its
//! read, its update and its delete all take that one refusal
//! ([`crate::set_delete_terminality::assert_entity_set_read_after_delete`]).
//!
//! `entity_set_id_refusal_classes.rs` owns the DIFFERENT claim an id outside the
//! alphabet the member is constrained to earns, and
//! `entity_set_absence_is_a_missing_resource.rs` that each refusal is a lookup over the
//! store; this suite owns the envelope itself.

use serde_json::{json, Value};

use crate::detector_lifecycle::{call, enabled_detector, error_code, error_shape, new_router, Router};
use crate::set_delete_terminality::assert_entity_set_read_after_delete;
use service_com_amazonaws_guardduty_guarddutyapiservice::scaffolded::{
    ENTITY_SET_NOT_FOUND_MESSAGE, INVALID_INPUT_EXCEPTION, RESOURCE_NOT_FOUND_EXCEPTION,
};

/// The status the missing-resource class carries, which is the shape's own `httpError`.
const ABSENCE_STATUS: u16 = 404;

/// A well-formed identifier (32 lowercase hexadecimal characters, the form every id
/// this service mints takes) that no create here ever minted.
const UNMINTED_ID: &str = "7c6b5a49382716057c6b5a4938271605";

/// The name the live set every row is checked against is created with.
const LIVE_NAME: &str = "envelope_probe-live";

/// One entity-set family: the collection segment under `/detector/{DetectorId}` and the
/// member its create reports the minted id in
/// (`smithy_query(operation="CreateThreatEntitySet,CreateTrustedEntitySet")`).
struct Family {
    case: &'static str,
    segment: &'static str,
    id_member: &'static str,
}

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

impl Family {
    fn collection(&self, detector_id: &str) -> String {
        format!("/detector/{detector_id}/{}", self.segment)
    }

    fn resource(&self, detector_id: &str, set_id: &str) -> String {
        format!("{}/{set_id}", self.collection(detector_id))
    }

    /// Create one set of this family, answering the id the create minted.
    async fn create(&self, router: &Router, detector_id: &str, body: Value, case: &str) -> String {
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

    /// Create a set of this family and delete it, answering the id a delete took away.
    async fn deleted(&self, router: &Router, detector_id: &str, body: Value, case: &str) -> String {
        let set_id = self.create(router, detector_id, body, case).await;
        // The set really is there first, so the refusals below are about the removal
        // and not about a create that never landed.
        let (status, got) = call(router, "GET", &self.resource(detector_id, &set_id), None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the created set must read back before its delete, got {status} {got:?}"
        );
        let (status, got) = call(
            router,
            "DELETE",
            &self.resource(detector_id, &set_id),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the delete to answer 200, got {status} {got:?}"
        );
        set_id
    }

    /// The three operations that carry an entity-set id. The update's body names only
    /// the `Name`, so a refusal cannot be mistaken for a rejection of what it would
    /// have written.
    fn requests(
        &self,
        detector_id: &str,
        set_id: &str,
    ) -> [(&'static str, &'static str, String, Option<Value>); 3] {
        let path = self.resource(detector_id, set_id);
        [
            ("read", "GET", path.clone(), None),
            (
                "update",
                "POST",
                path.clone(),
                Some(json!({"name": "must-not-land"})),
            ),
            ("delete", "DELETE", path, None),
        ]
    }
}

/// The create bodies the deleted rows are built from. The formats are members of
/// `ThreatEntitySetFormat` / `TrustedEntitySetFormat`, which the two families model
/// identically (`smithy_query(shape="ThreatEntitySetFormat,TrustedEntitySetFormat")`
/// lists TXT, STIX, OTX_CSV, ALIEN_VAULT, PROOF_POINT and FIRE_EYE), and `Name` is
/// `len 1..300` (`smithy_query(operation="CreateThreatEntitySet")`), so the rows span
/// both ends of it.
fn create_bodies() -> Vec<(&'static str, Value)> {
    vec![
        (
            "an activated STIX set from an s3:// URL",
            json!({
                "name": "e",
                "format": "STIX",
                "location": "s3://guardduty-lists/envelope/one.stix",
                "activate": true,
            }),
        ),
        (
            "an unused ALIEN_VAULT set from a virtual-hosted object URL, tagged",
            json!({
                "name": "envelope_probe-2",
                "format": "ALIEN_VAULT",
                "location": "https://guardduty-lists.s3.us-west-2.amazonaws.com/envelope/two.csv",
                "activate": false,
                "tags": {"team": "secops", "env": "test"},
                "expectedBucketOwner": "000000000000",
            }),
        ),
        (
            "an unused PROOF_POINT set with the longest name the model accepts",
            json!({
                "name": "p".repeat(300),
                "format": "PROOF_POINT",
                "location": "https://s3.eu-west-1.amazonaws.com/guardduty-lists/envelope/three.txt",
                "activate": false,
            }),
        ),
    ]
}

/// Assert `status`/`body` is the entity sets' absence refusal, member by member: the
/// status, the class in the body's `__type` and its `type` member, the shape in
/// `x-amzn-errortype`, the fixed sentence word for word, and nothing of the caller's
/// id or of an entity set in the body.
fn assert_absence_envelope(case: &str, status: u16, body: &Value, id: &str) {
    assert_eq!(
        status, ABSENCE_STATUS,
        "case {case:?}: expected HTTP {ABSENCE_STATUS}, got {status} {body:?}"
    );
    let class = error_code(body);
    assert_eq!(
        class, RESOURCE_NOT_FOUND_EXCEPTION,
        "case {case:?}: expected the {RESOURCE_NOT_FOUND_EXCEPTION} class, got {class:?} {body:?}"
    );
    assert_ne!(
        class, INVALID_INPUT_EXCEPTION,
        "case {case:?}: a resource the detector does not hold is no claim about the request, \
         got {body:?}"
    );
    assert_eq!(
        body["type"].as_str(),
        Some(RESOURCE_NOT_FOUND_EXCEPTION),
        "case {case:?}: expected the class in the body's type member, got {body:?}"
    );
    let shape = error_shape(body);
    assert_eq!(
        shape, RESOURCE_NOT_FOUND_EXCEPTION,
        "case {case:?}: expected {RESOURCE_NOT_FOUND_EXCEPTION} in x-amzn-errortype, got \
         {shape:?} {body:?}"
    );
    let message = body["message"].as_str().unwrap_or_default();
    assert_eq!(
        message, ENTITY_SET_NOT_FOUND_MESSAGE,
        "case {case:?}: expected {ENTITY_SET_NOT_FOUND_MESSAGE:?}, got {message:?}"
    );
    assert!(
        !message.contains(id),
        "case {case:?}: the refusal must not echo the id {id:?}, got {message:?}"
    );
    for member in ["name", "format", "location", "status", "createdAt", "updatedAt"] {
        assert!(
            body.get(member).is_none(),
            "case {case:?}: a refusal must report no entity set, got {member} in {body:?}"
        );
    }
}

#[tokio::test]
async fn an_entity_set_id_that_resolves_to_nothing_is_refused_as_a_missing_resource() {
    for (index, family) in FAMILIES.iter().enumerate() {
        let sibling = &FAMILIES[1 - index];
        let router = new_router();
        let detector_id = enabled_detector(&router).await;

        // Why each id names no set this detector holds. The deleted rows come
        // first: a delete frees the slot its set held at once — the trusted family
        // holds one set at a time — so the sets created afterwards are served. Their
        // `true` marks the id as one whose record is still kept to report the
        // deletion, which only its own read answers with.
        let mut rows: Vec<(String, String, bool)> = vec![(
            UNMINTED_ID.to_string(),
            "an id no create minted".to_string(),
            false,
        )];
        for (shape, body) in create_bodies() {
            let case = format!("{}: {shape}", family.case);
            let gone = family.deleted(&router, &detector_id, body, &case).await;
            rows.push((
                gone,
                format!("an id whose delete has been accepted: {shape}"),
                true,
            ));
        }

        // An id the sibling family really holds under this very detector, and one
        // another endpoint's detector minted: both are well-formed ids this service
        // minted, and neither names a set of THIS family on THIS detector.
        let theirs = sibling
            .create(
                &router,
                &detector_id,
                json!({
                    "name": "envelope_probe-sibling",
                    "format": "TXT",
                    "location": "s3://guardduty-lists/envelope/sibling.txt",
                    "activate": false,
                }),
                sibling.case,
            )
            .await;
        rows.push((theirs, "the sibling family's stored id".to_string(), false));

        let elsewhere = new_router();
        let other_detector = enabled_detector(&elsewhere).await;
        let far = family
            .create(
                &elsewhere,
                &other_detector,
                json!({
                    "name": "envelope_probe-elsewhere",
                    "format": "TXT",
                    "location": "s3://guardduty-lists/envelope/elsewhere.txt",
                    "activate": false,
                }),
                family.case,
            )
            .await;
        rows.push((
            far.clone(),
            "an id another endpoint's detector minted".to_string(),
            false,
        ));

        // A live set of this family on this detector, so every refusal below is shown
        // to be a lookup over the store rather than a constant.
        let live = family
            .create(
                &router,
                &detector_id,
                json!({
                    "name": LIVE_NAME,
                    "format": "TXT",
                    "location": "s3://guardduty-lists/envelope/live.txt",
                    "activate": false,
                }),
                family.case,
            )
            .await;

        for (id, why, kept) in &rows {
            for (op, method, path, body) in family.requests(&detector_id, id) {
                let case = format!("{} {op}: {why}", family.case);
                let (status, got) = call(&router, method, &path, body).await;
                if *kept && op == "read" {
                    // The record kept to report the deletion is what the family's own
                    // read answers with; every other call is the absence refusal,
                    // because the set is one the detector holds no more.
                    assert_entity_set_read_after_delete(&case, status, &got);
                    continue;
                }
                assert_absence_envelope(&case, status, &got, id);
            }
        }

        // The live set still reads back with what its create stored, and the id another
        // endpoint minted still answers where it was minted.
        let (status, got) = call(&router, "GET", &family.resource(&detector_id, &live), None).await;
        assert_eq!(
            status, 200,
            "case {:?}: the live set must be untouched by the refusals, got {status} {got:?}",
            family.case
        );
        assert_eq!(
            got["name"].as_str(),
            Some(LIVE_NAME),
            "case {:?}: expected the live set's stored name, got {got:?}",
            family.case
        );
        let (status, got) = call(
            &elsewhere,
            "GET",
            &family.resource(&other_detector, &far),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: the other endpoint's set must still read back there, got {status} {got:?}",
            family.case
        );
    }
}
