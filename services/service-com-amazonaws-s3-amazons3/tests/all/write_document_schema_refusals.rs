// SPDX-License-Identifier: CC0-1.0

//! The SCHEMA every write document of this service is judged against before any of it is read.
//!
//! One rule, driven through four of the documents that carry it — the `Tagging` container both
//! tag-set writes take, the `ServerSideEncryptionConfiguration` of a bucket's default
//! encryption, the `InventoryConfiguration` of an S3 Inventory report and the `Retention` of a
//! version's Object Lock period: a request document that does not validate against the schema
//! the API publishes for its payload container is refused with HTTP 400 `MalformedXML`, under
//! that code's own fixed sentence, and nothing it describes is recorded; a document the schema
//! DOES admit is not refused for its schema at all.
//!
//! Why it cannot be read off the parsed input: a codec reads an element it does not know by
//! IGNORING it, so a document that misspells, misnests or invents an element parses to a record
//! missing the member that element was meant to carry — indistinguishable, after parsing, from a
//! request that never sent it. Each table therefore spans what the rule generalises over: which
//! element the document departs from the schema in (misspelled, invented, nested in the wrong
//! container, spelled one level too high), the root naming another container of this API, a
//! single member named twice, a container naming none of a child the schema requires, and bytes
//! that are no XML document at all — against documents of the SAME containers that the schema
//! admits, down to the forms a client's XML writer varies freely (the namespace attribute, the
//! XML declaration, layout whitespace, member order, an empty list container and a
//! self-closing element).
//!
//! Every request goes through the router, so what is pinned is the wire behaviour — status,
//! code and sentence — rather than any handler's internals.

use service_com_amazonaws_s3_amazons3::state::{MALFORMED_XML_CODE, MALFORMED_XML_MESSAGE};
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, send, Answer};
use super::object_and_tagging_roundtrip::{bucket, put_object, text};

