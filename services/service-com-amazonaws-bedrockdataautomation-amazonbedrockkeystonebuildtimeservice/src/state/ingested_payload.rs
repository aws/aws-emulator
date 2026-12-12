// SPDX-License-Identifier: CC0-1.0

//! What one ingestion job INGESTS: the payload resolved from its `inputConfiguration` at the
//! instant the submission was accepted, which is what the entity fold applies when the job's
//! completion falls due ([`super::library_entities`]).
//!
//! RULE. The modelled `InputConfiguration`
//! (`smithy_query(query="shape",shape="InputConfiguration")`) carries the SAME payload in
//! either of two spellings: `inlinePayload`, the `InlinePayload` union in the request itself,
//! and `s3Object`, an Amazon S3 object the job reads that payload out of. A job therefore
//! ingests what its source describes whichever spelling carried it — the object is the
//! out-of-line form of the one modelled payload, so its bytes are read as that union's own
//! `restJson1` JSON — and a job whose source this service could not read as a payload ingests
//! NOTHING and reaches its failed status saying so, rather than reporting a success that left
//! the library unchanged.
//!
//! The model states no schema for the object's content, so the reading above is this
//! emulator's: the two members are two arms of one input, and the service has exactly one
//! reading of a payload, so the document is that payload as a client would have spelled it in
//! the request. What a request's `inlinePayload` carries has passed the request boundary's
//! constraint walk before any handler runs; a document read out of an object has passed
//! nothing, so every modelled constraint of the members it fills is checked HERE — a document
//! outside them describes no payload this service could have accepted inline either.
//!
//! The object's bytes are parsed by the maintained JSON reader this crate already depends on
//! (`serde_json`): nothing here reads JSON itself. What this module does is fill the modelled
//! payload from that document, bounded in every direction a caller controls — at most
//! [`MAX_SOURCE_BYTES`] are read at all, and the walk below descends the fixed depth the
//! modelled payload has rather than recursing on anything the document carries.
//!
//! The object is read over the in-process hop every cross-service call of an emulated service
//! is made over ([`::service_common::s3_object_read`]), which opens no socket, resolves no
//! name and reaches nothing outside this process: an object a caller staged with `PutObject`
//! is the object this read serves. Whether the location names an object the store holds at all
//! is asked BEFORE the job is minted ([`super::ingestion_locations`]), so a submission naming
//! an object nothing holds is refused rather than accepted as a job that must fail.

use ::std::ops::RangeInclusive;

use ::serde_json::{Map, Value};
use ::smithy_server_runtime::EmbeddedEmulator;

use super::library_entities::DELETE_OPERATION;
use super::library_entity_types::UPSERT_OPERATION;
use crate::ops::types::{
    DeleteEntitiesInfo, InlinePayload, InputConfiguration, Phrase, UpsertEntityInfo,
    VocabularyEntityInfo, LANGUAGE_VALUES,
};

/// What one stored job ingests when the clock makes its completion due.
#[derive(Debug, Clone)]
pub enum IngestedPayload {
    /// The payload the job applies: the arm the submission carried inline, or the one the
    /// object it named carried.
    Applied(InlinePayload),
    /// The job's source could not be read as a payload, so the job applies nothing and
    /// reaches its failed status carrying this `errorType` and `errorMessage`
    /// (`smithy_query(query="shape",shape="DataAutomationLibraryIngestionJob")` models both
    /// as free-form strings).
    Unreadable {
        error_type: String,
        error_message: String,
    },
}

impl IngestedPayload {
    /// The payload this job applies, or `None` for a job whose source could not be read.
    #[must_use]
    pub fn applied(&self) -> Option<&InlinePayload> {
        match self {
            Self::Applied(payload) => Some(payload),
            Self::Unreadable { .. } => None,
        }
    }

    /// The `errorType` and `errorMessage` a job whose source could not be read reports once
    /// it has settled, or `None` for a job that ingests a payload.
    #[must_use]
    pub fn failure(&self) -> Option<(&str, &str)> {
        match self {
            Self::Applied(_) => None,
            Self::Unreadable {
                error_type,
                error_message,
            } => Some((error_type.as_str(), error_message.as_str())),
        }
    }

