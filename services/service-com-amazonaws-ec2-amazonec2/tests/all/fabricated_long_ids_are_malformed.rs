// SPDX-License-Identifier: CC0-1.0

//! A hand-crafted LONG-FORM resource id is answered as a value the service cannot read, not as
//! a resource that is absent — driven over the wire the service actually speaks: `ec2Query` — an
//! `application/x-www-form-urlencoded` POST whose body carries `Action=…`, answered with XML
//! (README.md / OPERATIONS.md "Wire protocol").
//!
//! The rule under test: EC2 hands out a long-format resource id as an OBFUSCATED identifier and
//! DECODES it before it resolves anything, so a value that is merely spelled in that form —
//! `<prefix>-` and seventeen hexadecimal digits — but carries an identifier the service could
//! never have reached names no resource it could ever have held. It is refused BEFORE any
//! lookup, with the malformed class of the operation that was asked, rather than reported as a
//! resource that does not exist: a client treats "not found" as "it existed and is gone, or may
//! yet appear" and polls or branches on it, while the malformed class is a permanent caller
//! error.
//!
//! WHICH identifiers those are is a fact of the operation, recorded with it: an operation
//! recorded refusing one only above the run its mints have REACHED screens in that direction
//! alone, while the report of the account's images — recorded answering `InvalidAMIID.NotFound`
//! for a well-formed id above those runs — screens BELOW them, the direction no mint can ever
//! reach ([`crate::describe_images`] carries that half).
//!
//! The NOT-FOUND half stays reachable, and the rows prove it: the retired SHORT form carries no
//! identifier to decode, so an id in it that names nothing is still reported absent, and so is
//! the id of a resource this service ISSUED and the caller has since deleted.
//!
//! WHICH class an operation words that refusal in is a fact of the operation, recorded with it
//! — an operation that resolves the one resource it acts on answers that resource's own
//! `Invalid<Kind>.Malformed`, while one that validates the id as a request PARAMETER answers
//! `InvalidParameterValue` and names the parameter — so each row carries the code and the whole
//! sentence its own operation answers. The rows span the three operations the rule was found
//! through, both id classes (a resource's own and a parameter's), and both halves of the split.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, error_code, error_message, indexed};
use super::wire::{param as p, Param};

/// The Region every call of this suite is signed for.
const REGION: &str = "us-west-2";

/// One call, as its status and body.
async fn attempt(router: &MultiServiceRouter, action: &str, params: &[Param]) -> (u16, String) {
    call(router, REGION, action, params).await
}

