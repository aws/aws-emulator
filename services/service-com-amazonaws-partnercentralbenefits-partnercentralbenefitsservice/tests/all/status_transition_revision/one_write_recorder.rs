// SPDX-License-Identifier: CC0-1.0

//! The ONE recorder of a write to a stored benefit application, end to end over the wire.
//!
//! Every assertion goes through the real request path — the shared `Harness` of
//! `tests/all/benefit_application_lifecycle.rs` (`MultiServiceRouter::dispatch` with
//! `awsJson1_0` bodies, `POST /` and `X-Amz-Target:
//! PartnerCentralBenefitsService.<Operation>`) — and every effect is read back through
//! `GetBenefitApplication` (and, for the tag set, `ListTagsForResource`), so what this
//! suite pins is the emulator's HTTP behaviour on the persisted record.
//!
//! The rule under test: a change to a stored benefit application is recorded in ONE way,
//! so the record's `Revision` — its optimistic-concurrency token, which the model
//! documents as "the current revision number of the benefit application to ensure
//! optimistic concurrency control" — and its `UpdatedAt` move TOGETHER. Whichever
//! operation carried the write, and whatever part of the record it named, the two members
//! either both move (the call changed the application's own content) or neither does (the
//! call changed nothing, or changed only state the model binds on no application output),
//! and never one without the other: a call cannot date the record later while leaving the
//! revision a caller is holding acceptable, and cannot invalidate that revision without
//! saying the record was written.
//!
//! The rows differ along what the rule generalises over: which of this service's writing
//! operations carries the call (all nine of them — `UpdateBenefitApplication`,
//! `AmendBenefitApplication`, `SubmitBenefitApplication`, `RecallBenefitApplication`,
//! `CancelBenefitApplication`, `AssociateBenefitApplicationResource`,
//! `DisassociateBenefitApplicationResource`, `TagResource`, `UntagResource`), which part
//! of the record the call names (the application's own content, its status, its associated
//! resources, the tag set beside it), and whether the call actually changed anything.

use serde_json::{json, Value};

use crate::benefit_application_lifecycle::{instant, text, Harness, CATALOG};
use crate::resource_tagging::{tag_payload, tags_of};

/// The `Name` every application below is created with, so a request naming it is naming
/// the value the record already holds.
const SEED_NAME: &str = "one-recorder-subject";

/// The `CampaignName` the seeded details document carries, which an amendment can name
/// again.
const SEED_CAMPAIGN: &str = "spring";

/// A tag key the create stores, so the removal row has a key to remove.
const SEED_TAG_KEY: &str = "seeded";

/// Two AWS resource ARNs the modelled `ResourceArn` pattern admits
/// (`^arn:aws:([a-zA-Z0-9\-])+:([a-z]{2}(-gov)?-[a-z]+-\d{1})?:(\d{12})?:(.+)$`): one the
/// association rows store, one no row ever stores.
const STORED_RESOURCE: &str = "arn:aws:ec2:us-west-2:000000000000:instance/i-0123456789abcdef0";
const UNSTORED_RESOURCE: &str = "arn:aws:s3:::partner-proposals";

/// The application one row runs on, with every value a request of that row may name.
struct Subject {
    id: String,
    /// The ARN the create minted — what the tagging operations name the resource by.
    arn: String,
    /// The revision the record is CURRENTLY at, re-read before each call, so a request
    /// binding the concurrency token never names a stale one.
    revision: String,
    /// A `ClientToken` stem unique to the row, so no call is read as a retry of another.
    token: String,
}

/// One call a row makes: the operation, as the model names it, and a body built from the
/// application the row runs on.
struct Call {
    operation: &'static str,
    body: fn(&Subject) -> Value,
}

/// What the call under test changed — and therefore what the one recorder owes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Effect {
    /// The application's own content (its status included): the recorder runs, so both
    /// members move.
    Record,
    /// Nothing at all: there is no write to record, so neither member moves.
    Nothing,
    /// Only the tag set, which the model binds on no application output: the application's
    /// own record is unwritten, so neither member moves.
    TagsOnly,
}