    /// The failure of a job whose source document the store SERVED and which describes no
    /// payload: the fault is in what the request pointed at, so it is reported under the name
    /// of the modelled exception for an input that does not validate.
    #[must_use]
    fn invalid_document(reason: &str) -> Self {
        Self::Unreadable {
            error_type: INVALID_SOURCE_ERROR_TYPE.to_string(),
            error_message: format!("{INVALID_SOURCE_MESSAGE} {reason}"),
        }
    }

    /// The failure of a job whose source the store would not let it read.
    #[must_use]
    fn denied_source() -> Self {
        Self::Unreadable {
            error_type: DENIED_SOURCE_ERROR_TYPE.to_string(),
            error_message: DENIED_SOURCE_MESSAGE.to_string(),
        }
    }

    /// The failure of a job whose source could not be read at all: the object store answered
    /// something no object can be read through, or nothing answered the read.
    #[must_use]
    fn unreadable_source() -> Self {
        Self::Unreadable {
            error_type: UNREADABLE_SOURCE_ERROR_TYPE.to_string(),
            error_message: UNREADABLE_SOURCE_MESSAGE.to_string(),
        }
    }
}

/// The `errorType` of a job whose source document describes no payload: the name of the
/// modelled exception this service refuses an input it cannot validate with
/// (`smithy_query(query="operation",operation="InvokeDataAutomationLibraryIngestionJob")`
/// lists it among the operation's errors), which is the fault a document outside the modelled
/// constraints is.
pub const INVALID_SOURCE_ERROR_TYPE: &str = "ValidationException";

/// The fixed first sentence of that job's `errorMessage`; what follows it is WHICH part of the
/// document is outside the payload the model states, derived from the document itself.
pub const INVALID_SOURCE_MESSAGE: &str =
    "The object named by inputConfiguration.s3Object does not carry an ingestion payload:";

/// The `errorType` of a job whose source the object store would not serve, named after the
/// modelled exception for a denied request.
pub const DENIED_SOURCE_ERROR_TYPE: &str = "AccessDeniedException";

/// What that job reports: fixed text naming the member that carried the location, with nothing
/// of the request interpolated.
pub const DENIED_SOURCE_MESSAGE: &str =
    "The object named by inputConfiguration.s3Object could not be read: access was denied.";

/// The `errorType` of a job whose source could not be read at all, named after the modelled
/// exception for a fault on this service's own side.
pub const UNREADABLE_SOURCE_ERROR_TYPE: &str = "InternalServerException";

/// What that job reports: fixed text, for the same reason as [`DENIED_SOURCE_MESSAGE`].
pub const UNREADABLE_SOURCE_MESSAGE: &str =
    "The object named by inputConfiguration.s3Object could not be read.";

/// The most bytes of a source object this service reads.
///
/// THIS EMULATOR'S OWN CEILING, not a published limit: a delete payload is bounded by the
/// model (`EntityIdList` is `@length(1..1000)` of `EntityId` `@length(1..128)`), but
/// `VocabularyEntityInfo$phrases` carries only `@length(min: 1)`
/// (`smithy_query(query="shape",shape="VocabularyEntityInfo")`), so the document an upsert can
/// describe is bounded by nothing the model states. This sits far above the largest payload
/// the modelled bounds imply, and a document past it is reported as a source this service
/// could not read rather than buffered whole.
pub const MAX_SOURCE_BYTES: usize = 1 << 20;

/// The `InlinePayload` union member carrying the entries an upsert applies.
const UPSERT_MEMBER: &str = "upsertEntitiesInfo";

/// The `InlinePayload` union member carrying what a delete takes out.
const DELETE_MEMBER: &str = "deleteEntitiesInfo";

/// The single member of the modelled `UpsertEntityInfo` union
/// (`smithy_query(query="shape",shape="UpsertEntityInfo")`).
const VOCABULARY_MEMBER: &str = "vocabulary";

/// How many entries one upsert payload carries: `UpsertEntitiesInfo` is `@length(min: 1, max:
/// 10)`.
const UPSERT_ENTRIES: RangeInclusive<usize> = 1..=10;

/// How many ids one delete payload carries: `EntityIdList` is `@length(min: 1, max: 1000)`.
const DELETE_IDS: RangeInclusive<usize> = 1..=1000;

