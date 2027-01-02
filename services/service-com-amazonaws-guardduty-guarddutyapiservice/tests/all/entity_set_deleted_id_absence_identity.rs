// SPDX-License-Identifier: CC0-1.0

//! The read of an entity-set id whose delete has been ACCEPTED, on both entity-set
//! families (`GetThreatEntitySet` / `GetTrustedEntitySet`), end to end over the wire.
//!
//! Every request goes through [`smithy_server_runtime::MultiServiceRouter::dispatch`]
//! (the harness lives in the `detector_lifecycle` suite, the two families' wire harness
//! in `entity_set_delete_window.rs`), so routing, restJson1 (de)serialization and the
//! handlers are exercised together.
//!
//! The rule under test, asserted over a TABLE rather than over one call: once a delete
//! of an entity-set id has been accepted, that id resolves to NOTHING, so its read
//! answers the very same absence any other id the detector holds no record for answers
//! with — the identical refusal, not merely one of the same class, and carrying nothing
//! the create stored. A read that could be told apart from another absence (a success
//! body, a status, a different sentence) would let a deletion waiter mistake a deleted
//! set for a live one.
//!
//! What the sibling suites own: `entity_set_read_after_delete.rs` the first read a
//! deletion waiter makes, `entity_set_delete_window.rs` that no later read walks the
//! set back into a status, `set_delete_terminality.rs` how the four detector-scoped set
//! families each report what a delete leaves behind, and `entity_set_absence_envelope.rs`
//! the envelope itself. What this suite adds is the IDENTITY: the answer on a deleted id
//! compared field for field against the answer on an id no create ever minted, while the
//! read stays a lookup — a replacement set created into the freed slot reads back with
//! what its own create stored, and the deleted id is still that same absence afterwards.
//!
//! The rows differ along what the rule generalises over: the family, the status the set
//! held when the delete arrived (settled in use, settled unused, and the transitional
//! status a create opens), the `*EntitySetFormat` the create stored, the S3 URL form of
//! the `Location`, whether the caller activated the set, whether it carried an
//! `ExpectedBucketOwner`, the number of tags and the size of the `Name` (both ends of the
//! modelled `len 1..300`).

use serde_json::{json, Value};

use crate::detector_lifecycle::{call, enabled_detector, new_router};
use crate::entity_set_delete_window::FAMILIES;
use crate::set_delete_terminality::{assert_entity_set_read_after_delete, ABSENT_SET_ID};
use service_com_amazonaws_guardduty_guarddutyapiservice::state::{
    ENTITY_SET_ACTIVE, ENTITY_SET_INACTIVE,
};

/// Every member a successful entity-set read reports, so a refusal can be shown to carry
/// none of them: the output members of `GetThreatEntitySet`, which `GetTrustedEntitySet`
/// models identically
/// (`smithy_query(operation="GetThreatEntitySet,GetTrustedEntitySet")`).
const RECORD_MEMBERS: &[&str] = &[
    "name",
    "format",
    "location",
    "status",
    "tags",
    "createdAt",
    "updatedAt",
    "expectedBucketOwner",
    "errorDetails",
];

/// The name the replacement set carries, so a read of it is recognisable.
const REPLACEMENT_NAME: &str = "absence_identity-replacement";

/// One case: the create body and whether the create's own transition is waited out
/// before the delete arrives.
struct Row {
    case: &'static str,
    create: Value,
    settle_first: bool,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a set in use, deleted once its create settled",
            create: json!({
                "name": "absence_identity-1",
                "format": "TXT",
                "location": "s3://guardduty-lists/identity/list.txt",
                "activate": true,
                "tags": {"team": "secops"},
            }),
            settle_first: true,
        },
        Row {
            case: "a set stored unused, with a bucket owner, two tags and the longest name",
            create: json!({
                "name": "i".repeat(300),
                "format": "PROOF_POINT",
                "location": "https://guardduty-lists.s3.us-west-2.amazonaws.com/identity/p.txt",
                "activate": false,
                "expectedBucketOwner": "123456789012",
                "tags": {"team": "secops", "env": "test"},
            }),
            settle_first: true,
        },
        Row {
            case: "a set deleted mid-activation, named by a single character",
            create: json!({
                "name": "i",
                "format": "ALIEN_VAULT",
                "location": "https://s3.amazonaws.com/guardduty-lists/identity/deep/a.csv",
                "activate": true,
            }),
            settle_first: false,
        },
    ]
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

