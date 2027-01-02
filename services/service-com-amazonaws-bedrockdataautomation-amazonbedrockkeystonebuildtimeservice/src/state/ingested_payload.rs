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
//! The payload has to be the arm of that union the job's `operationType` PERFORMS whichever
//! spelling carried it ([`performed_member`]) — an upsert job carrying a delete payload
//! describes no upsert — and WHERE the mismatch is answered follows from which spelling it is
//! in: the request's own `inlinePayload` is the request stating a payload and an operation that
//! do not go together, so the submission is refused on input before a job exists
//! ([`inline_payload_is_unperformed`]), while an object's content is known only once the job
//! that reads it has been minted, so that job ingests nothing and settles failed.
//!
//! The model states no schema for the object's content, so the reading above is this
//! emulator's: the two members are two arms of one input, and the service has exactly one
//! reading of a payload, so the document is that payload as a client would have spelled it in
//! the request. What a request's `inlinePayload` carries has passed the request boundary's
//! constraint walk before any handler runs; a document read out of an object has passed
//! nothing, so every modelled constraint of the members it fills is checked HERE — by that
//! same walk, run against the same modelled shape ([`outside_the_modelled_payload`]), rather
//! than by a copy of the constraints kept beside it, which is how one spelling of the input
//! came to admit what the other refuses. A document outside them describes no payload this
//! service could have accepted inline either.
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
    VocabularyEntityInfo,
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
pub(super) const VOCABULARY_MEMBER: &str = "vocabulary";

/// How many entries one upsert payload carries: `UpsertEntitiesInfo` is `@length(min: 1, max:
/// 10)` (`smithy_query(query="shape",shape="InlinePayload")`).
///
/// The one constraint of the payload this module asks itself, because it sits on the UNION's
/// own member rather than on a structure the walk fills, and the walk that holds the filled
/// payload to the model ([`outside_the_modelled_payload`]) reaches a union's members only
/// through the structures under them. Every constraint of those structures — the delete arm's
/// own `entityIds` among them — comes from the model there, not from here.
const UPSERT_ENTRIES: RangeInclusive<usize> = 1..=10;

/// The first thing the modelled `InlinePayload` does not admit about `payload`, or `None` for
/// a payload inside every constraint the model states.
///
/// SINGLE HOME of every constraint the filled payload's own shapes carry — each string
/// member's `@length` AND its `@pattern`, each enum member's value set, each list's
/// `@length`, down the whole tree — because this is the very constraint walk the request
/// boundary runs over an `inlinePayload` before any handler sees it, run here against the same
/// modelled shape. A document a job reads is held to it for the reason the module states: a
/// value outside ANY of those constraints describes no payload this service could have
/// accepted inline either, and a walk of this module's own copy of half the constraints would
/// admit through the object spelling of the input what the inline spelling refuses.
fn outside_the_modelled_payload(payload: &InlinePayload) -> Option<String> {
    ::aws_smithy_schema_server::validate(payload, &InlinePayload::SCHEMA)
        .first()
        .map(::aws_smithy_schema_server::Violation::message)
}

/// The `InlinePayload` union member an `operationType` of `operation_type` PERFORMS, or `None`
/// for a value that performs neither (no value the modelled
/// `LibraryIngestionJobOperationType` states, since the constraint walk ahead of the handler
/// admits only its two).
///
/// SINGLE HOME of the pairing between the two modelled sets: `UpsertEntitiesInfo` describes
/// what an upsert PUTS IN and `DeleteEntitiesInfo` what a delete TAKES OUT
/// (`smithy_query(query="shape",shape="InlinePayload")`), so each operation performs exactly
/// one of the union's arms and the other describes no work it does. Both spellings of the
/// payload are held to this one reading — the `inlinePayload` the request itself carries
/// ([`performs`], asked of the submission before a job is minted) and a document read out of
/// an object ([`payload_of_document`]) — so the two cannot drift apart.
#[must_use]
pub fn performed_member(operation_type: &str) -> Option<&'static str> {
    match operation_type {
        UPSERT_OPERATION => Some(UPSERT_MEMBER),
        DELETE_OPERATION => Some(DELETE_MEMBER),
        _ => None,
    }
}

