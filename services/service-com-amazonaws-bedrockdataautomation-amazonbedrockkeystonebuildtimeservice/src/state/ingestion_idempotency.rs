// SPDX-License-Identifier: CC0-1.0

//! What one `InvokeDataAutomationLibraryIngestionJob` `clientToken` says about the submission
//! carrying it.
//!
//! RULE. An `@idempotencyToken` is scoped to the REQUEST it first accepted
//! (`smithy_query(query="operation",operation="InvokeDataAutomationLibraryIngestionJob")`
//! marks `clientToken` `@idempotencyToken`): a call repeating that token with the same
//! parameters is a retry, and answers about the job the first call accepted rather than
//! accepting a second one; a call repeating it with DIFFERENT parameters is not a retry of
//! anything but a programming fault on the input, and is refused with the modelled
//! `ValidationException` (HTTP 400) and [`CLIENT_TOKEN_MISMATCH_MESSAGE`] — minting and
//! storing nothing, so the entities it named stay unresolvable and the library keeps
//! listing only the jobs it accepted. A call carrying no token is always a new submission:
//! the token is the retry key, so a request without one states no retry.
//!
//! WHICH parameters: every member of the submission except the token itself
//! ([`SubmissionIdentity`]), because each of them is part of the work the first call
//! accepted — the library it ingests into, the entity and operation types, the payload or
//! the object it reads, where it writes, whether it notifies, and the tags the job carries.
//! The identity is read off the STORED job for the accepted call and off the REQUEST for
//! the one being served, through the one projection below, so the two readings of "the same
//! request" cannot drift apart and nothing has to be stored twice.

use ::serde_json::{json, Value};

use super::library_ingestion::DataAutomationLibraryIngestionJobRecord;
use super::ComAmazonawsBedrockdataautomationAmazonbedrockkeystonebuildtimeserviceState as ServiceState;
use crate::ops::types::{
    InlinePayload, InputConfiguration, InvokeDataAutomationLibraryIngestionJobInput,
    NotificationConfiguration, OutputConfiguration, Tag, UpsertEntityInfo,
};

/// What a submission reusing a token that was already spent on a DIFFERENT submission is
/// answered with.
///
/// RECORDED behaviour for this error class, and entirely FIXED text: the sentence names
/// neither the token, nor the member that differed, nor anything else taken from the request
/// or from state — so it is spelled here once and never formatted.
pub const CLIENT_TOKEN_MISMATCH_MESSAGE: &str = "ClientToken already sent with different parameters.";

/// What a submission's `clientToken` says about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenReplay {
    /// The submission carries no token, or one no live job of this store was accepted
    /// under: a new submission.
    New,
    /// A retry of the submission that minted this `jobArn`, carrying the same parameters.
    Replay(String),
    /// The token was already spent on a submission carrying different parameters.
    Mismatch,
}

/// The parameters one ingestion submission consists of: every member of the request but the
/// `clientToken` that keys it.
///
/// Borrowed rather than owned, so asking whether two submissions are the same request copies
/// nothing: both the request being served and the job a spent token resolves to are read
/// through this one projection.
#[derive(Debug)]
pub struct SubmissionIdentity<'submission> {
    pub library_arn: &'submission str,
    pub entity_type: &'submission str,
    pub operation_type: &'submission str,
    pub input_configuration: &'submission InputConfiguration,
    pub output_configuration: &'submission OutputConfiguration,
    pub notification_configuration: Option<&'submission NotificationConfiguration>,
    pub tags: &'submission [Tag],
}

impl<'submission> SubmissionIdentity<'submission> {
    /// The identity of the submission a request states.
    #[must_use]
    pub fn of_request(
        input: &'submission InvokeDataAutomationLibraryIngestionJobInput,
    ) -> Self {
        Self {
            library_arn: &input.library_arn,
            entity_type: &input.entity_type,
            operation_type: &input.operation_type,
            input_configuration: &input.input_configuration,
            output_configuration: &input.output_configuration,
            notification_configuration: input.notification_configuration.as_ref(),
            // A request carrying no `tags` carries the empty list, which is what the
            // accepted submission's record holds for it — so the two spellings of "no tags"
            // are one identity rather than two.
            tags: input.tags.as_deref().unwrap_or(&[]),
        }
    }

    /// The identity of the submission a STORED job was accepted for.
    #[must_use]
    pub fn of_record(record: &'submission DataAutomationLibraryIngestionJobRecord) -> Self {
        Self {
            library_arn: &record.library_arn,
            entity_type: &record.entity_type,
            operation_type: &record.operation_type,
            input_configuration: &record.input_configuration,
            output_configuration: &record.output_configuration,
            notification_configuration: record.notification_configuration.as_ref(),
            tags: &record.tags,
        }
    }

