// SPDX-License-Identifier: CC0-1.0

//! The schema and the serializer for the BATCH-EVALUATION responses, whose timestamp members
//! carry a format the vendored derive cannot attach.
//!
//! WHY THIS MODULE EXISTS. `StartBatchEvaluationResponse$createdAt`,
//! `GetBatchEvaluationResponse$createdAt` / `$updatedAt` and
//! `BatchEvaluationSummary$createdAt` / `$updatedAt` each carry
//! `@timestampFormat("date-time")` on the MEMBER
//! (`smithy_query(query="operation",operation="StartBatchEvaluation,GetBatchEvaluation",model_path="services/service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore/smithy-model/com-amazonaws-bedrockagentcore-amazonbedrockagentcore.json")`
//! and `smithy_query(query="shape",shape="BatchEvaluationSummary")`), so on this service's
//! restJson1 wire each of those members is an RFC 3339 / ISO-8601 STRING.
//! `vendor/smithy-macros` never emits `.with_timestamp_format(..)` onto a member schema, so a
//! member the derive built went onto the wire as a bare epoch number — not even the modelled
//! JSON type, so an SDK deserializing it rejects or mis-parses the response. This is the same
//! gap, and the same compensation, as [`super::date_time_wire`], [`super::payment_intent_wire`]
//! and [`super::recommendation_wire`]: the batch-evaluation family is declared here rather
//! than beside them so each file holds one resource family's wire declarations.
//!
//! WHAT IS DELIBERATELY ABSENT, for the same reasons the sibling modules state: constraint
//! traits (the validating walk runs on operation INPUTS, and every shape here is
//! output-only), `with_list_member(..)` (read only by the XML codecs; this service's sole
//! protocol is restJson1) and `@jsonName`/`@xmlName` (no member below declares either, so
//! each one's wire name IS its Smithy member name). A `DeserializableStruct` impl is absent
//! for the two response shapes — an operation's `Output` only has to be serializable, and
//! nothing in this emulator reads a response back — and present for the summary, because it
//! is a MEMBER of a derived response's list and the derive asks its member shape for both
//! halves.
//!
//! Each member list below is the model's, member for member: same shape ids, same wire
//! names, same order (the member index is that position), same shape types.

use ::aws_smithy_schema::serde::{
    SerdeError, SerializableStruct, ShapeDeserializer, ShapeSerializer,
};
use ::aws_smithy_schema::traits::TimestampFormat;
use ::aws_smithy_schema::{Schema, ShapeId, ShapeType};
use ::aws_smithy_schema_server::{missing_member, DeserializableStruct};

use super::{
    BatchEvaluationSummary, EvaluationJobResults, Evaluator, GetBatchEvaluationOutput, Insight,
    StartBatchEvaluationOutput,
};

/// The namespace every shape of this service lives in.
const NS: &str = "com.amazonaws.bedrockagentcore";

/// One member schema of a batch-evaluation shape, named, typed and indexed as the model
/// orders it — exactly what `#[smithy_macros::smithy(shape = ...)]` emits for that member.
macro_rules! batch_evaluation_member {
    ($shape:literal, $name:literal, $ty:ident, $index:literal) => {
        Schema::new_member(
            ShapeId::from_static(
                concat!("com.amazonaws.bedrockagentcore#", $shape, "$", $name),
                NS,
                $name,
            ),
            ShapeType::$ty,
            $name,
            $index,
        )
    };
}

/// The same, for a member carrying `@timestampFormat("date-time")`: the one chain call the
/// vendored codegen omits is what puts the instant on the wire as a date-time string.
macro_rules! batch_evaluation_date_time_member {
    ($shape:literal, $name:literal, $index:literal) => {
        batch_evaluation_member!($shape, $name, Timestamp, $index)
            .with_timestamp_format(TimestampFormat::DateTime)
    };
}

impl StartBatchEvaluationOutput {
    pub const M_BATCH_EVALUATION_ID: Schema = batch_evaluation_member!(
        "StartBatchEvaluationResponse",
        "batchEvaluationId",
        String,
        0
    );

    pub const M_BATCH_EVALUATION_ARN: Schema = batch_evaluation_member!(
        "StartBatchEvaluationResponse",
        "batchEvaluationArn",
        String,
        1
    );