// ---------------------------------------------------------------------------
// The rule: a deleted id's read is the SAME absence any other unheld id earns.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_deleted_entity_set_id_reads_as_the_same_absence_as_an_id_no_create_minted() {
    for family in FAMILIES.iter() {
        for row in rows() {
            let case = format!("{}: {}", family.case, row.case);
            let case = case.as_str();
            // One store per row, so what a read reports is this row's work.
            let router = new_router();
            let detector_id = enabled_detector(&router).await;

            let set_id = family
                .create(&router, &detector_id, row.create.clone(), case)
                .await;
            if row.settle_first {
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

            let (status, body) = call(
                &router,
                "DELETE",
                &family.resource(&detector_id, &set_id),
                None,
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the delete to answer 200, got {status} {body:?}"
            );

            // The refusal the read of the deleted id answers with, and the refusal the
            // read of a well-formed id no create ever minted answers with, under the
            // same detector.
            let (deleted_status, deleted) = family.get(&router, &detector_id, &set_id).await;
            assert_entity_set_read_after_delete(
                &format!("{case}: the read of the deleted id"),
                deleted_status,
                &deleted,
            );
            let (absent_status, absent) = family.get(&router, &detector_id, ABSENT_SET_ID).await;
            assert_entity_set_read_after_delete(
                &format!("{case}: the read of an id no create minted"),
                absent_status,
                &absent,
            );

            // The rule: the two are ONE answer — same status, and the same body field
            // for field (the error class in `__type`, the exception's own `type`
            // member, the sentence, and the shape `x-amzn-errortype` names, which the
            // harness folds into the body as `__errorType`).
            assert_eq!(
                deleted_status, absent_status,
                "case {case:?}: expected the deleted id to answer the status an id no create \
                 minted answers ({absent_status}), got {deleted_status} {deleted:?}"
            );
            assert_eq!(
                deleted, absent,
                "case {case:?}: expected the deleted id's refusal to be the one an id no create \
                 minted earns ({absent:?}), got {deleted:?}"
            );

            // Nothing the create stored survives the removal: the refusal reports no
            // member of the read's output at all, a status least of all.
            for member in RECORD_MEMBERS {
                assert!(
                    deleted.get(*member).is_none(),
                    "case {case:?}: expected the refusal to report no {member}, got {deleted:?}"
                );
            }

            // The read stays a LOOKUP rather than a constant refusal: the slot the
            // delete freed takes a replacement, which reads back with what its own
            // create stored — while the deleted id is still the same absence.
            let replacement = family
                .create(
                    &router,
                    &detector_id,
                    json!({
                        "name": REPLACEMENT_NAME,
                        "format": "STIX",
                        "location": "s3://guardduty-lists/identity/replacement.stix",
                        "activate": false,
                    }),
                    case,
                )
                .await;
            assert_ne!(
                replacement, set_id,
                "case {case:?}: expected the replacement create to mint an id of its own, got the \
                 deleted id {set_id} back"
            );
            let read = family
                .read(&router, &detector_id, &replacement, case)
                .await;
            assert_eq!(
                read["name"].as_str().unwrap_or_default(),
                REPLACEMENT_NAME,
                "case {case:?}: expected the replacement to report the name it was created with, \
                 got {read:?}"
            );
            let (status, after) = family.get(&router, &detector_id, &set_id).await;
            assert_entity_set_read_after_delete(
                &format!("{case}: the deleted id after the replacement create"),
                status,
                &after,
            );
            assert_eq!(
                after, absent,
                "case {case:?}: expected the deleted id to stay the absence an id no create minted \
                 earns ({absent:?}), got {after:?}"
            );
        }
    }
}