/// The `InlinePayload` union member `payload` carries, named as the model spells it.
#[must_use]
pub fn carried_member(payload: &InlinePayload) -> &'static str {
    match payload {
        InlinePayload::upsertEntitiesInfo(_) => UPSERT_MEMBER,
        InlinePayload::deleteEntitiesInfo(_) => DELETE_MEMBER,
    }
}

/// Whether `payload` is the arm an `operationType` of `operation_type` performs — the one
/// question that decides whether a submission describes any ingestion at all.
#[must_use]
pub fn performs(operation_type: &str, payload: &InlinePayload) -> bool {
    performed_member(operation_type) == Some(carried_member(payload))
}

/// Whether this submission carries an `inlinePayload` that is NOT the arm its `operationType`
/// performs.
///
/// Nothing in the model ties the two members together
/// (`smithy_query(query="shape",shape="InputConfiguration")` makes both optional and
/// `operationType` is a member of the request beside them), so the constraint walk ahead of the
/// handler cannot refuse the pair: only the service can say that the payload the REQUEST ITSELF
/// states is not the one the operation it names performs, and such a submission describes no
/// ingestion, so it is refused on input rather than accepted as a job that would apply nothing
/// ([`super::library_ingestion::INVALID_INGESTION_INPUT_MESSAGE`]). The out-of-line spelling
/// cannot be asked this here — the object has to be READ first — so a mismatch there settles
/// the job it was already minted for into its failed status instead ([`payload_of_document`]).
#[must_use]
pub fn inline_payload_is_unperformed(
    input_configuration: &InputConfiguration,
    operation_type: &str,
) -> bool {
    input_configuration
        .inline_payload
        .as_ref()
        .is_some_and(|payload| !performs(operation_type, payload))
}

/// What this job ingests, resolved from the `inputConfiguration` the submission carried.
///
/// The inline arm is the payload itself, already held to the arm its `operationType` performs:
/// a submission carrying the other arm is refused on input before anything is resolved
/// ([`inline_payload_is_unperformed`]). The `s3Object` arm is read out of the object the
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
        // The arm the job performs: a submission whose inline arm is not the one its
        // `operationType` performs is refused before this is reached, exactly as one naming no
        // source at all is, so every inline payload resolved here is one the job applies.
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
    if performed_member(operation_type) != Some(*arm) {
        return Err(format!(
            "it carries \"{arm}\", which is not the payload an operationType of \
             \"{operation_type}\" performs"
        ));
    }
    let payload = match *arm {
        UPSERT_MEMBER => InlinePayload::upsertEntitiesInfo(upsert_entries(carried)?),
        // The only other member `named` admits, the arm a delete performs.
        _ => InlinePayload::deleteEntitiesInfo(delete_info(carried)?),
    };
    // What the document SPELLS is read above — which members it carries, of which JSON types,
    // under the arm the job performs — and what the model ADMITS is asked of the payload that
    // reading filled, so no constraint of a member this walk fills is left to a copy of the
    // model kept here.
    if let Some(outside) = outside_the_modelled_payload(&payload) {
        return Err(outside);
    }
    Ok(payload)
}

/// The entries an upsert document carries, read as the modelled `UpsertEntitiesInfo`.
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
    Ok(UpsertEntityInfo::Vocabulary(VocabularyEntityInfo {
        entity_id: optional_text(vocabulary, "entityId", &at)?,
        description: optional_text(vocabulary, "description", &at)?,
        language: required_text(vocabulary, "language", &at)?,
        phrases: phrases(vocabulary.get("phrases"), &at)?,
    }))
}

/// The phrases one entry carries, read as the modelled `PhraseList` of `Phrase`.
fn phrases(carried: Option<&Value>, at: &str) -> Result<Vec<Phrase>, String> {
    let listed = carried
        .ok_or_else(|| format!("{at} carries no \"phrases\""))?
        .as_array()
        .ok_or_else(|| format!("{at}'s \"phrases\" is not a JSON list"))?;
    listed
        .iter()
        .enumerate()
        .map(|(index, phrase)| {
            let at = format!("{at}'s phrase {index}");
            let members = phrase
                .as_object()
                .ok_or_else(|| format!("{at} is not a JSON object"))?;
            Ok(Phrase {
                text: required_text(members, "text", &at)?,
                display_as_text: optional_text(members, "displayAsText", &at)?,
            })
        })
        .collect()
}