    pub const M_BATCH_EVALUATION_NAME: Schema = batch_evaluation_member!(
        "StartBatchEvaluationResponse",
        "batchEvaluationName",
        String,
        2
    );

    pub const M_EVALUATORS: Schema =
        batch_evaluation_member!("StartBatchEvaluationResponse", "evaluators", List, 3);

    pub const M_INSIGHTS: Schema =
        batch_evaluation_member!("StartBatchEvaluationResponse", "insights", List, 4);

    pub const M_STATUS: Schema =
        batch_evaluation_member!("StartBatchEvaluationResponse", "status", String, 5);

    /// Carries `@timestampFormat("date-time")`, hence the format the derive cannot attach.
    pub const M_CREATED_AT: Schema =
        batch_evaluation_date_time_member!("StartBatchEvaluationResponse", "createdAt", 6);

    pub const M_OUTPUT_CONFIG: Schema =
        batch_evaluation_member!("StartBatchEvaluationResponse", "outputConfig", Union, 7);

    pub const M_TAGS: Schema =
        batch_evaluation_member!("StartBatchEvaluationResponse", "tags", Map, 8);

    pub const M_KMS_KEY_ARN: Schema =
        batch_evaluation_member!("StartBatchEvaluationResponse", "kmsKeyArn", String, 9);

    pub const M_DESCRIPTION: Schema =
        batch_evaluation_member!("StartBatchEvaluationResponse", "description", String, 10);

    pub const SCHEMA: Schema = Schema::new_struct(
        ShapeId::from_static(
            "com.amazonaws.bedrockagentcore#StartBatchEvaluationResponse",
            NS,
            "StartBatchEvaluationResponse",
        ),
        ShapeType::Structure,
        &[
            &Self::M_BATCH_EVALUATION_ID,
            &Self::M_BATCH_EVALUATION_ARN,
            &Self::M_BATCH_EVALUATION_NAME,
            &Self::M_EVALUATORS,
            &Self::M_INSIGHTS,
            &Self::M_STATUS,
            &Self::M_CREATED_AT,
            &Self::M_OUTPUT_CONFIG,
            &Self::M_TAGS,
            &Self::M_KMS_KEY_ARN,
            &Self::M_DESCRIPTION,
        ],
    );
}

pub static START_BATCH_EVALUATION_OUTPUT_SCHEMA: &Schema = &StartBatchEvaluationOutput::SCHEMA;

impl SerializableStruct for StartBatchEvaluationOutput {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        s.write_string(
            &Self::M_BATCH_EVALUATION_ID,
            self.batch_evaluation_id.as_str(),
        )?;
        s.write_string(
            &Self::M_BATCH_EVALUATION_ARN,
            self.batch_evaluation_arn.as_str(),
        )?;
        s.write_string(
            &Self::M_BATCH_EVALUATION_NAME,
            self.batch_evaluation_name.as_str(),
        )?;
        if let Some(evaluators) = self.evaluators.as_ref() {
            s.write_list(&Self::M_EVALUATORS, &|list| {
                for evaluator in evaluators {
                    list.write_struct(&Evaluator::SCHEMA, evaluator)?;
                }
                Ok(())
            })?;
        }
        if let Some(insights) = self.insights.as_ref() {
            s.write_list(&Self::M_INSIGHTS, &|list| {
                for insight in insights {
                    list.write_struct(&Insight::SCHEMA, insight)?;
                }
                Ok(())
            })?;
        }
        s.write_string(&Self::M_STATUS, self.status.as_str())?;
        s.write_timestamp(&Self::M_CREATED_AT, &self.created_at)?;
        if let Some(output_config) = self.output_config.as_ref() {
            s.write_struct(&Self::M_OUTPUT_CONFIG, output_config)?;
        }
        if let Some(tags) = self.tags.as_ref() {
            s.write_map(&Self::M_TAGS, &|entries| {
                for (key, value) in tags {
                    entries.write_string(&Self::M_TAGS, key.as_str())?;
                    entries.write_string(&Self::M_TAGS, value.as_str())?;
                }
                Ok(())
            })?;
        }
        if let Some(kms_key_arn) = self.kms_key_arn.as_ref() {
            s.write_string(&Self::M_KMS_KEY_ARN, kms_key_arn.as_str())?;
        }
        if let Some(description) = self.description.as_ref() {
            s.write_string(&Self::M_DESCRIPTION, description.as_str())?;
        }
        Ok(())
    }
}