/// The modelled `EntityId` length (`@length(min: 1, max: 128)`).
const ENTITY_ID_LENGTH: RangeInclusive<usize> = 1..=128;

/// The modelled `EntityDescription` length (`@length(min: 0, max: 300)`).
const DESCRIPTION_LENGTH: RangeInclusive<usize> = 0..=300;

/// The modelled `PhraseText` and `PhraseDisplayAsText` length (`@length(min: 1, max: 256)`).
const PHRASE_TEXT_LENGTH: RangeInclusive<usize> = 1..=256;

/// How many phrases one entry carries: `PhraseList` is `@length(min: 1)` and states no
/// ceiling, so the only ceiling is what [`MAX_SOURCE_BYTES`] leaves room for.
const PHRASES_MIN: usize = 1;

/// What this job ingests, resolved from the `inputConfiguration` the submission carried.
///
/// The inline arm is the payload itself. The `s3Object` arm is read out of the object the
/// submission named, over this emulator's own Amazon S3, and the bytes are held to the
/// modelled payload ([`payload_of_document`]). A submission carrying BOTH arms ingests the
/// inline one: it is the payload the request itself states, and the object beside it describes
/// no second ingestion.
///
/// Awaited with no lock of this service's state held — it calls another emulated service — and
/// before the job is minted, so the record this stores is complete from the instant it exists:
/// every later read of the job, and every fold of the library's entities, is a pure function
/// of what is stored.
pub async fn resolve(
    callback: &EmbeddedEmulator,
    region: &str,
    input_configuration: &InputConfiguration,
    operation_type: &str,
) -> IngestedPayload {
    if let Some(payload) = input_configuration.inline_payload.as_ref() {
        return IngestedPayload::Applied(payload.clone());
    }
    let Some(object) = input_configuration.s3_object.as_ref() else {
        // Unreachable through the handler: a submission naming neither source is refused
        // before anything is resolved. Reported as a source that could not be read rather
        // than as a payload, because there is none.
        return IngestedPayload::unreadable_source();
    };
    let Some((bucket, key)) = ::service_common::s3_uri::object_address(&object.s3_uri) else {
        return IngestedPayload::unreadable_source();
    };
    let read = ::service_common::s3_object_read::read_object(
        callback,
        region,
        &bucket,
        &key,
        object.version.as_deref(),
        MAX_SOURCE_BYTES,
    )
    .await;
    match read {
        ::service_common::s3_object_read::ObjectRead::Served(bytes) => {
            match payload_of_document(&bytes, operation_type) {
                Ok(payload) => IngestedPayload::Applied(payload),
                Err(reason) => {
                    ::tracing::debug!(
                        reason = ?reason,
                        "an ingestion job's source object describes no ingestion payload"
                    );
                    IngestedPayload::invalid_document(&reason)
                }
            }
        }
        ::service_common::s3_object_read::ObjectRead::Denied => IngestedPayload::denied_source(),
        // Absent here is a source that went away between the resolution that admitted the
        // submission and this read: there is nothing to ingest either way.
        ::service_common::s3_object_read::ObjectRead::Absent
        | ::service_common::s3_object_read::ObjectRead::Unreadable
        | ::service_common::s3_object_read::ObjectRead::Unanswered => {
            IngestedPayload::unreadable_source()
        }
    }
}

/// The payload `document` describes for a job whose `operationType` is `operation_type`, or
/// WHY it describes none.
///
/// The document is the modelled `InlinePayload` union as `restJson1` spells it: a JSON object
/// carrying exactly one of the union's two members, which has to be the arm the job's
/// `operationType` performs — an upsert job reading a delete document describes no upsert —
/// with every member held to the constraint its modelled shape carries, since nothing else
/// has checked them.
pub fn payload_of_document(document: &[u8], operation_type: &str) -> Result<InlinePayload, String> {
    let value: Value = ::serde_json::from_slice(document)
        .map_err(|error| format!("it is not a JSON document ({error})"))?;
    let members = value
        .as_object()
        .ok_or_else(|| "its top level is not a JSON object".to_string())?;
    let named: Vec<(&str, &Value)> = [UPSERT_MEMBER, DELETE_MEMBER]
        .into_iter()
        .filter_map(|member| members.get(member).map(|carried| (member, carried)))
        .collect();
    let [(arm, carried)] = named.as_slice() else {
        return Err(format!(
            "it must carry exactly one of \"{UPSERT_MEMBER}\" and \"{DELETE_MEMBER}\""
        ));
    };
    match (*arm, operation_type) {
        (UPSERT_MEMBER, UPSERT_OPERATION) => {
            Ok(InlinePayload::upsertEntitiesInfo(upsert_entries(carried)?))
        }
        (DELETE_MEMBER, DELETE_OPERATION) => {
            Ok(InlinePayload::deleteEntitiesInfo(delete_info(carried)?))
        }
        (arm, operation_type) => Err(format!(
            "it carries \"{arm}\", which is not the payload an operationType of \
             \"{operation_type}\" performs"
        )),
    }
}

