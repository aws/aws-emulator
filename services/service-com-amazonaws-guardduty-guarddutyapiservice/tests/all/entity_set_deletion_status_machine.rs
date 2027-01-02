// SPDX-License-Identifier: CC0-1.0

//! The DELETION half of both entity-set families' status machine, and the error class
//! an id that resolves to no record earns, end to end over the wire:
//! `Delete{Threat,Trusted}EntitySet` read back through `Get{Threat,Trusted}EntitySet`.
//!
//! Every request goes through [`smithy_server_runtime::MultiServiceRouter::dispatch`]
//! (the harness lives in the `detector_lifecycle` suite), so routing, restJson1
//! (de)serialization and the handlers are exercised together.
//!
//! The rules under test, each asserted over a TABLE rather than over one call:
//!
//! 1. A delete takes the set AWAY when it is served, from every status the set can
//!    be in when the delete arrives (settled in use, settled unused, and the
//!    transitional status a create opens): from that instant the read of the id it
//!    deleted is the family's absence refusal, and nothing walks it back.
//! 2. An id that resolves to no record at all is refused as the MISSING RESOURCE it
//!    is — HTTP 404 with `ResourceNotFoundException` in the `x-amzn-errortype` header
//!    an SDK resolves the error shape from and in the body's `__type` and `type`, a
//!    modelled shape of this service (`smithy_query(shape="ResourceNotFoundException")`
//!    carries `httpError` 404) — and never as a rejection of the REQUEST, which is a
//!    different claim with its own class and status.
//!
//! The rows differ along what the rules generalise over: the family, the status the set
//! held when the delete arrived (settled in use, settled unused and the transitional one
//! a create opens), the `*EntitySetFormat` the create stored, the S3 URL form of the
//! `Location`, whether the caller activated the set, and — for rule 2 — the operation
//! carrying the id and the reason the id resolves to nothing.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::detector_lifecycle::{call, enabled_detector, error_code, error_shape, new_router, Router};
use crate::set_delete_terminality::assert_entity_set_read_after_delete;
use service_com_amazonaws_guardduty_guarddutyapiservice::scaffolded::{
    BAD_REQUEST_EXCEPTION, ENTITY_SET_NOT_FOUND_MESSAGE, INVALID_INPUT_EXCEPTION,
    RESOURCE_NOT_FOUND_EXCEPTION,
};
use service_com_amazonaws_guardduty_guarddutyapiservice::state::{
    ENTITY_SET_ACTIVE, ENTITY_SET_INACTIVE,
};

/// How long a poll may run before the emulator is considered to have left the deletion
/// unfinished. Generous on purpose: every loop below ends on the CONDITION it polls for,
/// and this is only the deadline past which a never-ending wait is reported rather than
/// hanging the suite.
const DEADLINE: Duration = Duration::from_secs(60);

/// The gap between two reads of a poll. Only the pause between attempts; no loop below
/// ever ends on it.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// One entity-set family: its collection segment under `/detector/{DetectorId}` and the
/// member its create reports the minted id in
/// (`smithy_query(operation="CreateThreatEntitySet,CreateTrustedEntitySet")`).
struct Family {
    case: &'static str,
    segment: &'static str,
    id_member: &'static str,
}

/// Both families: they share one deletion rule, so neither may drift from it.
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

/// One case: the create body and whether the create's own transition is waited out
/// before the delete arrives.
struct Row {
    case: &'static str,
    create: Value,
    settle_first: bool,
}

