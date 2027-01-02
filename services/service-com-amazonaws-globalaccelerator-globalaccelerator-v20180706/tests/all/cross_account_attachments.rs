// SPDX-License-Identifier: CC0-1.0

//! The CROSS-ACCOUNT ATTACHMENT slice, driven over the wire: what `CreateCrossAccountAttachment`
//! persists, what `DescribeCrossAccountAttachment` and `ListCrossAccountAttachments` read back,
//! what `DeleteCrossAccountAttachment` removes, and what `ListTagsForResource` answers for one.
//!
//! The rule under test: **an attachment is a resource of this control plane in its own right —
//! the service MINTS the `AttachmentArn` every later call addresses it by, and the record a read
//! answers is the configuration the create was given, under that ARN — so a client that created
//! one reads back exactly what it asked for, a repeated create with one token mints one
//! attachment, and an ARN the store holds no attachment for is refused with the modelled
//! `AttachmentNotFoundException`.**
//!
//! The rows differ along what the rule generalises over: how many principals and resources the
//! declaration lists (none, one, several), which member of a listed resource it states (an
//! endpoint id, a CIDR, each with and without a Region), whether it carries tags, and the length
//! of the name inside the bound its own member admits.
//!
//! Every call goes through the real router (`POST /` with
//! `X-Amz-Target: GlobalAccelerator_V20180706.<Operation>`, `awsJson1_1` body), so routing,
//! deserialization, constraint validation, the handler and the response envelope are all
//! exercised — not just a handler function.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::accelerator_lifecycle::{call, create_accelerator, emulator, error_code, ok};
use super::input_refusals::error_message;

/// The ARN prefix this service mints an attachment's identity under: its own namespace, NO
/// Region (Global Accelerator is a global service) and this emulator's account.
const ATTACHMENT_ARN_PREFIX: &str = "arn:aws:globalaccelerator::000000000000:attachment/";

/// Create one attachment and return the record the create answered.
async fn create_attachment(router: &MultiServiceRouter, mut request: Value, token: &str) -> Value {
    if let Some(members) = request.as_object_mut() {
        members.insert(
            "IdempotencyToken".to_string(),
            Value::String(token.to_string()),
        );
    }
    let answered = ok(router, "CreateCrossAccountAttachment", request).await;
    answered
        .get("CrossAccountAttachment")
        .cloned()
        .unwrap_or(Value::Null)
}

/// The attachment this service reports for `arn`, out of its own read.
async fn describe_attachment(router: &MultiServiceRouter, arn: &str) -> Value {
    ok(
        router,
        "DescribeCrossAccountAttachment",
        json!({ "AttachmentArn": arn }),
    )
    .await
    .get("CrossAccountAttachment")
    .cloned()
    .unwrap_or(Value::Null)
}

