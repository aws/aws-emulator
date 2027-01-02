// SPDX-License-Identifier: CC0-1.0

//! What `CreateBucket` answers a `CreateBucketConfiguration` whose `Bucket` container states a
//! `Type` the model does not publish.
//!
//! The rule under test: `BucketInfo$Type` is an enum whose whole vocabulary is `Directory`
//! (`smithy_query(query="shape",shape="BucketType")`, which is what
//! [`service_com_amazonaws_s3_amazons3::ops::types::BUCKET_TYPE_VALUES`] carries), so a document
//! stating anything else for that element does not validate against the schema this API publishes
//! for the payload — whatever KIND of bucket the rest of the document describes. Such a create is
//! refused HTTP 400 `MalformedXML` under that code's own fixed sentence, which carries no part of
//! the request, and NO bucket comes into being, so a following `HeadBucket` on the same name
//! answers no 200.
//!
//! A value the vocabulary DOES admit is a different class: the document validates, and what is
//! answered then is about the placement the rest of it states rather than about the document. Both
//! classes are rows here, because the whole point of the rule is which of the two a caller is
//! told — a client told its XML is malformed re-serializes the document it sent, where a client
//! told one member is at fault changes that member.
//!
//! Why it matters: a value outside a closed enum of a request document is the one thing
//! `MalformedXML` reports, and a caller that branches on it — directory-bucket provisioning code
//! that re-serializes its `CreateBucketConfiguration` — never takes that branch when the refusal
//! arrives under a member-shaped code instead.
//!
//! The rows differ along what the rule generalises over: the FORM the unpublished value takes (a
//! value naming the other kind of bucket, the spelling of the published value in another case, a
//! published value of the sibling `DataRedundancy` member, the published value with text appended,
//! and the element spelled with nothing in it), and the SURFACE the rest of the document describes
//! (a general purpose create naming the Region the bucket goes in, the `Bucket` container alone,
//! and a directory bucket's full placement). Every assertion drives a real HTTP request through
//! the router, so what is pinned is the wire document.

use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, send_in_region, Answer};
use super::object_and_tagging_roundtrip::text;

/// The Region whose endpoint every create here is addressed to, and whose zone the directory
/// names state. NOT `us-east-1`: that is the Region `BucketLocationConstraint` publishes no value
/// for, so a document naming a Region names another one.
const REGION: &str = "us-west-2";

/// A zone of [`REGION`] S3 Express One Zone is offered in — "an example AZ ID value is
/// `usw2-az1`" (`LocationInfo$Name`).
const ZONE: &str = "usw2-az1";

/// The code S3 answers a document that does not validate against the schema this API publishes
/// for it, and that code's own fixed sentence — no part of it comes from the request.
const MALFORMED_XML: &str = "MalformedXML";
/// See [`MALFORMED_XML`].
const MALFORMED_XML_MESSAGE: &str =
    "The XML you provided was not well-formed or did not validate against our published schema";

/// The one value `BucketInfo$Type` publishes, which is the kind of bucket placed in a zone.
const DIRECTORY: &str = "Directory";

/// The redundancy a directory bucket in an Availability Zone is kept with, which is the value the
/// sibling member publishes for such a placement.
const SINGLE_AVAILABILITY_ZONE: &str = "SingleAvailabilityZone";

/// Which surface the rest of the document describes — the half of the request the unpublished
/// value travels in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Surface {
    /// A general purpose create: the document names the Region the bucket goes in and carries the
    /// `Bucket` container beside it, which is the shape the report cited.
    RegionAndBucket,
    /// The `Bucket` container alone, with nothing placing the bucket.
    BucketAlone,
    /// A directory bucket's full placement: the zone and the kind of bucket, under a name carrying
    /// that zone and the suffix reserved to directory buckets.
    DirectoryPlacement,
}

impl Surface {
    /// The part of a bucket name that says which surface this is, so one row's name is never
    /// another's.
    fn slug(self) -> &'static str {
        match self {
            Self::RegionAndBucket => "region",
            Self::BucketAlone => "bucket",
            Self::DirectoryPlacement => "zone",
        }
    }

    /// The name such a create asks for: a directory bucket's name states the zone it is placed in
    /// and ends in the reserved suffix, and every other name is a general purpose bucket's.
    fn name(self, base: &str) -> String {
        match self {
            Self::DirectoryPlacement => format!("{base}--{ZONE}--x-s3"),
            _ => base.to_string(),
        }
    }

    /// The `CreateBucketConfiguration` such a create carries, stating `bucket_type` in its
    /// `Bucket` container.
    fn document(self, bucket_type: &str) -> String {
        let bucket = match self {
            Self::DirectoryPlacement => format!(
                "<Bucket><DataRedundancy>{SINGLE_AVAILABILITY_ZONE}</DataRedundancy>\
                 <Type>{bucket_type}</Type></Bucket>"
            ),
            _ => format!("<Bucket><Type>{bucket_type}</Type></Bucket>"),
        };
        let placement = match self {
            Self::RegionAndBucket => format!("<LocationConstraint>{REGION}</LocationConstraint>"),
            Self::BucketAlone => String::new(),
            Self::DirectoryPlacement => {
                format!("<Location><Type>AvailabilityZone</Type><Name>{ZONE}</Name></Location>")
            }
        };
        format!(
            "<CreateBucketConfiguration xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
             {placement}{bucket}</CreateBucketConfiguration>"
        )
    }
}

