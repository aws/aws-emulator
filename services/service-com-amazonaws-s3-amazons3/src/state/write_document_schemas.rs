// SPDX-License-Identifier: CC0-1.0

//! The schemas the remaining WRITE documents of this service have to validate against before
//! any of them is read: the `ServerSideEncryptionConfiguration` a bucket's default encryption
//! arrives in, the `InventoryConfiguration` an S3 Inventory report is described by, the
//! `Tagging` container both tag-set writes carry, and the `Retention` a version's Object Lock
//! period arrives in.
//!
//! Each payload IS its container. A codec reads an element it does not know by IGNORING it, so
//! a document that misspells, misnests or invents one — or that names a single member of a
//! container twice — parses to a record MISSING what that element was meant to carry, and the
//! parsed input no longer says the caller spelled it. What S3 answers such a document is that
//! the document did not validate, not that the record it parsed to is wrong.
//!
//! Read from the BYTES the request carried (`crate::service::wire::request_document`), which is
//! the only place an element the codec ignored still exists, and walked by the one reading of
//! that question this service has ([`super::document_fault`]) — the same walk
//! [`super::ownership_controls_document_is_malformed`] gives the ownership-controls document —
//! so no two documents of this service drift apart on what "validates" means.

use super::*;

/// Every element the published `ServerSideEncryptionConfiguration` schema declares, with the
/// elements each one may contain — the ROOT element first.
///
/// Source: that shape's closure (`smithy_query(query="shape",
/// shape="ServerSideEncryptionConfiguration,ServerSideEncryptionRule,
/// ServerSideEncryptionByDefault,BlockedEncryptionTypes",
/// model_path="services/service-com-amazonaws-s3-amazons3/smithy-model/com-amazonaws-s3-amazons3.json")`):
/// the root is the `@httpPayload` member's own shape, its one list member is spelled with that
/// member's `xmlName` (`Rule`, flattened), the blocked-types container holds its own flattened
/// list under its member's name (`EncryptionType`), and every member targeting a string or an
/// enum is a LEAF — it carries text, not elements.
pub const ENCRYPTION_DOCUMENT_SCHEMA: &[(&str, &[&str])] = &[
    ("ServerSideEncryptionConfiguration", &["Rule"]),
    (
        "Rule",
        &[
            "ApplyServerSideEncryptionByDefault",
            "BucketKeyEnabled",
            "BlockedEncryptionTypes",
        ],
    ),
    (
        "ApplyServerSideEncryptionByDefault",
        &["SSEAlgorithm", "KMSMasterKeyID"],
    ),
    ("BlockedEncryptionTypes", &["EncryptionType"]),
];

/// The children [`ENCRYPTION_DOCUMENT_SCHEMA`]'s containers REQUIRE.
///
/// Source: the same closure, whose `required` members are
/// `ServerSideEncryptionConfiguration$Rules` and `ServerSideEncryptionByDefault$SSEAlgorithm`.
/// A container naming none of the child it owes does not validate against the published schema,
/// however well spelled the children it does name are.
pub const ENCRYPTION_DOCUMENT_REQUIRED_ELEMENTS: &[(&str, &str)] = &[
    ("ServerSideEncryptionConfiguration", "Rule"),
    ("ApplyServerSideEncryptionByDefault", "SSEAlgorithm"),
];

/// The children of [`ENCRYPTION_DOCUMENT_SCHEMA`] a container may name MORE THAN ONCE: the two
/// LIST members of the closure, the configuration's rules and the types a rule blocks. Every
/// other declared child is a single member of the structure it arrives in, so a document naming
/// one of them twice does not validate against the published schema.
pub const ENCRYPTION_DOCUMENT_REPEATABLE_ELEMENTS: &[(&str, &str)] = &[
    ("ServerSideEncryptionConfiguration", "Rule"),
    ("BlockedEncryptionTypes", "EncryptionType"),
];

/// The tables above as the one schema a default-encryption document is walked against.
const ENCRYPTION_DOCUMENT: DocumentSchema = DocumentSchema {
    elements: ENCRYPTION_DOCUMENT_SCHEMA,
    required: ENCRYPTION_DOCUMENT_REQUIRED_ELEMENTS,
    repeatable: ENCRYPTION_DOCUMENT_REPEATABLE_ELEMENTS,
    numeric: &[],
    repeats_that_agree: false,
};

/// Whether S3 would refuse the default-encryption `document` for its SHAPE: an element the
/// published schema does not declare where it arrived — a root naming another container
/// included — a single member named twice, a container naming none of a child it requires, or
/// bytes no XML reader can walk at all.
///
/// The refusal such a document earns is the one S3 answers every document that does not
/// validate ([`MALFORMED_XML_CODE`] at [`MALFORMED_XML_STATUS`], under that code's own FIXED
/// published sentence [`MALFORMED_XML_MESSAGE`], with nothing of the request in it), so this
/// reports WHETHER the document validates and the handler words the one refusal — exactly as
/// [`ownership_controls_document_is_malformed`] does.
#[must_use]
pub fn encryption_document_is_malformed(document: &[u8]) -> bool {
    document_fault(&ENCRYPTION_DOCUMENT, document).is_some()
}