/// Every attachment ARN the account's listing reports, in the order the page carries them.
async fn listed_attachments(router: &MultiServiceRouter) -> Vec<String> {
    let page = ok(
        router,
        "ListCrossAccountAttachments",
        json!({ "MaxResults": 100 }),
    )
    .await;
    page.get("CrossAccountAttachments")
        .and_then(Value::as_array)
        .map(|attachments| {
            attachments
                .iter()
                .filter_map(|one| one.get("AttachmentArn").and_then(Value::as_str))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// One member of a record, as the JSON value it carries (`Null` where the record states none).
fn member(record: &Value, name: &str) -> Value {
    record.get(name).cloned().unwrap_or(Value::Null)
}

/// RULE: the create persists the configuration it was given under the ARN this service minted,
/// and that is what every read of the attachment answers.
#[tokio::test]
async fn an_attachment_round_trips_through_the_store() {
    // (case, the declared request)
    let rows: [(&str, Value); 5] = [
        (
            "a name alone",
            json!({ "Name": "suite-plain" }),
        ),
        (
            "one principal and one endpoint resource",
            json!({
                "Name": "suite-one-of-each",
                "Principals": ["123456789012"],
                "Resources": [{"EndpointId": "i-0123456789abcdef0", "Region": "us-west-2"}],
            }),
        ),
        (
            "several principals and a CIDR resource with no Region",
            json!({
                "Name": "suite-many-principals",
                "Principals": ["123456789012", "210987654321"],
                "Resources": [{"Cidr": "169.254.59.0/24"}],
            }),
        ),
        (
            "an endpoint resource with no Region beside a CIDR with one",
            json!({
                "Name": "suite-mixed-resources",
                "Resources": [
                    {"EndpointId": "arn:aws:elasticloadbalancing:us-west-2:000000000000:loadbalancer/net/a/0"},
                    {"Cidr": "198.51.100.0/24", "Region": "eu-west-1"},
                ],
            }),
        ),
        (
            // `AttachmentName` admits at most 64 characters, so a name of exactly that length is
            // the longest one the member takes.
            "a name at the length its member admits, with tags",
            json!({
                "Name": "y".repeat(64),
                "Principals": ["123456789012"],
                "Tags": [{"Key": "Suite", "Value": "attachments"}],
            }),
        ),
    ];

    for (index, (case, request)) in rows.iter().enumerate() {
        let router = emulator();
        let created = create_attachment(&router, request.clone(), &format!("token-{index}")).await;
        let arn = created
            .get("AttachmentArn")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        assert!(
            arn.starts_with(ATTACHMENT_ARN_PREFIX) && arn.len() > ATTACHMENT_ARN_PREFIX.len(),
            "case {case:?}: expected an ARN under {ATTACHMENT_ARN_PREFIX:?}, got {arn:?}"
        );

        // Every member the declaration stated comes back as it was stated; a list it stated
        // none of comes back EMPTY, which is the set the attachment holds.
        let read = describe_attachment(&router, &arn).await;
        assert_eq!(
            member(&read, "AttachmentArn"),
            json!(arn),
            "case {case:?}: expected the read to answer under the minted ARN, got {read}"
        );
        assert_eq!(
            member(&read, "Name"),
            member(request, "Name"),
            "case {case:?}: expected the declared name, got {read}"
        );
        for list in ["Principals", "Resources"] {
            let declared = match member(request, list) {
                Value::Null => json!([]),
                stated => stated,
            };
            assert_eq!(
                member(&read, list),
                declared,
                "case {case:?}: expected {list} as declared, got {read}"
            );
        }
        for instant in ["CreatedTime", "LastModifiedTime"] {
            assert!(
                read.get(instant).and_then(Value::as_f64).is_some(),
                "case {case:?}: expected the attachment's {instant}, got {read}"
            );
        }

        // ...and the account's listing reports exactly that attachment.
        assert_eq!(
            listed_attachments(&router).await,
            vec![arn.clone()],
            "case {case:?}: expected the account's listing to report the one attachment"
        );

        // ...and its tags are the ones the declaration asked for, which is what the tag read
        // answers for the ARN the create minted.
        let tags = ok(&router, "ListTagsForResource", json!({ "ResourceArn": arn }))
            .await
            .get("Tags")
            .cloned()
            .unwrap_or(Value::Null);
        let declared_tags = match member(request, "Tags") {
            Value::Null => json!([]),
            stated => stated,
        };
        assert_eq!(
            tags, declared_tags,
            "case {case:?}: expected the declared tag set, got {tags}"
        );
    }
}

/// RULE: one `IdempotencyToken` mints ONE attachment — a repeated create with the same token
/// answers the attachment that token already made rather than a second one.
#[tokio::test]
async fn a_repeated_create_with_one_token_mints_one_attachment() {
    let router = emulator();
    let request = json!({ "Name": "suite-idempotent", "Principals": ["123456789012"] });
    let first = create_attachment(&router, request.clone(), "one-token").await;
    let again = create_attachment(&router, request.clone(), "one-token").await;
    assert_eq!(
        member(&first, "AttachmentArn"),
        member(&again, "AttachmentArn"),
        "expected the replay to answer the attachment the token already minted, got {again}"
    );

    // A DIFFERENT token mints a second attachment, and the listing then reports both.
    let other = create_attachment(&router, request, "another-token").await;
    assert_ne!(
        member(&first, "AttachmentArn"),
        member(&other, "AttachmentArn"),
        "expected a fresh token to mint a second attachment, got {other}"
    );
    assert_eq!(
        listed_attachments(&router).await.len(),
        2,
        "expected the account's listing to report both attachments"
    );
}

/// RULE: the ARN is the whole handle — a delete removes the attachment it names and nothing
/// else, and every call about an ARN the store no longer holds is the modelled not-found error,
/// naming the ARN the request carried.
#[tokio::test]
async fn a_deleted_attachment_is_refused_by_every_call_about_it() {
    let router = emulator();
    let kept = create_attachment(&router, json!({ "Name": "suite-kept" }), "kept").await;
    let gone = create_attachment(&router, json!({ "Name": "suite-gone" }), "gone").await;
    let kept_arn = member(&kept, "AttachmentArn")
        .as_str()
        .unwrap_or_default()
        .to_string();
    let gone_arn = member(&gone, "AttachmentArn")
        .as_str()
        .unwrap_or_default()
        .to_string();

    ok(
        &router,
        "DeleteCrossAccountAttachment",
        json!({ "AttachmentArn": gone_arn.clone() }),
    )
    .await;
    assert_eq!(
        listed_attachments(&router).await,
        vec![kept_arn.clone()],
        "expected the delete to take away only the attachment it named"
    );

    // Every call about the removed ARN answers the modelled not-found error with the recorded
    // sentence, which names the ARN the request carried.
    let expected = format!("Attachment {gone_arn} not found");
    for (operation, request) in [
        (
            "DescribeCrossAccountAttachment",
            json!({ "AttachmentArn": gone_arn.clone() }),
        ),
        (
            "DeleteCrossAccountAttachment",
            json!({ "AttachmentArn": gone_arn.clone() }),
        ),
        (
            "ListTagsForResource",
            json!({ "ResourceArn": gone_arn.clone() }),
        ),
    ] {
        let (status, parsed) = call(&router, operation, request).await;
        assert_eq!(
            (status, error_code(&parsed).as_str()),
            (400, "AttachmentNotFoundException"),
            "case {operation:?}: expected the modelled not-found error, got {status} with {parsed}"
        );
        assert_eq!(
            error_message(&parsed),
            expected,
            "case {operation:?}: expected {expected:?}, got {parsed}"
        );
    }

    // ...and the attachment the delete did not name is still read back in full.
    let still_there = describe_attachment(&router, &kept_arn).await;
    assert_eq!(
        member(&still_there, "Name"),
        json!("suite-kept"),
        "expected the other attachment untouched, got {still_there}"
    );
}

/// RULE: a tag read is about the resource the ARN names, whichever kind of this service's
/// resources that is — so an accelerator's ARN answers the accelerator's tags and an
/// attachment's ARN answers the attachment's, and neither answers the other's.
#[tokio::test]
async fn a_tag_read_answers_the_resource_its_arn_names() {
    let router = emulator();
    let accelerator = create_accelerator(&router, "suite-tag-reads", "accelerator-token").await;
    let accelerator_arn = accelerator
        .get("AcceleratorArn")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let attachment = create_attachment(
        &router,
        json!({
            "Name": "suite-tagged-attachment",
            "Tags": [{"Key": "Owner", "Value": "attachment"}],
        }),
        "attachment-token",
    )
    .await;
    let attachment_arn = member(&attachment, "AttachmentArn")
        .as_str()
        .unwrap_or_default()
        .to_string();

    // (case, the ARN read, the tag set it answers)
    let rows: [(&str, String, Value); 2] = [
        (
            "an accelerator created with no tags",
            accelerator_arn,
            json!([]),
        ),
        (
            "an attachment created with one tag",
            attachment_arn,
            json!([{"Key": "Owner", "Value": "attachment"}]),
        ),
    ];
    for (case, arn, expected) in rows {
        let answered = ok(&router, "ListTagsForResource", json!({ "ResourceArn": arn }))
            .await
            .get("Tags")
            .cloned()
            .unwrap_or(Value::Null);
        assert_eq!(
            answered, expected,
            "case {case:?}: expected {expected}, got {answered}"
        );
    }
}

/// RULE: an update applies the REMOVALS it states and then the ADDITIONS, to the stored record
/// its ARN names — so every later read answers the lists the updates left, an entry added twice is
/// listed once, and an entry removed that was never listed removes nothing.
#[tokio::test]
async fn an_update_applies_its_removals_and_additions_to_the_stored_attachment() {
    let router = emulator();
    let created = create_attachment(
        &router,
        json!({
            "Name": "suite-updates",
            "Principals": ["123456789012"],
            "Resources": [{"Cidr": "169.254.59.0/24"}],
        }),
        "updates",
    )
    .await;
    let arn = member(&created, "AttachmentArn")
        .as_str()
        .unwrap_or_default()
        .to_string();

    // (case, the update stated, the name / principals / resources the record then holds)
    let rows: [(&str, Value, Value, Value, Value); 6] = [
        (
            "a rename alone",
            json!({ "Name": "suite-renamed" }),
            json!("suite-renamed"),
            json!(["123456789012"]),
            json!([{"Cidr": "169.254.59.0/24"}]),
        ),
        (
            "a principal added",
            json!({ "AddPrincipals": ["210987654321"] }),
            json!("suite-renamed"),
            json!(["123456789012", "210987654321"]),
            json!([{"Cidr": "169.254.59.0/24"}]),
        ),
        (
            "a principal already listed, added again",
            json!({ "AddPrincipals": ["210987654321"] }),
            json!("suite-renamed"),
            json!(["123456789012", "210987654321"]),
            json!([{"Cidr": "169.254.59.0/24"}]),
        ),
        (
            "a principal removed beside a resource added",
            json!({
                "RemovePrincipals": ["123456789012"],
                "AddResources": [{"EndpointId": "i-0123456789abcdef0", "Region": "us-west-2"}],
            }),
            json!("suite-renamed"),
            json!(["210987654321"]),
            json!([
                {"Cidr": "169.254.59.0/24"},
                {"EndpointId": "i-0123456789abcdef0", "Region": "us-west-2"},
            ]),
        ),
        (
            "a resource removed",
            json!({ "RemoveResources": [{"Cidr": "169.254.59.0/24"}] }),
            json!("suite-renamed"),
            json!(["210987654321"]),
            json!([{"EndpointId": "i-0123456789abcdef0", "Region": "us-west-2"}]),
        ),
        (
            "a removal of what the attachment never listed",
            json!({ "RemovePrincipals": ["999999999999"] }),
            json!("suite-renamed"),
            json!(["210987654321"]),
            json!([{"EndpointId": "i-0123456789abcdef0", "Region": "us-west-2"}]),
        ),
    ];

    for (case, update, name, principals, resources) in rows {
        let mut request = update;
        if let Some(members) = request.as_object_mut() {
            members.insert("AttachmentArn".to_string(), Value::String(arn.clone()));
        }
        let answered = ok(&router, "UpdateCrossAccountAttachment", request).await;
        let updated = member(&answered, "CrossAccountAttachment");

        // What the update answered and what the read answers are the same record.
        let read = describe_attachment(&router, &arn).await;
        assert_eq!(
            updated, read,
            "case {case:?}: expected the update's answer to be the stored record, got {updated}"
        );
        for (member_name, expected) in [
            ("Name", name),
            ("Principals", principals),
            ("Resources", resources),
        ] {
            assert_eq!(
                member(&read, member_name),
                expected,
                "case {case:?}: expected {member_name} {expected}, got {read}"
            );
        }
    }

    // ...and a principal from the attachment owner's own account is refused here too, leaving the
    // record as the accepted updates left it.
    let before = describe_attachment(&router, &arn).await;
    let (status, parsed) = call(
        &router,
        "UpdateCrossAccountAttachment",
        json!({ "AttachmentArn": arn.clone(), "AddPrincipals": ["000000000000"] }),
    )
    .await;
    assert_eq!(
        (status, error_code(&parsed).as_str()),
        (400, "InvalidArgumentException"),
        "case \"the owner's own account added\": expected HTTP 400 InvalidArgumentException, \
         got {status} with {parsed}"
    );
    assert_eq!(
        error_message(&parsed),
        "Principal list must include only principals from other accounts, not the attachment \
         owner's account. The following principal is from the attachment owner's account: \
         000000000000",
        "case \"the owner's own account added\": expected the refusal to name the principal, \
         got {parsed}"
    );
    assert_eq!(
        describe_attachment(&router, &arn).await,
        before,
        "case \"the owner's own account added\": expected the refusal to change nothing"
    );
}