/// One row: the calls that put the application into the state the row needs, the call
/// under test, and what that call changed.
struct Row {
    case: &'static str,
    prepare: Vec<Call>,
    measured: Call,
    effect: Effect,
}

// Every writing operation's call below, each built from the subject it is driven on: the
// ones that bind the optimistic-concurrency token name the revision the record is at, and
// each spells a `ClientToken` of its own so no call is read as a retry of another.

fn update_to_new_name() -> Call {
    Call {
        operation: "UpdateBenefitApplication",
        body: |subject: &Subject| {
            json!({
                "Catalog": CATALOG,
                "ClientToken": format!("{}-update-new", subject.token),
                "Identifier": subject.id,
                "Revision": subject.revision,
                "Name": "renamed-by-the-update",
            })
        },
    }
}

fn update_to_stored_name() -> Call {
    Call {
        operation: "UpdateBenefitApplication",
        body: |subject: &Subject| {
            json!({
                "Catalog": CATALOG,
                "ClientToken": format!("{}-update-same", subject.token),
                "Identifier": subject.id,
                "Revision": subject.revision,
                "Name": SEED_NAME,
            })
        },
    }
}

fn amend_to_stored_name() -> Call {
    Call {
        operation: "AmendBenefitApplication",
        body: |subject: &Subject| {
            json!({
                "Catalog": CATALOG,
                "ClientToken": format!("{}-amend-same", subject.token),
                "Identifier": subject.id,
                "Revision": subject.revision,
                "AmendmentReason": "the partner reviewed the application",
                "Amendments": [{ "FieldPath": "Name", "NewValue": SEED_NAME }],
            })
        },
    }
}

fn amend_to_new_campaign() -> Call {
    Call {
        operation: "AmendBenefitApplication",
        body: |subject: &Subject| {
            json!({
                "Catalog": CATALOG,
                "ClientToken": format!("{}-amend-new", subject.token),
                "Identifier": subject.id,
                "Revision": subject.revision,
                "AmendmentReason": "the partner corrected the campaign",
                "Amendments": [{
                    "FieldPath": "BenefitApplicationDetails.CampaignName",
                    "NewValue": "autumn",
                }],
            })
        },
    }
}

fn submit() -> Call {
    Call {
        operation: "SubmitBenefitApplication",
        // A submission models no `ClientToken` member at all.
        body: |subject: &Subject| json!({ "Catalog": CATALOG, "Identifier": subject.id }),
    }
}

fn recall() -> Call {
    Call {
        operation: "RecallBenefitApplication",
        body: |subject: &Subject| {
            json!({
                "Catalog": CATALOG,
                "ClientToken": format!("{}-recall", subject.token),
                "Identifier": subject.id,
                "Reason": "the partner is reworking the figures",
            })
        },
    }
}

fn cancel() -> Call {
    Call {
        operation: "CancelBenefitApplication",
        body: |subject: &Subject| {
            json!({
                "Catalog": CATALOG,
                "ClientToken": format!("{}-cancel", subject.token),
                "Identifier": subject.id,
                "Reason": "no longer needed",
            })
        },
    }
}

fn associate_stored_resource() -> Call {
    Call {
        operation: "AssociateBenefitApplicationResource",
        body: |subject: &Subject| {
            json!({
                "Catalog": CATALOG,
                "BenefitApplicationIdentifier": subject.id,
                "ResourceArn": STORED_RESOURCE,
            })
        },
    }
}

fn disassociate_stored_resource() -> Call {
    Call {
        operation: "DisassociateBenefitApplicationResource",
        body: |subject: &Subject| {
            json!({
                "Catalog": CATALOG,
                "BenefitApplicationIdentifier": subject.id,
                "ResourceArn": STORED_RESOURCE,
            })
        },
    }
}