/// One call that must be served, as its body.
async fn ok(router: &MultiServiceRouter, case: &str, action: &str, params: &[Param]) -> String {
    let (status, body) = attempt(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// One row: the operation, the id it names, and the `(code, message)` it must be refused with.
struct Row {
    case: String,
    action: &'static str,
    params: Vec<Param>,
    code: &'static str,
    message: String,
}

/// RULE: a long-form id whose identifier this service never issued is refused as unreadable,
/// while an id it could have issued is looked up and reported absent.
#[tokio::test]
async fn a_fabricated_long_form_id_is_refused_before_any_lookup() {
    let (router, _engine) = super::ec2_query::emulator();

    // A volume this account HELD and deleted: its id is one this service issued, so it stays
    // readable and names no volume — the not-found half, for an id the caller did not invent.
    let case = "a volume of the account, deleted";
    let created = ok(
        &router,
        case,
        "CreateVolume",
        &[p("AvailabilityZone", "us-west-2a"), p("Size", "1")],
    )
    .await;
    let withdrawn = element(&created, "volumeId")
        .unwrap_or_else(|| panic!("case {case:?}: the create must mint a volume: {created}"));
    ok(&router, case, "DeleteVolume", &[p("VolumeId", &withdrawn)]).await;

    let rows: Vec<Row> = vec![
        // The three operations the rule was found through, each with the hand-written
        // long-form id a probe reaches for.
        Row {
            case: "a snapshot of a volume id no mint of this service reached".to_string(),
            action: "CreateSnapshot",
            params: vec![p("VolumeId", "vol-0123456789abcdef0")],
            code: "InvalidVolumeID.Malformed",
            message: "Value ( vol-0123456789abcdef0 ) for parameter VOLUME is invalid. "
                .to_string(),
        },
        Row {
            case: "a describe of an AMI id below every run this service allots from".to_string(),
            action: "DescribeImages",
            params: indexed("ImageId", &["ami-0000000000000000f"]),
            code: "InvalidAMIID.Malformed",
            message: "Invalid id: \"ami-0000000000000000f\"".to_string(),
        },
        Row {
            case: "a read of an attribute of an instance id this service never drew".to_string(),
            action: "DescribeInstanceAttribute",
            params: vec![
                p("InstanceId", "i-0000000000000000f"),
                p("Attribute", "instanceType"),
            ],
            code: "InvalidParameterValue",
            message: "Value (i-0000000000000000f) for parameter instanceId is invalid. \
                      Expected: 'i-...'."
                .to_string(),
        },
        // Another fabricated value per operation, so no row is the one recorded id: the
        // documentation-shaped identifier on every kind this service screens in that
        // direction, and the near-neighbour of nothing.
        Row {
            case: "a describe of an AMI id one below every run this service allots from"
                .to_string(),
            action: "DescribeImages",
            params: indexed("ImageId", &["ami-00000000000000001"]),
            code: "InvalidAMIID.Malformed",
            message: "Invalid id: \"ami-00000000000000001\"".to_string(),
        },
        Row {
            case: "a read of an attribute of an instance id of that same shape".to_string(),
            action: "DescribeInstanceAttribute",
            params: vec![
                p("InstanceId", "i-0123456789abcdef0"),
                p("Attribute", "instanceType"),
            ],
            code: "InvalidParameterValue",
            message: "Value (i-0123456789abcdef0) for parameter instanceId is invalid. \
                      Expected: 'i-...'."
                .to_string(),
        },
        // The NOT-FOUND half: the retired short form, which carries no identifier to decode.
        Row {
            case: "a snapshot of a short-form volume id naming nothing".to_string(),
            action: "CreateSnapshot",
            params: vec![p("VolumeId", "vol-1a2b3c4d")],
            code: "InvalidVolume.NotFound",
            message: "The volume 'vol-1a2b3c4d' does not exist.".to_string(),
        },
        Row {
            case: "a read of an attribute of a short-form instance id naming nothing".to_string(),
            action: "DescribeInstanceAttribute",
            params: vec![
                p("InstanceId", "i-1a2b3c4d"),
                p("Attribute", "instanceType"),
            ],
            code: "InvalidInstanceID.NotFound",
            message: "The instance ID 'i-1a2b3c4d' does not exist".to_string(),
        },
        // … and an id this service ISSUED whose resource the caller deleted.
        Row {
            case: "a snapshot of a volume this account held and deleted".to_string(),
            action: "CreateSnapshot",
            params: vec![p("VolumeId", &withdrawn)],
            code: "InvalidVolume.NotFound",
            message: format!("The volume '{withdrawn}' does not exist."),
        },
        // … and the other direction of the split: an AMI id of the documentation shape sits
        // ABOVE the runs this service's mints have reached, which the report of the account's
        // images leaves to the lookup and answers as an image that is not there.
        Row {
            case: "a describe of an AMI id above every run this service has reached".to_string(),
            action: "DescribeImages",
            params: indexed("ImageId", &["ami-0123456789abcdef0"]),
            code: "InvalidAMIID.NotFound",
            message: "The image id '[ami-0123456789abcdef0]' does not exist".to_string(),
        },
    ];

    for row in &rows {
        let Row {
            case,
            action,
            params,
            code,
            message,
        } = row;
        let (status, body) = attempt(&router, action, params).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 from {action}, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            *code,
            "case {case:?}: expected the code {code}, got {body}"
        );
        assert_eq!(
            error_message(&body),
            *message,
            "case {case:?}: expected the whole sentence, got {:?}",
            error_message(&body)
        );
    }
}

/// The contrast: an id each of those operations CAN resolve is served, so the rows above are
/// about the id the request named rather than about an operation that refuses everything.
#[tokio::test]
async fn the_same_operations_serve_an_id_this_service_issued() {
    let (router, _engine) = super::ec2_query::emulator();

    // A volume of the account: its id is one this service MINTED, so the snapshot of it is
    // served.
    let case = "a volume of the account";
    let created = ok(
        &router,
        case,
        "CreateVolume",
        &[p("AvailabilityZone", "us-west-2a"), p("Size", "1")],
    )
    .await;
    let volume_id = element(&created, "volumeId")
        .unwrap_or_else(|| panic!("case {case:?}: the create must mint a volume: {created}"));
    let body = ok(&router, case, "CreateSnapshot", &[p("VolumeId", &volume_id)]).await;
    assert!(
        element(&body, "snapshotId").is_some(),
        "case {case:?}: the snapshot must be served, got {body}"
    );

    // An AMI of the published catalog, named by the id the service reports for it.
    let case = "an AMI the service publishes";
    let catalog = ok(&router, case, "DescribeImages", &indexed("Owner", &["amazon"])).await;
    let image_id = element(&catalog, "imageId")
        .unwrap_or_else(|| panic!("case {case:?}: the catalog must publish an AMI: {catalog}"));
    let body = ok(
        &router,
        case,
        "DescribeImages",
        &indexed("ImageId", &[&image_id]),
    )
    .await;
    assert_eq!(
        element(&body, "imageId").as_deref(),
        Some(image_id.as_str()),
        "case {case:?}: the describe must report the AMI it was asked for, got {body}"
    );

    // An instance this account launched, read through the attribute describe.
    let case = "an instance of the account";
    let launched = ok(
        &router,
        case,
        "RunInstances",
        &[
            p("ImageId", &image_id),
            p("MinCount", "1"),
            p("MaxCount", "1"),
        ],
    )
    .await;
    let instance_id = element(&launched, "instanceId")
        .unwrap_or_else(|| panic!("case {case:?}: the launch must mint an instance: {launched}"));
    let body = ok(
        &router,
        case,
        "DescribeInstanceAttribute",
        &[
            p("InstanceId", &instance_id),
            p("Attribute", "instanceType"),
        ],
    )
    .await;
    assert_eq!(
        element(&body, "instanceId").as_deref(),
        Some(instance_id.as_str()),
        "case {case:?}: the read must report the instance it was asked about, got {body}"
    );
}