/// The entries an upsert document carries, held to the modelled `UpsertEntitiesInfo`.
fn upsert_entries(carried: &Value) -> Result<Vec<UpsertEntityInfo>, String> {
    let entries = carried
        .as_array()
        .ok_or_else(|| format!("\"{UPSERT_MEMBER}\" is not a JSON list"))?;
    if !UPSERT_ENTRIES.contains(&entries.len()) {
        return Err(format!(
            "\"{UPSERT_MEMBER}\" carries {} entries, outside the modelled {}..{}",
            entries.len(),
            UPSERT_ENTRIES.start(),
            UPSERT_ENTRIES.end()
        ));
    }
    entries
        .iter()
        .enumerate()
        .map(|(index, entry)| vocabulary_entry(entry, index))
        .collect()
}

/// One entry of an upsert document: the `UpsertEntityInfo` union's single arm, whose
/// `VocabularyEntityInfo` fills the entity the job upserts.
fn vocabulary_entry(entry: &Value, index: usize) -> Result<UpsertEntityInfo, String> {
    let at = format!("entry {index}");
    let members = entry
        .as_object()
        .ok_or_else(|| format!("{at} is not a JSON object"))?;
    if members.len() != 1 || !members.contains_key(VOCABULARY_MEMBER) {
        return Err(format!(
            "{at} must carry the single member \"{VOCABULARY_MEMBER}\""
        ));
    }
    let vocabulary = members
        .get(VOCABULARY_MEMBER)
        .and_then(Value::as_object)
        .ok_or_else(|| format!("{at}'s \"{VOCABULARY_MEMBER}\" is not a JSON object"))?;
    let entity_id = optional_text(vocabulary, "entityId", &at, &ENTITY_ID_LENGTH)?;
    if let Some(entity_id) = entity_id.as_deref() {
        if !entity_id_is_well_formed(entity_id) {
            return Err(format!(
                "{at}'s \"entityId\" carries a character the modelled pattern does not admit"
            ));
        }
    }
    let language = required_text(vocabulary, "language", &at, None)?;
    if !LANGUAGE_VALUES.contains(&language.as_str()) {
        return Err(format!(
            "{at}'s \"language\" is not one of the languages the model admits"
        ));
    }
    Ok(UpsertEntityInfo::Vocabulary(VocabularyEntityInfo {
        entity_id,
        description: optional_text(vocabulary, "description", &at, &DESCRIPTION_LENGTH)?,
        language,
        phrases: phrases(vocabulary.get("phrases"), &at)?,
    }))
}

/// The phrases one entry carries, held to the modelled `PhraseList` and `Phrase`.
fn phrases(carried: Option<&Value>, at: &str) -> Result<Vec<Phrase>, String> {
    let listed = carried
        .ok_or_else(|| format!("{at} carries no \"phrases\""))?
        .as_array()
        .ok_or_else(|| format!("{at}'s \"phrases\" is not a JSON list"))?;
    if listed.len() < PHRASES_MIN {
        return Err(format!(
            "{at}'s \"phrases\" carries {} phrases, under the modelled minimum of \
             {PHRASES_MIN}",
            listed.len()
        ));
    }
    listed
        .iter()
        .enumerate()
        .map(|(index, phrase)| {
            let at = format!("{at}'s phrase {index}");
            let members = phrase
                .as_object()
                .ok_or_else(|| format!("{at} is not a JSON object"))?;
            Ok(Phrase {
                text: required_text(members, "text", &at, Some(&PHRASE_TEXT_LENGTH))?,
                display_as_text: optional_text(
                    members,
                    "displayAsText",
                    &at,
                    &PHRASE_TEXT_LENGTH,
                )?,
            })
        })
        .collect()
}