/// Every element the published `InventoryConfiguration` schema declares, with the elements each
/// one may contain — the ROOT element first.
///
/// Source: the operation's closure (`smithy_query(query="closure",
/// operation="PutBucketInventoryConfiguration",
/// model_path="services/service-com-amazonaws-s3-amazons3/smithy-model/com-amazonaws-s3-amazons3.json")`):
/// the root is the `@httpPayload` member's own shape, the two encryption containers are spelled
/// with their own `xmlName`s (`SSE-S3` and `SSE-KMS`), `OptionalFields` holds its entries under
/// its member's `xmlName` (`Field`), and every member targeting a string, a boolean or an enum
/// is a LEAF.
pub const INVENTORY_DOCUMENT_SCHEMA: &[(&str, &[&str])] = &[
    (
        "InventoryConfiguration",
        &[
            "Destination",
            "IsEnabled",
            "Filter",
            "Id",
            "IncludedObjectVersions",
            "OptionalFields",
            "Schedule",
        ],
    ),
    ("Destination", &["S3BucketDestination"]),
    (
        "S3BucketDestination",
        &["AccountId", "Bucket", "Format", "Prefix", "Encryption"],
    ),
    ("Encryption", &["SSE-S3", "SSE-KMS"]),
    ("SSE-KMS", &["KeyId"]),
    ("Filter", &["Prefix"]),
    ("OptionalFields", &["Field"]),
    ("Schedule", &["Frequency"]),
];

/// The children [`INVENTORY_DOCUMENT_SCHEMA`]'s containers REQUIRE.
///
/// Source: the same closure, whose `required` members are `InventoryConfiguration$Destination`,
/// `$IsEnabled`, `$Id`, `$IncludedObjectVersions` and `$Schedule`,
/// `InventoryDestination$S3BucketDestination`, `InventoryS3BucketDestination$Bucket` and
/// `$Format`, `InventoryFilter$Prefix`, `InventorySchedule$Frequency` and `SSEKMS$KeyId`.
///
/// The `Encryption` container owes NEITHER of the two it declares: the published schema makes
/// both optional, because a report is encrypted with an S3 managed key or with a KMS one, so a
/// document naming either names a child the schema declares there.
pub const INVENTORY_DOCUMENT_REQUIRED_ELEMENTS: &[(&str, &str)] = &[
    ("InventoryConfiguration", "Destination"),
    ("InventoryConfiguration", "IsEnabled"),
    ("InventoryConfiguration", "Id"),
    ("InventoryConfiguration", "IncludedObjectVersions"),
    ("InventoryConfiguration", "Schedule"),
    ("Destination", "S3BucketDestination"),
    ("S3BucketDestination", "Bucket"),
    ("S3BucketDestination", "Format"),
    ("Filter", "Prefix"),
    ("Schedule", "Frequency"),
    ("SSE-KMS", "KeyId"),
];

/// The one child of [`INVENTORY_DOCUMENT_SCHEMA`] a container may name MORE THAN ONCE: the
/// optional fields of the report, which are the closure's one LIST member.
pub const INVENTORY_DOCUMENT_REPEATABLE_ELEMENTS: &[(&str, &str)] =
    &[("OptionalFields", "Field")];

/// The tables above as the one schema an S3 Inventory document is walked against.
const INVENTORY_DOCUMENT: DocumentSchema = DocumentSchema {
    elements: INVENTORY_DOCUMENT_SCHEMA,
    required: INVENTORY_DOCUMENT_REQUIRED_ELEMENTS,
    repeatable: INVENTORY_DOCUMENT_REPEATABLE_ELEMENTS,
    numeric: &[],
    repeats_that_agree: false,
};

/// Whether S3 would refuse the S3 Inventory `document` for its SHAPE — the question
/// [`encryption_document_is_malformed`] answers for the default-encryption document, over this
/// one's own schema.
#[must_use]
pub fn inventory_document_is_malformed(document: &[u8]) -> bool {
    document_fault(&INVENTORY_DOCUMENT, document).is_some()
}

/// Every element the published `Tagging` schema declares, with the elements each one may
/// contain — the ROOT element first.
///
/// Source: that shape's closure (`smithy_query(query="shape",shape="Tagging,TagSet,Tag",
/// model_path="services/service-com-amazonaws-s3-amazons3/smithy-model/com-amazonaws-s3-amazons3.json")`):
/// the root is the `@httpPayload` member's own shape, the set holds its entries under its
/// member's `xmlName` (`Tag`), and a tag's key and value target strings, so both are LEAVES.
///
/// ONE table for the bucket's tag set and the object's: both operations carry the same container
/// (`PutBucketTaggingRequest$Tagging` and `PutObjectTaggingRequest$Tagging` target `Tagging`), so
/// neither may judge the document its own way.
pub const TAGGING_DOCUMENT_SCHEMA: &[(&str, &[&str])] = &[
    ("Tagging", &["TagSet"]),
    ("TagSet", &["Tag"]),
    ("Tag", &["Key", "Value"]),
];