impl GetBatchEvaluationOutput {
    pub const M_BATCH_EVALUATION_ID: Schema =
        batch_evaluation_member!("GetBatchEvaluationResponse", "batchEvaluationId", String, 0);

    pub const M_BATCH_EVALUATION_ARN: Schema = batch_evaluation_member!(
        "GetBatchEvaluationResponse",
        "batchEvaluationArn",
        String,
        1
    );

    pub const M_BATCH_EVALUATION_NAME: Schema = batch_evaluation_member!(
        "GetBatchEvaluationResponse",
        "batchEvaluationName",
        String,
        2
    );

    pub const M_STATUS: Schema =
        batch_evaluation_member!("GetBatchEvaluationResponse", "status", String, 3);

    /// Carries `@timestampFormat("date-time")`, hence the format the derive cannot attach.
    pub const M_CREATED_AT: Schema =
        batch_evaluation_date_time_member!("GetBatchEvaluationResponse", "createdAt", 4);

    pub const M_EVALUATORS: Schema =
        batch_evaluation_member!("GetBatchEvaluationResponse", "evaluators", List, 5);

    pub const M_INSIGHTS: Schema =
        batch_evaluation_member!("GetBatchEvaluationResponse", "insights", List, 6);

    pub const M_DATA_SOURCE_CONFIG: Schema =
        batch_evaluation_member!("GetBatchEvaluationResponse", "dataSourceConfig", Union, 7);

    pub const M_OUTPUT_CONFIG: Schema =
        batch_evaluation_member!("GetBatchEvaluationResponse", "outputConfig", Union, 8);

    pub const M_EVALUATION_RESULTS: Schema = batch_evaluation_member!(
        "GetBatchEvaluationResponse",
        "evaluationResults",
        Structure,
        9
    );

    pub const M_INSIGHT_RESULTS: Schema =
        batch_evaluation_member!("GetBatchEvaluationResponse", "insightResults", List, 10);

    pub const M_FAILURE_ANALYSIS_RESULT: Schema = batch_evaluation_member!(
        "GetBatchEvaluationResponse",
        "failureAnalysisResult",
        Structure,
        11
    );

    pub const M_USER_INTENT_RESULT: Schema = batch_evaluation_member!(
        "GetBatchEvaluationResponse",
        "userIntentResult",
        Structure,
        12
    );

    pub const M_EXECUTION_SUMMARY_RESULT: Schema = batch_evaluation_member!(
        "GetBatchEvaluationResponse",
        "executionSummaryResult",
        Structure,
        13
    );

    pub const M_ERROR_DETAILS: Schema =
        batch_evaluation_member!("GetBatchEvaluationResponse", "errorDetails", List, 14);

    pub const M_DESCRIPTION: Schema =
        batch_evaluation_member!("GetBatchEvaluationResponse", "description", String, 15);

    /// Carries `@timestampFormat("date-time")`, hence the format the derive cannot attach.
    pub const M_UPDATED_AT: Schema =
        batch_evaluation_date_time_member!("GetBatchEvaluationResponse", "updatedAt", 16);

    pub const M_KMS_KEY_ARN: Schema =
        batch_evaluation_member!("GetBatchEvaluationResponse", "kmsKeyArn", String, 17);

    pub const M_DATASET_EXECUTION_DETAILS: Schema = batch_evaluation_member!(
        "GetBatchEvaluationResponse",
        "datasetExecutionDetails",
        Structure,
        18
    );

    pub const SCHEMA: Schema = Schema::new_struct(
        ShapeId::from_static(
            "com.amazonaws.bedrockagentcore#GetBatchEvaluationResponse",
            NS,
            "GetBatchEvaluationResponse",
        ),
        ShapeType::Structure,
        &[
            &Self::M_BATCH_EVALUATION_ID,
            &Self::M_BATCH_EVALUATION_ARN,
            &Self::M_BATCH_EVALUATION_NAME,
            &Self::M_STATUS,
            &Self::M_CREATED_AT,
            &Self::M_EVALUATORS,
            &Self::M_INSIGHTS,
            &Self::M_DATA_SOURCE_CONFIG,
            &Self::M_OUTPUT_CONFIG,
            &Self::M_EVALUATION_RESULTS,
            &Self::M_INSIGHT_RESULTS,
            &Self::M_FAILURE_ANALYSIS_RESULT,
            &Self::M_USER_INTENT_RESULT,
            &Self::M_EXECUTION_SUMMARY_RESULT,
            &Self::M_ERROR_DETAILS,
            &Self::M_DESCRIPTION,
            &Self::M_UPDATED_AT,
            &Self::M_KMS_KEY_ARN,
            &Self::M_DATASET_EXECUTION_DETAILS,
        ],
    );
}