/// What a delete document takes out, read as the modelled `DeleteEntitiesInfo`.
fn delete_info(carried: &Value) -> Result<DeleteEntitiesInfo, String> {
    let members = carried
        .as_object()
        .ok_or_else(|| format!("\"{DELETE_MEMBER}\" is not a JSON object"))?;
    let listed = members
        .get("entityIds")
        .ok_or_else(|| format!("\"{DELETE_MEMBER}\" carries no \"entityIds\""))?
        .as_array()
        .ok_or_else(|| format!("\"{DELETE_MEMBER}\"'s \"entityIds\" is not a JSON list"))?;
    let mut entity_ids = Vec::with_capacity(listed.len());
    for (index, id) in listed.iter().enumerate() {
        let text = id
            .as_str()
            .ok_or_else(|| format!("id {index} is not a JSON string"))?;
        entity_ids.push(text.to_string());
    }
    Ok(DeleteEntitiesInfo { entity_ids })
}

/// An optional string member of a document object.
///
/// A member present but carrying something other than a string is a document fault rather than
/// an absent member: the model says what that member is. What the value may SAY is the
/// model's own walk to answer ([`outside_the_modelled_payload`]).
fn optional_text(
    members: &Map<String, Value>,
    member: &str,
    at: &str,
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
    Ok(Some(text.to_string()))
}

