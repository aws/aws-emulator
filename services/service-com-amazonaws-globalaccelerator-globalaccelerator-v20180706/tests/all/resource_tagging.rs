// SPDX-License-Identifier: CC0-1.0

//! TAGGING a resource of this service, and what a caller-supplied ARN has to be for the call to
//! be about a resource at all, driven over the wire.
//!
//! The rules under test:
//!
//! * **a tag write upserts the supplied tags BY KEY into the tag set the store holds on the
//!   resource its ARN names, and a tag removal takes the keys it names out of that same set, so
//!   the tag read then answers the union of the set the create was given and every write since,
//!   less every removal** — whichever of this service's resource kinds the ARN names; and
//! * **an ARN whose syntax names no resource of this service is a malformed argument, refused
//!   with the modelled `InvalidArgumentException` in the wording of the argument it was supplied
//!   as, while the not-found error family is reserved for a well-formed ARN whose resource the
//!   store does not hold**; and
//! * **a cross-account attachment grants OTHER accounts access to the owner's resources, so a
//!   declaration listing a principal from the attachment owner's own account is refused and
//!   nothing is persisted.**
//!
//! The rows differ along what each rule generalises over: the resource kind the ARN names, the
//! shape of the tag set written (a fresh key, a key the resource already carries, several at
//! once), the way an ARN fails to name a resource (field count, namespace, account field,
//! resource path, id form), and the form a principal takes (an account id, an accelerator ARN).
//!
//! Every call goes through the real router, so routing, deserialization, constraint validation,
//! the handler and the response envelope are all exercised.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::accelerator_lifecycle::{call, emulator, error_code, ok};
use super::input_refusals::error_message;

/// A well-formed accelerator ARN of this service that no create here ever minted: the form
/// `CreateAccelerator` answers, over a UUID of its own.
const UNMINTED_ACCELERATOR: &str = "arn:aws:globalaccelerator::000000000000:accelerator/\
                                    33333333-3333-4333-8333-333333333333";

/// A well-formed cross-account attachment ARN of this service that no create here ever minted.
const UNMINTED_ATTACHMENT: &str = "arn:aws:globalaccelerator::000000000000:attachment/\
                                   44444444-4444-4444-8444-444444444444";

/// The `Tags` list an operation answered, as the wire carries it (an empty list where it
/// answered none).
fn tags_of(answered: &Value) -> Value {
    answered.get("Tags").cloned().unwrap_or(json!([]))
}

/// Read one resource's tag set back through `ListTagsForResource`.
async fn listed_tags(router: &MultiServiceRouter, arn: &str) -> Value {
    tags_of(&ok(router, "ListTagsForResource", json!({ "ResourceArn": arn })).await)
}

/// One resource of each kind this service holds, each ARN read out of its own create's answer.
struct Resources {
    accelerator: String,
    custom_routing_accelerator: String,
    listener: String,
    endpoint_group: String,
    attachment: String,
}