fn disassociate_unstored_resource() -> Call {
    Call {
        operation: "DisassociateBenefitApplicationResource",
        body: |subject: &Subject| {
            json!({
                "Catalog": CATALOG,
                "BenefitApplicationIdentifier": subject.id,
                "ResourceArn": UNSTORED_RESOURCE,
            })
        },
    }
}

fn tag() -> Call {
    Call {
        operation: "TagResource",
        body: |subject: &Subject| {
            json!({
                "resourceArn": subject.arn,
                "tags": tag_payload(&[("team", "partner-ops")]),
            })
        },
    }
}

fn untag() -> Call {
    Call {
        operation: "UntagResource",
        body: |subject: &Subject| {
            json!({ "resourceArn": subject.arn, "tagKeys": [SEED_TAG_KEY] })
        },
    }
}

/// Every row of the table: one per writing operation, and one per kind of change each of
/// them can carry.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an update naming a new name",
            prepare: Vec::new(),
            measured: update_to_new_name(),
            effect: Effect::Record,
        },
        Row {
            case: "an update naming the name it already holds",
            prepare: Vec::new(),
            measured: update_to_stored_name(),
            effect: Effect::Nothing,
        },
        Row {
            case: "an amendment naming a new campaign",
            prepare: Vec::new(),
            measured: amend_to_new_campaign(),
            effect: Effect::Record,
        },
        Row {
            case: "an amendment naming the name it already holds",
            prepare: Vec::new(),
            measured: amend_to_stored_name(),
            effect: Effect::Nothing,
        },
        Row {
            case: "a submit",
            prepare: Vec::new(),
            measured: submit(),
            effect: Effect::Record,
        },
        Row {
            case: "a recall of a submitted application",
            prepare: vec![submit()],
            measured: recall(),
            effect: Effect::Record,
        },
        Row {
            case: "a cancel of a draft",
            prepare: Vec::new(),
            measured: cancel(),
            effect: Effect::Record,
        },
        Row {
            case: "a cancel of a submitted application",
            prepare: vec![submit()],
            measured: cancel(),
            effect: Effect::Record,
        },
        Row {
            case: "an association of a resource not stored yet",
            prepare: Vec::new(),
            measured: associate_stored_resource(),
            effect: Effect::Record,
        },
        Row {
            case: "an association of the resource already stored",
            prepare: vec![associate_stored_resource()],
            measured: associate_stored_resource(),
            effect: Effect::Nothing,
        },
        Row {
            case: "a removal of the stored resource",
            prepare: vec![associate_stored_resource()],
            measured: disassociate_stored_resource(),
            effect: Effect::Record,
        },
        Row {
            case: "a removal of a resource that was never stored",
            prepare: vec![associate_stored_resource()],
            measured: disassociate_unstored_resource(),
            effect: Effect::Nothing,
        },
        Row {
            case: "a tagging call",
            prepare: Vec::new(),
            measured: tag(),
            effect: Effect::TagsOnly,
        },
        Row {
            case: "a removal of a stored tag key",
            prepare: Vec::new(),
            measured: untag(),
            effect: Effect::TagsOnly,
        },
    ]
}

/// Create one draft application carrying everything a row may name, and return it as the
/// subject the row runs on.
async fn seed(harness: &Harness, case: &str, token: &str) -> Subject {
    let benefit_id = text(case, &harness.active_benefit().await, "Id");
    let created = harness
        .create(
            case,
            &json!({
                "Catalog": CATALOG,
                "ClientToken": format!("{token}-create"),
                "BenefitIdentifier": benefit_id,
                "Name": SEED_NAME,
                "Description": "the application the one-recorder rule is asserted on",
                // The two fields the first `ACTIVE` benefit of `CATALOG` declares in its
                // `BenefitRequestSchema`.
                "BenefitApplicationDetails": {
                    "CampaignName": SEED_CAMPAIGN,
                    "RequestedAmount": 2500,
                },
                "Tags": tag_payload(&[(SEED_TAG_KEY, "from-create")]),
            }),
        )
        .await;
    Subject {
        id: text(case, &created, "Id"),
        arn: text(case, &created, "Arn"),
        revision: text(case, &created, "Revision"),
        token: token.to_string(),
    }
}