/// The children [`TAGGING_DOCUMENT_SCHEMA`]'s containers REQUIRE.
///
/// Source: the same closure, whose `required` members are `Tagging$TagSet`, `Tag$Key` and
/// `Tag$Value`. The SET itself owes no entry: restXml spells a tag set with no tag as a
/// container with no child, and a write carrying one is how a caller takes every tag away.
///
/// The CONTAINER is not owed either, for the same reason: `Tagging$TagSet` is a LIST restXml
/// spells with a container of its own, so a document naming no container states a tag set with
/// no entries — exactly what a container spelled empty states, and what the codec reads either
/// of them as. S3 serves such a write (recorded behaviour), so the container's absence is a tag
/// set of none rather than a document that does not validate; what that empty set does to the
/// resource is judged where the set is read.
pub const TAGGING_DOCUMENT_REQUIRED_ELEMENTS: &[(&str, &str)] =
    &[("Tag", "Key"), ("Tag", "Value")];

/// The one child of [`TAGGING_DOCUMENT_SCHEMA`] a container may name MORE THAN ONCE: the tags of
/// the set, which are the closure's one LIST member.
pub const TAGGING_DOCUMENT_REPEATABLE_ELEMENTS: &[(&str, &str)] = &[("TagSet", "Tag")];

/// The tables above as the one schema a tag-set document is walked against.
const TAGGING_DOCUMENT: DocumentSchema = DocumentSchema {
    elements: TAGGING_DOCUMENT_SCHEMA,
    required: TAGGING_DOCUMENT_REQUIRED_ELEMENTS,
    repeatable: TAGGING_DOCUMENT_REPEATABLE_ELEMENTS,
    numeric: &[],
    repeats_that_agree: false,
};

/// Whether S3 would refuse the tag-set `document` for its SHAPE — the question
/// [`encryption_document_is_malformed`] answers for the default-encryption document, over the
/// schema both tag-set writes publish.
///
/// The CONTENTS are what is judged: the tag-set container's own NAME is not part of what this
/// payload's schema states, so a body whose root element names something else still states the
/// tag set its children spell and S3 carries the write out (recorded behaviour, for both tag-set
/// writes). Walked by [`document_contents_fault`] for that reason, where a document whose
/// container S3 does name is walked by [`document_fault`]; everything else about the document —
/// an element the schema does not declare where it arrived, a member of a tag named twice, a tag
/// naming none of the key or value it owes, and bytes no XML reader can walk — is judged exactly
/// as it is for every other document of this service.
#[must_use]
pub fn tagging_document_is_malformed(document: &[u8]) -> bool {
    document_contents_fault(&TAGGING_DOCUMENT, document).is_some()
}

/// Every element the published `Retention` schema declares, with the elements each one may
/// contain — the ROOT element first.
///
/// Source: the operation's own input (`smithy_query(query="operation",
/// operation="PutObjectRetention",
/// model_path="services/service-com-amazonaws-s3-amazons3/smithy-model/com-amazonaws-s3-amazons3.json")`
/// reports `Retention: {target: ObjectLockRetention, xmlName: "Retention"}`) and the
/// `ObjectLockRetention` closure: the root is spelled with the payload member's `xmlName`, the
/// event-hold period is its own container of two numbers, and the mode, the date and the hold are
/// LEAVES.
pub const RETENTION_DOCUMENT_SCHEMA: &[(&str, &[&str])] = &[
    (
        "Retention",
        &["Mode", "RetainUntilDate", "EventHold", "EventHoldDuration"],
    ),
    ("EventHoldDuration", &["Days", "Years"]),
];

/// The tables above as the one schema a `Retention` document is walked against.
///
/// Nothing is REQUIRED: every member of `ObjectLockRetention` is optional, so a container naming
/// none of them still validates against the published schema — what such a request asks of the
/// version is judged where the members are read, by the operation itself. Nothing is REPEATABLE:
/// the closure declares no list, so each declared child is a single member its document may state
/// once. `Days` and `Years` are MODELLED integers, so the codec binds them from the text itself
/// and no number is owed here.
const RETENTION_DOCUMENT: DocumentSchema = DocumentSchema {
    elements: RETENTION_DOCUMENT_SCHEMA,
    required: &[],
    repeatable: &[],
    numeric: &[],
    repeats_that_agree: false,
};

/// Whether S3 would refuse the `Retention` `document` for its SHAPE — the question
/// [`encryption_document_is_malformed`] answers for the default-encryption document, over this
/// one's own schema.
#[must_use]
pub fn retention_document_is_malformed(document: &[u8]) -> bool {
    document_fault(&RETENTION_DOCUMENT, document).is_some()
}