pub static GET_BATCH_EVALUATION_OUTPUT_SCHEMA: &Schema = &GetBatchEvaluationOutput::SCHEMA;

impl SerializableStruct for GetBatchEvaluationOutput {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        s.write_string(
            &Self::M_BATCH_EVALUATION_ID,
            self.batch_evaluation_id.as_str(),
        )?;
        s.write_string(
            &Self::M_BATCH_EVALUATION_ARN,
            self.batch_evaluation_arn.as_str(),
        )?;
        s.write_string(
            &Self::M_BATCH_EVALUATION_NAME,
            self.batch_evaluation_name.as_str(),
        )?;
        s.write_string(&Self::M_STATUS, self.status.as_str())?;
        s.write_timestamp(&Self::M_CREATED_AT, &self.created_at)?;
        if let Some(evaluators) = self.evaluators.as_ref() {
            s.write_list(&Self::M_EVALUATORS, &|list| {
                for evaluator in evaluators {
                    list.write_struct(&Evaluator::SCHEMA, evaluator)?;
                }
                Ok(())
            })?;
        }
        if let Some(insights) = self.insights.as_ref() {
            s.write_list(&Self::M_INSIGHTS, &|list| {
                for insight in insights {
                    list.write_struct(&Insight::SCHEMA, insight)?;
                }
                Ok(())
            })?;
        }
        if let Some(data_source_config) = self.data_source_config.as_ref() {
            s.write_struct(&Self::M_DATA_SOURCE_CONFIG, data_source_config)?;
        }
        if let Some(output_config) = self.output_config.as_ref() {
            s.write_struct(&Self::M_OUTPUT_CONFIG, output_config)?;
        }
        if let Some(evaluation_results) = self.evaluation_results.as_ref() {
            s.write_struct(&Self::M_EVALUATION_RESULTS, evaluation_results)?;
        }
        if let Some(insight_results) = self.insight_results.as_ref() {
            s.write_list(&Self::M_INSIGHT_RESULTS, &|list| {
                for insight_result in insight_results {
                    list.write_struct(&super::InsightResult::SCHEMA, insight_result)?;
                }
                Ok(())
            })?;
        }
        if let Some(failure_analysis_result) = self.failure_analysis_result.as_ref() {
            s.write_struct(&Self::M_FAILURE_ANALYSIS_RESULT, failure_analysis_result)?;
        }
        if let Some(user_intent_result) = self.user_intent_result.as_ref() {
            s.write_struct(&Self::M_USER_INTENT_RESULT, user_intent_result)?;
        }
        if let Some(execution_summary_result) = self.execution_summary_result.as_ref() {
            s.write_struct(&Self::M_EXECUTION_SUMMARY_RESULT, execution_summary_result)?;
        }
        if let Some(error_details) = self.error_details.as_ref() {
            s.write_list(&Self::M_ERROR_DETAILS, &|list| {
                for detail in error_details {
                    list.write_string(&Self::M_ERROR_DETAILS, detail.as_str())?;
                }
                Ok(())
            })?;
        }
        if let Some(description) = self.description.as_ref() {
            s.write_string(&Self::M_DESCRIPTION, description.as_str())?;
        }
        if let Some(updated_at) = self.updated_at.as_ref() {
            s.write_timestamp(&Self::M_UPDATED_AT, updated_at)?;
        }
        if let Some(kms_key_arn) = self.kms_key_arn.as_ref() {
            s.write_string(&Self::M_KMS_KEY_ARN, kms_key_arn.as_str())?;
        }
        if let Some(details) = self.dataset_execution_details.as_ref() {
            s.write_struct(&Self::M_DATASET_EXECUTION_DETAILS, details)?;
        }
        Ok(())
    }
}