    /// This submission's parameters in one comparable value: equal exactly when two
    /// submissions state the same request.
    ///
    /// Every member is placed by POSITION rather than by name — this value is never served
    /// to a caller, it only ever answers "the same request?" — and an absent optional member
    /// is a null of its own, so omitting a member is never the same identity as filling it.
    #[must_use]
    pub fn fingerprint(&self) -> String {
        json!([
            self.library_arn,
            self.entity_type,
            self.operation_type,
            input_identity(self.input_configuration),
            self.output_configuration.s3_uri,
            self.notification_configuration
                .map(|configuration| configuration.event_bridge_configuration.event_bridge_enabled),
            self.tags
                .iter()
                .map(|tag| json!([tag.key, tag.value]))
                .collect::<Vec<Value>>(),
        ])
        .to_string()
    }
}

/// The identity of an `inputConfiguration`: both of the spellings the modelled shape carries,
/// each as its own position, so a submission reading an object is never the same request as
/// one carrying the payload inline.
fn input_identity(configuration: &InputConfiguration) -> Value {
    json!([
        configuration
            .s3_object
            .as_ref()
            .map(|object| json!([object.s3_uri, object.version])),
        configuration.inline_payload.as_ref().map(payload_identity),
    ])
}

/// The identity of an `inlinePayload`: the arm it carries, named as the model spells it
/// (`super::ingested_payload::carried_member`, the one home of that naming), and what that
/// arm describes.
fn payload_identity(payload: &InlinePayload) -> Value {
    let carried = super::ingested_payload::carried_member(payload);
    match payload {
        InlinePayload::upsertEntitiesInfo(entries) => json!([
            carried,
            entries.iter().map(upsert_identity).collect::<Vec<Value>>()
        ]),
        InlinePayload::deleteEntitiesInfo(info) => json!([carried, info.entity_ids]),
    }
}

/// The identity of one `UpsertEntityInfo` entry: its arm and every member of the entity it
/// describes, so two upserts of different entities — or of one entity with different phrases
/// — are different requests.
fn upsert_identity(entry: &UpsertEntityInfo) -> Value {
    match entry {
        UpsertEntityInfo::Vocabulary(info) => json!([
            super::ingested_payload::VOCABULARY_MEMBER,
            info.entity_id,
            info.description,
            info.language,
            info.phrases
                .iter()
                .map(|phrase| json!([phrase.text, phrase.display_as_text]))
                .collect::<Vec<Value>>(),
        ]),
    }
}

