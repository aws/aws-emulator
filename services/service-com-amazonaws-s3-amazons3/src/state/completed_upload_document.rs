// SPDX-License-Identifier: CC0-1.0

//! The schema the parts list a COMPLETION carries has to validate against before any of it is
//! read.
//!
//! `CompleteMultipartUpload`'s payload IS the container, and what it names decides which parts
//! the assembled object is composed of and which digest each of them is claimed to carry. A
//! codec reads an element it does not know by IGNORING it, so a document that misspells,
//! misnests or invents one — or that names a single member of a part twice — parses to a list
//! MISSING what that element was meant to carry, and the parsed input no longer says the caller
//! spelled it. What S3 answers such a document is that the document did not validate, not that
//! the part it parsed to cannot be found.
//!
//! The container's own NAME is not part of what this payload's schema states: a body whose root
//! element names something else still states the parts its children spell, and S3 resolves them
//! against the upload (recorded behaviour) — so the CONTENTS are what is judged here
//! ([`super::document_contents_fault`]).
//!
//! Read from the BYTES the request carried (`crate::service::wire::request_document`), which is
//! the only place an element the codec ignored still exists, and walked by the one reading of
//! that question this service has ([`super::document_fault`]) — the same walk every other
//! document of this service is judged by.

use super::*;

/// Every element the published parts-list schema declares, with the elements each one may
/// contain — the ROOT element FIRST.
///
/// Source: the `CompleteMultipartUpload` operation's closure
/// (`smithy_query(query="shape",shape="CompletedMultipartUpload,CompletedPart",
/// model_path="services/service-com-amazonaws-s3-amazons3/smithy-model/com-amazonaws-s3-amazons3.json")`):
/// the root is the `@httpPayload` member's own `xmlName` (`CompleteMultipartUpload`), its one
/// list member is `xmlFlattened` under the name `Part`, and each part's members are its entity
/// tag, its number and the ten `Checksum*` members, every one of which targets a plain string or
/// an integer and so is a LEAF.
pub const COMPLETED_UPLOAD_DOCUMENT_SCHEMA: &[(&str, &[&str])] = &[
    ("CompleteMultipartUpload", &["Part"]),
    (
        "Part",
        &[
            "ETag",
            "ChecksumCRC32",
            "ChecksumCRC32C",
            "ChecksumCRC64NVME",
            "ChecksumSHA1",
            "ChecksumSHA256",
            "ChecksumSHA512",
            "ChecksumMD5",
            "ChecksumXXHASH64",
            "ChecksumXXHASH3",
            "ChecksumXXHASH128",
            "PartNumber",
        ],
    ),
];

/// The one child of [`COMPLETED_UPLOAD_DOCUMENT_SCHEMA`] a container may name MORE THAN ONCE:
/// the parts of the list, which are its one LIST member.
///
/// Every member of a part is a single member of that structure, which a document may state once
/// — restXml writes a single member one element, so a second element of that name is a child the
/// published schema does not declare there a second time.
pub const COMPLETED_UPLOAD_DOCUMENT_REPEATABLE_ELEMENTS: &[(&str, &str)] =
    &[("CompleteMultipartUpload", "Part")];

/// The tables above as the one schema a completion's parts list is walked against.
///
/// Nothing is REQUIRED here: a list naming no `Part`, and a part naming neither its number nor
/// its tag, are refusals the operation itself answers — it tells a caller that carried NO
/// document to supply a parts list at all, which a schema refusal would not
/// (`crate::ops::complete_multipart_upload`).
const COMPLETED_UPLOAD_DOCUMENT: DocumentSchema = DocumentSchema {
    elements: COMPLETED_UPLOAD_DOCUMENT_SCHEMA,
    required: &[],
    repeatable: COMPLETED_UPLOAD_DOCUMENT_REPEATABLE_ELEMENTS,
    numeric: &[],
    repeats_that_agree: false,
};

/// Whether S3 would refuse the completion's parts list `document` for its SHAPE: an element the
/// published schema does not declare where it arrived, or a single member of a part named twice.
///
/// The root element's own NAME is not judged ([`document_contents_fault`]): see this module's
/// own header for why.
///
/// The refusal such a document earns is the one S3 answers every document that does not validate
/// ([`MALFORMED_XML_CODE`] at [`MALFORMED_XML_STATUS`], under that code's own FIXED published
/// sentence), so this reports WHETHER the document validates and the handler words the one
/// refusal — exactly as [`ownership_controls_document_is_malformed`] does.
#[must_use]
pub fn completed_upload_document_is_malformed(document: &[u8]) -> bool {
    document_contents_fault(&COMPLETED_UPLOAD_DOCUMENT, document).is_some()
}