impl BatchEvaluationSummary {
    pub const M_BATCH_EVALUATION_ID: Schema =
        batch_evaluation_member!("BatchEvaluationSummary", "batchEvaluationId", String, 0);

    pub const M_BATCH_EVALUATION_ARN: Schema =
        batch_evaluation_member!("BatchEvaluationSummary", "batchEvaluationArn", String, 1);

    pub const M_BATCH_EVALUATION_NAME: Schema =
        batch_evaluation_member!("BatchEvaluationSummary", "batchEvaluationName", String, 2);

    pub const M_STATUS: Schema =
        batch_evaluation_member!("BatchEvaluationSummary", "status", String, 3);

    /// Carries `@timestampFormat("date-time")`, hence the format the derive cannot attach.
    pub const M_CREATED_AT: Schema =
        batch_evaluation_date_time_member!("BatchEvaluationSummary", "createdAt", 4);

    pub const M_DESCRIPTION: Schema =
        batch_evaluation_member!("BatchEvaluationSummary", "description", String, 5);

    pub const M_EVALUATORS: Schema =
        batch_evaluation_member!("BatchEvaluationSummary", "evaluators", List, 6);

    pub const M_INSIGHTS: Schema =
        batch_evaluation_member!("BatchEvaluationSummary", "insights", List, 7);

    pub const M_EVALUATION_RESULTS: Schema =
        batch_evaluation_member!("BatchEvaluationSummary", "evaluationResults", Structure, 8);

    pub const M_ERROR_DETAILS: Schema =
        batch_evaluation_member!("BatchEvaluationSummary", "errorDetails", List, 9);

    pub const M_KMS_KEY_ARN: Schema =
        batch_evaluation_member!("BatchEvaluationSummary", "kmsKeyArn", String, 10);

    /// Carries `@timestampFormat("date-time")`, hence the format the derive cannot attach.
    pub const M_UPDATED_AT: Schema =
        batch_evaluation_date_time_member!("BatchEvaluationSummary", "updatedAt", 11);

    pub const SCHEMA: Schema = Schema::new_struct(
        ShapeId::from_static(
            "com.amazonaws.bedrockagentcore#BatchEvaluationSummary",
            NS,
            "BatchEvaluationSummary",
        ),
        ShapeType::Structure,
        &[
            &Self::M_BATCH_EVALUATION_ID,
            &Self::M_BATCH_EVALUATION_ARN,
            &Self::M_BATCH_EVALUATION_NAME,
            &Self::M_STATUS,
            &Self::M_CREATED_AT,
            &Self::M_DESCRIPTION,
            &Self::M_EVALUATORS,
            &Self::M_INSIGHTS,
            &Self::M_EVALUATION_RESULTS,
            &Self::M_ERROR_DETAILS,
            &Self::M_KMS_KEY_ARN,
            &Self::M_UPDATED_AT,
        ],
    );
}

pub static BATCH_EVALUATION_SUMMARY_SCHEMA: &Schema = &BatchEvaluationSummary::SCHEMA;

impl SerializableStruct for BatchEvaluationSummary {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        s.write_string(
            &Self::M_BATCH_EVALUATION_ID,
            self.batch_evaluation_id.as_str(),
        )?;
        s.write_string(
            &Self::M_BATCH_EVALUATION_ARN,
            self.batch_evaluation_arn.as_str(),
        )?;
        s.write_string(
            &Self::M_BATCH_EVALUATION_NAME,
            self.batch_evaluation_name.as_str(),
        )?;
        s.write_string(&Self::M_STATUS, self.status.as_str())?;
        s.write_timestamp(&Self::M_CREATED_AT, &self.created_at)?;
        if let Some(description) = self.description.as_ref() {
            s.write_string(&Self::M_DESCRIPTION, description.as_str())?;
        }
        if let Some(evaluators) = self.evaluators.as_ref() {
            s.write_list(&Self::M_EVALUATORS, &|list| {
                for evaluator in evaluators {
                    list.write_struct(&Evaluator::SCHEMA, evaluator)?;
                }
                Ok(())
            })?;
        }
        if let Some(insights) = self.insights.as_ref() {
            s.write_list(&Self::M_INSIGHTS, &|list| {
                for insight in insights {
                    list.write_struct(&Insight::SCHEMA, insight)?;
                }
                Ok(())
            })?;
        }
        if let Some(evaluation_results) = self.evaluation_results.as_ref() {
            s.write_struct(&Self::M_EVALUATION_RESULTS, evaluation_results)?;
        }
        if let Some(error_details) = self.error_details.as_ref() {
            s.write_list(&Self::M_ERROR_DETAILS, &|list| {
                for detail in error_details {
                    list.write_string(&Self::M_ERROR_DETAILS, detail.as_str())?;
                }
                Ok(())
            })?;
        }
        if let Some(kms_key_arn) = self.kms_key_arn.as_ref() {
            s.write_string(&Self::M_KMS_KEY_ARN, kms_key_arn.as_str())?;
        }
        if let Some(updated_at) = self.updated_at.as_ref() {
            s.write_timestamp(&Self::M_UPDATED_AT, updated_at)?;
        }
        Ok(())
    }
}