/// The rows differ along the status the delete arrives at, the format (members of
/// `ThreatEntitySetFormat`, which the trusted family models identically —
/// `smithy_query(shape="ThreatEntitySetFormat")`), the S3 URL form of the location and
/// whether the caller activated the set.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a set in use when the delete arrived",
            create: json!({
                "name": "status_machine-active",
                "format": "TXT",
                "location": "s3://guardduty-lists/machine/active.txt",
                "activate": true,
            }),
            settle_first: true,
        },
        Row {
            case: "a set stored unused",
            create: json!({
                "name": "status_machine-unused",
                "format": "FIRE_EYE",
                "location": "https://guardduty-lists.s3.us-west-2.amazonaws.com/machine/f.csv",
                "activate": false,
            }),
            settle_first: true,
        },
        Row {
            case: "a set still activating when the delete arrived",
            create: json!({
                "name": "s",
                "format": "ALIEN_VAULT",
                "location": "https://s3.amazonaws.com/guardduty-lists/machine/deep/a.csv",
                "activate": true,
            }),
            settle_first: false,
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

    /// Read `set_id` until it reports `want`, or until [`DEADLINE`] has passed — the
    /// CONDITION ends the wait, never a fixed pause.
    async fn read_until_status(
        &self,
        router: &Router,
        detector_id: &str,
        set_id: &str,
        want: &str,
        case: &str,
    ) -> Value {
        let deadline = Instant::now() + DEADLINE;
        loop {
            let body = self.read(router, detector_id, set_id, case).await;
            if body["status"].as_str() == Some(want) {
                return body;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: {set_id} never reached {want}, last read {body:?}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    /// The three operations that carry an entity-set id, so rule 2 is asserted on each.
    /// The update names only the set's `Name`, so a refusal cannot be mistaken for a
    /// rejection of what it would have written.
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

    /// Create a set and delete it — and answer that id: a value a create really minted,
    /// for which this detector now holds no record at all.
    ///
    /// A delete takes the set away when it is served, so one cycle is what puts an id
    /// a create really minted out of reach everywhere.
    async fn deleted_id(&self, router: &Router, detector_id: &str, case: &str) -> String {
        let id = self
            .create(
                router,
                detector_id,
                json!({
                    "name": "status_machine-deleted",
                    "format": "STIX",
                    "location": "s3://guardduty-lists/machine/deleted.stix",
                    "activate": false,
                }),
                case,
            )
            .await;
        let (status, body) = self.delete(router, detector_id, &id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the delete to answer 200, got {status} {body:?}"
        );
        id
    }
}

// ---------------------------------------------------------------------------
// Rule 1: the delete takes the set away, and its own read answers the absence.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_delete_takes_the_set_away_and_its_read_answers_the_absence() {
    for family in &FAMILIES {
        for row in rows() {
            let case = format!("{}: {}", family.case, row.case);
            let case = case.as_str();
            // One store per row: the trusted family holds one set at a time, so a row
            // cannot share a detector with the next.
            let router = new_router();
            let detector_id = enabled_detector(&router).await;
            let set_id = family
                .create(&router, &detector_id, row.create.clone(), case)
                .await;
            if row.settle_first {
                let want = if row.create["activate"] == json!(true) {
                    ENTITY_SET_ACTIVE
                } else {
                    ENTITY_SET_INACTIVE
                };
                family
                    .read_until_status(&router, &detector_id, &set_id, want, case)
                    .await;
            }

            let (status, body) = family.delete(&router, &detector_id, &set_id).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the delete to answer 200, got {status} {body:?}"
            );

            // The set is GONE from the instant the delete is served: the read straight
            // after it is the family's absence refusal, and every later read agrees
            // rather than walking the set back.
            for attempt in 1..=3 {
                let (status, body) = family.get(&router, &detector_id, &set_id).await;
                assert_entity_set_read_after_delete(
                    &format!("{case}: read {attempt} after the delete"),
                    status,
                    &body,
                );
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Rule 2: an id that resolves to no record is refused as a missing resource.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn an_unresolvable_entity_set_id_is_refused_as_a_missing_resource() {
    for family in &FAMILIES {
        let router = new_router();
        let detector_id = enabled_detector(&router).await;

        // The rows differ along WHY the id names no set this detector holds: a
        // well-formed value no create ever minted, and one a create really minted whose
        // delete has been served — one absence either way, on every operation.
        let deleted = family.deleted_id(&router, &detector_id, family.case).await;
        let rows: [(&str, String, bool); 2] = [
            (
                "an id no create minted",
                "0f1e2d3c4b5a69780f1e2d3c4b5a6978".to_string(),
                false,
            ),
            ("an id whose delete has been served", deleted, true),
        ];

        for (why, id, _) in &rows {
            for (op, method, path, body) in family.requests(&detector_id, id) {
                let case = format!("{} {op}: {why}", family.case);
                let case = case.as_str();
                let (status, got) = call(&router, method, &path, body).await;
                // The status and the shape GuardDuty reports a resource it does not
                // hold with, and the class the body names it by.
                assert_eq!(
                    status, 404,
                    "case {case:?}: expected the missing resource's 404, got {status} {got:?}"
                );
                let shape = error_shape(&got);
                assert_eq!(
                    shape, RESOURCE_NOT_FOUND_EXCEPTION,
                    "case {case:?}: expected {RESOURCE_NOT_FOUND_EXCEPTION} in x-amzn-errortype, \
                     got {shape:?} {got:?}"
                );
                assert_ne!(
                    shape, BAD_REQUEST_EXCEPTION,
                    "case {case:?}: a resource the service does not hold is no claim about the \
                     request, got {got:?}"
                );
                let class = error_code(&got);
                assert_eq!(
                    class, RESOURCE_NOT_FOUND_EXCEPTION,
                    "case {case:?}: expected the {RESOURCE_NOT_FOUND_EXCEPTION} class, got \
                     {class:?} {got:?}"
                );
                assert_ne!(
                    class, INVALID_INPUT_EXCEPTION,
                    "case {case:?}: an absence is not this service's input rejection, got {got:?}"
                );
                assert_eq!(
                    got["type"].as_str(),
                    Some(RESOURCE_NOT_FOUND_EXCEPTION),
                    "case {case:?}: expected the class in the body's type member, got {got:?}"
                );
                let message = got["message"].as_str().unwrap_or_default();
                assert_eq!(
                    message, ENTITY_SET_NOT_FOUND_MESSAGE,
                    "case {case:?}: expected {ENTITY_SET_NOT_FOUND_MESSAGE:?}, got {message:?}"
                );
                assert!(
                    !message.contains(id.as_str()),
                    "case {case:?}: the refusal must not echo the id {id:?}, got {message:?}"
                );
                assert!(
                    got.get("status").is_none(),
                    "case {case:?}: a refusal reports no entity set, got {got:?}"
                );
            }
        }
    }
}