/// One row of a document table: the case, and the document the request carries.
type Row = (&'static str, String);

/// The XML namespace a client's writer puts on an S3 request payload, which is an ATTRIBUTE of
/// the root element and no part of the schema's element names.
const XMLNS: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

/// The declaration a client's XML writer may open a document with.
const DECLARATION: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>";

/// A `Tagging` document the published schema ADMITS, in each form a client's writer varies
/// freely.
///
/// Source for the container's elements: the `Tagging` shape closure
/// (`smithy_query(query="shape",shape="Tagging,TagSet,Tag")`) — a `Tagging` of a `TagSet` of
/// `Tag`s, each a `Key` and a `Value`.
fn admitted_tagging_documents() -> Vec<Row> {
    vec![
        (
            "one tag, as a client's writer sends it",
            format!("<Tagging xmlns=\"{XMLNS}\"><TagSet><Tag><Key>team</Key><Value>s3</Value></Tag></TagSet></Tagging>"),
        ),
        (
            "no namespace attribute at all",
            "<Tagging><TagSet><Tag><Key>team</Key><Value>s3</Value></Tag></TagSet></Tagging>"
                .to_string(),
        ),
        (
            "an XML declaration in front of the root",
            format!("{DECLARATION}<Tagging><TagSet><Tag><Key>team</Key><Value>s3</Value></Tag></TagSet></Tagging>"),
        ),
        (
            "layout whitespace between every element",
            "<Tagging>\n  <TagSet>\n    <Tag>\n      <Key>team</Key>\n      \
             <Value>s3</Value>\n    </Tag>\n  </TagSet>\n</Tagging>\n"
                .to_string(),
        ),
        (
            "the members of a tag in the other order",
            "<Tagging><TagSet><Tag><Value>s3</Value><Key>team</Key></Tag></TagSet></Tagging>"
                .to_string(),
        ),
        (
            "two tags, the list member named again",
            "<Tagging><TagSet><Tag><Key>a</Key><Value>1</Value></Tag>\
             <Tag><Key>b</Key><Value>2</Value></Tag></TagSet></Tagging>"
                .to_string(),
        ),
        (
            "a tag whose value states no text",
            "<Tagging><TagSet><Tag><Key>team</Key><Value></Value></Tag></TagSet></Tagging>"
                .to_string(),
        ),
        (
            "a tag whose value element is self-closing",
            "<Tagging><TagSet><Tag><Key>team</Key><Value/></Tag></TagSet></Tagging>".to_string(),
        ),
        (
            "a set naming no tag, which is how a write takes every tag away",
            "<Tagging><TagSet></TagSet></Tagging>".to_string(),
        ),
        (
            "a self-closing set, the same set spelled the other way",
            "<Tagging><TagSet/></Tagging>".to_string(),
        ),
        (
            "a value carrying the punctuation a tag value may hold",
            "<Tagging><TagSet><Tag><Key>expression</Key><Value>a + b = c.d_e:f/g@h</Value></Tag>\
             </TagSet></Tagging>"
                .to_string(),
        ),
        // The CONTAINER's own name is not part of what this payload's schema states: S3 reads
        // the tag set the children spell under whatever name the root carries, which
        // [`super::request_document_root_elements`] pins end to end.
        (
            "a root naming another container of this API",
            "<OwnershipControls><TagSet><Tag><Key>team</Key><Value>s3</Value></Tag></TagSet>\
             </OwnershipControls>"
                .to_string(),
        ),
    ]
}

/// A `Tagging` document the published schema does NOT admit, one row per way a document departs
/// from it.
fn refused_tagging_documents() -> Vec<Row> {
    vec![
        (
            "a misspelled container",
            "<Tagging><TagSett><Tag><Key>team</Key><Value>s3</Value></Tag></TagSett></Tagging>"
                .to_string(),
        ),
        (
            "an element the schema declares nowhere",
            "<Tagging><TagSet><Tag><Key>team</Key><Value>s3</Value><Colour>red</Colour></Tag>\
             </TagSet></Tagging>"
                .to_string(),
        ),
        (
            "a tag spelled one level too high",
            "<Tagging><Tag><Key>team</Key><Value>s3</Value></Tag></Tagging>".to_string(),
        ),
        (
            "a set nested inside a tag",
            "<Tagging><TagSet><Tag><Key>team</Key><Value>s3</Value><TagSet/></Tag></TagSet>\
             </Tagging>"
                .to_string(),
        ),
        (
            "a tag naming its key twice",
            "<Tagging><TagSet><Tag><Key>team</Key><Key>other</Key><Value>s3</Value></Tag>\
             </TagSet></Tagging>"
                .to_string(),
        ),
        (
            "a tag naming no value",
            "<Tagging><TagSet><Tag><Key>team</Key></Tag></TagSet></Tagging>".to_string(),
        ),
        (
            "a tag naming no key",
            "<Tagging><TagSet><Tag><Value>s3</Value></Tag></TagSet></Tagging>".to_string(),
        ),
        (
            "an element left unclosed",
            "<Tagging><TagSet><Tag><Key>team</Key><Value>s3</Value></Tag></TagSet>".to_string(),
        ),
        (
            "bytes that are no XML document at all",
            "TagSet=team:s3".to_string(),
        ),
    ]
}

/// A `ServerSideEncryptionConfiguration` the published schema ADMITS.
///
/// Source: that shape's closure (`smithy_query(query="shape",
/// shape="ServerSideEncryptionConfiguration,ServerSideEncryptionRule,
/// ServerSideEncryptionByDefault,BlockedEncryptionTypes")`).
fn admitted_encryption_documents() -> Vec<Row> {
    vec![
        (
            "the SSE-S3 default, as a client's writer sends it",
            format!("<ServerSideEncryptionConfiguration xmlns=\"{XMLNS}\"><Rule>\
                     <ApplyServerSideEncryptionByDefault><SSEAlgorithm>AES256</SSEAlgorithm>\
                     </ApplyServerSideEncryptionByDefault></Rule>\
                     </ServerSideEncryptionConfiguration>"),
        ),
        (
            "a KMS default naming its key, and a bucket key beside it",
            "<ServerSideEncryptionConfiguration><Rule>\
             <ApplyServerSideEncryptionByDefault><SSEAlgorithm>aws:kms</SSEAlgorithm>\
             <KMSMasterKeyID>arn:aws:kms:us-east-1:111122223333:key/1234abcd-12ab-34cd-56ef-1234567890ab</KMSMasterKeyID>\
             </ApplyServerSideEncryptionByDefault><BucketKeyEnabled>true</BucketKeyEnabled>\
             </Rule></ServerSideEncryptionConfiguration>"
                .to_string(),
        ),
        (
            "a rule naming only the bucket key setting",
            "<ServerSideEncryptionConfiguration><Rule>\
             <BucketKeyEnabled>false</BucketKeyEnabled></Rule>\
             </ServerSideEncryptionConfiguration>"
                .to_string(),
        ),
        (
            "a rule blocking an encryption type",
            "<ServerSideEncryptionConfiguration><Rule><BlockedEncryptionTypes>\
             <EncryptionType>SSE-C</EncryptionType></BlockedEncryptionTypes></Rule>\
             </ServerSideEncryptionConfiguration>"
                .to_string(),
        ),
        (
            "layout whitespace between every element",
            "<ServerSideEncryptionConfiguration>\n  <Rule>\n    \
             <ApplyServerSideEncryptionByDefault>\n      <SSEAlgorithm>AES256</SSEAlgorithm>\n    \
             </ApplyServerSideEncryptionByDefault>\n  </Rule>\n\
             </ServerSideEncryptionConfiguration>\n"
                .to_string(),
        ),
    ]
}

/// A `ServerSideEncryptionConfiguration` the published schema does NOT admit.
fn refused_encryption_documents() -> Vec<Row> {
    vec![
        (
            "a misspelled default-encryption container",
            "<ServerSideEncryptionConfiguration><Rule>\
             <ApplyServerSideEncryptionByDefalt><SSEAlgorithm>AES256</SSEAlgorithm>\
             </ApplyServerSideEncryptionByDefalt></Rule></ServerSideEncryptionConfiguration>"
                .to_string(),
        ),
        (
            "an element the schema declares nowhere",
            "<ServerSideEncryptionConfiguration><Rule>\
             <ApplyServerSideEncryptionByDefault><SSEAlgorithm>AES256</SSEAlgorithm>\
             </ApplyServerSideEncryptionByDefault><Encrypted>yes</Encrypted></Rule>\
             </ServerSideEncryptionConfiguration>"
                .to_string(),
        ),
        (
            "the algorithm spelled one level too high",
            "<ServerSideEncryptionConfiguration><Rule><SSEAlgorithm>AES256</SSEAlgorithm></Rule>\
             </ServerSideEncryptionConfiguration>"
                .to_string(),
        ),
        (
            "a default-encryption container naming no algorithm",
            "<ServerSideEncryptionConfiguration><Rule>\
             <ApplyServerSideEncryptionByDefault><KMSMasterKeyID>alias/s3</KMSMasterKeyID>\
             </ApplyServerSideEncryptionByDefault></Rule></ServerSideEncryptionConfiguration>"
                .to_string(),
        ),
        (
            "a default-encryption container naming its algorithm twice",
            "<ServerSideEncryptionConfiguration><Rule>\
             <ApplyServerSideEncryptionByDefault><SSEAlgorithm>AES256</SSEAlgorithm>\
             <SSEAlgorithm>aws:kms</SSEAlgorithm></ApplyServerSideEncryptionByDefault></Rule>\
             </ServerSideEncryptionConfiguration>"
                .to_string(),
        ),
        (
            "a rule nested inside another rule",
            "<ServerSideEncryptionConfiguration><Rule><Rule>\
             <ApplyServerSideEncryptionByDefault><SSEAlgorithm>AES256</SSEAlgorithm>\
             </ApplyServerSideEncryptionByDefault></Rule></Rule>\
             </ServerSideEncryptionConfiguration>"
                .to_string(),
        ),
        (
            "a root naming another container of this API",
            "<OwnershipControls><Rule><ApplyServerSideEncryptionByDefault>\
             <SSEAlgorithm>AES256</SSEAlgorithm></ApplyServerSideEncryptionByDefault></Rule>\
             </OwnershipControls>"
                .to_string(),
        ),
    ]
}

/// A `Retention` document the published schema ADMITS.
///
/// Source: `PutObjectRetention`'s own input (`Retention: {target: ObjectLockRetention, xmlName:
/// "Retention"}`) and the `ObjectLockRetention` closure.
fn admitted_retention_documents() -> Vec<Row> {
    vec![
        (
            "a governance retention, as a client's writer sends it",
            format!("<Retention xmlns=\"{XMLNS}\"><Mode>GOVERNANCE</Mode>\
                     <RetainUntilDate>2999-01-01T00:00:00.000Z</RetainUntilDate></Retention>"),
        ),
        (
            "a container naming nothing, which takes the retention away",
            "<Retention></Retention>".to_string(),
        ),
        (
            "an event hold and its period",
            "<Retention><EventHold>ON</EventHold><EventHoldDuration><Days>30</Days>\
             </EventHoldDuration></Retention>"
                .to_string(),
        ),
    ]
}

/// A `Retention` document the published schema does NOT admit.
fn refused_retention_documents() -> Vec<Row> {
    vec![
        (
            "a misspelled mode",
            "<Retention><Moda>GOVERNANCE</Moda>\
             <RetainUntilDate>2999-01-01T00:00:00.000Z</RetainUntilDate></Retention>"
                .to_string(),
        ),
        (
            "an element the schema declares nowhere",
            "<Retention><Mode>GOVERNANCE</Mode>\
             <RetainUntilDate>2999-01-01T00:00:00.000Z</RetainUntilDate>\
             <Forever>true</Forever></Retention>"
                .to_string(),
        ),
        (
            "the hold period's days spelled one level too high",
            "<Retention><EventHold>ON</EventHold><Days>30</Days></Retention>".to_string(),
        ),
        (
            "a container naming its mode twice",
            "<Retention><Mode>GOVERNANCE</Mode><Mode>COMPLIANCE</Mode>\
             <RetainUntilDate>2999-01-01T00:00:00.000Z</RetainUntilDate></Retention>"
                .to_string(),
        ),
        (
            "a root naming another container of this API",
            "<LegalHold><Mode>GOVERNANCE</Mode>\
             <RetainUntilDate>2999-01-01T00:00:00.000Z</RetainUntilDate></LegalHold>"
                .to_string(),
        ),
    ]
}

/// An `InventoryConfiguration` for `id`, built from the elements the published schema declares,
/// with `extra` spelled inside the configuration and `destination_extra` inside its destination
/// — the empty string for a document that departs from the schema nowhere.
fn inventory_document(id: &str, extra: &str, destination_extra: &str) -> String {
    format!(
        "<InventoryConfiguration xmlns=\"{XMLNS}\"><Id>{id}</Id><IsEnabled>true</IsEnabled>\
         <IncludedObjectVersions>All</IncludedObjectVersions><Schedule>\
         <Frequency>Daily</Frequency></Schedule><Destination><S3BucketDestination>\
         <Bucket>arn:aws:s3:::reports</Bucket><Format>CSV</Format>{destination_extra}\
         </S3BucketDestination></Destination>{extra}</InventoryConfiguration>"
    )
}

/// An `InventoryConfiguration` the published schema ADMITS.
fn admitted_inventory_documents() -> Vec<Row> {
    vec![
        (
            "the smallest configuration the schema admits",
            inventory_document("plain", "", ""),
        ),
        (
            "a configuration naming optional fields and a filter",
            inventory_document(
                "fields",
                "<OptionalFields><Field>Size</Field><Field>ETag</Field></OptionalFields>\
                 <Filter><Prefix>logs/</Prefix></Filter>",
                "",
            ),
        ),
        (
            "a destination encrypted with an S3 managed key",
            inventory_document("sse-s3", "", "<Encryption><SSE-S3></SSE-S3></Encryption>"),
        ),
        (
            "a destination encrypted with a KMS key",
            inventory_document(
                "sse-kms",
                "",
                "<Encryption><SSE-KMS><KeyId>arn:aws:kms:us-east-1:111122223333:key/1234abcd-12ab-34cd-56ef-1234567890ab</KeyId></SSE-KMS></Encryption>",
            ),
        ),
    ]
}

/// An `InventoryConfiguration` the published schema does NOT admit.
fn refused_inventory_documents() -> Vec<Row> {
    vec![
        (
            "an element the schema declares nowhere",
            inventory_document("unknown", "<Enabled>true</Enabled>", ""),
        ),
        (
            "a misspelled destination encryption container",
            inventory_document("misspelled", "", "<Encrytion><SSE-S3/></Encrytion>"),
        ),
        (
            "the destination's bucket spelled one level too high",
            "<InventoryConfiguration><Id>high</Id><IsEnabled>true</IsEnabled>\
             <IncludedObjectVersions>All</IncludedObjectVersions><Schedule>\
             <Frequency>Daily</Frequency></Schedule><Destination>\
             <Bucket>arn:aws:s3:::reports</Bucket><Format>CSV</Format></Destination>\
             </InventoryConfiguration>"
                .to_string(),
        ),
        (
            "a configuration naming its schedule twice",
            "<InventoryConfiguration><Id>twice</Id><IsEnabled>true</IsEnabled>\
             <IncludedObjectVersions>All</IncludedObjectVersions>\
             <Schedule><Frequency>Daily</Frequency></Schedule>\
             <Schedule><Frequency>Weekly</Frequency></Schedule><Destination>\
             <S3BucketDestination><Bucket>arn:aws:s3:::reports</Bucket>\
             <Format>CSV</Format></S3BucketDestination></Destination>\
             </InventoryConfiguration>"
                .to_string(),
        ),
        (
            "a destination naming no bucket",
            "<InventoryConfiguration><Id>no-bucket</Id><IsEnabled>true</IsEnabled>\
             <IncludedObjectVersions>All</IncludedObjectVersions><Schedule>\
             <Frequency>Daily</Frequency></Schedule><Destination><S3BucketDestination>\
             <Format>CSV</Format></S3BucketDestination></Destination>\
             </InventoryConfiguration>"
                .to_string(),
        ),
        // The two encryption containers are ALTERNATIVES: a report is encrypted with the S3
        // managed key or with a KMS one, so a container naming neither states no encryption at
        // all and one naming both states two.
        (
            "a destination encryption naming neither type",
            inventory_document("neither", "", "<Encryption></Encryption>"),
        ),
        (
            "a destination encryption naming both types",
            inventory_document(
                "both",
                "",
                "<Encryption><SSE-S3></SSE-S3><SSE-KMS><KeyId>arn:aws:kms:us-east-1:111122223333:key/1234abcd-12ab-34cd-56ef-1234567890ab</KeyId></SSE-KMS></Encryption>",
            ),
        ),
    ]
}

/// Assert that `answer` is the refusal S3 answers a document that does not validate against the
/// schema it publishes: HTTP 400 `MalformedXML`, under that code's own fixed sentence.
fn assert_schema_refusal(answer: &Answer, call: &str, case: &str) {
    assert_eq!(
        answer.status,
        400,
        "case {case:?} on {call}: expected HTTP 400 for a document the published schema does \
         not admit, got {} with body {:?}",
        answer.status,
        text(answer)
    );
    assert_eq!(
        answer.error_code(),
        MALFORMED_XML_CODE,
        "case {case:?} on {call}: expected the schema refusal's own code, got {:?}",
        answer.error_code()
    );
    assert_eq!(
        answer.error_message(),
        MALFORMED_XML_MESSAGE,
        "case {case:?} on {call}: expected the fixed sentence that code publishes, got {:?}",
        answer.error_message()
    );
}

/// Assert that `answer` refuses nothing about the document's SCHEMA: whatever else the call is
/// answered with, a document the published schema admits is never the schema refusal.
fn assert_not_a_schema_refusal(answer: &Answer, call: &str, case: &str) {
    assert_ne!(
        answer.error_code(),
        MALFORMED_XML_CODE,
        "case {case:?} on {call}: the published schema admits this document, so it must not be \
         refused for its schema; got HTTP {} with body {:?}",
        answer.status,
        text(answer)
    );
}

/// Assert that `answer` carried out the write: a 2xx, which this family answers with an empty
/// body.
fn assert_stored(answer: &Answer, call: &str, case: &str) {
    assert!(
        (200..300).contains(&answer.status),
        "case {case:?} on {call}: expected the document the published schema admits to be \
         stored, got HTTP {} with body {:?}",
        answer.status,
        text(answer)
    );
}

#[tokio::test]
async fn a_tagging_document_outside_the_published_schema_is_refused_on_both_tag_set_writes() {
    let router = router();
    bucket(&router, "tagging-documents").await;
    let written = put_object(&router, "tagging-documents", "tagged.txt", b"payload", &[]).await;
    assert_eq!(
        written.status,
        200,
        "the object to tag must be written first, got {} with body {:?}",
        written.status,
        text(&written)
    );

    for (case, document) in refused_tagging_documents() {
        let bucket_write = put_tagging(&router, "/tagging-documents?tagging", &document).await;
        assert_schema_refusal(&bucket_write, "PutBucketTagging", case);

        let object_write =
            put_tagging(&router, "/tagging-documents/tagged.txt?tagging", &document).await;
        assert_schema_refusal(&object_write, "PutObjectTagging", case);
    }

    // And nothing a refused document described was recorded: the bucket and the object each
    // still report the tag set they carried, which is none.
    for address in ["/tagging-documents?tagging", "/tagging-documents/tagged.txt?tagging"] {
        let read = send(&router, "GET", address, &[], "").await;
        assert!(
            read.elements("Key").is_empty(),
            "no refused tagging document may leave a tag behind at {address}, got {:?}",
            text(&read)
        );
    }
}

#[tokio::test]
async fn a_tagging_document_the_published_schema_admits_is_stored_on_both_tag_set_writes() {
    let router = router();
    bucket(&router, "admitted-tagging").await;
    let written = put_object(&router, "admitted-tagging", "tagged.txt", b"payload", &[]).await;
    assert_eq!(
        written.status,
        200,
        "the object to tag must be written first, got {} with body {:?}",
        written.status,
        text(&written)
    );

    for (case, document) in admitted_tagging_documents() {
        let bucket_write = put_tagging(&router, "/admitted-tagging?tagging", &document).await;
        assert_not_a_schema_refusal(&bucket_write, "PutBucketTagging", case);
        assert_stored(&bucket_write, "PutBucketTagging", case);

        let object_write =
            put_tagging(&router, "/admitted-tagging/tagged.txt?tagging", &document).await;
        assert_not_a_schema_refusal(&object_write, "PutObjectTagging", case);
        assert_stored(&object_write, "PutObjectTagging", case);
    }
}

#[tokio::test]
async fn a_default_encryption_document_is_judged_against_the_published_schema() {
    let router = router();
    bucket(&router, "encryption-documents").await;

    for (case, document) in refused_encryption_documents() {
        let answer = put_tagging(&router, "/encryption-documents?encryption", &document).await;
        assert_schema_refusal(&answer, "PutBucketEncryption", case);
    }
    for (case, document) in admitted_encryption_documents() {
        let answer = put_tagging(&router, "/encryption-documents?encryption", &document).await;
        assert_not_a_schema_refusal(&answer, "PutBucketEncryption", case);
        assert_stored(&answer, "PutBucketEncryption", case);
    }
}

#[tokio::test]
async fn an_inventory_configuration_document_is_judged_against_the_published_schema() {
    let router = router();
    bucket(&router, "inventory-documents").await;

    for (case, document) in refused_inventory_documents() {
        let answer = put_inventory(&router, "inventory-documents", "any", &document).await;
        assert_schema_refusal(&answer, "PutBucketInventoryConfiguration", case);
    }
    for (case, document) in admitted_inventory_documents() {
        // The `id` argument and the document's own `Id` name ONE configuration, so each
        // admitted row is addressed by the id it states.
        let id = answer_id(&document);
        let answer = put_inventory(&router, "inventory-documents", &id, &document).await;
        assert_not_a_schema_refusal(&answer, "PutBucketInventoryConfiguration", case);
        assert_stored(&answer, "PutBucketInventoryConfiguration", case);
    }
}

#[tokio::test]
async fn a_retention_document_is_judged_against_the_published_schema() {
    let router = router();
    bucket(&router, "retention-documents").await;
    let written = put_object(&router, "retention-documents", "locked.txt", b"payload", &[]).await;
    assert_eq!(
        written.status,
        200,
        "the object to address must be written first, got {} with body {:?}",
        written.status,
        text(&written)
    );

    for (case, document) in refused_retention_documents() {
        let answer = put_tagging(
            &router,
            "/retention-documents/locked.txt?retention",
            &document,
        )
        .await;
        assert_schema_refusal(&answer, "PutObjectRetention", case);
    }
    // A document the schema admits is left to the operation, which refuses this bucket for
    // carrying no Object Lock configuration — a refusal about the BUCKET and never the schema.
    for (case, document) in admitted_retention_documents() {
        let answer = put_tagging(
            &router,
            "/retention-documents/locked.txt?retention",
            &document,
        )
        .await;
        assert_not_a_schema_refusal(&answer, "PutObjectRetention", case);
    }
}

/// The `Id` the inventory document states, which is the id the request has to address it by.
fn answer_id(document: &str) -> String {
    super::bucket_lifecycle::elements_of(document, "Id")
        .first()
        .cloned()
        .unwrap_or_default()
}

/// `PUT <address>` carrying `document` as its payload.
async fn put_tagging(router: &MultiServiceRouter, address: &str, document: &str) -> Answer {
    send(router, "PUT", address, &[], document).await
}

/// `PUT /<bucket>?inventory&id=<id>` — `PutBucketInventoryConfiguration`.
async fn put_inventory(
    router: &MultiServiceRouter,
    bucket: &str,
    id: &str,
    document: &str,
) -> Answer {
    send(
        router,
        "PUT",
        &format!("/{bucket}?inventory&id={id}"),
        &[],
        document,
    )
    .await
}