impl ServiceState {
    /// What `token` says about a submission whose parameters are `fingerprint`.
    ///
    /// The accepted submission is read back out of the job the token resolves to, so a token
    /// whose job this store no longer holds (its library was released, which drops both) says
    /// nothing about the submission being served: it is a new one.
    #[must_use]
    pub fn ingestion_token_replay(&self, token: Option<&str>, fingerprint: &str) -> TokenReplay {
        let Some(token) = token else {
            return TokenReplay::New;
        };
        let Some(job_arn) = self.ingestion_job_idempotency.get(token) else {
            return TokenReplay::New;
        };
        match self.ingestion_jobs.get(job_arn) {
            None => TokenReplay::New,
            Some(record)
                if SubmissionIdentity::of_record(record).fingerprint() == fingerprint =>
            {
                TokenReplay::Replay(record.job_arn.clone())
            }
            Some(_) => TokenReplay::Mismatch,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{
        DeleteEntitiesInfo, EventBridgeConfiguration, Phrase, S3Object, VocabularyEntityInfo,
    };
    use crate::state::ingested_payload::IngestedPayload;

    /// The library every case of this module submits against.
    const LIBRARY: &str =
        "arn:aws:bedrock:us-east-1:000000000000:data-automation-library/abcdefabcdef";

    /// One accepted submission, as `InvokeDataAutomationLibraryIngestionJob` leaves it: the
    /// upsert arm of the modelled payload, one vocabulary entity, and no tags.
    fn request() -> InvokeDataAutomationLibraryIngestionJobInput {
        InvokeDataAutomationLibraryIngestionJobInput {
            library_arn: LIBRARY.to_string(),
            client_token: Some("ingestionjobclienttoken0000000001".to_string()),
            input_configuration: InputConfiguration {
                s3_object: None,
                inline_payload: Some(InlinePayload::upsertEntitiesInfo(vec![
                    UpsertEntityInfo::Vocabulary(VocabularyEntityInfo {
                        entity_id: Some("thermocouple".to_string()),
                        description: None,
                        language: "EN".to_string(),
                        phrases: vec![Phrase {
                            text: "thermocouple".to_string(),
                            display_as_text: None,
                        }],
                    }),
                ])),
            },
            entity_type: "VOCABULARY".to_string(),
            operation_type: "UPSERT".to_string(),
            output_configuration: OutputConfiguration {
                s3_uri: "s3://bda-ingestion/output/".to_string(),
            },
            notification_configuration: None,
            tags: None,
        }
    }

    /// The job a submission of `input` minted, stored as the handler stores it.
    fn record(
        job_arn: &str,
        input: &InvokeDataAutomationLibraryIngestionJobInput,
    ) -> DataAutomationLibraryIngestionJobRecord {
        DataAutomationLibraryIngestionJobRecord {
            job_arn: job_arn.to_string(),
            library_arn: input.library_arn.clone(),
            entity_type: input.entity_type.clone(),
            operation_type: input.operation_type.clone(),
            input_configuration: input.input_configuration.clone(),
            payload: IngestedPayload::Unreadable {
                error_type: "ValidationException".to_string(),
                error_message: "nothing to ingest".to_string(),
            },
            output_configuration: input.output_configuration.clone(),
            notification_configuration: input.notification_configuration.clone(),
            creation_time: ::aws_smithy_types::DateTime::from_secs(0),
            completes_at: ::std::time::SystemTime::UNIX_EPOCH,
            completion_time: ::aws_smithy_types::DateTime::from_secs(0),
            tags: input.tags.clone().unwrap_or_default(),
        }
    }

    /// RULE: the identity covers EVERY member of the submission but the token — so a retry
    /// repeating the request fingerprints the same, and a call differing in any one member
    /// fingerprints differently, whichever member that is.
    #[test]
    fn the_identity_covers_every_member_of_the_submission_but_the_token() {
        let accepted = request();
        let baseline = SubmissionIdentity::of_request(&accepted).fingerprint();

        // (case, the submission the second call states) — each row differs from the accepted
        // one in exactly ONE member of the request.
        let mut rows: Vec<(&str, InvokeDataAutomationLibraryIngestionJobInput)> = Vec::new();

        let mut other_token = accepted.clone();
        other_token.client_token = Some("ingestionjobclienttoken0000000002".to_string());
        rows.push(("only the token differs", other_token));

        let mut other_library = accepted.clone();
        other_library.library_arn =
            "arn:aws:bedrock:us-east-1:000000000000:data-automation-library/0123456789ab"
                .to_string();
        rows.push(("another libraryArn", other_library));

        let mut other_entity_type = accepted.clone();
        other_entity_type.entity_type = "RECOGNIZED_PERSON".to_string();
        rows.push(("another entityType", other_entity_type));

        let mut other_operation = accepted.clone();
        other_operation.operation_type = "DELETE".to_string();
        other_operation.input_configuration.inline_payload = Some(
            InlinePayload::deleteEntitiesInfo(DeleteEntitiesInfo {
                entity_ids: vec!["thermocouple".to_string()],
            }),
        );
        rows.push(("another operationType and its payload arm", other_operation));

        let mut other_entity = accepted.clone();
        other_entity.input_configuration.inline_payload =
            Some(InlinePayload::upsertEntitiesInfo(vec![
                UpsertEntityInfo::Vocabulary(VocabularyEntityInfo {
                    entity_id: Some("pyrometer".to_string()),
                    description: None,
                    language: "EN".to_string(),
                    phrases: vec![Phrase {
                        text: "pyrometer".to_string(),
                        display_as_text: None,
                    }],
                }),
            ]));
        rows.push(("another entityId and phrases", other_entity));

        let mut more_phrases = accepted.clone();
        more_phrases.input_configuration.inline_payload =
            Some(InlinePayload::upsertEntitiesInfo(vec![
                UpsertEntityInfo::Vocabulary(VocabularyEntityInfo {
                    entity_id: Some("thermocouple".to_string()),
                    description: None,
                    language: "EN".to_string(),
                    phrases: vec![
                        Phrase {
                            text: "thermocouple".to_string(),
                            display_as_text: None,
                        },
                        Phrase {
                            text: "thermocouples".to_string(),
                            display_as_text: None,
                        },
                    ],
                }),
            ]));
        rows.push(("one more phrase", more_phrases));

        let mut described = accepted.clone();
        described.input_configuration.inline_payload =
            Some(InlinePayload::upsertEntitiesInfo(vec![
                UpsertEntityInfo::Vocabulary(VocabularyEntityInfo {
                    entity_id: Some("thermocouple".to_string()),
                    description: Some("a temperature probe".to_string()),
                    language: "EN".to_string(),
                    phrases: vec![Phrase {
                        text: "thermocouple".to_string(),
                        display_as_text: None,
                    }],
                }),
            ]));
        rows.push(("a description the accepted call omitted", described));

        let mut from_object = accepted.clone();
        from_object.input_configuration.inline_payload = None;
        from_object.input_configuration.s3_object = Some(S3Object {
            s3_uri: "s3://bda-ingestion/source.json".to_string(),
            version: None,
        });
        rows.push(("the object spelling of the input", from_object));

        let mut other_output = accepted.clone();
        other_output.output_configuration.s3_uri = "s3://bda-ingestion/elsewhere/".to_string();
        rows.push(("another outputConfiguration", other_output));

        let mut notified = accepted.clone();
        notified.notification_configuration = Some(NotificationConfiguration {
            event_bridge_configuration: EventBridgeConfiguration {
                event_bridge_enabled: true,
            },
        });
        rows.push(("a notificationConfiguration", notified));

        let mut tagged = accepted.clone();
        tagged.tags = Some(vec![Tag {
            key: "owner".to_string(),
            value: "metrology".to_string(),
        }]);
        rows.push(("a tag the accepted call did not carry", tagged));

        for (case, submission) in rows {
            let actual = SubmissionIdentity::of_request(&submission).fingerprint();
            let same_request = case == "only the token differs";
            if same_request {
                assert_eq!(
                    actual, baseline,
                    "case {case:?}: the token itself is not part of the request's identity, \
                     got {actual:?}"
                );
            } else {
                assert_ne!(
                    actual, baseline,
                    "case {case:?}: a submission differing in this member is a different \
                     request, got {actual:?}"
                );
            }
        }

        // A retry repeating the accepted request — built independently, not cloned — states
        // the same identity, and the STORED job it minted states it too.
        let retry = request();
        let retried = SubmissionIdentity::of_request(&retry).fingerprint();
        assert_eq!(
            retried, baseline,
            "case \"a retry of the accepted submission\": expected {baseline:?}, got \
             {retried:?}"
        );
        let stored = SubmissionIdentity::of_record(&record("job-arn", &accepted)).fingerprint();
        assert_eq!(
            stored, baseline,
            "case \"the job the accepted submission minted\": expected {baseline:?}, got \
             {stored:?}"
        );
    }

    /// RULE: the ledger replays a token only for the same request, refuses it for a
    /// different one, and says nothing about a token no live job was accepted under.
    #[test]
    fn a_token_replays_only_the_request_it_was_spent_on() {
        let accepted = request();
        let token = accepted.client_token.clone();
        let job_arn = "arn:aws:bedrock:us-east-1:000000000000:data-automation-library-ingestion-job/0000000000001";
        let mut store = ServiceState::default();
        store
            .ingestion_jobs
            .insert(job_arn.to_string(), record(job_arn, &accepted));
        store
            .ingestion_job_idempotency
            .insert(token.clone().expect("a token"), job_arn.to_string());

        let mut different = accepted.clone();
        different.output_configuration.s3_uri = "s3://bda-ingestion/elsewhere/".to_string();

        // (case, the token the call carries, the submission it states, what the token says)
        let rows: [(&str, Option<String>, &InvokeDataAutomationLibraryIngestionJobInput, TokenReplay); 4] = [
            (
                "the same token and the same parameters",
                token.clone(),
                &accepted,
                TokenReplay::Replay(job_arn.to_string()),
            ),
            (
                "the same token with different parameters",
                token.clone(),
                &different,
                TokenReplay::Mismatch,
            ),
            (
                "a token nothing was accepted under",
                Some("ingestionjobclienttoken0000000009".to_string()),
                &accepted,
                TokenReplay::New,
            ),
            ("no token at all", None, &different, TokenReplay::New),
        ];
        for (case, carried, submission, expected) in rows {
            let fingerprint = SubmissionIdentity::of_request(submission).fingerprint();
            let actual = store.ingestion_token_replay(carried.as_deref(), &fingerprint);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }

        // The token resolves through the JOB, so a store that no longer holds it — the
        // library it belonged to was released — says nothing about a later submission.
        store.ingestion_jobs.remove(job_arn);
        let fingerprint = SubmissionIdentity::of_request(&accepted).fingerprint();
        let actual = store.ingestion_token_replay(token.as_deref(), &fingerprint);
        assert_eq!(
            actual,
            TokenReplay::New,
            "case \"a token whose job this store no longer holds\": expected \
             {:?}, got {actual:?}",
            TokenReplay::New
        );
    }
}