impl DeserializableStruct for BatchEvaluationSummary {
    fn deserialize(d: &mut dyn ShapeDeserializer) -> Result<Self, SerdeError> {
        let mut batch_evaluation_id = None;
        let mut batch_evaluation_arn = None;
        let mut batch_evaluation_name = None;
        let mut status = None;
        let mut created_at = None;
        let mut description = None;
        let mut evaluators = None;
        let mut insights = None;
        let mut evaluation_results = None;
        let mut error_details = None;
        let mut kms_key_arn = None;
        let mut updated_at = None;
        d.read_struct(&Self::SCHEMA, &mut |member, d| {
            match member.member_index() {
                Some(0) => {
                    batch_evaluation_id = Some(d.read_string(&Self::M_BATCH_EVALUATION_ID)?);
                }
                Some(1) => {
                    batch_evaluation_arn = Some(d.read_string(&Self::M_BATCH_EVALUATION_ARN)?);
                }
                Some(2) => {
                    batch_evaluation_name = Some(d.read_string(&Self::M_BATCH_EVALUATION_NAME)?);
                }
                Some(3) => status = Some(d.read_string(&Self::M_STATUS)?),
                Some(4) => created_at = Some(d.read_timestamp(&Self::M_CREATED_AT)?),
                Some(5) => description = Some(d.read_string(&Self::M_DESCRIPTION)?),
                Some(6) => {
                    let mut read: Vec<Evaluator> = Vec::new();
                    d.read_list(&Self::M_EVALUATORS, &mut |element| {
                        read.push(Evaluator::deserialize(element)?);
                        Ok(())
                    })?;
                    evaluators = Some(read);
                }
                Some(7) => {
                    let mut read: Vec<Insight> = Vec::new();
                    d.read_list(&Self::M_INSIGHTS, &mut |element| {
                        read.push(Insight::deserialize(element)?);
                        Ok(())
                    })?;
                    insights = Some(read);
                }
                Some(8) => {
                    evaluation_results = Some(EvaluationJobResults::deserialize(d)?);
                }
                Some(9) => {
                    let mut read: Vec<String> = Vec::new();
                    d.read_list(&Self::M_ERROR_DETAILS, &mut |element| {
                        read.push(element.read_string(&Self::M_ERROR_DETAILS)?);
                        Ok(())
                    })?;
                    error_details = Some(read);
                }
                Some(10) => kms_key_arn = Some(d.read_string(&Self::M_KMS_KEY_ARN)?),
                Some(11) => updated_at = Some(d.read_timestamp(&Self::M_UPDATED_AT)?),
                _ => {}
            }
            Ok(())
        })?;
        Ok(Self {
            batch_evaluation_id: batch_evaluation_id
                .ok_or_else(|| missing_member("batchEvaluationId"))?,
            batch_evaluation_arn: batch_evaluation_arn
                .ok_or_else(|| missing_member("batchEvaluationArn"))?,
            batch_evaluation_name: batch_evaluation_name
                .ok_or_else(|| missing_member("batchEvaluationName"))?,
            status: status.ok_or_else(|| missing_member("status"))?,
            created_at: created_at.ok_or_else(|| missing_member("createdAt"))?,
            description,
            evaluators,
            insights,
            evaluation_results,
            error_details,
            kms_key_arn,
            updated_at,
        })
    }
}