/// Create one resource of every kind, so one tag rule can be asserted across all of them.
async fn resources(router: &MultiServiceRouter) -> Resources {
    let accelerator = ok(
        router,
        "CreateAccelerator",
        json!({
            "Name": "tagging-standard",
            "IdempotencyToken": "tagging-standard",
            "Tags": [{ "Key": "suite", "Value": "created" }],
        }),
    )
    .await["Accelerator"]["AcceleratorArn"]
        .as_str()
        .expect("the create answers an AcceleratorArn")
        .to_string();
    let custom_routing_accelerator = ok(
        router,
        "CreateCustomRoutingAccelerator",
        json!({
            "Name": "tagging-custom-routing",
            "IdempotencyToken": "tagging-custom-routing",
            "Tags": [{ "Key": "suite", "Value": "created" }],
        }),
    )
    .await["Accelerator"]["AcceleratorArn"]
        .as_str()
        .expect("the create answers an AcceleratorArn")
        .to_string();
    let listener = ok(
        router,
        "CreateListener",
        json!({
            "AcceleratorArn": accelerator,
            "PortRanges": [{ "FromPort": 80, "ToPort": 81 }],
            "Protocol": "TCP",
            "IdempotencyToken": "tagging-listener",
        }),
    )
    .await["Listener"]["ListenerArn"]
        .as_str()
        .expect("the create answers a ListenerArn")
        .to_string();
    let endpoint_group = ok(
        router,
        "CreateEndpointGroup",
        json!({
            "ListenerArn": listener,
            "EndpointGroupRegion": "eu-west-1",
            "IdempotencyToken": "tagging-endpoint-group",
        }),
    )
    .await["EndpointGroup"]["EndpointGroupArn"]
        .as_str()
        .expect("the create answers an EndpointGroupArn")
        .to_string();
    let attachment = ok(
        router,
        "CreateCrossAccountAttachment",
        json!({
            "Name": "tagging-attachment",
            "IdempotencyToken": "tagging-attachment",
            "Tags": [{ "Key": "suite", "Value": "created" }],
        }),
    )
    .await["CrossAccountAttachment"]["AttachmentArn"]
        .as_str()
        .expect("the create answers an AttachmentArn")
        .to_string();

    Resources {
        accelerator,
        custom_routing_accelerator,
        listener,
        endpoint_group,
        attachment,
    }
}