/// A read application's `Revision` as the number it renders, so two tokens compare by
/// value and the step between them is observable.
fn revision_of(case: &str, body: &Value) -> u64 {
    let rendered = text(case, body, "Revision");
    rendered.parse().unwrap_or_else(|error| {
        panic!("case {case:?}: Revision {rendered:?} is not a number: {error}")
    })
}

/// Drive one call, re-reading the revision the record is at first, and assert it is served.
async fn drive(harness: &Harness, case: &str, call: &Call, subject: &mut Subject) {
    let read = harness.get(case, &subject.id).await;
    subject.revision = text(case, &read, "Revision");
    harness
        .ok(case, call.operation, &(call.body)(subject))
        .await;
}

/// Every write this service serves moves the application's `Revision` and its `UpdatedAt`
/// together: both when the call changed the application's own record, neither when it
/// changed nothing or changed only the tag set beside it — never one without the other.
#[tokio::test]
async fn every_write_moves_the_revision_and_updated_at_together() {
    let harness = Harness::new();

    for (row, spec) in rows().into_iter().enumerate() {
        let case = spec.case;
        let mut subject = seed(&harness, case, &format!("tok-{row}")).await;
        for step in &spec.prepare {
            drive(&harness, case, step, &mut subject).await;
        }

        let before = harness.get(case, &subject.id).await;
        let before_tags = tags_of(&harness, case, &subject.arn).await;
        let before_revision = revision_of(case, &before);
        let before_updated_at = instant(case, &before, "UpdatedAt");

        drive(&harness, case, &spec.measured, &mut subject).await;

        let after = harness.get(case, &subject.id).await;
        let after_tags = tags_of(&harness, case, &subject.arn).await;
        let after_revision = revision_of(case, &after);
        let after_updated_at = instant(case, &after, "UpdatedAt");

        // The rule itself, asserted on every row whatever it expected: one recorder, so
        // the two members move together.
        let moved_revision = after_revision != before_revision;
        let moved_updated_at = after_updated_at != before_updated_at;
        assert_eq!(
            moved_revision, moved_updated_at,
            "case {case:?} on {}: Revision and UpdatedAt must move together, got revision \
             {before_revision} -> {after_revision} and UpdatedAt {before_updated_at} -> \
             {after_updated_at}",
            spec.measured.operation
        );

        match spec.effect {
            Effect::Record => {
                assert_eq!(
                    after_revision,
                    before_revision + 1,
                    "case {case:?} on {}: a write that changed the record must advance the \
                     revision to {}, got {after_revision} in {after:?}",
                    spec.measured.operation,
                    before_revision + 1
                );
                assert!(
                    after_updated_at > before_updated_at,
                    "case {case:?} on {}: a write that changed the record must advance \
                     UpdatedAt past {before_updated_at}, got {after_updated_at}",
                    spec.measured.operation
                );
            }
            Effect::Nothing => {
                assert_eq!(
                    after, before,
                    "case {case:?} on {}: a call that changed nothing must leave the record \
                     exactly as it was, got {after:?}",
                    spec.measured.operation
                );
                assert_eq!(
                    after_tags, before_tags,
                    "case {case:?} on {}: a call that changed nothing must leave the tag set \
                     as it was, got {after_tags:?}",
                    spec.measured.operation
                );
            }
            Effect::TagsOnly => {
                assert_eq!(
                    after, before,
                    "case {case:?} on {}: a call that wrote only the tag set must leave the \
                     application's own record exactly as it was, got {after:?}",
                    spec.measured.operation
                );
                // The row is not vacuous: the call DID write, it just wrote state no
                // application output binds.
                assert_ne!(
                    after_tags, before_tags,
                    "case {case:?} on {}: the call must have changed the tag set, got \
                     {after_tags:?}",
                    spec.measured.operation
                );
            }
        }
    }
}