/// A required string member of a document object: one the modelled shape declares `@required`,
/// so a document carrying none fills no payload at all.
fn required_text(members: &Map<String, Value>, member: &str, at: &str) -> Result<String, String> {
    let text = members
        .get(member)
        .ok_or_else(|| format!("{at} carries no \"{member}\""))?
        .as_str()
        .ok_or_else(|| format!("{at}'s \"{member}\" is not a JSON string"))?;
    Ok(text.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The published ceilings of the string members an upsert entry carries, written out so
    /// each row says what it tests
    /// (`smithy_query(query="shape",shape="EntityId,EntityDescription,PhraseText")`:
    /// `EntityId` is `@length(min: 1, max: 128)`, `EntityDescription` `@length(min: 0, max:
    /// 300)`, `PhraseText` and `PhraseDisplayAsText` `@length(min: 1, max: 256)`).
    const ENTITY_ID_MAX: usize = 128;
    const DESCRIPTION_MAX: usize = 300;
    const PHRASE_TEXT_MAX: usize = 256;

    /// A source document whose single entry carries `description`, and whose single phrase
    /// carries `text` and `display_as_text`.
    fn entry_with(
        description: Option<&str>,
        text: &str,
        display_as_text: Option<&str>,
    ) -> Vec<u8> {
        let mut phrase = ::serde_json::json!({ "text": text });
        if let Some(display_as_text) = display_as_text {
            phrase["displayAsText"] = ::serde_json::json!(display_as_text);
        }
        let mut vocabulary = ::serde_json::json!({
            "entityId": "vocab-1",
            "language": "EN",
            "phrases": [phrase],
        });
        if let Some(description) = description {
            vocabulary["description"] = ::serde_json::json!(description);
        }
        ::serde_json::json!({ "upsertEntitiesInfo": [{ "vocabulary": vocabulary }] })
            .to_string()
            .into_bytes()
    }

    /// RULE: a string member a source document fills is held to EVERY constraint its modelled
    /// shape carries — its `@pattern` as much as its `@length` — so a value one spelling of
    /// the input refuses describes no payload in the other either.
    ///
    /// The rows span each constrained string member of the payload and what its own pattern
    /// generalises over. `EntityDescription`'s is a character class, so its rows walk the
    /// classes of character a value can be built from — ASCII letters and digits, the
    /// punctuation and accented, ligature, currency and symbol characters the class names,
    /// scripts outside it (Cyrillic, CJK, Latin letters it does not name) and an emoji — none
    /// of which the issue's own case cited beyond one; `PhraseText` and `PhraseDisplayAsText`
    /// carry `.+`, which admits any script and refuses only a value made of nothing but line
    /// breaks. Each member is tested at its published ceiling and one character past it too,
    /// so neither constraint is read as standing in for the other.
    #[test]
    fn a_document_s_members_are_held_to_their_modelled_pattern_as_well_as_their_length() {
        // (case, the document, whether it describes a payload)
        let rows: Vec<(&str, Vec<u8>, bool)> = vec![
            (
                "a description of ASCII letters, digits and spaces",
                entry_with(Some("a mockingbird 2"), "mockingbird", None),
                true,
            ),
            (
                "the empty description the modelled minimum admits",
                entry_with(Some(""), "mockingbird", None),
                true,
            ),
            (
                "a description of the ASCII punctuation the class names",
                entry_with(
                    Some("!\"#$%'&()*+,-./:;=?@[\\]^_`{|}~><"),
                    "mockingbird",
                    None,
                ),
                true,
            ),
            (
                "a description of the accented, ligature, currency and symbol characters the \
                 class names",
                entry_with(Some("Œuvre café ¡Olé! €5 ✓ ±3µ ẞ ⑆"), "mockingbird", None),
                true,
            ),
            (
                "a description at the ceiling of the modelled length",
                entry_with(Some(&"d".repeat(DESCRIPTION_MAX)), "mockingbird", None),
                true,
            ),
            (
                "a description one character over the ceiling",
                entry_with(Some(&"d".repeat(DESCRIPTION_MAX + 1)), "mockingbird", None),
                false,
            ),
            (
                "a description in Cyrillic, a script the class does not name",
                entry_with(Some("описание"), "mockingbird", None),
                false,
            ),
            (
                "a description in CJK, a script the class does not name",
                entry_with(Some("説明"), "mockingbird", None),
                false,
            ),
            (
                "a description carrying a Latin letter the class does not name",
                entry_with(Some("Ćwiczenie"), "mockingbird", None),
                false,
            ),
            (
                "a description carrying an emoji",
                entry_with(Some("a bird 🙂"), "mockingbird", None),
                false,
            ),
            (
                "a description inside the class but for one character at its end",
                entry_with(Some("a mockingbird\u{2122}\u{5b57}"), "mockingbird", None),
                false,
            ),
            (
                "a phrase text in Cyrillic, which the phrase pattern admits",
                entry_with(None, "акме", None),
                true,
            ),
            (
                "a phrase text at the ceiling of the modelled length",
                entry_with(None, &"p".repeat(PHRASE_TEXT_MAX), None),
                true,
            ),
            (
                "a phrase text one character over the ceiling",
                entry_with(None, &"p".repeat(PHRASE_TEXT_MAX + 1), None),
                false,
            ),
            (
                "a phrase text carrying a line break beside other characters",
                entry_with(None, "mimus\npolyglottos", None),
                true,
            ),
            (
                "a phrase text of nothing but a line break",
                entry_with(None, "\n", None),
                false,
            ),
            (
                "a phrase text of nothing but line breaks",
                entry_with(None, "\n\n\n", None),
                false,
            ),
            (
                "a displayAsText of nothing but a line break",
                entry_with(None, "mockingbird", Some("\n")),
                false,
            ),
            (
                "a displayAsText one character over the ceiling",
                entry_with(None, "mockingbird", Some(&"p".repeat(PHRASE_TEXT_MAX + 1))),
                false,
            ),
            (
                "a displayAsText at the ceiling of the modelled length",
                entry_with(None, "mockingbird", Some(&"p".repeat(PHRASE_TEXT_MAX))),
                true,
            ),
            (
                "an entityId at the ceiling of the modelled length",
                upsert_document(&"a".repeat(ENTITY_ID_MAX), "EN"),
                true,
            ),
            (
                "an entityId one character over the ceiling",
                upsert_document(&"a".repeat(ENTITY_ID_MAX + 1), "EN"),
                false,
            ),
            (
                "an entityId carrying a character its pattern does not admit",
                upsert_document("vocab.1", "EN"),
                false,
            ),
        ];
        for (case, document, describes_one) in rows {
            let parsed = payload_of_document(&document, UPSERT_OPERATION);
            assert_eq!(
                parsed.is_ok(),
                describes_one,
                "case {case:?}: expected describes_a_payload={describes_one}, got {parsed:?}"
            );
            if let Err(reason) = parsed {
                assert!(
                    !reason.trim().is_empty(),
                    "case {case:?}: a refusal must say why, got {reason:?}"
                );
            }
        }
    }

    /// RULE: the ids a delete document names are held to the same modelled `EntityId` as the
    /// `entityId` an upsert entry carries, each of them, whichever position it sits in.
    #[test]
    fn every_id_a_delete_document_names_is_held_to_the_modelled_entity_id() {
        // (case, the ids the document names, whether it describes a payload)
        let rows: Vec<(&str, Vec<String>, bool)> = vec![
            (
                "ids the pattern admits",
                vec!["vocab-1".to_string(), "VOCAB_2".to_string()],
                true,
            ),
            (
                "an id at the ceiling of the modelled length",
                vec!["a".repeat(ENTITY_ID_MAX)],
                true,
            ),
            (
                "an id one character over the ceiling",
                vec!["a".repeat(ENTITY_ID_MAX + 1)],
                false,
            ),
            (
                "a second id carrying a character the pattern does not admit",
                vec!["vocab-1".to_string(), "vocab.2".to_string()],
                false,
            ),
            (
                "the last of several ids carrying one in Cyrillic",
                vec![
                    "vocab-1".to_string(),
                    "vocab-2".to_string(),
                    "словарь".to_string(),
                ],
                false,
            ),
        ];
        for (case, entity_ids, describes_one) in rows {
            let document = ::serde_json::json!({
                "deleteEntitiesInfo": { "entityIds": entity_ids },
            })
            .to_string()
            .into_bytes();
            let parsed = payload_of_document(&document, DELETE_OPERATION);
            assert_eq!(
                parsed.is_ok(),
                describes_one,
                "case {case:?}: expected describes_a_payload={describes_one}, got {parsed:?}"
            );
        }
    }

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

    /// The object spelling of `payload`: the document a job reads the same arm out of.
    fn document_of(payload: &InlinePayload) -> Vec<u8> {
        let carried = match payload {
            InlinePayload::upsertEntitiesInfo(_) => ::serde_json::json!([{ "vocabulary": {
                "entityId": "vocab-1",
                "language": "EN",
                "phrases": [{ "text": "mockingbird" }],
            } }]),
            InlinePayload::deleteEntitiesInfo(_) => {
                ::serde_json::json!({ "entityIds": ["vocab-1"] })
            }
        };
        let mut members = Map::new();
        members.insert(carried_member(payload).to_string(), carried);
        Value::Object(members).to_string().into_bytes()
    }

    /// The inline payload carrying the union's upsert arm.
    fn upsert_payload() -> InlinePayload {
        InlinePayload::upsertEntitiesInfo(vec![UpsertEntityInfo::Vocabulary(
            VocabularyEntityInfo {
                entity_id: Some("vocab-1".to_string()),
                description: None,
                language: "EN".to_string(),
                phrases: vec![Phrase {
                    text: "mockingbird".to_string(),
                    display_as_text: None,
                }],
            },
        )])
    }

    /// The inline payload carrying the union's delete arm.
    fn delete_payload() -> InlinePayload {
        InlinePayload::deleteEntitiesInfo(DeleteEntitiesInfo {
            entity_ids: vec!["vocab-1".to_string()],
        })
    }

    /// RULE: the payload a job ingests is the arm of the modelled union its `operationType`
    /// performs — an upsert performs the entries an upsert puts in, a delete the ids it takes
    /// out — and no other arm, whichever member of the input carried it.
    ///
    /// The rows are the whole cross product of the modelled
    /// `LibraryIngestionJobOperationType` value set
    /// (`smithy_query(query="shape",shape="LibraryIngestionJobOperationType")` -> `["UPSERT",
    /// "DELETE"]`) with the `InlinePayload` union's two arms, plus a value outside that set.
    #[test]
    fn each_operation_performs_exactly_one_arm_of_the_payload() {
        // (case, operationType, the payload, whether that operation performs it)
        let rows: Vec<(&str, &str, InlinePayload, bool)> = vec![
            (
                "an upsert job carrying the upsert arm",
                UPSERT_OPERATION,
                upsert_payload(),
                true,
            ),
            (
                "an upsert job carrying the delete arm",
                UPSERT_OPERATION,
                delete_payload(),
                false,
            ),
            (
                "a delete job carrying the delete arm",
                DELETE_OPERATION,
                delete_payload(),
                true,
            ),
            (
                "a delete job carrying the upsert arm",
                DELETE_OPERATION,
                upsert_payload(),
                false,
            ),
            (
                "an operation outside the modelled value set",
                "REPLACE",
                upsert_payload(),
                false,
            ),
        ];
        for (case, operation_type, payload, performed) in rows {
            assert_eq!(
                performs(operation_type, &payload),
                performed,
                "case {case:?}: expected performs to answer {performed}, got {:?} for the \
                 operation's member {:?}",
                carried_member(&payload),
                performed_member(operation_type)
            );
            // The submission carrying that payload INLINE is refused exactly when the arm is
            // not the one performed, and the object spelling asks the same question of a
            // document carrying that arm.
            let configuration = InputConfiguration {
                s3_object: None,
                inline_payload: Some(payload.clone()),
            };
            assert_eq!(
                inline_payload_is_unperformed(&configuration, operation_type),
                !performed,
                "case {case:?}: expected the submission to be {} its inline arm, got the \
                 opposite for {configuration:?}",
                if performed { "admitted over" } else { "refused over" }
            );
            let document = document_of(&payload);
            assert_eq!(
                payload_of_document(&document, operation_type).is_ok(),
                performed,
                "case {case:?}: the object spelling of that payload must answer alike, got \
                 {:?}",
                payload_of_document(&document, operation_type)
            );
        }
    }

    /// RULE: a submission names an input object only where that object is the payload's source,
    /// so a request carrying an inline payload carries no unperformed arm to refuse whatever
    /// else it names.
    #[test]
    fn a_submission_with_no_inline_payload_has_no_arm_to_refuse() {
        let object = crate::ops::types::S3Object {
            s3_uri: "s3://input-bucket/entities.json".to_string(),
            version: None,
        };
        // (case, the configuration)
        let rows: Vec<(&str, InputConfiguration)> = vec![
            (
                "a submission reading an object",
                InputConfiguration {
                    s3_object: Some(object.clone()),
                    inline_payload: None,
                },
            ),
            ("a submission naming no source at all", InputConfiguration::default()),
        ];
        for (case, configuration) in rows {
            for operation_type in [UPSERT_OPERATION, DELETE_OPERATION] {
                assert!(
                    !inline_payload_is_unperformed(&configuration, operation_type),
                    "case {case:?} as {operation_type}: expected no inline arm to refuse, got a \
                     refusal for {configuration:?}"
                );
            }
        }
        // The arm beside an inline payload is still read as the inline one, so the pair is
        // refused on the INLINE arm alone.
        let both = InputConfiguration {
            s3_object: Some(object),
            inline_payload: Some(delete_payload()),
        };
        assert!(
            inline_payload_is_unperformed(&both, UPSERT_OPERATION),
            "case \"both arms, the inline one unperformed\": expected the submission refused \
             over its inline arm, got none for {both:?}"
        );
        assert!(
            !inline_payload_is_unperformed(&both, DELETE_OPERATION),
            "case \"both arms, the inline one performed\": expected the submission admitted, \
             got a refusal for {both:?}"
        );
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
                upsert_document(&"a".repeat(ENTITY_ID_MAX), "EN"),
                UPSERT_OPERATION,
                true,
            ),
            (
                "an entityId one character over the ceiling",
                upsert_document(&"a".repeat(ENTITY_ID_MAX + 1), "EN"),
                UPSERT_OPERATION,
                false,
            ),
            (
                "a description one character over the ceiling",
                ::serde_json::json!({
                    "upsertEntitiesInfo": [{
                        "vocabulary": {
                            "description": "d".repeat(DESCRIPTION_MAX + 1),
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
                            "phrases": [{ "text": "p".repeat(PHRASE_TEXT_MAX + 1) }],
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