/// RULE: a tag write upserts BY KEY into the tag set the store holds on the resource its ARN
/// names, and the tag read then answers that same set — the union of what the create was given
/// and what every write since has added.
#[tokio::test]
async fn a_tag_write_is_what_the_tag_read_answers() {
    let router = emulator();
    let made = resources(&router).await;

    // (case, the ARN written to, the tags written, the set the read then answers)
    let rows: [(&str, String, Value, Value); 5] = [
        (
            "an accelerator created with one tag, two fresh keys added",
            made.accelerator.clone(),
            json!([{ "Key": "owner", "Value": "probe" }, { "Key": "phase", "Value": "task" }]),
            json!([
                { "Key": "suite", "Value": "created" },
                { "Key": "owner", "Value": "probe" },
                { "Key": "phase", "Value": "task" },
            ]),
        ),
        (
            "a custom routing accelerator, a key it already carries rewritten in place",
            made.custom_routing_accelerator.clone(),
            json!([{ "Key": "suite", "Value": "rewritten" }]),
            json!([{ "Key": "suite", "Value": "rewritten" }]),
        ),
        (
            "a listener, whose create offers no tags at all",
            made.listener.clone(),
            json!([{ "Key": "owner", "Value": "listener" }]),
            json!([{ "Key": "owner", "Value": "listener" }]),
        ),
        (
            "an endpoint group, two keys at once",
            made.endpoint_group.clone(),
            json!([{ "Key": "owner", "Value": "group" }, { "Key": "phase", "Value": "task" }]),
            json!([{ "Key": "owner", "Value": "group" }, { "Key": "phase", "Value": "task" }]),
        ),
        (
            "an attachment, a held key rewritten beside a fresh one",
            made.attachment.clone(),
            json!([{ "Key": "suite", "Value": "rewritten" }, { "Key": "phase", "Value": "task" }]),
            json!([
                { "Key": "suite", "Value": "rewritten" },
                { "Key": "phase", "Value": "task" },
            ]),
        ),
    ];

    for (case, arn, written, expected) in rows {
        let (status, parsed) = call(
            &router,
            "TagResource",
            json!({ "ResourceArn": arn, "Tags": written }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the tag write to succeed, got {status} with {parsed}"
        );

        let answered = listed_tags(&router, &arn).await;
        assert_eq!(
            answered, expected,
            "case {case:?}: expected {expected}, got {answered}"
        );
    }

    // ...and a SECOND write accumulates onto the first rather than replacing it: the set a read
    // answers is the union of every write.
    ok(
        &router,
        "TagResource",
        json!({
            "ResourceArn": made.accelerator,
            "Tags": [{ "Key": "phase", "Value": "verify" }, { "Key": "wave", "Value": "two" }],
        }),
    )
    .await;
    assert_eq!(
        listed_tags(&router, &made.accelerator).await,
        json!([
            { "Key": "suite", "Value": "created" },
            { "Key": "owner", "Value": "probe" },
            { "Key": "phase", "Value": "verify" },
            { "Key": "wave", "Value": "two" },
        ]),
        "case \"a second write\": expected the union of both writes over the created set"
    );
}

/// RULE: a tag removal takes the keys it names out of that same stored set, so the tag read then
/// answers what is left — and a key the resource does not carry removes nothing.
#[tokio::test]
async fn a_tag_removal_is_what_the_tag_read_answers() {
    let router = emulator();
    let made = resources(&router).await;

    // (case, the ARN, the keys removed, the set the read then answers) — the accelerator and the
    // attachment start from the tag their creates were given plus the two written here.
    for arn in [&made.accelerator, &made.attachment] {
        ok(
            &router,
            "TagResource",
            json!({
                "ResourceArn": arn,
                "Tags": [{ "Key": "owner", "Value": "probe" }, { "Key": "phase", "Value": "task" }],
            }),
        )
        .await;
    }

    let rows: [(&str, String, Value, Value); 4] = [
        (
            "one key of three",
            made.accelerator.clone(),
            json!(["owner"]),
            json!([
                { "Key": "suite", "Value": "created" },
                { "Key": "phase", "Value": "task" },
            ]),
        ),
        (
            "a key the resource does not carry",
            made.accelerator.clone(),
            json!(["absent"]),
            json!([
                { "Key": "suite", "Value": "created" },
                { "Key": "phase", "Value": "task" },
            ]),
        ),
        (
            "several keys at once",
            made.attachment.clone(),
            json!(["suite", "phase"]),
            json!([{ "Key": "owner", "Value": "probe" }]),
        ),
        (
            "no key at all",
            made.attachment.clone(),
            json!([]),
            json!([{ "Key": "owner", "Value": "probe" }]),
        ),
    ];

    for (case, arn, removed, expected) in rows {
        let (status, parsed) = call(
            &router,
            "UntagResource",
            json!({ "ResourceArn": arn, "TagKeys": removed }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the tag removal to succeed, got {status} with {parsed}"
        );

        let answered = listed_tags(&router, &arn).await;
        assert_eq!(
            answered, expected,
            "case {case:?}: expected {expected}, got {answered}"
        );
    }

    // ...and a removal from a resource the store does not hold SUCCEEDS: "the operation succeeds
    // even if you attempt to remove tags from an accelerator that was already removed".
    let (status, parsed) = call(
        &router,
        "UntagResource",
        json!({ "ResourceArn": UNMINTED_ACCELERATOR, "TagKeys": ["owner"] }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"a resource already removed\": expected the removal to succeed, \
         got {status} with {parsed}"
    );
}

/// RULE: an ARN whose syntax names no resource of this service is a MALFORMED ARGUMENT — every
/// tag call answers HTTP 400 `InvalidArgumentException` naming the ARN it could not identify —
/// and nothing of the store is read or written for it.
#[tokio::test]
async fn a_tag_call_on_an_arn_that_names_no_resource_is_a_malformed_argument() {
    let router = emulator();
    let made = resources(&router).await;

    // (case, the ARN supplied) — each fails to name a resource of this service in a different
    // way: field count, namespace, account field, resource path, nothing ARN-like at all.
    let rows: [(&str, String); 7] = [
        (
            "too few fields to be an ARN",
            "arn:aws:globalaccelerator::not-an-arn".to_string(),
        ),
        ("no ARN prefix at all", "not-an-arn".to_string()),
        (
            "another service's namespace",
            UNMINTED_ACCELERATOR.replace("globalaccelerator", "elasticloadbalancing"),
        ),
        (
            "an account field that is not an account id",
            UNMINTED_ACCELERATOR.replace("000000000000", "my-account"),
        ),
        (
            "a resource path of no kind this service mints",
            UNMINTED_ACCELERATOR.replace(":accelerator/", ":widget/"),
        ),
        (
            "a kind segment with no id after it",
            "arn:aws:globalaccelerator::000000000000:attachment/".to_string(),
        ),
        (
            "a resource path one segment deeper than any kind",
            format!("{UNMINTED_ACCELERATOR}/listener/0a0a0a0a/subnet/1"),
        ),
    ];

    for (case, arn) in rows {
        let expected = format!("Unable to identify resource: {arn}");
        for (operation, request) in [
            ("ListTagsForResource", json!({ "ResourceArn": arn })),
            (
                "TagResource",
                json!({ "ResourceArn": arn, "Tags": [{ "Key": "k", "Value": "v" }] }),
            ),
            (
                "UntagResource",
                json!({ "ResourceArn": arn, "TagKeys": ["k"] }),
            ),
        ] {
            let (status, parsed) = call(&router, operation, request).await;
            assert_eq!(
                (status, error_code(&parsed).as_str()),
                (400, "InvalidArgumentException"),
                "case {case:?}/{operation}: expected HTTP 400 InvalidArgumentException, \
                 got {status} with {parsed}"
            );
            assert_eq!(
                error_message(&parsed),
                expected,
                "case {case:?}/{operation}: expected {expected:?}, got {parsed}"
            );
        }
    }

    // ...and the resources that DO exist kept the tag sets their creates were given: none of the
    // refusals above wrote anything.
    assert_eq!(
        listed_tags(&router, &made.accelerator).await,
        json!([{ "Key": "suite", "Value": "created" }]),
        "expected the refusals to leave the accelerator's tag set as its create gave it"
    );
}

/// RULE: the not-found family is reserved for a WELL-FORMED ARN whose resource the store does
/// not hold — the tag read answers the not-found error of the kind that ARN names, in that
/// kind's own wording, rather than a malformed-argument refusal.
#[tokio::test]
async fn a_well_formed_arn_of_a_missing_resource_is_the_not_found_error_of_its_kind() {
    let router = emulator();

    // (case, the ARN supplied, the error class it answers, its message)
    let rows: [(&str, String, &str, String); 4] = [
        (
            "an accelerator ARN that was never minted",
            UNMINTED_ACCELERATOR.to_string(),
            "AcceleratorNotFoundException",
            format!("Accelerator {UNMINTED_ACCELERATOR} not found."),
        ),
        (
            "a listener ARN under an accelerator that was never minted",
            format!("{UNMINTED_ACCELERATOR}/listener/0a0a0a0a"),
            "ListenerNotFoundException",
            format!("Listener {UNMINTED_ACCELERATOR}/listener/0a0a0a0a not found."),
        ),
        (
            "an endpoint group ARN under that listener",
            format!("{UNMINTED_ACCELERATOR}/listener/0a0a0a0a/endpoint-group/0b0b0b0b0b0b"),
            "EndpointGroupNotFoundException",
            format!(
                "EndpointGroup {UNMINTED_ACCELERATOR}/listener/0a0a0a0a/\
                 endpoint-group/0b0b0b0b0b0b does not exist."
            ),
        ),
        (
            "an attachment ARN that was never minted",
            UNMINTED_ATTACHMENT.to_string(),
            "AttachmentNotFoundException",
            format!("Attachment {UNMINTED_ATTACHMENT} not found"),
        ),
    ];

    for (case, arn, expected_code, expected_message) in rows {
        let (status, parsed) = call(
            &router,
            "ListTagsForResource",
            json!({ "ResourceArn": arn }),
        )
        .await;
        assert_eq!(
            (status, error_code(&parsed).as_str()),
            (400, expected_code),
            "case {case:?}: expected HTTP 400 {expected_code}, got {status} with {parsed}"
        );
        assert_eq!(
            error_message(&parsed),
            expected_message,
            "case {case:?}: expected {expected_message:?}, got {parsed}"
        );
    }
}

/// RULE: a tag WRITE to a well-formed ARN whose resource the store does not hold is the modelled
/// `AcceleratorNotFoundException`, worded with the ARN the request carried ALONE — whichever of
/// this service's kinds that ARN names.
#[tokio::test]
async fn a_tag_write_to_a_missing_resource_names_it_by_its_arn() {
    let router = emulator();

    // (case, the ARN written to) — one of every kind the store holds a tag set for, each
    // well-formed and none of them minted here.
    let rows: [(&str, String); 4] = [
        (
            "an accelerator ARN that was never minted",
            UNMINTED_ACCELERATOR.to_string(),
        ),
        (
            "a listener ARN under it",
            format!("{UNMINTED_ACCELERATOR}/listener/0a0a0a0a"),
        ),
        (
            "an endpoint group ARN under that listener",
            format!("{UNMINTED_ACCELERATOR}/listener/0a0a0a0a/endpoint-group/0b0b0b0b0b0b"),
        ),
        (
            "an attachment ARN that was never minted",
            UNMINTED_ATTACHMENT.to_string(),
        ),
    ];

    for (case, arn) in rows {
        let (status, parsed) = call(
            &router,
            "TagResource",
            json!({ "ResourceArn": arn, "Tags": [{ "Key": "owner", "Value": "probe" }] }),
        )
        .await;
        assert_eq!(
            (status, error_code(&parsed).as_str()),
            (400, "AcceleratorNotFoundException"),
            "case {case:?}: expected HTTP 400 AcceleratorNotFoundException, \
             got {status} with {parsed}"
        );
        assert_eq!(
            error_message(&parsed),
            arn,
            "case {case:?}: expected the ARN alone as the message, got {parsed}"
        );
    }
}

/// RULE: a call that addresses ONE attachment validates its `AttachmentArn` before looking it up
/// — an ARN that does not validate as an attachment's is HTTP 400 `InvalidArgumentException`
/// naming it, while a valid ARN the store does not hold is the modelled not-found error.
#[tokio::test]
async fn an_attachment_call_tells_an_invalid_arn_from_a_missing_attachment() {
    let router = emulator();
    let minted = ok(
        &router,
        "CreateCrossAccountAttachment",
        json!({ "Name": "arn-validation", "IdempotencyToken": "arn-validation" }),
    )
    .await["CrossAccountAttachment"]["AttachmentArn"]
        .as_str()
        .expect("the create answers an AttachmentArn")
        .to_string();

    // (case, the ARN supplied, the error class, its message)
    let rows: [(&str, String, &str, String); 6] = [
        (
            "an attachment path over an id that is not one this service mints",
            "arn:aws:globalaccelerator::000000000000:attachment/probe-ga-missing-99cc1128"
                .to_string(),
            "InvalidArgumentException",
            "Invalid Attachment Arn arn:aws:globalaccelerator::000000000000:attachment/\
             probe-ga-missing-99cc1128"
                .to_string(),
        ),
        (
            "an id one hexadecimal digit short of a UUID",
            "arn:aws:globalaccelerator::000000000000:attachment/\
             4444444-4444-4444-8444-444444444444"
                .to_string(),
            "InvalidArgumentException",
            "Invalid Attachment Arn arn:aws:globalaccelerator::000000000000:attachment/\
             4444444-4444-4444-8444-444444444444"
                .to_string(),
        ),
        (
            "an accelerator's ARN, which names another kind",
            UNMINTED_ACCELERATOR.to_string(),
            "InvalidArgumentException",
            format!("Invalid Attachment Arn {UNMINTED_ACCELERATOR}"),
        ),
        (
            "nothing ARN-like at all",
            "not-an-arn".to_string(),
            "InvalidArgumentException",
            "Invalid Attachment Arn not-an-arn".to_string(),
        ),
        (
            "an attachment ARN in the form this service mints, for no attachment held",
            UNMINTED_ATTACHMENT.to_string(),
            "AttachmentNotFoundException",
            format!("Attachment {UNMINTED_ATTACHMENT} not found"),
        ),
        (
            "an attachment ARN this service minted, since deleted",
            minted.clone(),
            "AttachmentNotFoundException",
            format!("Attachment {minted} not found"),
        ),
    ];

    // The attachment this service minted IS served while it is held — the validation refuses no
    // ARN the service itself hands out.
    let read = ok(
        &router,
        "DescribeCrossAccountAttachment",
        json!({ "AttachmentArn": minted }),
    )
    .await;
    assert_eq!(
        read["CrossAccountAttachment"]["AttachmentArn"],
        json!(minted),
        "expected the minted ARN to be served, got {read}"
    );
    ok(
        &router,
        "DeleteCrossAccountAttachment",
        json!({ "AttachmentArn": minted }),
    )
    .await;

    for (case, arn, expected_code, expected_message) in rows {
        for operation in [
            "DescribeCrossAccountAttachment",
            "DeleteCrossAccountAttachment",
        ] {
            let (status, parsed) =
                call(&router, operation, json!({ "AttachmentArn": arn })).await;
            assert_eq!(
                (status, error_code(&parsed).as_str()),
                (400, expected_code),
                "case {case:?}/{operation}: expected HTTP 400 {expected_code}, \
                 got {status} with {parsed}"
            );
            assert_eq!(
                error_message(&parsed),
                expected_message,
                "case {case:?}/{operation}: expected {expected_message:?}, got {parsed}"
            );
        }
    }
}

/// RULE: a cross-account attachment grants OTHER accounts access to the owner's resources, so a
/// declaration listing a principal from the attachment owner's own account is refused with HTTP
/// 400 `InvalidArgumentException` naming that principal, and nothing is persisted; a principal
/// from any other account is accepted.
#[tokio::test]
async fn a_principal_from_the_attachment_owners_own_account_is_refused() {
    let owner = engine::emulator_account_id();
    let owned_accelerator = format!("arn:aws:globalaccelerator::{owner}:accelerator/\
                                     55555555-5555-4555-8555-555555555555");

    // (case, the principals declared, the principal the refusal names — `None` where the
    // declaration is accepted)
    let rows: [(&str, Value, Option<String>); 6] = [
        (
            "the owner's own account id, alone",
            json!([owner]),
            Some(owner.to_string()),
        ),
        (
            "the owner's account id after another account's",
            json!(["123456789012", owner]),
            Some(owner.to_string()),
        ),
        (
            "an accelerator ARN in the owner's account",
            json!([owned_accelerator.clone()]),
            Some(owned_accelerator.clone()),
        ),
        (
            "another account's id alone",
            json!(["123456789012"]),
            None,
        ),
        (
            "two other accounts, and an accelerator ARN of one of them",
            json!([
                "123456789012",
                "210987654321",
                "arn:aws:globalaccelerator::123456789012:accelerator/\
                 66666666-6666-4666-8666-666666666666",
            ]),
            None,
        ),
        ("no principals at all", json!([]), None),
    ];

    for (index, (case, principals, offending)) in rows.iter().enumerate() {
        let router = emulator();
        let (status, parsed) = call(
            &router,
            "CreateCrossAccountAttachment",
            json!({
                "Name": format!("principals-{index}"),
                "IdempotencyToken": format!("principals-{index}"),
                "Principals": principals,
            }),
        )
        .await;

        match offending {
            Some(principal) => {
                let expected = format!(
                    "Principal list must include only principals from other accounts, not the \
                     attachment owner's account. The following principal is from the attachment \
                     owner's account: {principal}"
                );
                assert_eq!(
                    (status, error_code(&parsed).as_str()),
                    (400, "InvalidArgumentException"),
                    "case {case:?}: expected HTTP 400 InvalidArgumentException, \
                     got {status} with {parsed}"
                );
                assert_eq!(
                    error_message(&parsed),
                    expected,
                    "case {case:?}: expected {expected:?}, got {parsed}"
                );

                // ...and the refused declaration was not persisted: the account holds no
                // attachment at all.
                let page = ok(&router, "ListCrossAccountAttachments", json!({})).await;
                assert_eq!(
                    page.get("CrossAccountAttachments").cloned(),
                    Some(json!([])),
                    "case {case:?}: expected the refusal to persist nothing, got {page}"
                );
            }
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the declaration to be accepted, \
                     got {status} with {parsed}"
                );
                assert_eq!(
                    parsed["CrossAccountAttachment"]["Principals"],
                    *principals,
                    "case {case:?}: expected the principals as declared, got {parsed}"
                );
            }
        }
    }
}

/// RULE: a resource's tag set is BOUNDED — a write whose fresh keys would take it past the
/// per-resource limit is refused with HTTP 400 `InvalidArgumentException` and writes none of
/// them, so the set a read answers is the one the last accepted write left.
#[tokio::test]
async fn a_tag_write_past_the_per_resource_limit_is_refused_whole() {
    // The documented per-accelerator tag limit, as the handler's own constant states it.
    const MAX_TAGS: usize = 50;

    let router = emulator();
    let arn = ok(
        &router,
        "CreateAccelerator",
        json!({ "Name": "tag-limit", "IdempotencyToken": "tag-limit" }),
    )
    .await["Accelerator"]["AcceleratorArn"]
        .as_str()
        .expect("the create answers an AcceleratorArn")
        .to_string();

    let keys = |first: usize, count: usize| -> Value {
        Value::Array(
            (first..first + count)
                .map(|index| json!({ "Key": format!("key-{index}"), "Value": index.to_string() }))
                .collect(),
        )
    };

    // Filling the set to the limit in one write is taken.
    ok(
        &router,
        "TagResource",
        json!({ "ResourceArn": arn, "Tags": keys(0, MAX_TAGS) }),
    )
    .await;
    let filled = listed_tags(&router, &arn).await;
    assert_eq!(
        filled.as_array().map(Vec::len),
        Some(MAX_TAGS),
        "expected the resource to hold {MAX_TAGS} tags, got {filled}"
    );

    // ...and one fresh key past it is refused, leaving that set exactly as it was.
    let (status, parsed) = call(
        &router,
        "TagResource",
        json!({ "ResourceArn": arn, "Tags": keys(MAX_TAGS, 1) }),
    )
    .await;
    assert_eq!(
        (status, error_code(&parsed).as_str()),
        (400, "InvalidArgumentException"),
        "case \"one key past the limit\": expected HTTP 400 InvalidArgumentException, \
         got {status} with {parsed}"
    );
    assert_eq!(
        error_message(&parsed),
        format!("a resource may hold at most {MAX_TAGS} tags"),
        "case \"one key past the limit\": expected the limit stated, got {parsed}"
    );
    assert_eq!(
        listed_tags(&router, &arn).await,
        filled,
        "case \"one key past the limit\": expected the refusal to write nothing"
    );

    // ...while a write that only rewrites keys the set already carries is taken at the limit.
    ok(
        &router,
        "TagResource",
        json!({
            "ResourceArn": arn,
            "Tags": [{ "Key": "key-0", "Value": "rewritten" }],
        }),
    )
    .await;
    let after = listed_tags(&router, &arn).await;
    assert_eq!(
        after.get(0).and_then(|tag| tag.get("Value")).cloned(),
        Some(json!("rewritten")),
        "case \"a rewrite at the limit\": expected the held key to take the new value, got {after}"
    );
}