/// `PUT /<bucket>` with `document` as the body, addressed to [`REGION`]'s own endpoint.
async fn create(router: &MultiServiceRouter, name: &str, document: &str) -> Answer {
    send_in_region(router, REGION, "PUT", &format!("/{name}"), &[], document).await
}

/// `HEAD /<bucket>` at that same endpoint — how a create is read back, and how a refused one is
/// shown to have recorded nothing.
async fn head(router: &MultiServiceRouter, name: &str) -> Answer {
    send_in_region(router, REGION, "HEAD", &format!("/{name}"), &[], "").await
}

/// Every value the rows state for the element, each with the form that makes it wrong (or right):
/// the unpublished ones the schema refusal is about, and the published one that tells that class
/// apart from everything else a document can be answered for.
///
/// Asserted below to agree with the published vocabulary, so the table cannot drift from the
/// model's own enum.
const VALUES: [(&str, &str); 6] = [
    // The kind of bucket that is NOT placed in a zone: general purpose buckets exist, but the
    // element names no value for them, which is what makes the document invalid.
    ("a value naming the other kind of bucket", "GeneralPurpose"),
    ("the published value spelled in another case", "directory"),
    (
        "a value the SIBLING member publishes",
        // `BucketInfo$DataRedundancy` publishes `SingleAvailabilityZone`
        // (`smithy_query(query="shape",shape="DataRedundancy")`), which is no kind of bucket.
        SINGLE_AVAILABILITY_ZONE,
    ),
    ("the published value with text appended", "DirectoryBucket"),
    ("the element spelled with nothing in it", ""),
    ("the published value", DIRECTORY),
];

/// What the create stating `bucket_type` on `surface` must answer: `None` for a create that is
/// served, or the code and the sentence its refusal carries.
///
/// An unpublished value is the document refusal on every surface. The published value leaves the
/// document validating, and what is answered then is that surface's own judgement: a directory
/// placement states the kind of bucket its name and its zone agree on, so the create is served; a
/// general purpose document naming the Region is served as the create that placement states; and
/// the `Bucket` container with nothing placing the bucket states a directory bucket under a
/// general purpose name, which is no configuration the published schema declares for that request
/// — the document refusal again, by a rule of its own
/// ([`crate::create_bucket_configuration_bucket_kind`]).
fn expected(surface: Surface, bucket_type: &str) -> Option<(&'static str, &'static str)> {
    let published =
        service_com_amazonaws_s3_amazons3::ops::types::BUCKET_TYPE_VALUES.contains(&bucket_type);
    match (published, surface) {
        (false, _) | (true, Surface::BucketAlone) => {
            Some((MALFORMED_XML, MALFORMED_XML_MESSAGE))
        }
        (true, _) => None,
    }
}

/// RULE: a `CreateBucketConfiguration` stating a `Bucket` `Type` outside the vocabulary the model
/// publishes does not validate against the published schema, so the create is refused
/// `MalformedXML` under that code's own fixed sentence and no bucket comes into being — on every
/// surface, while the published value leaves the document validating.
#[tokio::test]
async fn a_bucket_type_outside_the_published_vocabulary_is_refused_as_a_malformed_document() {
    let router = router();

    // The table's own reading of the vocabulary, against the model's: the one published value it
    // names is the whole of it, so nothing here is judged against a set that has drifted.
    let published = service_com_amazonaws_s3_amazons3::ops::types::BUCKET_TYPE_VALUES;
    assert_eq!(
        published,
        [DIRECTORY],
        "case \"the published vocabulary\": expected the one value the model publishes, got \
         {published:?}"
    );

    let surfaces = [
        Surface::RegionAndBucket,
        Surface::BucketAlone,
        Surface::DirectoryPlacement,
    ];
    for (index, (form, bucket_type)) in VALUES.iter().enumerate() {
        for surface in surfaces {
            let case = format!("{form} in {surface:?}");
            let name = surface.name(&format!("buckettype-{index}-{}", surface.slug()));
            let answered = create(&router, &name, &surface.document(bucket_type)).await;
            let body = text(&answered);
            let Some((code, message)) = expected(surface, bucket_type) else {
                assert_eq!(
                    answered.status, 200,
                    "case {case:?} ({name:?}): this document validates and places the bucket, \
                     expected HTTP 200, got {} with body {body:?}",
                    answered.status
                );
                let read = head(&router, &name).await;
                assert_eq!(
                    read.status, 200,
                    "case {case:?}: the created bucket must read back, got HTTP {}",
                    read.status
                );
                continue;
            };
            assert_eq!(
                (
                    answered.status,
                    answered.error_code().as_str(),
                    answered.error_message().as_str()
                ),
                (400, code, message),
                "case {case:?} ({name:?}): expected 400 {code} {message:?}, got {} {:?} with body \
                 {body:?}",
                answered.status,
                answered.error_code()
            );
            // The document refusal is about the BODY, so it echoes nothing of the request: no
            // `<BucketName>` naming a name that is not what failed to validate.
            let named = answered.element("BucketName");
            assert_eq!(
                named, None,
                "case {case:?}: a document refusal must echo nothing of the request, got \
                 {named:?} in {body:?}"
            );
            // Nothing was recorded: the name holds no bucket afterwards, so the refused create
            // consumed neither the name nor a kind of bucket S3 cannot create.
            let read = head(&router, &name).await;
            assert_ne!(
                read.status, 200,
                "case {case:?}: a refused create must leave no bucket behind, got HTTP {} from \
                 the read",
                read.status
            );
        }
    }
}