/// What a delete document takes out, held to the modelled `DeleteEntitiesInfo`.
fn delete_info(carried: &Value) -> Result<DeleteEntitiesInfo, String> {
    let members = carried
        .as_object()
        .ok_or_else(|| format!("\"{DELETE_MEMBER}\" is not a JSON object"))?;
    let listed = members
        .get("entityIds")
        .ok_or_else(|| format!("\"{DELETE_MEMBER}\" carries no \"entityIds\""))?
        .as_array()
        .ok_or_else(|| format!("\"{DELETE_MEMBER}\"'s \"entityIds\" is not a JSON list"))?;
    if !DELETE_IDS.contains(&listed.len()) {
        return Err(format!(
            "\"{DELETE_MEMBER}\" carries {} ids, outside the modelled {}..{}",
            listed.len(),
            DELETE_IDS.start(),
            DELETE_IDS.end()
        ));
    }
    let mut entity_ids = Vec::with_capacity(listed.len());
    for (index, id) in listed.iter().enumerate() {
        let text = id
            .as_str()
            .ok_or_else(|| format!("id {index} is not a JSON string"))?;
        if !ENTITY_ID_LENGTH.contains(&text.chars().count()) {
            return Err(format!(
                "id {index} is {} characters, outside the modelled {}..{}",
                text.chars().count(),
                ENTITY_ID_LENGTH.start(),
                ENTITY_ID_LENGTH.end()
            ));
        }
        if !entity_id_is_well_formed(text) {
            return Err(format!(
                "id {index} carries a character the modelled pattern does not admit"
            ));
        }
        entity_ids.push(text.to_string());
    }
    Ok(DeleteEntitiesInfo { entity_ids })
}

/// Whether `entity_id` is inside the modelled `EntityId` pattern
/// (`smithy_query(query="shape",shape="EntityId")`: `^[a-zA-Z0-9-_]+$`).
fn entity_id_is_well_formed(entity_id: &str) -> bool {
    !entity_id.is_empty()
        && entity_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// An optional string member of a document object, held to the modelled length of its member.
///
/// A member present but carrying something other than a string is a document fault rather than
/// an absent member: the model says what that member is.
fn optional_text(
    members: &Map<String, Value>,
    member: &str,
    at: &str,
    length: &RangeInclusive<usize>,
) -> Result<Option<String>, String> {
    let Some(carried) = members.get(member) else {
        return Ok(None);
    };
    if carried.is_null() {
        return Ok(None);
    }
    let text = carried
        .as_str()
        .ok_or_else(|| format!("{at}'s \"{member}\" is not a JSON string"))?;
    if !length.contains(&text.chars().count()) {
        return Err(format!(
            "{at}'s \"{member}\" is {} characters, outside the modelled {}..{}",
            text.chars().count(),
            length.start(),
            length.end()
        ));
    }
    Ok(Some(text.to_string()))
}

/// A required string member of a document object, held to the modelled length of its member
/// where that member carries one.
fn required_text(
    members: &Map<String, Value>,
    member: &str,
    at: &str,
    length: Option<&RangeInclusive<usize>>,
) -> Result<String, String> {
    let text = members
        .get(member)
        .ok_or_else(|| format!("{at} carries no \"{member}\""))?
        .as_str()
        .ok_or_else(|| format!("{at}'s \"{member}\" is not a JSON string"))?;
    if let Some(length) = length {
        if !length.contains(&text.chars().count()) {
            return Err(format!(
                "{at}'s \"{member}\" is {} characters, outside the modelled {}..{}",
                text.chars().count(),
                length.start(),
                length.end()
            ));
        }
    }
    Ok(text.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A source document carrying one upsert entry, spelled the way a request's
    /// `inlinePayload` carries it.
    fn upsert_document(entity_id: &str, language: &str) -> Vec<u8> {
        ::serde_json::json!({
            "upsertEntitiesInfo": [{
                "vocabulary": {
                    "entityId": entity_id,
                    "language": language,
                    "phrases": [{ "text": "mockingbird", "displayAsText": "Mockingbird" }],
                },
            }],
        })
        .to_string()
        .into_bytes()
    }

    /// RULE: a source document is the modelled payload a request's `inlinePayload` carries, so
    /// the entries it describes are the ones the job applies — with every member filled from
    /// the document.
    #[test]
    fn a_source_document_describes_the_payload_the_job_applies() {
        let document = ::serde_json::json!({
            "upsertEntitiesInfo": [
                {
                    "vocabulary": {
                        "entityId": "vocab-1",
                        "description": "a bird",
                        "language": "EN",
                        "phrases": [
                            { "text": "mockingbird", "displayAsText": "Mockingbird" },
                            { "text": "mimus polyglottos" },
                        ],
                    },
                },
                {
                    "vocabulary": {
                        "language": "DE",
                        "phrases": [{ "text": "nachtigall" }],
                    },
                },
            ],
        })
        .to_string()
        .into_bytes();
        let payload = payload_of_document(&document, UPSERT_OPERATION)
            .expect("case \"an upsert document\": the document describes a payload");
        let InlinePayload::upsertEntitiesInfo(entries) = payload else {
            panic!("case \"an upsert document\": expected the upsert arm, got {payload:?}");
        };
        assert_eq!(
            entries.len(),
            2,
            "case \"an upsert document\": expected both entries, got {entries:?}"
        );
        let UpsertEntityInfo::Vocabulary(first) = &entries[0];
        assert_eq!(
            (
                first.entity_id.as_deref(),
                first.description.as_deref(),
                first.language.as_str(),
                first.phrases.len(),
            ),
            (Some("vocab-1"), Some("a bird"), "EN", 2),
            "case \"the first entry\": expected the document's own members, got {first:?}"
        );
        assert_eq!(
            (
                first.phrases[0].text.as_str(),
                first.phrases[0].display_as_text.as_deref(),
                first.phrases[1].display_as_text.as_deref(),
            ),
            ("mockingbird", Some("Mockingbird"), None),
            "case \"the first entry's phrases\": expected the document's phrases, got {first:?}"
        );
        let UpsertEntityInfo::Vocabulary(second) = &entries[1];
        assert_eq!(
            (second.entity_id.as_deref(), second.language.as_str()),
            (None, "DE"),
            "case \"the second entry\": an entry naming no entityId carries none, got {second:?}"
        );

        let document = ::serde_json::json!({
            "deleteEntitiesInfo": { "entityIds": ["vocab-1", "vocab_2", "VOCAB-3"] },
        })
        .to_string()
        .into_bytes();
        let payload = payload_of_document(&document, DELETE_OPERATION)
            .expect("case \"a delete document\": the document describes a payload");
        let InlinePayload::deleteEntitiesInfo(info) = payload else {
            panic!("case \"a delete document\": expected the delete arm, got {payload:?}");
        };
        assert_eq!(
            info.entity_ids,
            vec![
                "vocab-1".to_string(),
                "vocab_2".to_string(),
                "VOCAB-3".to_string()
            ],
            "case \"a delete document\": expected the document's ids, got {info:?}"
        );
    }

    /// RULE: a document outside the payload the model states describes NO payload, so the job
    /// reading it ingests nothing.
    ///
    /// The rows span the document's form (not JSON, not an object, no arm, both arms, an arm
    /// the `operationType` does not perform), each modelled constraint of the members it fills
    /// (the entry count at both published bounds and one past each, the entry union's single
    /// member, a `language` outside the modelled enum, an `entityId` outside the pattern and
    /// one past its length, a `description` past its length, an absent or empty `phrases`, a
    /// phrase text past its length) and the delete arm's own ids.
    #[test]
    fn a_document_outside_the_modelled_payload_describes_none() {
        let phrase = ::serde_json::json!([{ "text": "mockingbird" }]);
        // (case, the document, the job's operationType, whether it describes a payload)
        let rows: Vec<(&str, Vec<u8>, &str, bool)> = vec![
            (
                "an upsert document for an upsert job",
                upsert_document("vocab-1", "EN"),
                UPSERT_OPERATION,
                true,
            ),
            (
                "a language the model admits beside the first",
                upsert_document("vocab-1", "HK"),
                UPSERT_OPERATION,
                true,
            ),
            (
                "an upsert document read by a delete job",
                upsert_document("vocab-1", "EN"),
                DELETE_OPERATION,
                false,
            ),
            (
                "bytes that are no JSON document",
                b"not a document at all".to_vec(),
                UPSERT_OPERATION,
                false,
            ),
            (
                "a truncated JSON document",
                b"{\"upsertEntitiesInfo\": [{\"vocabulary\": {\"language\"".to_vec(),
                UPSERT_OPERATION,
                false,
            ),
            (
                "an empty document",
                Vec::new(),
                UPSERT_OPERATION,
                false,
            ),
            (
                "a JSON document whose top level is a list",
                b"[]".to_vec(),
                UPSERT_OPERATION,
                false,
            ),
            (
                "a document carrying neither arm",
                b"{\"entities\":[]}".to_vec(),
                UPSERT_OPERATION,
                false,
            ),
            (
                "a document carrying both arms",
                ::serde_json::json!({
                    "upsertEntitiesInfo": [{
                        "vocabulary": { "language": "EN", "phrases": phrase.clone() },
                    }],
                    "deleteEntitiesInfo": { "entityIds": ["vocab-1"] },
                })
                .to_string()
                .into_bytes(),
                UPSERT_OPERATION,
                false,
            ),
            (
                "an upsert document at the floor of the modelled entry count",
                entry_document(*UPSERT_ENTRIES.start()),
                UPSERT_OPERATION,
                true,
            ),
            (
                "an upsert document at the ceiling of the modelled entry count",
                entry_document(*UPSERT_ENTRIES.end()),
                UPSERT_OPERATION,
                true,
            ),
            (
                "an upsert document one entry over the ceiling",
                entry_document(*UPSERT_ENTRIES.end() + 1),
                UPSERT_OPERATION,
                false,
            ),
            (
                "an upsert document under the floor",
                entry_document(0),
                UPSERT_OPERATION,
                false,
            ),
            (
                "an entry carrying a member the union does not declare",
                ::serde_json::json!({
                    "upsertEntitiesInfo": [{
                        "person": { "language": "EN", "phrases": phrase.clone() },
                    }],
                })
                .to_string()
                .into_bytes(),
                UPSERT_OPERATION,
                false,
            ),
            (
                "a language outside the modelled enum",
                upsert_document("vocab-1", "ZZ"),
                UPSERT_OPERATION,
                false,
            ),
            (
                "an entityId carrying a character the pattern does not admit",
                upsert_document("vocab 1", "EN"),
                UPSERT_OPERATION,
                false,
            ),
            (
                "an entityId at the ceiling of the modelled length",
                upsert_document(&"a".repeat(*ENTITY_ID_LENGTH.end()), "EN"),
                UPSERT_OPERATION,
                true,
            ),
            (
                "an entityId one character over the ceiling",
                upsert_document(&"a".repeat(*ENTITY_ID_LENGTH.end() + 1), "EN"),
                UPSERT_OPERATION,
                false,
            ),
            (
                "a description one character over the ceiling",
                ::serde_json::json!({
                    "upsertEntitiesInfo": [{
                        "vocabulary": {
                            "description": "d".repeat(*DESCRIPTION_LENGTH.end() + 1),
                            "language": "EN",
                            "phrases": phrase.clone(),
                        },
                    }],
                })
                .to_string()
                .into_bytes(),
                UPSERT_OPERATION,
                false,
            ),
            (
                "an entry carrying no phrases member",
                ::serde_json::json!({
                    "upsertEntitiesInfo": [{ "vocabulary": { "language": "EN" } }],
                })
                .to_string()
                .into_bytes(),
                UPSERT_OPERATION,
                false,
            ),
            (
                "an entry carrying an empty phrase list",
                ::serde_json::json!({
                    "upsertEntitiesInfo": [{
                        "vocabulary": { "language": "EN", "phrases": [] },
                    }],
                })
                .to_string()
                .into_bytes(),
                UPSERT_OPERATION,
                false,
            ),
            (
                "a phrase text one character over the ceiling",
                ::serde_json::json!({
                    "upsertEntitiesInfo": [{
                        "vocabulary": {
                            "language": "EN",
                            "phrases": [{ "text": "p".repeat(*PHRASE_TEXT_LENGTH.end() + 1) }],
                        },
                    }],
                })
                .to_string()
                .into_bytes(),
                UPSERT_OPERATION,
                false,
            ),
            (
                "a delete document for a delete job",
                ::serde_json::json!({ "deleteEntitiesInfo": { "entityIds": ["vocab-1"] } })
                    .to_string()
                    .into_bytes(),
                DELETE_OPERATION,
                true,
            ),
            (
                "a delete document read by an upsert job",
                ::serde_json::json!({ "deleteEntitiesInfo": { "entityIds": ["vocab-1"] } })
                    .to_string()
                    .into_bytes(),
                UPSERT_OPERATION,
                false,
            ),
            (
                "a delete document naming no id",
                ::serde_json::json!({ "deleteEntitiesInfo": { "entityIds": [] } })
                    .to_string()
                    .into_bytes(),
                DELETE_OPERATION,
                false,
            ),
            (
                "a delete document naming an id the pattern does not admit",
                ::serde_json::json!({ "deleteEntitiesInfo": { "entityIds": ["vocab 1"] } })
                    .to_string()
                    .into_bytes(),
                DELETE_OPERATION,
                false,
            ),
            (
                "a delete document carrying no entityIds",
                ::serde_json::json!({ "deleteEntitiesInfo": {} })
                    .to_string()
                    .into_bytes(),
                DELETE_OPERATION,
                false,
            ),
        ];
        for (case, document, operation_type, describes_one) in rows {
            let parsed = payload_of_document(&document, operation_type);
            assert_eq!(
                parsed.is_ok(),
                describes_one,
                "case {case:?}: expected describes_a_payload={describes_one}, got {parsed:?}"
            );
            // A document that describes none says WHY, so the job reading it can report it.
            if let Err(reason) = parsed {
                assert!(
                    !reason.trim().is_empty(),
                    "case {case:?}: a refusal must say why, got {reason:?}"
                );
            }
        }
    }

    /// A document carrying `entries` upsert entries, for the entry-count bounds above.
    fn entry_document(entries: usize) -> Vec<u8> {
        let listed: Vec<Value> = (0..entries)
            .map(|index| {
                ::serde_json::json!({
                    "vocabulary": {
                        "entityId": format!("vocab-{index}"),
                        "language": "EN",
                        "phrases": [{ "text": "mockingbird" }],
                    },
                })
            })
            .collect();
        ::serde_json::json!({ "upsertEntitiesInfo": listed })
            .to_string()
            .into_bytes()
    }

    /// RULE: a job whose source could not be read carries an `errorType` and an
    /// `errorMessage` saying so, and one that ingests a payload carries neither.
    #[test]
    fn only_a_job_that_could_not_read_its_source_carries_an_error() {
        let applied = IngestedPayload::Applied(InlinePayload::deleteEntitiesInfo(
            DeleteEntitiesInfo {
                entity_ids: vec!["vocab-1".to_string()],
            },
        ));
        assert!(
            applied.failure().is_none() && applied.applied().is_some(),
            "case \"a job that ingests a payload\": expected no failure, got {applied:?}"
        );
        // (case, the failure, the error type it reports)
        let rows: [(&str, IngestedPayload, &str); 3] = [
            (
                "a source document describing no payload",
                IngestedPayload::invalid_document("it is not a JSON document"),
                INVALID_SOURCE_ERROR_TYPE,
            ),
            (
                "a source the store would not serve",
                IngestedPayload::denied_source(),
                DENIED_SOURCE_ERROR_TYPE,
            ),
            (
                "a source that could not be read at all",
                IngestedPayload::unreadable_source(),
                UNREADABLE_SOURCE_ERROR_TYPE,
            ),
        ];
        for (case, failure, error_type) in rows {
            let reported = failure
                .failure()
                .unwrap_or_else(|| panic!("case {case:?}: expected a failure, got {failure:?}"));
            assert_eq!(
                reported.0, error_type,
                "case {case:?}: expected the error type {error_type:?}, got {reported:?}"
            );
            assert!(
                !reported.1.is_empty() && failure.applied().is_none(),
                "case {case:?}: expected a message and no payload, got {reported:?}"
            );
        }
    }
}
