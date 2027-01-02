// SPDX-License-Identifier: CC0-1.0

//! The foundation-model CATALOGUE of [`super`]: the models this emulator publishes, what
//! each supports, the access state of each and the renderings the model and inference
//! profile surfaces report them through.

use super::*;
mod published_routing;
pub use published_routing::*;

/// How a per-model capability table is read for a model it does not name: the entry the
/// model's published LINE states. Here rather than in this file so one file holds one
/// concern; nothing it declares is part of the state surface, so it is not re-exported.
mod published_lines;
use published_lines::{line_publishes, line_published_value};

/// The TERMS a published model's agreement offer is made on. Here rather than in this file
/// so one file holds one concern; every name it declares is re-exported, so a handler still
/// reaches it as `crate::state::…`.
mod agreement_terms;
pub use agreement_terms::*;

/// What Amazon Bedrock publishes ABOUT a model — the prose of its catalogue page, the context
/// window it is published with, its release date and a canonical invocation of it — here for
/// the reason [`agreement_terms`] is, and re-exported the same way.
mod descriptions;
pub use descriptions::*;

/// One foundation model Amazon Bedrock offers, as this control plane reports it.
///
/// Every field is `&'static` because the catalog is PUBLISHED data rather than anything a
/// request brings into being: this service has no operation that creates a foundation
/// model, so these rows are the same for every account and no handler writes one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FoundationModel {
    /// `BedrockModelId` — the id every operation that names a base model names it by.
    pub model_id: &'static str,
    /// `BrandedName` (len 1..20) — the model's own name.
    pub model_name: &'static str,
    /// `BrandedName` (len 1..20) — the provider that publishes the model.
    pub provider_name: &'static str,
    /// The model LINE this model belongs to: the branded family name its provider publishes
    /// the model under ("Amazon Bedrock foundation models" groups each provider's models by
    /// family, and the model catalogue reports that family beside the model), with the
    /// per-model variant left off — the family of a model is what it shares with its
    /// siblings, so two sizes or two dated revisions of one line carry the same family.
    ///
    /// Stored rather than derived: a family is branded data, so it is published for the
    /// model rather than computable from its id.
    pub model_family: &'static str,
    /// `ModelModalityList` — what the model takes, each value out of `ModelModality`
    /// (`crate::ops::types::MODEL_MODALITY_VALUES`).
    pub input_modalities: &'static [&'static str],
    /// `ModelModalityList` — what the model produces, from the same value set.
    pub output_modalities: &'static [&'static str],
    /// Whether the model streams its response.
    pub response_streaming_supported: bool,
    /// `ModelCustomizationList` — the customizations the model supports, each value out of
    /// `ModelCustomization` (`crate::ops::types::MODEL_CUSTOMIZATION_VALUES`); empty for a
    /// model that supports none.
    pub customizations_supported: &'static [&'static str],
    /// `InferenceTypeList` — the inference types the model is offered under, each value out
    /// of `InferenceType` (`crate::ops::types::INFERENCE_TYPE_VALUES`).
    pub inference_types_supported: &'static [&'static str],
    /// The Amazon Bedrock FEATURES published for this model, each out of
    /// [`PUBLISHED_FEATURE_VALUES`].
    ///
    /// Every one of them is a feature Amazon Bedrock layers ON a model — caching a prompt
    /// prefix, routing a prompt between models, optimizing inference latency, running the
    /// model over a dataset — and each publishes the models it supports in its own
    /// "Supported models" table in the Amazon Bedrock User Guide. So it is a published
    /// per-model fact and NOT derivable from what the model does: two models with the same
    /// modalities, streaming and inference types differ here when the feature's table lists
    /// one and not the other, and a model no table lists supports none of them — a freshly
    /// offered model is exactly that case.
    pub features_supported: &'static [&'static str],
    /// `FoundationModelLifecycleStatus` — `ACTIVE` for a model that is available, `LEGACY`
    /// for one that is deprecated
    /// (`crate::ops::types::FOUNDATION_MODEL_LIFECYCLE_STATUS_VALUES`).
    pub lifecycle_status: &'static str,
    /// `FoundationModelLifecycle$startOfLifeTime` — "Launch time when the model first
    /// becomes available" (`smithy_query(query="shape",shape="FoundationModelLifecycle")`),
    /// as an RFC 3339 instant: the day AWS made the model available on Amazon Bedrock, taken
    /// from that model's launch, at midnight UTC because what is published for it is a day
    /// rather than an instant. Every offered model has one — a model that is offered has
    /// launched — so this is not an `Option`.
    pub start_of_life_time: &'static str,
    /// `FoundationModelLifecycle$legacyTime` and `$endOfLifeTime` — the legacy window AWS
    /// publishes for a deprecated model ([`LegacyWindow`]), carried by a row whose
    /// [`FoundationModel::lifecycle_status`] is [`LIFECYCLE_LEGACY`] and by no other: a
    /// model that is still available has entered no legacy state and is scheduled for no
    /// end of life, and an instant for one is not something to invent.
    pub legacy_window: Option<LegacyWindow>,
}

/// The legacy window AWS publishes for a deprecated base model ("Model lifecycle" in the
/// Amazon Bedrock User Guide): a model enters legacy state on one date and stops being
/// available on another, and a caller is expected to move off it in between.
///
/// The two instants travel together because they are two ends of ONE window: a model that
/// has entered legacy state has an end of life, and one that has not has neither.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LegacyWindow {
    /// `FoundationModelLifecycle$legacyTime` — "Time when the model enters legacy state"
    /// (`smithy_query(query="shape",shape="FoundationModelLifecycle")`), as RFC 3339.
    pub entered_at: &'static str,
    /// `FoundationModelLifecycle$endOfLifeTime` — "Time when the model is no longer
    /// available for use", the far end of the window, as RFC 3339.
    pub end_of_life_at: &'static str,
    /// `FoundationModelLifecycle$publicExtendedAccessTime` — the instant INSIDE the window at
    /// which the model stops being available to new callers and goes on being served to the
    /// callers already using it, as RFC 3339.
    ///
    /// An `Option` because it is published for the deprecated models AWS grants that extended
    /// access for and for no other: a model withdrawn from everyone at its end of life has no
    /// such instant, and one for it is not something to invent.
    pub public_extended_access_at: Option<&'static str>,
}

/// `ModelModality` — a model that takes text only.
pub(super) const IN_TEXT: &[&str] = &["TEXT"];
/// `ModelModality` — a model that takes text or an image.
pub(super) const IN_TEXT_AND_IMAGE: &[&str] = &["TEXT", "IMAGE"];
/// `ModelModality` — a model that takes text, an image or a VIDEO clip, which is what a
/// multimodal line published with video understanding takes.
pub(super) const IN_TEXT_IMAGE_AND_VIDEO: &[&str] = &["TEXT", "IMAGE", MODALITY_VIDEO];
/// `ModelModality` — a model that generates text.
pub(super) const OUT_TEXT: &[&str] = &["TEXT"];
/// `ModelModality` — a model that generates an image.
pub(super) const OUT_IMAGE: &[&str] = &["IMAGE"];
/// `ModelModality` — a model that generates a VIDEO clip.
pub(super) const OUT_VIDEO: &[&str] = &[MODALITY_VIDEO];
/// `ModelModality` — a model that produces an embedding vector.
pub(super) const OUT_EMBEDDING: &[&str] = &["EMBEDDING"];
/// `ModelModality` — a model that takes a SPOKEN turn, beside the text it is prompted with.
pub(super) const IN_SPEECH_AND_TEXT: &[&str] = &[MODALITY_SPEECH, "TEXT"];
/// `ModelModality` — a model that answers a SPOKEN turn, and the text that turn transcribes.
pub(super) const OUT_SPEECH_AND_TEXT: &[&str] = &[MODALITY_SPEECH, "TEXT"];
/// `InferenceType` — a model offered on demand only.
pub(super) const ON_DEMAND: &[&str] = &["ON_DEMAND"];
/// The inference type of a model Amazon Bedrock offers ONLY through a cross-region inference
/// profile: it is invoked by naming such a profile rather than the model itself, so neither
/// on-demand nor reserved capacity is offered over the model id.
///
/// `InferenceType` declares ON_DEMAND and PROVISIONED in this model copy
/// (`crate::ops::types::INFERENCE_TYPE_VALUES`) and no value for a model reached that way,
/// while the catalog publishes one for the models offered through a profile alone — RECORDED
/// behaviour, not modelled, like the capability members of a summary — so the value is
/// stated here and reported as published. A `byInferenceType` filter still accepts the two
/// values the enum declares and no other, because the validating walk runs on operation
/// INPUTS.
pub(super) const INFERENCE_PROFILE_ONLY: &[&str] = &[INFERENCE_TYPE_INFERENCE_PROFILE];
/// `inferenceTypesSupported` — the model is reached through a cross-region inference profile.
pub(super) const INFERENCE_TYPE_INFERENCE_PROFILE: &str = "INFERENCE_PROFILE";
/// `InferenceType` — the offering of a model id AWS sells RESERVED CAPACITY over.
///
/// Amazon Bedrock publishes a model's throughput offerings under SEPARATE model ids: the
/// base id is the one it serves on demand ("Amazon Bedrock base model IDs (on-demand
/// throughput)") and the version-and-context qualified id of the same model is the one a
/// Provisioned Throughput is bought over ("base model IDs (provisioned throughput)"). So a
/// row names the ONE offering its own id is published under — on demand, reserved capacity
/// or a cross-region inference profile ([`INFERENCE_PROFILE_ONLY`]) — and never two, and
/// `featuresSupported.provisionedThroughput` is published for the qualified row alone
/// ([`supports_provisioned_throughput`]).
pub(super) const PROVISIONED_CAPACITY: &[&str] = &[INFERENCE_TYPE_PROVISIONED];
/// `ModelCustomizationList` — a model no customization job accepts.
pub(super) const NO_CUSTOMIZATION: &[&str] = &[];
/// `ModelCustomization` — a model that can be fine-tuned on labelled data.
pub(super) const FINE_TUNING: &[&str] = &["FINE_TUNING"];
/// `ModelCustomization` — a model that accepts both fine-tuning and distillation.
pub(super) const FINE_TUNING_AND_DISTILLATION: &[&str] = &["FINE_TUNING", "DISTILLATION"];

/// The launch instant the OpenAI GPT-5.6 models were made available on Amazon Bedrock at.
///
/// Named because the three models of that line were launched TOGETHER — one announcement,
/// one instant — so their rows publish one value rather than three copies of it.
pub(super) const GPT_5_6_LAUNCH: &str = "2026-08-13T17:00:00Z";

/// Every Amazon Bedrock feature a catalog row can publish support for
/// ([`FoundationModel::features_supported`]), in the order a summary reports them.
///
/// Each one has its own "Supported models" table in the Amazon Bedrock User Guide, which is
/// what makes support for it a published per-model fact; the order here is that of the
/// feature names, so two rows list the features they share in the same order. The features a
/// summary reports out of a table of their own rather than off the row — a token count
/// ([`COUNT_TOKENS_MODELS`]), prompt optimization ([`PROMPT_OPTIMIZATION_MODELS`]) and the
/// batch-inference scopes ([`BATCH_INFERENCE_FEATURE_IN_REGION`],
/// [`BATCH_INFERENCE_FEATURE_CROSS_REGION`]) — are not among these values, because no row
/// carries them.
///
/// Batch inference is published per REGION SCOPE — a model a job may run where it is offered
/// is not thereby a model a job in another region may run — and a summary reports each scope
/// TWICE: once as whether a job accepts the model in it (`batchSupported`) and once as
/// whether the feature is offered for the model in it
/// (`featuresSupported.batchInference`). Two reports of ONE published fact cannot disagree,
/// so the scope's own published list is the single place it is stated
/// ([`model_batch_supported`], [`model_cross_region_batch_supported`]) and no row carries a
/// second copy of it.
pub const PUBLISHED_FEATURE_VALUES: &[&str] = &[
    FEATURE_INTELLIGENT_PROMPT_ROUTING,
    FEATURE_LATENCY_OPTIMIZATION,
    FEATURE_PROMPT_CACHING,
];

/// `featuresSupported` — no feature's table lists the model, which is where a freshly
/// offered model starts.
pub(super) const NO_FEATURES: &[&str] = &[];
/// `featuresSupported` — a model a prompt router routes to, and which no other feature's
/// table lists.
pub(super) const ROUTING_ONLY: &[&str] = &[FEATURE_INTELLIGENT_PROMPT_ROUTING];
/// `featuresSupported` — a model only prompt caching's table lists.
pub(super) const CACHING_ONLY: &[&str] = &[FEATURE_PROMPT_CACHING];
/// `featuresSupported` — a model a prompt router routes to, whose prompt prefix may be cached
/// and over which latency-optimized inference is offered: every feature a row can carry.
///
/// Prompt optimization is NOT among them: it is published in the feature's own
/// supported-models table ([`PROMPT_OPTIMIZATION_MODELS`]) rather than on a row, and so are
/// the batch-inference scopes ([`PUBLISHED_FEATURE_VALUES`]) — so a row that publishes every
/// feature a row can carry still says nothing about either.
pub(super) const ROUTING_CACHING_AND_LATENCY: &[&str] = &[
    FEATURE_INTELLIGENT_PROMPT_ROUTING,
    FEATURE_LATENCY_OPTIMIZATION,
    FEATURE_PROMPT_CACHING,
];
/// `FoundationModelLifecycleStatus` — the model is available.
pub(super) const LIFECYCLE_ACTIVE: &str = "ACTIVE";
/// `FoundationModelLifecycleStatus` — the model is deprecated: it is still offered and
/// still invocable, and callers are expected to move off it before its end of life. The
/// two values this enum carries are the two states an OFFERED model can be in; a model
/// past its end of life is no longer offered, so it is absent from this catalog rather
/// than carried in it under a status (see [`FOUNDATION_MODELS`]).
pub(super) const LIFECYCLE_LEGACY: &str = "LEGACY";

/// The legacy window this catalogue states for the generations it reports as deprecated: the
/// day they entered legacy state and the day they stop being available at all.
///
/// WHICH generations are deprecated is published — a deprecation is announced for a set of
/// models, and a row of this catalogue reports [`LIFECYCLE_LEGACY`] because its model is in
/// that set. The two instants of the window are this catalogue's own span rather than one AWS
/// states per model, and they are stated once for the set because the models an announcement
/// names enter legacy state together and are withdrawn together; a model deprecated on its own
/// carries the window stated for it ([`COHERE_COMMAND`] is such a row). Stated either way,
/// never derived: nothing computes an instant from a model id or from a launch.
pub(super) const PUBLISHED_LEGACY_WINDOW: LegacyWindow = LegacyWindow {
    entered_at: "2026-10-01T00:00:00Z",
    end_of_life_at: "2027-04-01T00:00:00Z",
    public_extended_access_at: None,
};

/// The same window for the deprecated models AWS grants PUBLIC EXTENDED ACCESS over: the
/// instant inside the legacy period from which the model goes on being served to the callers
/// already using it and is offered to nobody else. WHICH models that access is published for
/// is a published per-model fact — it is published for part of a deprecated catalogue rather
/// than for all of it, so the rows it is published for carry this window and every other row
/// of the same set carries [`PUBLISHED_LEGACY_WINDOW`] — while the instant itself is this
/// catalogue's span, read the way that window's is.
pub(super) const PUBLISHED_LEGACY_WINDOW_WITH_EXTENDED_ACCESS: LegacyWindow = LegacyWindow {
    entered_at: "2026-10-01T00:00:00Z",
    end_of_life_at: "2027-04-01T00:00:00Z",
    public_extended_access_at: Some("2027-01-01T00:00:00Z"),
};

/// A catalog row for a model that GENERATES TEXT: it answers with a turn of a conversation
/// and streams that answer, it is available, no customization job accepts it, and it is
/// offered on demand — which is what the catalog publishes for most of the models a client
/// converses with. The row of the qualified id AWS sells reserved capacity over is wrapped in
/// [`provisioned_capacity`].
pub(super) const fn text_model(
    model_id: &'static str,
    model_name: &'static str,
    provider_name: &'static str,
    model_family: &'static str,
    input_modalities: &'static [&'static str],
    features_supported: &'static [&'static str],
    start_of_life_time: &'static str,
) -> FoundationModel {
    FoundationModel {
        model_id,
        model_name,
        provider_name,
        model_family,
        input_modalities,
        output_modalities: OUT_TEXT,
        response_streaming_supported: true,
        customizations_supported: NO_CUSTOMIZATION,
        inference_types_supported: ON_DEMAND,
        features_supported,
        lifecycle_status: LIFECYCLE_ACTIVE,
        start_of_life_time,
        legacy_window: None,
    }
}

/// A catalog row for a model that carries a SPOKEN conversation: it takes a spoken turn
/// beside the text it is prompted with and answers with a spoken one, which is what a
/// speech-to-speech model is published as. The conversation runs as a stream in both
/// directions, so the model is available on demand and no customization job accepts it.
pub(super) const fn speech_model(
    model_id: &'static str,
    model_name: &'static str,
    provider_name: &'static str,
    model_family: &'static str,
    features_supported: &'static [&'static str],
    start_of_life_time: &'static str,
) -> FoundationModel {
    FoundationModel {
        model_id,
        model_name,
        provider_name,
        model_family,
        input_modalities: IN_SPEECH_AND_TEXT,
        output_modalities: OUT_SPEECH_AND_TEXT,
        response_streaming_supported: true,
        customizations_supported: NO_CUSTOMIZATION,
        inference_types_supported: ON_DEMAND,
        features_supported,
        lifecycle_status: LIFECYCLE_ACTIVE,
        start_of_life_time,
        legacy_window: None,
    }
}

/// A catalog row for a model that produces an EMBEDDING vector: a vector is no turn of a
/// conversation, so nothing it answers is streamed.
pub(super) const fn embedding_model(
    model_id: &'static str,
    model_name: &'static str,
    provider_name: &'static str,
    model_family: &'static str,
    input_modalities: &'static [&'static str],
    features_supported: &'static [&'static str],
    start_of_life_time: &'static str,
) -> FoundationModel {
    FoundationModel {
        model_id,
        model_name,
        provider_name,
        model_family,
        input_modalities,
        output_modalities: OUT_EMBEDDING,
        response_streaming_supported: false,
        customizations_supported: NO_CUSTOMIZATION,
        inference_types_supported: ON_DEMAND,
        features_supported,
        lifecycle_status: LIFECYCLE_ACTIVE,
        start_of_life_time,
        legacy_window: None,
    }
}

/// A catalog row for a model that produces an IMAGE: an image is answered in one piece, so
/// nothing it answers is streamed.
pub(super) const fn image_model(
    model_id: &'static str,
    model_name: &'static str,
    provider_name: &'static str,
    model_family: &'static str,
    input_modalities: &'static [&'static str],
    features_supported: &'static [&'static str],
    start_of_life_time: &'static str,
) -> FoundationModel {
    FoundationModel {
        model_id,
        model_name,
        provider_name,
        model_family,
        input_modalities,
        output_modalities: OUT_IMAGE,
        response_streaming_supported: false,
        customizations_supported: NO_CUSTOMIZATION,
        inference_types_supported: ON_DEMAND,
        features_supported,
        lifecycle_status: LIFECYCLE_ACTIVE,
        start_of_life_time,
        legacy_window: None,
    }
}

/// A catalog row for a model that generates a VIDEO CLIP: a clip takes minutes to generate
/// and is written to Amazon S3 rather than answered in a response body, which is what Amazon
/// Bedrock serves through an ASYNCHRONOUS invocation
/// ([`model_async_invoke_supported`]) — so nothing it answers is streamed and nothing it
/// answers arrives in one piece either.
pub(super) const fn video_model(
    model_id: &'static str,
    model_name: &'static str,
    provider_name: &'static str,
    model_family: &'static str,
    input_modalities: &'static [&'static str],
    features_supported: &'static [&'static str],
    start_of_life_time: &'static str,
) -> FoundationModel {
    FoundationModel {
        model_id,
        model_name,
        provider_name,
        model_family,
        input_modalities,
        output_modalities: OUT_VIDEO,
        response_streaming_supported: false,
        customizations_supported: NO_CUSTOMIZATION,
        inference_types_supported: ON_DEMAND,
        features_supported,
        lifecycle_status: LIFECYCLE_ACTIVE,
        start_of_life_time,
        legacy_window: None,
    }
}

/// The same row offered with PROVISIONED THROUGHPUT: the row of the id AWS sells reserved
/// capacity over ("Supported Regions and models for Provisioned Throughput"), which is what
/// `byInferenceType=PROVISIONED` narrows a listing to.
///
/// It REPLACES the on-demand offering rather than joining it ([`PROVISIONED_CAPACITY`]): the
/// two offerings of one model are published under two ids, so the row of an id names the one
/// its own id is sold under.
pub(super) const fn provisioned_capacity(model: FoundationModel) -> FoundationModel {
    FoundationModel {
        inference_types_supported: PROVISIONED_CAPACITY,
        ..model
    }
}

/// The same row, offered ONLY THROUGH A CROSS-REGION INFERENCE PROFILE: a model Amazon
/// Bedrock serves by naming such a profile rather than the model id, so the row publishes
/// [`INFERENCE_PROFILE_ONLY`] instead of an on-demand or reserved-capacity offering, and a
/// client reading the row knows to route its invocation through the profile.
pub(super) const fn inference_profile_only(model: FoundationModel) -> FoundationModel {
    FoundationModel {
        inference_types_supported: INFERENCE_PROFILE_ONLY,
        ..model
    }
}

/// The same row, publishing the CUSTOMIZATIONS the model's training variant accepts.
///
/// Amazon Bedrock publishes a customizable model under its TRAINING-QUALIFIED id — the
/// model id with its version and context-length qualifiers — and it is that id a
/// customization job names, so the customizations belong to the variant's row and the
/// on-demand row publishes none. One published model, two ids a client may address it by,
/// each publishing what it is offered for.
///
/// Only while the model still takes a customization, though: a deprecated model
/// ([`LIFECYCLE_LEGACY`]) accepts no new customization job, so no variant row is published
/// for one (see [`FOUNDATION_MODELS`]).
pub(super) const fn customizable(
    model: FoundationModel,
    customizations_supported: &'static [&'static str],
) -> FoundationModel {
    FoundationModel {
        customizations_supported,
        ..model
    }
}

/// The same row under ANOTHER published id of the same model: the
/// version-and-context-qualified id Amazon Bedrock publishes a model under beside its base
/// id, which is the id a Provisioned Throughput over the model names.
///
/// One published model addressed by two ids, so every published fact of the model — its
/// brand, what it takes and answers, the features published for it and the point of its
/// lifecycle it has reached — is the same on both rows. What differs is the id and the
/// OFFERING that id is published under: the qualified id is the one a Provisioned Throughput
/// is bought over ([`provisioned_capacity`]), which is why the base row it is derived from
/// goes on naming the on-demand offering alone. A deprecated model keeps its qualified row
/// for as long as the catalog offers it under that id: the id is how a client reaches
/// reserved capacity it already bought, which outlives the model's move into legacy state.
pub(super) const fn under_qualified_id(
    model: FoundationModel,
    model_id: &'static str,
) -> FoundationModel {
    provisioned_capacity(FoundationModel { model_id, ..model })
}

/// The same row with the lifecycle of a DEPRECATED model: it publishes
/// [`LIFECYCLE_LEGACY`] and the legacy window published for the model ([`LegacyWindow`]) —
/// when it entered the state, when it stops being offered to a caller that is not already
/// using it, and when it stops being available at all.
///
/// A wrapper for the reason [`provisioned_capacity`] is one: the move into legacy state
/// changes the lifecycle a row publishes and nothing else about the model, so every other
/// published fact of it is carried over rather than restated.
pub(super) const fn deprecated(
    model: FoundationModel,
    legacy_window: LegacyWindow,
) -> FoundationModel {
    FoundationModel {
        lifecycle_status: LIFECYCLE_LEGACY,
        legacy_window: Some(legacy_window),
        ..model
    }
}

/// The published row of the deprecated Cohere Command model, named so the catalog can
/// publish it under its base id and under the qualified id of the same model
/// ([`under_qualified_id`]) without holding two copies of its facts.
const COHERE_COMMAND: FoundationModel = FoundationModel {
    model_id: "cohere.command-text-v14",
    model_name: "Command",
    provider_name: "Cohere",
    model_family: "Command",
    input_modalities: IN_TEXT,
    output_modalities: OUT_TEXT,
    response_streaming_supported: true,
    customizations_supported: NO_CUSTOMIZATION,
    inference_types_supported: ON_DEMAND,
    features_supported: NO_FEATURES,
    lifecycle_status: LIFECYCLE_LEGACY,
    start_of_life_time: "2023-09-28T00:00:00Z",
    legacy_window: Some(LegacyWindow {
        entered_at: "2025-04-30T00:00:00Z",
        end_of_life_at: "2027-06-30T00:00:00Z",
        public_extended_access_at: None,
    }),
};

/// The published row of the deprecated Cohere Command Light model, named for the reason
/// [`COHERE_COMMAND`] is.
const COHERE_COMMAND_LIGHT: FoundationModel = FoundationModel {
    model_id: "cohere.command-light-text-v14",
    model_name: "Command Light",
    ..COHERE_COMMAND
};

/// The published row of the Cohere Embed English model under the version-qualified id — the
/// id reserved capacity over the model is bought under ([`provisioned_capacity`]) — named so
/// the catalog can publish it under the context-qualified id of the same model too
/// ([`under_qualified_id`]).
const COHERE_EMBED_ENGLISH_V3_0: FoundationModel = provisioned_capacity(embedding_model(
    "cohere.embed-english-v3:0",
    "Embed English",
    "Cohere",
    "Embed",
    IN_TEXT,
    NO_FEATURES,
    "2023-11-29T00:00:00Z",
));

/// The published row of the Cohere Embed Multilingual model, named for the reason
/// [`COHERE_EMBED_ENGLISH_V3_0`] is: the catalog publishes it under its base id and under two
/// qualified ids of the same model.
const COHERE_EMBED_MULTILINGUAL_V3: FoundationModel = embedding_model(
    "cohere.embed-multilingual-v3",
    "Embed Multilingual",
    "Cohere",
    "Embed",
    IN_TEXT,
    NO_FEATURES,
    "2023-11-29T00:00:00Z",
);

/// The published row of Meta's Llama 3.1 70B Instruct model, named so the catalog can publish
/// it under the CONTEXT-QUALIFIED id of the same model too ([`under_qualified_id`]), which is
/// the id reserved capacity over it is bought under.
///
/// The generation is offered ON DEMAND under its own base id and is still in life, so the row
/// is the plain available one ([`text_model`]): no deprecation is announced for it, and the
/// catalog offers batch inference over this id in the Region it is offered in
/// ([`BATCH_INFERENCE_FEATURE_IN_REGION`]) — a job a client submits by naming the model id
/// itself, which is an offering of the id and not of a profile over it.
const LLAMA_3_1_70B: FoundationModel = text_model(
    "meta.llama3-1-70b-instruct-v1:0",
    "Llama 3.1 70B",
    "Meta",
    "Llama 3.1",
    IN_TEXT,
    NO_FEATURES,
    "2024-07-23T00:00:00Z",
);

/// The published row of Meta's Llama 3.1 8B Instruct model, named for the reason
/// [`LLAMA_3_1_70B`] is, and offered the same way: on demand under its own base id, with
/// reserved capacity over it bought under its context-qualified id — two ids of one model,
/// each published under its own offering.
const LLAMA_3_1_8B: FoundationModel = text_model(
    "meta.llama3-1-8b-instruct-v1:0",
    "Llama 3.1 8B",
    "Meta",
    "Llama 3.1",
    IN_TEXT,
    NO_FEATURES,
    "2024-07-23T00:00:00Z",
);

/// The published row of Meta's Llama 3.3 70B Instruct model, named for the reason
/// [`LLAMA_3_1_70B`] is.
const LLAMA_3_3_70B: FoundationModel = deprecated(
    text_model(
        "meta.llama3-3-70b-instruct-v1:0",
        "Llama 3.3 70B",
        "Meta",
        "Llama 3.3",
        IN_TEXT,
        NO_FEATURES,
        "2024-12-06T00:00:00Z",
    ),
    PUBLISHED_LEGACY_WINDOW,
);

/// Every foundation model this emulator's Amazon Bedrock offers, in `modelId` order.
///
/// Amazon Bedrock publishes its base models rather than letting a caller create one —
/// there is no `CreateFoundationModel` — so this is the published catalog itself: the set
/// `ListFoundationModels` reports and `GetFoundationModel` resolves one row of, not
/// anything a request can add to or remove from.
///
/// It is the set of models the service currently OFFERS, which is what makes it the set
/// both of those operations answer out of: a model is here while it is available
/// ([`LIFECYCLE_ACTIVE`]) and while it is deprecated ([`LIFECYCLE_LEGACY`]), and a model
/// past its end of life is not offered at all, so it is in no row — it is listed by
/// nothing and resolves for nobody. The inference plane keeps such an id in its own
/// inventory to refuse it, which is where the end-of-life refusal belongs; the control
/// plane simply no longer carries the model.
///
/// The ids are the base model ids AWS publishes in "Amazon Bedrock base model IDs
/// (on-demand throughput)" and "Supported foundation models in Amazon Bedrock", and the
/// rows AWS marks deprecated carry the status "Model lifecycle" lists them under; this
/// emulator's bedrock-runtime plane serves the same ids, so the two planes agree about
/// which models exist. Each row's provider, family, modalities, streaming support,
/// customizations, inference types and published features are as those pages publish them
/// for that model — the features from each feature's own "Supported models" table, so a
/// model a table does not list does not support that feature — and a per-model attribute no
/// page publishes is left out of the row rather than invented. A row AWS marks deprecated
/// carries the legacy window this catalogue states for it ([`PUBLISHED_LEGACY_WINDOW`]), and
/// the `publicExtendedAccessTime` inside it only where that access is published for the model
/// ([`PUBLISHED_LEGACY_WINDOW_WITH_EXTENDED_ACCESS`]).
///
/// Every value of each member a caller can filter on is carried by a row — except the
/// customization AWS offered only for models that are past their end of life, which no
/// offered row carries — so a filter on one of them narrows the catalog to the rows that do.
///
/// A model a customization job accepts is published under a second, TRAINING-QUALIFIED id
/// beside its on-demand one ([`customizable`]), and the CUSTOMIZATIONS belong to that second
/// row: a DEPRECATED model ([`LIFECYCLE_LEGACY`]) takes no new customization job, which is
/// why no row here is both deprecated and customizable. The qualified id is published for the
/// model all the same ([`under_qualified_id`]) — it is the id a Provisioned Throughput over
/// the model names, which outlives the model's move into legacy state — and it names the same
/// published model, so it also resolves to the base row
/// ([`FoundationModelCatalog::qualified_model`]) and the inference plane goes on serving it.
///
/// A row whose published attributes differ from the three kinds below — a model a
/// customization job accepts, or a deprecated one — is written out member by member; every
/// other row is built by [`text_model`], [`embedding_model`] or [`image_model`], which are
/// those three kinds, wrapped in [`provisioned_capacity`] where the row is the qualified id
/// AWS sells reserved capacity over and in [`inference_profile_only`] where the model is
/// reached by naming a cross-region profile instead of the id itself. A row names the ONE
/// offering its own id is published under, so no row carries two.
pub const FOUNDATION_MODELS: &[FoundationModel] = &[
    // Amazon Ergo — a line Amazon publishes beside Nova, so its row carries its own family
    // rather than the Nova one.
    text_model(
        "amazon.ergo-1.0",
        "Ergo 1.0",
        "Amazon",
        "Ergo",
        IN_TEXT_AND_IMAGE,
        CACHING_ONLY,
        "2026-12-01T17:00:00Z",
    ),
    // Amazon Nova — the Nova 2 generation, offered on demand.
    speech_model(
        "amazon.nova-2-5-sonic",
        "Nova 2.5 Sonic",
        "Amazon",
        "Nova 2",
        CACHING_ONLY,
        "2026-03-10T00:00:00Z",
    ),
    inference_profile_only(text_model(
        "amazon.nova-2-lite-v1:0",
        "Nova 2 Lite",
        "Amazon",
        "Nova 2",
        IN_TEXT_IMAGE_AND_VIDEO,
        CACHING_ONLY,
        "2025-12-03T00:00:00Z",
    )),
    speech_model(
        "amazon.nova-2-sonic-v1:0",
        "Nova 2 Sonic",
        "Amazon",
        "Nova 2",
        CACHING_ONLY,
        "2025-12-03T00:00:00Z",
    ),
    // The Nova text models are served ON DEMAND over their own ids, while the reserved
    // capacity AWS sells over the line is bought under no id this catalogue publishes.
    FoundationModel {
        model_id: "amazon.nova-lite-v1:0",
        model_name: "Nova Lite",
        provider_name: "Amazon",
        model_family: "Nova",
        input_modalities: IN_TEXT_IMAGE_AND_VIDEO,
        output_modalities: OUT_TEXT,
        response_streaming_supported: true,
        customizations_supported: FINE_TUNING_AND_DISTILLATION,
        inference_types_supported: ON_DEMAND,
        features_supported: ROUTING_CACHING_AND_LATENCY,
        lifecycle_status: LIFECYCLE_ACTIVE,
        start_of_life_time: "2024-12-03T00:00:00Z",
        legacy_window: None,
    },
    FoundationModel {
        model_id: "amazon.nova-micro-v1:0",
        model_name: "Nova Micro",
        provider_name: "Amazon",
        model_family: "Nova",
        input_modalities: IN_TEXT,
        output_modalities: OUT_TEXT,
        response_streaming_supported: true,
        customizations_supported: FINE_TUNING_AND_DISTILLATION,
        inference_types_supported: ON_DEMAND,
        features_supported: ROUTING_CACHING_AND_LATENCY,
        lifecycle_status: LIFECYCLE_ACTIVE,
        start_of_life_time: "2024-12-03T00:00:00Z",
        legacy_window: None,
    },
    FoundationModel {
        model_id: "amazon.nova-pro-v1:0",
        model_name: "Nova Pro",
        provider_name: "Amazon",
        model_family: "Nova",
        input_modalities: IN_TEXT_IMAGE_AND_VIDEO,
        output_modalities: OUT_TEXT,
        response_streaming_supported: true,
        customizations_supported: FINE_TUNING_AND_DISTILLATION,
        inference_types_supported: ON_DEMAND,
        features_supported: ROUTING_CACHING_AND_LATENCY,
        lifecycle_status: LIFECYCLE_ACTIVE,
        start_of_life_time: "2024-12-03T00:00:00Z",
        legacy_window: None,
    },
    // A reranking model scores passages against a query, so what it answers is no turn of a
    // conversation either.
    embedding_model(
        "amazon.rerank-v1:0",
        "Rerank",
        "Amazon",
        "Rerank",
        IN_TEXT,
        NO_FEATURES,
        "2024-12-01T00:00:00Z",
    ),
    // The Titan and Cohere embedding rows below publish batch inference per REGION SCOPE, as
    // each scope's own supported-models table lists them
    // ([`BATCH_INFERENCE_FEATURE_IN_REGION`], [`BATCH_INFERENCE_FEATURE_CROSS_REGION`]); no
    // row states it, so their rows carry only the features a row publishes.
    embedding_model(
        "amazon.titan-embed-g1-text-02",
        "Titan Embed G1 Text",
        "Amazon",
        "Titan",
        IN_TEXT,
        NO_FEATURES,
        "2023-09-28T00:00:00Z",
    ),
    FoundationModel {
        model_id: "amazon.titan-embed-image-v1",
        model_name: "Titan Embed Image",
        provider_name: "Amazon",
        model_family: "Titan",
        input_modalities: IN_TEXT_AND_IMAGE,
        output_modalities: OUT_EMBEDDING,
        response_streaming_supported: false,
        customizations_supported: NO_CUSTOMIZATION,
        inference_types_supported: ON_DEMAND,
        features_supported: NO_FEATURES,
        lifecycle_status: LIFECYCLE_ACTIVE,
        start_of_life_time: "2023-11-29T00:00:00Z",
        legacy_window: None,
    },
    // The same two Titan embedding models under the VERSION-QUALIFIED ids the catalog also
    // publishes them under: one published model, two ids a client may address it by, the
    // qualified one being the id reserved capacity is bought over. It is also the id a
    // customization names, so it is the row that publishes the customizations the model
    // accepts ([`customizable`]).
    customizable(
        provisioned_capacity(embedding_model(
            "amazon.titan-embed-image-v1:0",
            "Titan Embed Image",
            "Amazon",
            "Titan",
            IN_TEXT_AND_IMAGE,
            NO_FEATURES,
            "2023-11-29T00:00:00Z",
        )),
        FINE_TUNING,
    ),
    embedding_model(
        "amazon.titan-embed-text-v1",
        "Titan Embed Text",
        "Amazon",
        "Titan",
        IN_TEXT,
        NO_FEATURES,
        "2023-09-28T00:00:00Z",
    ),
    provisioned_capacity(embedding_model(
        "amazon.titan-embed-text-v1:2:8k",
        "Titan Embed Text",
        "Amazon",
        "Titan",
        IN_TEXT,
        NO_FEATURES,
        "2023-09-28T00:00:00Z",
    )),
    // The display name this row is published under is the one AWS publishes for the model,
    // which is longer than the twenty characters `BrandedName` declares: a published brand is
    // not derivable from the model id, and the constraint is inert on a response member (the
    // validating walk runs on operation INPUTS), so the row carries the published name.
    FoundationModel {
        model_id: "amazon.titan-embed-text-v2:0",
        model_name: "Titan Text Embeddings V2",
        provider_name: "Amazon",
        model_family: "Titan",
        input_modalities: IN_TEXT,
        output_modalities: OUT_EMBEDDING,
        response_streaming_supported: false,
        customizations_supported: NO_CUSTOMIZATION,
        inference_types_supported: ON_DEMAND,
        features_supported: NO_FEATURES,
        lifecycle_status: LIFECYCLE_ACTIVE,
        start_of_life_time: "2024-04-30T00:00:00Z",
        legacy_window: None,
    },
    // Anthropic Claude — the Claude 4 and Claude 5 generations, each row under the line
    // ("family") its provider publishes it in: Anthropic brands a LINE by its tier (Claude
    // Opus, Claude Sonnet, Claude Haiku, Claude Fable) and a model of that line by the
    // generation it belongs to, so the generation is part of the model's name and not of its
    // family. Every one of them is offered through a CROSS-REGION INFERENCE PROFILE alone
    // ([`inference_profile_only`]): the generations from Claude 4 on are invoked by naming
    // such a profile rather than the model id, so no row of the line publishes an on-demand
    // or a reserved-capacity offering over the id itself. The generations AWS has announced
    // the deprecation of carry the legacy window this catalogue states for them
    // ([`deprecated`]).
    inference_profile_only(text_model(
        "anthropic.claude-fable-5",
        "Claude Fable 5",
        "Anthropic",
        FABLE_LINE_FAMILY,
        IN_TEXT_AND_IMAGE,
        CACHING_ONLY,
        "2026-05-05T00:00:00Z",
    )),
    inference_profile_only(text_model(
        "anthropic.claude-fable-5-1",
        "Claude Fable 5.1",
        "Anthropic",
        FABLE_LINE_FAMILY,
        IN_TEXT_AND_IMAGE,
        CACHING_ONLY,
        "2026-08-11T00:00:00Z",
    )),
    inference_profile_only(text_model(
        "anthropic.claude-fable-5-2",
        "Claude Fable 5.2",
        "Anthropic",
        FABLE_LINE_FAMILY,
        IN_TEXT_AND_IMAGE,
        CACHING_ONLY,
        "2026-11-03T17:00:00Z",
    )),
    inference_profile_only(text_model(
        "anthropic.claude-haiku-4-5-20251001-v1:0",
        "Claude Haiku 4.5",
        "Anthropic",
        BRANDED_HAIKU_FAMILY,
        IN_TEXT_AND_IMAGE,
        CACHING_ONLY,
        "2025-10-15T17:00:00Z",
    )),
    inference_profile_only(text_model(
        "anthropic.claude-haiku-5-5",
        "Claude Haiku 5.5",
        "Anthropic",
        HAIKU_LINE_FAMILY,
        IN_TEXT_AND_IMAGE,
        CACHING_ONLY,
        "2026-11-17T17:00:00Z",
    )),
    deprecated(
        inference_profile_only(text_model(
            "anthropic.claude-opus-4-1-20250805-v1:0",
            "Claude Opus 4.1",
            "Anthropic",
            BRANDED_OPUS_FAMILY,
            IN_TEXT_AND_IMAGE,
            CACHING_ONLY,
            "2025-08-05T00:00:00Z",
        )),
        // The legacy window this catalogue states for the model: it entered legacy state on
        // the day its line's successor generation became available (the launch instant of
        // `anthropic.claude-opus-5` below), and the two instants after that — when it stops
        // being offered to a caller not already using it, and when it is withdrawn — are a
        // span this catalogue chooses rather than one AWS states per model.
        LegacyWindow {
            entered_at: "2026-08-25T00:00:00Z",
            end_of_life_at: "2027-02-25T00:00:00Z",
            public_extended_access_at: Some("2026-11-25T00:00:00Z"),
        },
    ),
    deprecated(
        inference_profile_only(text_model(
            "anthropic.claude-opus-4-5-20251101-v1:0",
            "Claude Opus 4.5",
            "Anthropic",
            BRANDED_OPUS_FAMILY,
            IN_TEXT_AND_IMAGE,
            CACHING_ONLY,
            "2025-11-01T00:00:00Z",
        )),
        PUBLISHED_LEGACY_WINDOW_WITH_EXTENDED_ACCESS,
    ),
    inference_profile_only(text_model(
        "anthropic.claude-opus-4-6-v1",
        "Claude Opus 4.6",
        "Anthropic",
        BRANDED_OPUS_FAMILY,
        IN_TEXT_AND_IMAGE,
        CACHING_ONLY,
        "2026-02-05T00:00:00Z",
    )),
    inference_profile_only(text_model(
        "anthropic.claude-opus-4-7",
        "Claude Opus 4.7",
        "Anthropic",
        OPUS_LINE_FAMILY,
        IN_TEXT_AND_IMAGE,
        CACHING_ONLY,
        "2026-04-14T00:00:00Z",
    )),
    inference_profile_only(text_model(
        "anthropic.claude-opus-4-8",
        "Claude Opus 4.8",
        "Anthropic",
        OPUS_LINE_FAMILY,
        IN_TEXT_AND_IMAGE,
        CACHING_ONLY,
        "2026-06-16T00:00:00Z",
    )),
    inference_profile_only(text_model(
        "anthropic.claude-opus-5",
        "Claude Opus 5",
        "Anthropic",
        OPUS_LINE_FAMILY,
        IN_TEXT_AND_IMAGE,
        CACHING_ONLY,
        "2026-08-25T00:00:00Z",
    )),
    inference_profile_only(text_model(
        "anthropic.claude-opus-5-5",
        "Claude Opus 5.5",
        "Anthropic",
        OPUS_LINE_FAMILY,
        IN_TEXT_AND_IMAGE,
        CACHING_ONLY,
        "2026-10-20T00:00:00Z",
    )),
    deprecated(
        inference_profile_only(text_model(
            "anthropic.claude-sonnet-4-5-20250929-v1:0",
            "Claude Sonnet 4.5",
            "Anthropic",
            BRANDED_SONNET_FAMILY,
            IN_TEXT_AND_IMAGE,
            CACHING_ONLY,
            "2025-09-29T00:00:00Z",
        )),
        PUBLISHED_LEGACY_WINDOW_WITH_EXTENDED_ACCESS,
    ),
    inference_profile_only(text_model(
        "anthropic.claude-sonnet-4-6",
        "Claude Sonnet 4.6",
        "Anthropic",
        BRANDED_SONNET_FAMILY,
        IN_TEXT_AND_IMAGE,
        CACHING_ONLY,
        "2026-02-24T00:00:00Z",
    )),
    inference_profile_only(text_model(
        "anthropic.claude-sonnet-5",
        "Claude Sonnet 5",
        "Anthropic",
        SONNET_LINE_FAMILY,
        IN_TEXT_AND_IMAGE,
        CACHING_ONLY,
        "2026-07-14T00:00:00Z",
    )),
    inference_profile_only(text_model(
        "anthropic.claude-sonnet-5-5",
        "Claude Sonnet 5.5",
        "Anthropic",
        SONNET_LINE_FAMILY,
        IN_TEXT_AND_IMAGE,
        CACHING_ONLY,
        "2026-09-29T00:00:00Z",
    )),
    COHERE_COMMAND_LIGHT,
    // The same Command Light model under the VERSION-AND-CONTEXT-QUALIFIED id the catalog
    // also publishes it under — the id a Provisioned Throughput over the model names. One
    // published model, two ids a client may address it by, so the qualified row publishes the
    // model's own facts, its deprecation among them (`under_qualified_id`).
    under_qualified_id(COHERE_COMMAND_LIGHT, "cohere.command-light-text-v14:7:4k"),
    COHERE_COMMAND,
    under_qualified_id(COHERE_COMMAND, "cohere.command-text-v14:7:4k"),
    FoundationModel {
        model_id: "cohere.embed-english-v3",
        model_name: "Embed English",
        provider_name: "Cohere",
        model_family: "Embed",
        input_modalities: IN_TEXT,
        output_modalities: OUT_EMBEDDING,
        response_streaming_supported: false,
        customizations_supported: NO_CUSTOMIZATION,
        inference_types_supported: ON_DEMAND,
        features_supported: NO_FEATURES,
        lifecycle_status: LIFECYCLE_ACTIVE,
        start_of_life_time: "2023-11-29T00:00:00Z",
        legacy_window: None,
    },
    // Cohere — the Embed and Rerank lines, each embedding model also under the
    // version-qualified ids the catalog publishes it under.
    COHERE_EMBED_ENGLISH_V3_0,
    under_qualified_id(COHERE_EMBED_ENGLISH_V3_0, "cohere.embed-english-v3:0:512"),
    COHERE_EMBED_MULTILINGUAL_V3,
    under_qualified_id(COHERE_EMBED_MULTILINGUAL_V3, "cohere.embed-multilingual-v3:0"),
    under_qualified_id(
        COHERE_EMBED_MULTILINGUAL_V3,
        "cohere.embed-multilingual-v3:0:512",
    ),
    embedding_model(
        "cohere.embed-v4:0",
        "Embed 4",
        "Cohere",
        "Embed",
        IN_TEXT_AND_IMAGE,
        NO_FEATURES,
        "2025-04-15T00:00:00Z",
    ),
    embedding_model(
        "cohere.rerank-v3-5:0",
        "Rerank 3.5",
        "Cohere",
        "Rerank",
        IN_TEXT,
        NO_FEATURES,
        "2024-12-02T00:00:00Z",
    ),
    // DeepSeek.
    deprecated(
        text_model(
            "deepseek.r1-v1:0",
            "DeepSeek-R1",
            "DeepSeek",
            "DeepSeek R1",
            IN_TEXT,
            NO_FEATURES,
            "2025-03-10T00:00:00Z",
        ),
        PUBLISHED_LEGACY_WINDOW,
    ),
    text_model(
        "deepseek.v3-v1:0",
        "DeepSeek-V3",
        "DeepSeek",
        "DeepSeek V3",
        IN_TEXT,
        NO_FEATURES,
        "2025-09-30T00:00:00Z",
    ),
    text_model(
        "deepseek.v3.2",
        "DeepSeek-V3.2",
        "DeepSeek",
        "DeepSeek V3",
        IN_TEXT,
        NO_FEATURES,
        "2025-12-01T00:00:00Z",
    ),
    // Google Gemma.
    text_model(
        "google.gemma-3-12b-it",
        "Gemma 3 12B",
        "Google",
        "Gemma 3",
        IN_TEXT_AND_IMAGE,
        NO_FEATURES,
        "2026-01-20T00:00:00Z",
    ),
    text_model(
        "google.gemma-3-27b-it",
        "Gemma 3 27B",
        "Google",
        "Gemma 3",
        IN_TEXT_AND_IMAGE,
        NO_FEATURES,
        "2026-01-20T00:00:00Z",
    ),
    text_model(
        "google.gemma-3-4b-it",
        "Gemma 3 4B",
        "Google",
        "Gemma 3",
        IN_TEXT_AND_IMAGE,
        NO_FEATURES,
        "2026-01-20T00:00:00Z",
    ),
    // Luma AI generates a CLIP rather than a conversation: what it answers is a VIDEO, which
    // is written to Amazon S3 by an asynchronous invocation rather than answered in a
    // response body, so nothing it answers is streamed either.
    video_model(
        "luma.ray-v2:0",
        "Ray 2",
        "Luma AI",
        "Ray",
        IN_TEXT_AND_IMAGE,
        NO_FEATURES,
        "2025-02-20T00:00:00Z",
    ),
    // Meta Llama. A model whose entry is published under the SHORTENED form of its name is
    // named here by that form; the resources published over it name it at length
    // (`state/foundation_models/published_routing.rs`). Each of the Llama 3.1 and 3.3 models
    // is published under TWO ids — the one it is served under and the context-qualified one
    // reserved capacity over it is bought under ([`under_qualified_id`]).
    LLAMA_3_1_70B,
    under_qualified_id(LLAMA_3_1_70B, "meta.llama3-1-70b-instruct-v1:0:128k"),
    LLAMA_3_1_8B,
    under_qualified_id(LLAMA_3_1_8B, "meta.llama3-1-8b-instruct-v1:0:128k"),
    LLAMA_3_3_70B,
    under_qualified_id(LLAMA_3_3_70B, "meta.llama3-3-70b-instruct-v1:0:128k"),
    // The Llama 3 generation is offered ON DEMAND ONLY: AWS sells no reserved capacity for
    // either of its models, so neither is published under a context-qualified id and neither
    // backs a Provisioned Throughput — a purchase over one is refused as a model no such
    // throughput is offered over ([`supports_provisioned_throughput`]) rather than classified
    // against the account's model units. The Llama 3.1 and 3.3 models above are the Meta ones
    // AWS does sell reserved capacity for, and their qualified rows carry it.
    FoundationModel {
        model_id: "meta.llama3-70b-instruct-v1:0",
        model_name: "Llama 3 70B Instruct",
        provider_name: "Meta",
        model_family: "Llama 3",
        input_modalities: IN_TEXT,
        output_modalities: OUT_TEXT,
        response_streaming_supported: true,
        customizations_supported: NO_CUSTOMIZATION,
        inference_types_supported: ON_DEMAND,
        features_supported: NO_FEATURES,
        lifecycle_status: LIFECYCLE_LEGACY,
        start_of_life_time: "2024-04-18T00:00:00Z",
        legacy_window: Some(PUBLISHED_LEGACY_WINDOW),
    },
    deprecated(
        text_model(
            "meta.llama3-8b-instruct-v1:0",
            "Llama 3 8B Instruct",
            "Meta",
            "Llama 3",
            IN_TEXT,
            NO_FEATURES,
            "2024-04-18T00:00:00Z",
        ),
        PUBLISHED_LEGACY_WINDOW,
    ),
    // The Llama 4 generation is reached through a cross-region inference profile alone
    // ([`inference_profile_only`]).
    deprecated(
        inference_profile_only(text_model(
            "meta.llama4-maverick-17b-instruct-v1:0",
            "Llama 4 Maverick",
            "Meta",
            "Llama 4",
            IN_TEXT_AND_IMAGE,
            NO_FEATURES,
            "2025-04-29T00:00:00Z",
        )),
        PUBLISHED_LEGACY_WINDOW,
    ),
    deprecated(
        inference_profile_only(text_model(
            "meta.llama4-scout-17b-instruct-v1:0",
            "Llama 4 Scout",
            "Meta",
            "Llama 4",
            IN_TEXT_AND_IMAGE,
            NO_FEATURES,
            "2025-04-29T00:00:00Z",
        )),
        PUBLISHED_LEGACY_WINDOW,
    ),
    // MiniMax.
    text_model(
        "minimax.minimax-m2",
        "MiniMax M2",
        "MiniMax",
        "MiniMax M2",
        IN_TEXT,
        NO_FEATURES,
        "2025-11-11T00:00:00Z",
    ),
    text_model(
        "minimax.minimax-m2.1",
        "MiniMax M2.1",
        "MiniMax",
        "MiniMax M2",
        IN_TEXT,
        NO_FEATURES,
        "2026-01-13T00:00:00Z",
    ),
    text_model(
        "minimax.minimax-m2.5",
        "MiniMax M2.5",
        "MiniMax",
        "MiniMax M2",
        IN_TEXT,
        NO_FEATURES,
        "2026-04-07T00:00:00Z",
    ),
    // Mistral AI.
    text_model(
        "mistral.devstral-2-123b",
        "Devstral 2 123B",
        "Mistral AI",
        "Devstral 2",
        IN_TEXT,
        NO_FEATURES,
        "2026-01-27T00:00:00Z",
    ),
    text_model(
        "mistral.magistral-small-2509",
        "Magistral Small",
        "Mistral AI",
        "Magistral",
        IN_TEXT_AND_IMAGE,
        NO_FEATURES,
        "2025-09-18T00:00:00Z",
    ),
    text_model(
        "mistral.ministral-3-14b-instruct",
        "Ministral 3 14B",
        "Mistral AI",
        "Ministral 3",
        IN_TEXT_AND_IMAGE,
        NO_FEATURES,
        "2025-10-16T00:00:00Z",
    ),
    text_model(
        "mistral.ministral-3-3b-instruct",
        "Ministral 3 3B",
        "Mistral AI",
        "Ministral 3",
        IN_TEXT_AND_IMAGE,
        NO_FEATURES,
        "2025-10-16T00:00:00Z",
    ),
    text_model(
        "mistral.ministral-3-8b-instruct",
        "Ministral 3 8B",
        "Mistral AI",
        "Ministral 3",
        IN_TEXT_AND_IMAGE,
        NO_FEATURES,
        "2025-10-16T00:00:00Z",
    ),
    deprecated(
        text_model(
            "mistral.mistral-7b-instruct-v0:2",
            "Mistral 7B Instruct",
            "Mistral AI",
            "Mistral",
            IN_TEXT,
            NO_FEATURES,
            "2023-11-29T00:00:00Z",
        ),
        PUBLISHED_LEGACY_WINDOW,
    ),
    FoundationModel {
        model_id: "mistral.mistral-large-2402-v1:0",
        model_name: "Mistral Large",
        provider_name: "Mistral AI",
        model_family: "Mistral Large",
        input_modalities: IN_TEXT,
        output_modalities: OUT_TEXT,
        response_streaming_supported: true,
        customizations_supported: NO_CUSTOMIZATION,
        inference_types_supported: ON_DEMAND,
        features_supported: NO_FEATURES,
        lifecycle_status: LIFECYCLE_ACTIVE,
        start_of_life_time: "2024-04-02T00:00:00Z",
        legacy_window: None,
    },
    text_model(
        "mistral.mistral-large-2407-v1:0",
        "Mistral Large 2",
        "Mistral AI",
        "Mistral Large",
        IN_TEXT,
        NO_FEATURES,
        "2024-07-24T00:00:00Z",
    ),
    text_model(
        "mistral.mistral-large-3-675b-instruct",
        "Mistral Large 3",
        "Mistral AI",
        "Mistral Large",
        IN_TEXT_AND_IMAGE,
        NO_FEATURES,
        "2025-12-02T00:00:00Z",
    ),
    FoundationModel {
        model_id: "mistral.mixtral-8x7b-instruct-v0:1",
        model_name: "Mixtral 8x7B",
        provider_name: "Mistral AI",
        model_family: "Mixtral",
        input_modalities: IN_TEXT,
        output_modalities: OUT_TEXT,
        response_streaming_supported: true,
        customizations_supported: NO_CUSTOMIZATION,
        inference_types_supported: ON_DEMAND,
        features_supported: NO_FEATURES,
        lifecycle_status: LIFECYCLE_LEGACY,
        start_of_life_time: "2024-03-01T00:00:00Z",
        legacy_window: Some(PUBLISHED_LEGACY_WINDOW),
    },
    inference_profile_only(text_model(
        "mistral.pixtral-large-2502-v1:0",
        "Pixtral Large",
        "Mistral AI",
        "Pixtral",
        IN_TEXT_AND_IMAGE,
        NO_FEATURES,
        "2025-02-24T00:00:00Z",
    )),
    text_model(
        "mistral.voxtral-mini-3b-2507",
        "Voxtral Mini 3B",
        "Mistral AI",
        "Voxtral",
        IN_TEXT,
        NO_FEATURES,
        "2025-07-15T00:00:00Z",
    ),
    text_model(
        "mistral.voxtral-small-24b-2507",
        "Voxtral Small 24B",
        "Mistral AI",
        "Voxtral",
        IN_TEXT,
        NO_FEATURES,
        "2025-07-15T00:00:00Z",
    ),
    // Moonshot AI.
    text_model(
        "moonshot.kimi-k2-thinking",
        "Kimi K2 Thinking",
        "Moonshot AI",
        "Kimi K2",
        IN_TEXT,
        NO_FEATURES,
        "2025-11-06T00:00:00Z",
    ),
    FoundationModel {
        model_id: "moonshotai.kimi-k2.5",
        model_name: "Kimi K2.5",
        provider_name: "Moonshot AI",
        model_family: "Kimi K2.5",
        input_modalities: IN_TEXT_AND_IMAGE,
        output_modalities: OUT_TEXT,
        response_streaming_supported: true,
        customizations_supported: NO_CUSTOMIZATION,
        inference_types_supported: ON_DEMAND,
        features_supported: NO_FEATURES,
        lifecycle_status: LIFECYCLE_ACTIVE,
        start_of_life_time: "2025-12-09T17:00:00Z",
        legacy_window: None,
    },
    inference_profile_only(text_model(
        "moonshotai.kimi-k3",
        "Kimi K3",
        "Moonshot AI",
        "Kimi K3",
        IN_TEXT_AND_IMAGE,
        CACHING_ONLY,
        "2026-04-21T00:00:00Z",
    )),
    inference_profile_only(text_model(
        "moonshotai.kimi-k3.1",
        "Kimi K3.1",
        "Moonshot AI",
        "Kimi K3",
        IN_TEXT_AND_IMAGE,
        CACHING_ONLY,
        "2026-10-06T17:00:00Z",
    )),
    // NVIDIA Nemotron. The Nano V2 VL line takes an image beside the text it is prompted
    // with, which is what its published family says it is. Which FORM of a model's name the
    // catalogue reports is published with the model, as the Titan row above notes and the
    // Meta rows below show: these two rows carry the name NVIDIA publishes the checkpoint
    // under, at the length the catalogue reports it, while a Meta row carries the shortened
    // form its own entry is published with.
    text_model(
        "nvidia.nemotron-nano-12b-v2",
        "NVIDIA Nemotron Nano 12B v2 VL BF16",
        "NVIDIA",
        "Nemotron Nano V2 VL",
        IN_TEXT_AND_IMAGE,
        NO_FEATURES,
        "2025-12-02T00:00:00Z",
    ),
    text_model(
        "nvidia.nemotron-nano-3-30b",
        "Nemotron Nano 3 30B",
        "NVIDIA",
        "Nemotron Nano 3",
        IN_TEXT,
        NO_FEATURES,
        "2026-02-09T00:00:00Z",
    ),
    text_model(
        "nvidia.nemotron-nano-9b-v2",
        "NVIDIA Nemotron Nano 9B v2",
        "NVIDIA",
        "Nemotron Nano",
        IN_TEXT,
        NO_FEATURES,
        "2025-08-18T00:00:00Z",
    ),
    text_model(
        "nvidia.nemotron-super-3-120b",
        "Nemotron Super 3",
        "NVIDIA",
        "Nemotron Super 3",
        IN_TEXT,
        NO_FEATURES,
        "2026-03-16T00:00:00Z",
    ),
    // OpenAI — the models whose own OpenAI-compatible endpoints Amazon Bedrock serves
    // beside its own invocation APIs. The GPT-5.4-and-later models are offered through a
    // cross-region inference profile alone ([`inference_profile_only`]), and each is
    // published under the MINOR-versioned line its provider brands it in, so two revisions
    // of one generation carry two families.
    inference_profile_only(text_model(
        "openai.gpt-5.4",
        "GPT-5.4",
        "OpenAI",
        "GPT-5.4",
        IN_TEXT_AND_IMAGE,
        NO_FEATURES,
        "2026-01-15T00:00:00Z",
    )),
    inference_profile_only(text_model(
        "openai.gpt-5.5",
        "GPT-5.5",
        "OpenAI",
        "GPT-5.5",
        IN_TEXT_AND_IMAGE,
        NO_FEATURES,
        "2026-03-03T00:00:00Z",
    )),
    // The OpenAI GPT-5.6 and GPT-6 lines are published with PROMPT CACHING: each line's
    // models appear in that feature's own supported-models table, while the GPT-5.4 and
    // GPT-5.5 lines above it do not — support for a feature is published per model, so a
    // line gaining it leaves the earlier lines as they were.
    inference_profile_only(text_model(
        "openai.gpt-5.6-luna",
        "GPT-5.6 Luna",
        "OpenAI",
        "GPT-5.6",
        IN_TEXT_AND_IMAGE,
        CACHING_ONLY,
        GPT_5_6_LAUNCH,
    )),
    inference_profile_only(text_model(
        "openai.gpt-5.6-sol",
        "GPT-5.6 Sol",
        "OpenAI",
        "GPT-5.6",
        IN_TEXT_AND_IMAGE,
        CACHING_ONLY,
        GPT_5_6_LAUNCH,
    )),
    inference_profile_only(text_model(
        "openai.gpt-5.6-terra",
        "GPT-5.6 Terra",
        "OpenAI",
        "GPT-5.6",
        IN_TEXT_AND_IMAGE,
        CACHING_ONLY,
        GPT_5_6_LAUNCH,
    )),
    inference_profile_only(text_model(
        "openai.gpt-6-astra",
        "GPT-6 Astra",
        "OpenAI",
        "GPT-6",
        IN_TEXT_AND_IMAGE,
        CACHING_ONLY,
        "2026-09-08T17:00:00Z",
    )),
    inference_profile_only(text_model(
        "openai.gpt-6-luna",
        "GPT-6 Luna",
        "OpenAI",
        "GPT-6",
        IN_TEXT_AND_IMAGE,
        CACHING_ONLY,
        "2026-09-08T17:00:00Z",
    )),
    inference_profile_only(text_model(
        "openai.gpt-6-sol",
        "GPT-6 Sol",
        "OpenAI",
        "GPT-6",
        IN_TEXT_AND_IMAGE,
        CACHING_ONLY,
        "2026-09-08T17:00:00Z",
    )),
    inference_profile_only(text_model(
        "openai.gpt-6.1-sol",
        "GPT-6.1 Sol",
        "OpenAI",
        "GPT-6",
        IN_TEXT_AND_IMAGE,
        CACHING_ONLY,
        "2026-11-10T00:00:00Z",
    )),
    inference_profile_only(text_model(
        "openai.gpt-6.1-terra",
        "GPT-6.1 Terra",
        "OpenAI",
        "GPT-6",
        IN_TEXT_AND_IMAGE,
        CACHING_ONLY,
        "2026-11-10T00:00:00Z",
    )),
    inference_profile_only(text_model(
        "openai.gpt-6.2-astra",
        "GPT-6.2 Astra",
        "OpenAI",
        "GPT-6",
        IN_TEXT_AND_IMAGE,
        CACHING_ONLY,
        "2026-11-24T17:00:00Z",
    )),
    inference_profile_only(text_model(
        "openai.gpt-6.2-sol",
        "GPT-6.2 Sol",
        "OpenAI",
        "GPT-6",
        IN_TEXT_AND_IMAGE,
        CACHING_ONLY,
        "2026-11-24T17:00:00Z",
    )),
    inference_profile_only(text_model(
        "openai.gpt-6.3-astra",
        "GPT-6.3 Astra",
        "OpenAI",
        "GPT-6",
        IN_TEXT_AND_IMAGE,
        CACHING_ONLY,
        "2026-12-08T17:00:00Z",
    )),
    text_model(
        "openai.gpt-oss-120b-1:0",
        "GPT-OSS 120B",
        "OpenAI",
        "GPT-OSS",
        IN_TEXT,
        NO_FEATURES,
        "2025-08-05T00:00:00Z",
    ),
    text_model(
        "openai.gpt-oss-20b-1:0",
        "GPT-OSS 20B",
        "OpenAI",
        "GPT-OSS",
        IN_TEXT,
        NO_FEATURES,
        "2025-08-05T00:00:00Z",
    ),
    text_model(
        "openai.gpt-oss-safeguard-120b",
        "Safeguard 120B",
        "OpenAI",
        "GPT-OSS",
        IN_TEXT,
        NO_FEATURES,
        "2025-10-29T00:00:00Z",
    ),
    text_model(
        "openai.gpt-oss-safeguard-20b",
        "Safeguard 20B",
        "OpenAI",
        "GPT-OSS",
        IN_TEXT,
        NO_FEATURES,
        "2025-10-29T00:00:00Z",
    ),
    // Qwen.
    text_model(
        "qwen.qwen3-235b-a22b-2507-v1:0",
        "Qwen3 235B A22B 2507",
        "Qwen",
        "Qwen3",
        IN_TEXT,
        NO_FEATURES,
        "2025-09-15T00:00:00Z",
    ),
    text_model(
        "qwen.qwen3-32b-v1:0",
        "Qwen3 32B",
        "Qwen",
        "Qwen3",
        IN_TEXT,
        NO_FEATURES,
        "2025-07-29T00:00:00Z",
    ),
    text_model(
        "qwen.qwen3-coder-30b-a3b-v1:0",
        "Qwen3 Coder 30B",
        "Qwen",
        "Qwen3 Coder",
        IN_TEXT,
        NO_FEATURES,
        "2025-07-29T00:00:00Z",
    ),
    text_model(
        "qwen.qwen3-coder-480b-a35b-v1:0",
        "Qwen3 Coder 480B",
        "Qwen",
        "Qwen3 Coder",
        IN_TEXT,
        NO_FEATURES,
        "2025-07-29T00:00:00Z",
    ),
    text_model(
        "qwen.qwen3-next-80b-a3b",
        "Qwen3 Next 80B",
        "Qwen",
        "Qwen3 Next",
        IN_TEXT,
        NO_FEATURES,
        "2025-10-14T00:00:00Z",
    ),
    text_model(
        "qwen.qwen3-vl-235b-a22b",
        "Qwen3 VL 235B",
        "Qwen",
        "Qwen3 VL",
        IN_TEXT_AND_IMAGE,
        NO_FEATURES,
        "2025-11-18T00:00:00Z",
    ),
    // Stability AI — image generation and the image-editing models beside it, each of which
    // takes an image and a prompt and answers with an image.
    deprecated(
        image_model(
            "stability.sd3-5-large-v1:0",
            "SD3.5 Large",
            "Stability AI",
            "Stable Diffusion 3",
            IN_TEXT_AND_IMAGE,
            NO_FEATURES,
            "2024-12-03T00:00:00Z",
        ),
        PUBLISHED_LEGACY_WINDOW,
    ),
    image_model(
        "stability.stable-conservative-upscale-v1:0",
        "Conservative Upscale",
        "Stability AI",
        "Stable Image",
        IN_TEXT_AND_IMAGE,
        NO_FEATURES,
        "2025-07-15T00:00:00Z",
    ),
    image_model(
        "stability.stable-creative-upscale-v1:0",
        "Creative Upscale",
        "Stability AI",
        "Stable Image",
        IN_TEXT_AND_IMAGE,
        NO_FEATURES,
        "2025-07-15T00:00:00Z",
    ),
    FoundationModel {
        model_id: "stability.stable-diffusion-xl-v1",
        model_name: "SDXL 1.0",
        provider_name: "Stability AI",
        model_family: "SDXL",
        input_modalities: IN_TEXT_AND_IMAGE,
        output_modalities: OUT_IMAGE,
        response_streaming_supported: false,
        customizations_supported: NO_CUSTOMIZATION,
        inference_types_supported: ON_DEMAND,
        features_supported: NO_FEATURES,
        lifecycle_status: LIFECYCLE_ACTIVE,
        start_of_life_time: "2023-11-29T00:00:00Z",
        legacy_window: None,
    },
    image_model(
        "stability.stable-fast-upscale-v1:0",
        "Fast Upscale",
        "Stability AI",
        "Stable Image",
        IN_TEXT_AND_IMAGE,
        NO_FEATURES,
        "2025-07-15T00:00:00Z",
    ),
    image_model(
        "stability.stable-image-control-sketch-v1:0",
        "Control Sketch",
        "Stability AI",
        "Stable Image",
        IN_TEXT_AND_IMAGE,
        NO_FEATURES,
        "2025-07-15T00:00:00Z",
    ),
    image_model(
        "stability.stable-image-control-structure-v1:0",
        "Control Structure",
        "Stability AI",
        "Stable Image",
        IN_TEXT_AND_IMAGE,
        NO_FEATURES,
        "2025-07-15T00:00:00Z",
    ),
    deprecated(
        image_model(
            "stability.stable-image-core-v1:1",
            "Stable Image Core",
            "Stability AI",
            "Stable Image",
            IN_TEXT_AND_IMAGE,
            NO_FEATURES,
            "2024-09-05T00:00:00Z",
        ),
        PUBLISHED_LEGACY_WINDOW,
    ),
    image_model(
        "stability.stable-image-erase-object-v1:0",
        "Erase Object",
        "Stability AI",
        "Stable Image",
        IN_TEXT_AND_IMAGE,
        NO_FEATURES,
        "2025-07-15T00:00:00Z",
    ),
    image_model(
        "stability.stable-image-inpaint-v1:0",
        "Inpaint",
        "Stability AI",
        "Stable Image",
        IN_TEXT_AND_IMAGE,
        NO_FEATURES,
        "2025-07-15T00:00:00Z",
    ),
    image_model(
        "stability.stable-image-remove-background-v1:0",
        "Remove Background",
        "Stability AI",
        "Stable Image",
        IN_TEXT_AND_IMAGE,
        NO_FEATURES,
        "2025-07-15T00:00:00Z",
    ),
    image_model(
        "stability.stable-image-search-recolor-v1:0",
        "Search and Recolor",
        "Stability AI",
        "Stable Image",
        IN_TEXT_AND_IMAGE,
        NO_FEATURES,
        "2025-07-15T00:00:00Z",
    ),
    image_model(
        "stability.stable-image-search-replace-v1:0",
        "Search and Replace",
        "Stability AI",
        "Stable Image",
        IN_TEXT_AND_IMAGE,
        NO_FEATURES,
        "2025-07-15T00:00:00Z",
    ),
    image_model(
        "stability.stable-image-style-guide-v1:0",
        "Style Guide",
        "Stability AI",
        "Stable Image",
        IN_TEXT_AND_IMAGE,
        NO_FEATURES,
        "2025-07-15T00:00:00Z",
    ),
    deprecated(
        image_model(
            "stability.stable-image-ultra-v1:1",
            "Stable Image Ultra",
            "Stability AI",
            "Stable Image",
            IN_TEXT_AND_IMAGE,
            NO_FEATURES,
            "2024-09-05T00:00:00Z",
        ),
        PUBLISHED_LEGACY_WINDOW,
    ),
    image_model(
        "stability.stable-outpaint-v1:0",
        "Outpaint",
        "Stability AI",
        "Stable Image",
        IN_TEXT_AND_IMAGE,
        NO_FEATURES,
        "2025-07-15T00:00:00Z",
    ),
    image_model(
        "stability.stable-style-transfer-v1:0",
        "Style Transfer",
        "Stability AI",
        "Stable Image",
        IN_TEXT_AND_IMAGE,
        NO_FEATURES,
        "2025-07-15T00:00:00Z",
    ),
    // TwelveLabs reads a clip and answers about it in text, and is reached through a
    // cross-region inference profile alone.
    deprecated(
        inference_profile_only(text_model(
            "twelvelabs.pegasus-1-2-v1:0",
            "Pegasus 1.2",
            "TwelveLabs",
            "Pegasus",
            IN_TEXT_AND_IMAGE,
            NO_FEATURES,
            "2025-06-17T00:00:00Z",
        )),
        PUBLISHED_LEGACY_WINDOW,
    ),
    inference_profile_only(text_model(
        "twelvelabs.pegasus-1-5-v1:0",
        "Pegasus 1.5",
        "TwelveLabs",
        "Pegasus",
        IN_TEXT_AND_IMAGE,
        NO_FEATURES,
        "2026-09-15T17:00:00Z",
    )),
    // Writer.
    text_model(
        "writer.palmyra-vision-7b",
        "Palmyra Vision 7B",
        "Writer",
        "Palmyra Vision",
        IN_TEXT_AND_IMAGE,
        NO_FEATURES,
        "2026-02-17T00:00:00Z",
    ),
    // The Palmyra X line is reached through a cross-region inference profile alone, and both
    // of its models are deprecated.
    deprecated(
        inference_profile_only(text_model(
            "writer.palmyra-x4-v1:0",
            "Palmyra X4",
            "Writer",
            "Palmyra X",
            IN_TEXT,
            NO_FEATURES,
            "2025-04-30T00:00:00Z",
        )),
        PUBLISHED_LEGACY_WINDOW,
    ),
    deprecated(
        inference_profile_only(text_model(
            "writer.palmyra-x5-v1:0",
            "Palmyra X5",
            "Writer",
            "Palmyra X",
            IN_TEXT,
            NO_FEATURES,
            "2025-04-30T00:00:00Z",
        )),
        PUBLISHED_LEGACY_WINDOW,
    ),
    // xAI, whose Grok 4 line is reached the same way.
    inference_profile_only(text_model(
        "xai.grok-4.6",
        "Grok 4.6",
        "xAI",
        "Grok 4",
        IN_TEXT_AND_IMAGE,
        NO_FEATURES,
        "2026-01-08T00:00:00Z",
    )),
    inference_profile_only(text_model(
        "xai.grok-4.7",
        "Grok 4.7",
        "xAI",
        "Grok 4",
        IN_TEXT_AND_IMAGE,
        NO_FEATURES,
        "2026-03-24T00:00:00Z",
    )),
    // Z AI.
    text_model(
        "zai.glm-4.7",
        "GLM-4.7",
        "Z AI",
        "GLM-4",
        IN_TEXT,
        NO_FEATURES,
        "2026-01-06T00:00:00Z",
    ),
    text_model(
        "zai.glm-4.7-flash",
        "GLM-4.7 Flash",
        "Z AI",
        "GLM-4",
        IN_TEXT,
        NO_FEATURES,
        "2026-01-06T00:00:00Z",
    ),
    text_model(
        "zai.glm-5",
        "GLM-5",
        "Z AI",
        "GLM-5",
        IN_TEXT,
        NO_FEATURES,
        "2026-05-12T00:00:00Z",
    ),
    inference_profile_only(text_model(
        "zai.glm-5.3",
        "GLM-5.3",
        "Z AI",
        "GLM-5",
        IN_TEXT,
        CACHING_ONLY,
        "2026-09-22T00:00:00Z",
    )),
    inference_profile_only(text_model(
        "zai.glm-5.4",
        "GLM-5.4",
        "Z AI",
        "GLM-5",
        IN_TEXT,
        CACHING_ONLY,
        "2026-11-24T17:00:00Z",
    )),
];

/// The catalog as the per-service store holds it: one entry per `modelId`, keyed by it, so
/// iteration is in `modelId` order and a lookup by id is one map probe.
///
/// A newtype so it SEEDS ITSELF ([`Default`]) out of [`FOUNDATION_MODELS`]: the store
/// around it keeps its derived `Default`, and every handler that reports or resolves a
/// base model reads the catalog through the engine like any other part of this service's
/// state rather than reaching for the constant.
#[derive(Debug, Clone)]
pub struct FoundationModelCatalog(pub(super) BTreeMap<&'static str, FoundationModel>);

impl Default for FoundationModelCatalog {
    fn default() -> Self {
        Self(
            FOUNDATION_MODELS
                .iter()
                .map(|model| (model.model_id, *model))
                .collect(),
        )
    }
}

impl FoundationModelCatalog {
    /// Every model in the catalog, in `modelId` order.
    pub fn models(&self) -> impl Iterator<Item = &FoundationModel> {
        self.0.values()
    }

    /// The model a `modelId` names, or `None` when the catalog carries no such model.
    #[must_use]
    pub fn model(&self, model_id: &str) -> Option<&FoundationModel> {
        self.0.get(model_id)
    }

    /// The model a QUALIFIED base model id names: a `modelId` the catalog carries, or one
    /// of its ids followed by the `:`-separated version qualifiers AWS appends when it
    /// writes a base model id into a resource ARN (`…:0:8k`).
    ///
    /// Those qualifiers are part of the id a `CustomModelArn` embeds — its pattern admits
    /// `([:][a-z0-9-]{1,63}){0,2}` after the model id
    /// (`smithy_query(query="operation",operation="CreateCustomModelDeployment")`) — and
    /// they name a variant of the SAME published model, so the qualified id resolves to
    /// the catalog row its unqualified prefix names. Matching is at a `:` boundary only,
    /// so one model id is never read as a prefix of another.
    #[must_use]
    pub fn qualified_model(&self, qualified_model_id: &str) -> Option<&FoundationModel> {
        let mut candidate = qualified_model_id;
        loop {
            if let Some(model) = self.model(candidate) {
                return Some(model);
            }
            candidate = candidate.rsplit_once(':')?.0;
        }
    }

    /// What a `ModelIdentifier` naming a BASE model names: a model this account's catalog
    /// offers, a model this service still recognises and offers no longer
    /// ([`is_past_end_of_life`]), or no model at all.
    ///
    /// Both spellings the member admits are read — the bare model id and the model's
    /// `foundation-model` ARN ([`base_model_id_of`]) — and the id is resolved the way a base
    /// model id embedded in a resource is ([`Self::qualified_model`]), so a `:`-qualified
    /// variant names the published model it is a variant of.
    ///
    /// The three answers are what let an operation refuse a model it cannot act on for the
    /// right REASON: a model that exists but may not back this request is an eligibility or
    /// authorization decision of that operation, while only an identifier naming no model at
    /// all is a missing resource.
    #[must_use]
    pub fn resolve_base_model(&self, model_identifier: &str) -> BaseModelIdentity<'_> {
        let base_model_id = base_model_id_of(model_identifier);
        if let Some(model) = self.qualified_model(base_model_id) {
            return BaseModelIdentity::Offered(model);
        }
        if is_past_end_of_life(base_model_id) {
            return BaseModelIdentity::Retired;
        }
        BaseModelIdentity::Unknown
    }

    /// What a `modelId` handed to the foundation-model AGREEMENT surface names —
    /// `ListFoundationModelAgreementOffers`, `CreateFoundationModelAgreement` and
    /// `DeleteFoundationModelAgreement`.
    ///
    /// That surface asks ONE question of the member, so it is read here once: does this id
    /// name a model the published catalog offers under a provider's own terms
    /// ([`model_offered_under_agreement`])? Only such a model has an agreement for an offer
    /// to be an offer of and for a request to accept.
    ///
    /// The two ways an id names no such model are DIFFERENT diagnoses, which is why this
    /// reports them apart: a model the catalogue offers under NO agreement — one AWS
    /// publishes itself — is a model this surface does not act on, while a value naming no
    /// offered model at all (a model offered no longer, an id naming nothing) is a value this
    /// surface cannot read as an agreement-bearing model id, the INPUT fault this service
    /// states once ([`INVALID_MODEL_IDENTIFIER_MESSAGE`]). `modelId` is a `BedrockModelId`,
    /// whose pattern admits no ARN
    /// (`smithy_query(query="operation",operation="ListFoundationModelAgreementOffers")`), so
    /// no request to this surface carries the one spelling that reports a resource missing:
    /// telling a model that is GONE from one that was never there is what the CATALOGUE reads
    /// report ([`Self::resolve_base_model`], [`unoffered_foundation_model`]), while this
    /// surface answers about the TERMS a model is offered under rather than about a resource.
    #[must_use]
    pub fn agreement_subject(&self, model_id: &str) -> AgreementSubject<'_> {
        match self.resolve_base_model(model_id) {
            BaseModelIdentity::Offered(model) if model_offered_under_agreement(model) => {
                AgreementSubject::UnderAgreement(model)
            }
            BaseModelIdentity::Offered(_) => AgreementSubject::NotUnderAgreement,
            _ => AgreementSubject::Unreadable,
        }
    }

    /// The model whose AGREEMENT a `modelId` names, or `None` when the id names no model
    /// this service can act on the agreement of ([`Self::agreement_subject`], which tells
    /// the two reasons for that `None` apart).
    #[must_use]
    pub fn agreement_bearing_model(&self, model_id: &str) -> Option<&FoundationModel> {
        match self.agreement_subject(model_id) {
            AgreementSubject::UnderAgreement(model) => Some(model),
            _ => None,
        }
    }
}

/// What a `modelId` handed to the foundation-model agreement surface names
/// ([`FoundationModelCatalog::agreement_subject`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgreementSubject<'a> {
    /// A model the catalogue offers under its provider's own terms: the agreement an offer
    /// is an offer of, and a request accepts, exists.
    UnderAgreement(&'a FoundationModel),
    /// A model the catalogue offers under NO agreement — one AWS publishes itself — so this
    /// surface has no agreement of it to report or act on.
    NotUnderAgreement,
    /// A value this surface cannot read as the identifier of an agreement-bearing model.
    Unreadable,
}

impl AgreementSubject<'_> {
    /// The sentence a refusal about this subject carries, or `None` for a model that IS
    /// under an agreement — which is nothing to refuse.
    #[must_use]
    pub fn refusal_message(self) -> Option<&'static str> {
        match self {
            Self::UnderAgreement(_) => None,
            Self::NotUnderAgreement => Some(AGREEMENT_NOT_SUPPORTED_MESSAGE),
            Self::Unreadable => Some(INVALID_MODEL_IDENTIFIER_MESSAGE),
        }
    }
}

/// What this control plane answers a call on the foundation-model agreement surface naming a
/// model the catalogue offers under no agreement at all.
///
/// RECORDED behaviour, and a FIXED sentence: Amazon Bedrock reports that the MODEL has no
/// agreement rather than that the identifier could not be read, and quotes no part of the
/// request in it — so the sentence has no variable part to fill in. Stated once beside the
/// offers it is refused against, for the reason [`INVALID_MODEL_IDENTIFIER_MESSAGE`] is
/// stated once: one sentence for one class.
pub const AGREEMENT_NOT_SUPPORTED_MESSAGE: &str = "Agreement not supported for this model";

/// Whether this account reaches every model the catalog offers without asking for access to
/// one model at a time.
///
/// Reported beside the listing itself, because it is what tells a client whether a model it
/// found in the catalog needs an access request before it can be invoked, or is simply
/// there to be used. Account-level like [`ComAmazonawsBedrockAmazonbedrockcontrolplaneserviceState::use_case_for_model_access`],
/// and PUBLISHED rather than created: no operation of this service turns it off, so it
/// seeds itself the way the catalog does ([`FoundationModelCatalog::default`]) and a read
/// of it changes nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FoundationModelAccessDefault(pub(super) bool);

impl Default for FoundationModelAccessDefault {
    fn default() -> Self {
        Self(ACCESS_TO_ALL_MODELS_BY_DEFAULT)
    }
}

impl FoundationModelAccessDefault {
    /// Whether access to all models is on for this account.
    #[must_use]
    pub fn enabled(self) -> bool {
        self.0
    }
}

/// An account reaches the models this control plane offers without requesting access to
/// each one: the models that need a provider agreement accepted first say so through their
/// own offer ([`model_agreement_outstanding`]) rather than through this flag, so the flag
/// is the account-level default and not a per-model one.
pub const ACCESS_TO_ALL_MODELS_BY_DEFAULT: bool = true;

/// What a `modelId` naming a base model resolves to
/// ([`FoundationModelCatalog::resolve_base_model`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BaseModelIdentity<'a> {
    /// A model the published catalog offers: the row itself.
    Offered(&'a FoundationModel),
    /// A model this service recognises and no longer offers, so there is no row to read and
    /// nothing it is offered under.
    Retired,
    /// No model of this service: the identifier resolves to nothing at all.
    Unknown,
}

/// The base model ids this service still RECOGNISES although it offers the model no longer:
/// the ids AWS publishes as past their end of life ("Model lifecycle" in the Amazon Bedrock
/// User Guide) and that no published routing resource names — the ones that are still named
/// keep their whole published row instead ([`PAST_END_OF_LIFE_MODELS`]).
///
/// A model past its end of life is OFFERED by nobody, which is why [`FOUNDATION_MODELS`]
/// carries no row for one — no listing reports it and no read of the catalog resolves it.
/// Its id goes on naming a model this service knows, though, so a request that names one is
/// not a request whose identifier cannot be read: an operation deciding whether a model may
/// back what it is being asked for refuses it on THAT ground — the model is offered under
/// nothing — rather than reporting that the identifier names no model
/// ([`FoundationModelCatalog::resolve_base_model`]). This emulator's bedrock-runtime plane
/// keeps the same ids in its own inventory for the same reason, where they are answered with
/// the end-of-life refusal rather than an unreadable-identifier one.
pub const RETIRED_FOUNDATION_MODELS: &[&str] = &[
    "ai21.j2-grande-instruct",
    "ai21.j2-jumbo-instruct",
    "ai21.j2-mid-v1",
    "ai21.j2-ultra-v1",
    "ai21.jamba-1-5-mini-v1:0",
    "amazon.nova-canvas-v1:0",
    "amazon.titan-image-generator-v1",
    "amazon.titan-image-generator-v1:0",
    "amazon.titan-text-express-v1",
    "amazon.titan-text-lite-v1",
    "amazon.titan-text-lite-v1:0:4k",
    "amazon.titan-text-premier-v1:0",
    "anthropic.claude-instant-v1",
    "anthropic.claude-sonnet-4-20250514-v1:0",
    "anthropic.claude-v1",
    "anthropic.claude-v2",
    "anthropic.claude-v2:1",
    "meta.llama2-13b-chat-v1",
    "meta.llama2-70b-chat-v1",
    "stability.stable-diffusion-xl-v0",
];

/// The published rows of the models this service recognises and offers NO LONGER, which a
/// routing resource Amazon Bedrock publishes still names.
///
/// A model past its end of life is offered by nobody, so [`FOUNDATION_MODELS`] carries no
/// row for one and no listing reports it. The cross-region inference profile published over
/// a model and the default prompt router that routes to that profile are published
/// resources in their OWN right, though: AWS goes on publishing them once the model behind
/// them stops being offered, and each of them reports that model's own brand and the day it
/// launched. Those are published facts of the MODEL, so a row stays here for the catalogues
/// built over the models to read ([`published_row`]) instead of being copied into each of
/// them — and only while such a resource names the model, because a row nothing names is a
/// row no surface reports.
///
/// The id itself resolves exactly as any other past its end of life
/// ([`is_past_end_of_life`]): the model is offered under nothing, so no listing reports it
/// and every operation that resolves a base model refuses it with the end-of-life reason.
pub const PAST_END_OF_LIFE_MODELS: &[FoundationModel] = &[
    // The Anthropic Claude 3 and Claude 3.5 generations: offered no longer, and still the
    // models the published cross-region profiles of their line route to — one of them the
    // model the published Anthropic prompt router falls back to through such a profile.
    FoundationModel {
        model_id: "anthropic.claude-3-5-sonnet-20240620-v1:0",
        model_name: "Claude 3.5 Sonnet",
        provider_name: "Anthropic",
        model_family: "Claude 3.5",
        input_modalities: IN_TEXT_AND_IMAGE,
        output_modalities: OUT_TEXT,
        response_streaming_supported: true,
        customizations_supported: NO_CUSTOMIZATION,
        inference_types_supported: ON_DEMAND,
        features_supported: ROUTING_ONLY,
        lifecycle_status: LIFECYCLE_LEGACY,
        start_of_life_time: "2024-06-20T00:00:00Z",
        legacy_window: None,
    },
    FoundationModel {
        model_id: "anthropic.claude-3-5-sonnet-20241022-v2:0",
        model_name: "Claude 3.5 Sonnet",
        provider_name: "Anthropic",
        model_family: "Claude 3.5",
        input_modalities: IN_TEXT_AND_IMAGE,
        output_modalities: OUT_TEXT,
        response_streaming_supported: true,
        customizations_supported: NO_CUSTOMIZATION,
        inference_types_supported: ON_DEMAND,
        features_supported: ROUTING_ONLY,
        lifecycle_status: LIFECYCLE_LEGACY,
        start_of_life_time: "2024-10-22T00:00:00Z",
        legacy_window: None,
    },
    FoundationModel {
        model_id: "anthropic.claude-3-haiku-20240307-v1:0",
        model_name: "Claude 3 Haiku",
        provider_name: "Anthropic",
        model_family: "Claude 3",
        input_modalities: IN_TEXT_AND_IMAGE,
        output_modalities: OUT_TEXT,
        response_streaming_supported: true,
        customizations_supported: FINE_TUNING,
        inference_types_supported: ON_DEMAND,
        features_supported: ROUTING_ONLY,
        lifecycle_status: LIFECYCLE_LEGACY,
        start_of_life_time: "2024-03-13T00:00:00Z",
        legacy_window: None,
    },
    FoundationModel {
        model_id: "anthropic.claude-3-sonnet-20240229-v1:0",
        model_name: "Claude 3 Sonnet",
        provider_name: "Anthropic",
        model_family: "Claude 3",
        input_modalities: IN_TEXT_AND_IMAGE,
        output_modalities: OUT_TEXT,
        response_streaming_supported: true,
        customizations_supported: NO_CUSTOMIZATION,
        inference_types_supported: ON_DEMAND,
        features_supported: NO_FEATURES,
        lifecycle_status: LIFECYCLE_LEGACY,
        start_of_life_time: "2024-03-04T00:00:00Z",
        legacy_window: None,
    },
    // The Meta Llama 3.2 generation: the vision models take an image beside text, the small
    // ones text alone, and a cross-region profile is published over each of them.
    FoundationModel {
        model_id: "meta.llama3-2-11b-instruct-v1:0",
        model_name: "Llama 3.2 11B Instruct",
        provider_name: "Meta",
        model_family: "Llama 3.2",
        input_modalities: IN_TEXT_AND_IMAGE,
        output_modalities: OUT_TEXT,
        response_streaming_supported: true,
        customizations_supported: FINE_TUNING,
        inference_types_supported: ON_DEMAND,
        features_supported: NO_FEATURES,
        lifecycle_status: LIFECYCLE_LEGACY,
        start_of_life_time: "2024-09-25T00:00:00Z",
        legacy_window: None,
    },
    FoundationModel {
        model_id: "meta.llama3-2-1b-instruct-v1:0",
        model_name: "Llama 3.2 1B Instruct",
        provider_name: "Meta",
        model_family: "Llama 3.2",
        input_modalities: IN_TEXT,
        output_modalities: OUT_TEXT,
        response_streaming_supported: true,
        customizations_supported: FINE_TUNING,
        inference_types_supported: ON_DEMAND,
        features_supported: NO_FEATURES,
        lifecycle_status: LIFECYCLE_LEGACY,
        start_of_life_time: "2024-09-25T00:00:00Z",
        legacy_window: None,
    },
    FoundationModel {
        model_id: "meta.llama3-2-3b-instruct-v1:0",
        model_name: "Llama 3.2 3B Instruct",
        provider_name: "Meta",
        model_family: "Llama 3.2",
        input_modalities: IN_TEXT,
        output_modalities: OUT_TEXT,
        response_streaming_supported: true,
        customizations_supported: FINE_TUNING,
        inference_types_supported: ON_DEMAND,
        features_supported: NO_FEATURES,
        lifecycle_status: LIFECYCLE_LEGACY,
        start_of_life_time: "2024-09-25T00:00:00Z",
        legacy_window: None,
    },
    FoundationModel {
        model_id: "meta.llama3-2-90b-instruct-v1:0",
        model_name: "Llama 3.2 90B Instruct",
        provider_name: "Meta",
        model_family: "Llama 3.2",
        input_modalities: IN_TEXT_AND_IMAGE,
        output_modalities: OUT_TEXT,
        response_streaming_supported: true,
        customizations_supported: FINE_TUNING,
        inference_types_supported: ON_DEMAND,
        features_supported: NO_FEATURES,
        lifecycle_status: LIFECYCLE_LEGACY,
        start_of_life_time: "2024-09-25T00:00:00Z",
        legacy_window: None,
    },
];

/// The published row of a model offered no longer, or `None` when this service recognises no
/// such model or carries no row for it ([`PAST_END_OF_LIFE_MODELS`]).
#[must_use]
pub fn past_end_of_life_model(model_id: &str) -> Option<&'static FoundationModel> {
    PAST_END_OF_LIFE_MODELS
        .iter()
        .find(|model| model.model_id == model_id)
}

/// Whether `base_model_id` names a model this service recognises and offers no longer.
///
/// One reading for one question, because a model is past its end of life whether or not a
/// published routing resource still names it: the ids of the models nothing names
/// ([`RETIRED_FOUNDATION_MODELS`]) and the rows of the ones something does
/// ([`PAST_END_OF_LIFE_MODELS`]) are two records of the same lifecycle state.
#[must_use]
pub fn is_past_end_of_life(base_model_id: &str) -> bool {
    RETIRED_FOUNDATION_MODELS.contains(&base_model_id)
        || past_end_of_life_model(base_model_id).is_some()
}

/// The `foundation-model` ARN of `model_id` in `region`:
/// `arn:aws:bedrock:<region>::foundation-model/<modelId>`.
///
/// Built here rather than through `::engine::emulator_arn` because `FoundationModelArn` is
/// `^arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}::foundation-model/…$` — an EMPTY account
/// field, since a foundation model is published by AWS rather than owned by the account
/// reading it, so the canonical account id that helper interpolates would put this ARN
/// outside the pattern the model declares for it.
#[must_use]
pub fn foundation_model_arn(region: &str, model_id: &str) -> String {
    format!("arn:aws:{ARN_NAMESPACE}:{region}::foundation-model/{model_id}")
}

/// Whether `by_provider` — a `ListFoundationModels` `byProvider` filter — names `model`'s
/// provider.
///
/// Accepted spellings: the provider's own `providerName` as the catalog reports it, and the
/// provider segment of the `modelId` (everything before its first `.`), which is the
/// lowercase spelling the AWS CLI's own examples pass. Compared case-insensitively,
/// because `Provider` declares a pattern (`^[A-Za-z0-9- ]{1,63}$`) and no case.
#[must_use]
pub fn provider_matches(model: &FoundationModel, by_provider: &str) -> bool {
    let id_provider = model
        .model_id
        .split_once('.')
        .map_or(model.model_id, |(provider, _)| provider);
    by_provider.eq_ignore_ascii_case(model.provider_name)
        || by_provider.eq_ignore_ascii_case(id_provider)
}

// =============================================================================
// The capability projection of a published model
// =============================================================================
//
// Amazon Bedrock reports, beside the ten members `FoundationModelSummary` declares, the
// CAPABILITIES of the model: the family it belongs to, the invocation APIs it is reachable
// through, and whether guardrails, prompt caching, intelligent prompt routing, latency
// optimization and batch inference may be used with it. None of them is declared on the
// on-disk shape (`smithy_query(query="shape", shape="FoundationModelSummary")` lists
// modelArn/modelId/modelName/providerName/inputModalities/outputModalities/
// responseStreamingSupported/customizationsSupported/inferenceTypesSupported/
// modelLifecycle), so they are appended after it — a client decides from them whether it
// may stream, converse, guard, cache, route, batch or customise a model it picked out of
// the listing, which is what makes a listing that omits them undecidable.
//
// Each one is read off the PUBLISHED data of that model: the family, every feature of
// [`PUBLISHED_FEATURE_VALUES`] — each has its own "Supported models" table, so support for
// it is a fact about the model and not a consequence of what the model does, and batch
// inference publishes one table per region scope — and the two OpenAI-compatible endpoints
// ([`OPENAI_CHAT_COMPLETIONS_MODELS`], [`OPENAI_RESPONSES_MODELS`]), which are Amazon
// Bedrock surfaces in the shape of another API rather than a property of a provider. Only
// what genuinely FOLLOWS from an attribute the row already carries is computed — whether the
// answer arrives in one piece, whether a guardrail has written text to decide about — so a
// published fact is never derived from a model's modalities, streaming or provider. Nothing
// here is invented for a model: a feature no table lists the model in is simply not supported
// for it, which is where a freshly offered model starts.
//
// A capability is reported as a RECORD naming what is supported
// ([`CapabilitySupport`], [`BatchSupport`], [`FeaturesSupport`], [`ConverseSupport`])
// rather than as a bare boolean, because what one of them says about a model is more than
// one bit: batch inference, for instance, runs the base model, runs it from another region
// and runs a customization of it, and each of those is its own answer.
//
// And the capability members split by WHAT THEY ANSWER ABOUT. The ones that answer about an
// INVOCATION of the model — the APIs it is reachable through, the features Amazon Bedrock
// publishes for it, and the two of those features that are also reported one by one — are
// reported for every offered model, because every offered model can be invoked: a model
// that answers with a vector or an image is invoked through `InvokeModel` like any other,
// and a feature no table lists it in simply answers no for it. The ones that describe a
// CONVERSATION with the model, or a job built over one — the model's family line, the batch
// record and latency-optimized inference — are published for a model that ANSWERS A TURN of
// a conversation ([`model_answers_a_turn`]), spoken or written, and for no other, so the
// summary of a model that answers with a vector or an image reports none of those rather
// than one it made up. The Converse record is narrower still: it describes a WRITTEN
// conversation, so a model that answers by SPEAKING ([`model_speaks`]) carries none.

/// `ModelModality` — the modality a WRITTEN turn of a conversation is made of
/// (`crate::ops::types::MODEL_MODALITY_VALUES`).
pub(super) const MODALITY_TEXT: &str = "TEXT";

/// The `providerName` whose own API Amazon Bedrock's two OpenAI-compatible endpoints are the
/// shape of, and which publishes one ceiling for the whole line it serves its models under
/// ([`CONVERSE_PROVIDER_MAX_OUTPUT_TOKENS`]). WHICH models those endpoints serve is published
/// per model instead ([`OPENAI_CHAT_COMPLETIONS_MODELS`]), so this names the provider line
/// and nothing about an endpoint.
pub(super) const OPENAI_MODEL_PROVIDER: &str = "OpenAI";

/// The modality a turn of a SPOKEN conversation carries: the one a two-way stream is made
/// of, which a speech-to-speech model both takes and answers with ([`speech_model`]).
///
/// `ModelModality` declares TEXT, IMAGE and EMBEDDING in this model copy
/// (`crate::ops::types::MODEL_MODALITY_VALUES`) and no value for a spoken turn, while the
/// catalog publishes one for a model that carries a spoken conversation — RECORDED
/// behaviour, not modelled, like the capability members of a summary — so the value is
/// stated here and reported as published. A `byOutputModality` filter still accepts the
/// three values the enum declares and no other, because the validating walk runs on
/// operation INPUTS.
pub(super) const MODALITY_SPEECH: &str = "SPEECH";

/// `featuresSupported` — a prompt router may route a prompt to the model ("Supported models
/// and Regions for intelligent prompt routing").
pub(super) const FEATURE_INTELLIGENT_PROMPT_ROUTING: &str = "INTELLIGENT_PROMPT_ROUTING";
/// `featuresSupported` — the model is offered with latency-optimized inference ("Supported
/// models and Regions for latency-optimized inference").
pub(super) const FEATURE_LATENCY_OPTIMIZATION: &str = "LATENCY_OPTIMIZATION";
/// `featuresSupported` — a prompt prefix may be cached explicitly for the model ("Supported
/// models and Regions for prompt caching").
pub(super) const FEATURE_PROMPT_CACHING: &str = "PROMPT_CACHING";

/// Whether `model` takes part in a WRITTEN conversation: the turn it answers with is TEXT
/// and nothing else.
///
/// The precondition of every capability that acts on a WRITTEN turn — the Converse record,
/// guardrails and prompt optimization — so an embedding or image model, which says nothing
/// a written turn can be built from, has none of them, and neither has a model that answers
/// by SPEAKING ([`model_speaks`]): a spoken turn is carried by the bidirectional stream the
/// model is driven through rather than by the written-conversation surfaces, even though the
/// model also answers the text its speech transcribes.
#[must_use]
pub fn model_is_conversational(model: &FoundationModel) -> bool {
    model.output_modalities.contains(&MODALITY_TEXT) && !model_speaks(model)
}

/// Whether `model` answers by SPEAKING: it produces [`MODALITY_SPEECH`], the modality a
/// SPOKEN turn of a conversation is made of.
///
/// A spoken answer arrives as it is spoken rather than in one piece, so it decides the
/// calling modes an invocation API offers for the model
/// ([`model_inference_apis_supported`]): a spoken turn is answered through a stream and
/// through nothing else.
#[must_use]
pub fn model_speaks(model: &FoundationModel) -> bool {
    model.output_modalities.contains(&MODALITY_SPEECH)
}

/// Whether `model` answers a TURN of a conversation at all, spoken or written: it produces
/// TEXT ([`MODALITY_TEXT`]) or SPEECH ([`MODALITY_SPEECH`]).
///
/// What a client CONVERSES with, as against a model whose answer is an artifact — a vector
/// or an image — that no further turn can be built from. It is what the members describing a
/// conversation with the model or a job built over it are reported for: the family line the
/// model belongs to, the batch record and latency-optimized inference.
#[must_use]
pub fn model_answers_a_turn(model: &FoundationModel) -> bool {
    model_is_conversational(model) || model_speaks(model)
}

/// Whether a guardrail may be applied to `model`.
///
/// A guardrail decides about CONTENT: the written text a turn carries to the model and the
/// written text the model answers with, which is what a topic, word or contextual-grounding
/// policy evaluates — so it applies to a model whose turn is that text
/// ([`model_is_conversational`]), and not to one whose answer is a vector or a stream of
/// speech, where there is no written turn to decide about.
///
/// Beside those, Amazon Bedrock publishes guardrail support for the IMAGE models its own
/// table lists ([`GUARDRAIL_IMAGE_MODELS`]): an image a model generates is content a policy
/// decides about too, and whether that is offered for a given image model is published with
/// the model rather than implied by its modality — so one image model of a provider carries
/// it and an older one of the same provider does not.
#[must_use]
pub fn model_guardrails_supported(model: &FoundationModel) -> bool {
    model_is_conversational(model) || GUARDRAIL_IMAGE_MODELS.contains(&model.model_id)
}

/// The image models a guardrail may be applied to, by `modelId`, in `modelId` order.
///
/// The guardrail table's own entries for models that answer with an IMAGE, as the catalog
/// Amazon Bedrock serves for the region publishes them; an image model in no row reports no
/// guardrail support ([`model_guardrails_supported`]).
pub const GUARDRAIL_IMAGE_MODELS: &[&str] = &[
    "stability.sd3-5-large-v1:0",
    "stability.stable-conservative-upscale-v1:0",
    "stability.stable-creative-upscale-v1:0",
    "stability.stable-fast-upscale-v1:0",
    "stability.stable-image-control-sketch-v1:0",
    "stability.stable-image-control-structure-v1:0",
    "stability.stable-image-core-v1:1",
    "stability.stable-image-erase-object-v1:0",
    "stability.stable-image-inpaint-v1:0",
    "stability.stable-image-remove-background-v1:0",
    "stability.stable-image-search-recolor-v1:0",
    "stability.stable-image-search-replace-v1:0",
    "stability.stable-image-style-guide-v1:0",
    "stability.stable-image-ultra-v1:1",
    "stability.stable-outpaint-v1:0",
    "stability.stable-style-transfer-v1:0",
];

/// Whether `feature` — one of [`PUBLISHED_FEATURE_VALUES`] — is published for `model`.
pub(super) fn model_publishes_feature(model: &FoundationModel, feature: &str) -> bool {
    model.features_supported.contains(&feature)
}

/// Whether a prompt prefix may be cached explicitly for `model`.
#[must_use]
pub fn model_explicit_prompt_caching(model: &FoundationModel) -> bool {
    model_publishes_feature(model, FEATURE_PROMPT_CACHING)
}

/// One capability of a model as a summary reports it: the RECORD naming whether that
/// capability may be used with the model, which is the form each capability member of a
/// summary carries rather than a bare boolean.
#[must_use]
pub fn capability_support(is_supported: bool) -> CapabilitySupport {
    CapabilitySupport {
        is_supported: Some(is_supported),
    }
}

/// Whether a prompt router may route a prompt to `model`.
#[must_use]
pub fn model_intelligent_prompt_routing(model: &FoundationModel) -> bool {
    model_publishes_feature(model, FEATURE_INTELLIGENT_PROMPT_ROUTING)
}

/// Whether `model` is offered with latency-optimized inference.
#[must_use]
pub fn model_latency_optimization_supported(model: &FoundationModel) -> bool {
    model_publishes_feature(model, FEATURE_LATENCY_OPTIMIZATION)
}

/// Whether a model invocation job may run `model` over a dataset, as the record a summary
/// reports it: a job runs the base model itself, runs it from another region, and runs a
/// CUSTOMIZATION of it.
///
/// Each of the three is read off the published list of the SCOPE it answers about rather than
/// off one batch bit, because each is published in its own right: the base model's scope and
/// the cross-region scope have a supported-models table each
/// ([`BATCH_INFERENCE_FEATURE_IN_REGION`], [`BATCH_INFERENCE_FEATURE_CROSS_REGION`]), and
/// running a customization needs the model to accept a customization at all, so it holds of a
/// model whose `customizationsSupported` is not empty and of no other.
///
/// The same two lists `featuresSupported.batchInference` answers out of
/// ([`model_batch_inference_support`]), so these members and that record cannot disagree
/// about one published fact: whether a job submitted in a scope may run the model is stated
/// ONCE, by the scope's own list.
#[must_use]
pub fn model_batch_support(model: &FoundationModel) -> BatchSupport {
    let in_region = model_batch_supported(model);
    BatchSupport {
        base_model_supported: Some(in_region),
        cross_region_supported: Some(model_cross_region_batch_supported(model)),
        custom_model_supported: Some(in_region && !model.customizations_supported.is_empty()),
    }
}

/// Whether a model invocation job submitted in the region `model` is offered in may run it
/// over a dataset: the in-region scope's own published list
/// ([`BATCH_INFERENCE_FEATURE_IN_REGION`]) and nothing else — a row carries no second copy of
/// it, so the two members a summary reports the scope through answer alike.
#[must_use]
pub fn model_batch_supported(model: &FoundationModel) -> bool {
    BATCH_INFERENCE_FEATURE_IN_REGION.contains(&model.model_id)
}

/// Whether a model invocation job submitted in ANOTHER region may run `model` over a
/// dataset: the cross-region scope's own published list
/// ([`BATCH_INFERENCE_FEATURE_CROSS_REGION`]), published for the model in its own right, so a
/// model a job may run where it is offered is not thereby one a job elsewhere may run.
#[must_use]
pub fn model_cross_region_batch_supported(model: &FoundationModel) -> bool {
    BATCH_INFERENCE_FEATURE_CROSS_REGION.contains(&model.model_id)
}

/// The invocation APIs `model` is reachable through, as the RECORD a summary reports them
/// in: one member per API, each naming the calling modes that API offers FOR THIS MODEL.
///
/// A record rather than a list of API names because what an API offers for a model is more
/// than one bit, and a client reads the mode it is about to use by name: `converse` answers
/// a turn (`sync`) and streams that answer (`streaming`), and `invokeModel` answers in one
/// piece (`sync`), streams an answer back (`responseStreaming`) and carries a stream in both
/// directions (`bidirectionalStreaming`).
///
/// Each mode is read off the catalog row, and what decides every SYNC mode is whether the
/// model's answer arrives in ONE PIECE as the response to the call: a model that SPEAKS its
/// answer ([`model_speaks`]) is reached through a stream and through nothing else, and a
/// model whose answer is an artifact Amazon Bedrock writes to Amazon S3 instead of a
/// response body ([`model_async_invoke_supported`]) is reached by starting an asynchronous
/// invocation, so neither offers a sync mode however it is called. So `invokeModel` answers
/// in one piece for every model that neither speaks nor generates such an artifact, whatever
/// else it produces, and streams its answer exactly where the row streams;
/// `converse` answers a WRITTEN turn in one piece for a conversational model
/// ([`model_is_conversational`]) and streams a turn for any model that takes part in a
/// conversation at all, spoken or written, and streams it; each of the two OpenAI-compatible
/// endpoints reaches the models Amazon Bedrock publishes it FOR
/// ([`model_open_ai_chat_completions_supported`], [`model_open_ai_responses_supported`]);
/// and the two long-running modes are
/// [`model_async_invoke_supported`] and [`model_bidirectional_streaming_supported`].
#[must_use]
pub fn model_inference_apis_supported(model: &FoundationModel) -> InferenceApisSupport {
    let conversational = model_is_conversational(model);
    let speaks = model_speaks(model);
    let asynchronous = model_async_invoke_supported(model);
    InferenceApisSupport {
        async_invoke: Some(asynchronous),
        converse: Some(ConverseApiSupport {
            streaming: Some((conversational || speaks) && model.response_streaming_supported),
            sync: Some(conversational),
        }),
        invoke_model: Some(InvokeModelApiSupport {
            bidirectional_streaming: Some(model_bidirectional_streaming_supported(model)),
            response_streaming: Some(model.response_streaming_supported),
            sync: Some(!speaks && !asynchronous),
        }),
        open_ai_chat_completions: Some(model_open_ai_chat_completions_supported(model)),
        open_ai_responses: Some(model_open_ai_responses_supported(model)),
    }
}

/// Whether Amazon Bedrock serves `model` on its OpenAI-compatible CHAT COMPLETIONS endpoint.
///
/// PUBLISHED per model ([`OPENAI_CHAT_COMPLETIONS_MODELS`]) rather than implied by the
/// model's provider: the endpoint is an Amazon Bedrock surface in the SHAPE of the OpenAI
/// API, not the provider's own, so which models it serves is a fact Amazon Bedrock publishes
/// model by model — a provider whose own API the endpoint imitates has models the endpoint
/// does not serve, and models of every other provider are served on it.
///
/// A model the table does not name reads what its published LINE states — the entries of the
/// same `providerName` and `modelFamily` published no later than it — rather than nothing: the
/// endpoint is published for a line the catalog carries, so a later entry of that line is
/// served on it too, and only a model whose line the table names nowhere is served on Amazon
/// Bedrock's own invocation APIs alone.
#[must_use]
pub fn model_open_ai_chat_completions_supported(model: &FoundationModel) -> bool {
    OPENAI_CHAT_COMPLETIONS_MODELS.contains(&model.model_id)
        || line_publishes(OPENAI_CHAT_COMPLETIONS_MODELS, model)
}

/// Whether Amazon Bedrock serves `model` on its OpenAI-compatible RESPONSES endpoint.
///
/// Published per model ([`OPENAI_RESPONSES_MODELS`]) for the reason
/// [`model_open_ai_chat_completions_supported`] is, and published SEPARATELY from the Chat
/// Completions endpoint: the two endpoints are two surfaces, so a model served on one is not
/// thereby served on the other.
#[must_use]
pub fn model_open_ai_responses_supported(model: &FoundationModel) -> bool {
    OPENAI_RESPONSES_MODELS.contains(&model.model_id) || line_publishes(OPENAI_RESPONSES_MODELS, model)
}

/// The models Amazon Bedrock serves on its OpenAI-compatible Chat Completions endpoint, by
/// `modelId`.
///
/// A published per-model fact, in `modelId` order. A model in no row whose LINE is in no row
/// either is served on Amazon Bedrock's own invocation APIs alone, which is where a model of a
/// line nothing publishes the endpoint for starts.
pub const OPENAI_CHAT_COMPLETIONS_MODELS: &[&str] = &[
    "deepseek.v3-v1:0",
    "deepseek.v3.2",
    "google.gemma-3-12b-it",
    "google.gemma-3-27b-it",
    "google.gemma-3-4b-it",
    "minimax.minimax-m2",
    "minimax.minimax-m2.1",
    "minimax.minimax-m2.5",
    "mistral.devstral-2-123b",
    "mistral.magistral-small-2509",
    "mistral.ministral-3-14b-instruct",
    "mistral.ministral-3-3b-instruct",
    "mistral.ministral-3-8b-instruct",
    "mistral.mistral-large-3-675b-instruct",
    "mistral.voxtral-mini-3b-2507",
    "mistral.voxtral-small-24b-2507",
    "moonshot.kimi-k2-thinking",
    "moonshotai.kimi-k2.5",
    "moonshotai.kimi-k3",
    "nvidia.nemotron-nano-12b-v2",
    "nvidia.nemotron-nano-3-30b",
    "nvidia.nemotron-nano-9b-v2",
    "nvidia.nemotron-super-3-120b",
    "openai.gpt-5.4",
    "openai.gpt-5.5",
    "openai.gpt-5.6-luna",
    "openai.gpt-5.6-sol",
    "openai.gpt-5.6-terra",
    "openai.gpt-6-astra",
    "openai.gpt-6-luna",
    "openai.gpt-6-sol",
    "openai.gpt-6.1-sol",
    "openai.gpt-oss-120b-1:0",
    "openai.gpt-oss-20b-1:0",
    "openai.gpt-oss-safeguard-120b",
    "openai.gpt-oss-safeguard-20b",
    "qwen.qwen3-235b-a22b-2507-v1:0",
    "qwen.qwen3-32b-v1:0",
    "qwen.qwen3-coder-30b-a3b-v1:0",
    "qwen.qwen3-coder-480b-a35b-v1:0",
    "qwen.qwen3-next-80b-a3b",
    "qwen.qwen3-vl-235b-a22b",
    "writer.palmyra-vision-7b",
    "xai.grok-4.6",
    "xai.grok-4.7",
    "zai.glm-4.7",
    "zai.glm-4.7-flash",
    "zai.glm-5",
    "zai.glm-5.3",
];

/// The models Amazon Bedrock serves on its OpenAI-compatible Responses endpoint, by
/// `modelId`.
///
/// Published in its own right beside [`OPENAI_CHAT_COMPLETIONS_MODELS`], in `modelId` order:
/// the Responses endpoint is a surface of its own, so this is not that table — several models
/// Chat Completions serves are published for it and nothing else.
pub const OPENAI_RESPONSES_MODELS: &[&str] = &[
    "deepseek.v3.2",
    "google.gemma-3-12b-it",
    "google.gemma-3-27b-it",
    "google.gemma-3-4b-it",
    "minimax.minimax-m2",
    "minimax.minimax-m2.1",
    "minimax.minimax-m2.5",
    "mistral.devstral-2-123b",
    "mistral.magistral-small-2509",
    "mistral.ministral-3-14b-instruct",
    "mistral.ministral-3-3b-instruct",
    "mistral.ministral-3-8b-instruct",
    "mistral.mistral-large-3-675b-instruct",
    "mistral.voxtral-mini-3b-2507",
    "mistral.voxtral-small-24b-2507",
    "moonshot.kimi-k2-thinking",
    "moonshotai.kimi-k2.5",
    "moonshotai.kimi-k3",
    "nvidia.nemotron-nano-12b-v2",
    "nvidia.nemotron-nano-3-30b",
    "nvidia.nemotron-nano-9b-v2",
    "nvidia.nemotron-super-3-120b",
    "openai.gpt-5.4",
    "openai.gpt-5.5",
    "openai.gpt-5.6-luna",
    "openai.gpt-5.6-sol",
    "openai.gpt-5.6-terra",
    "openai.gpt-6-astra",
    "openai.gpt-6-luna",
    "openai.gpt-6-sol",
    "openai.gpt-6.1-sol",
    "openai.gpt-oss-safeguard-120b",
    "openai.gpt-oss-safeguard-20b",
    "qwen.qwen3-next-80b-a3b",
    "qwen.qwen3-vl-235b-a22b",
    "writer.palmyra-vision-7b",
    "xai.grok-4.6",
    "xai.grok-4.7",
    "zai.glm-4.7",
    "zai.glm-4.7-flash",
    "zai.glm-5",
    "zai.glm-5.3",
];

/// Whether an ASYNCHRONOUS invocation may be started for `model`.
///
/// `StartAsyncInvoke` answers with an artifact written to Amazon S3 instead of with a
/// response body, which is how Amazon Bedrock serves a model whose generation takes minutes
/// — a model that generates a CLIP ([`MODALITY_VIDEO`]), which is what the catalog publishes
/// for a video-generation row ([`video_model`]).
#[must_use]
pub fn model_async_invoke_supported(model: &FoundationModel) -> bool {
    model.output_modalities.contains(&MODALITY_VIDEO)
}

/// Whether `model` is reachable through a stream that runs in BOTH directions.
///
/// `InvokeModelWithBidirectionalStream` carries the conversation as a stream each way: the
/// caller streams what it says while the model streams what it answers. That takes a model
/// whose input and output are both the streamed modality a spoken turn is made of
/// ([`MODALITY_SPEECH`]), which is what a speech-to-speech model publishes
/// ([`speech_model`]) and what no other row of this catalog does.
#[must_use]
pub fn model_bidirectional_streaming_supported(model: &FoundationModel) -> bool {
    model.input_modalities.contains(&MODALITY_SPEECH)
        && model.output_modalities.contains(&MODALITY_SPEECH)
}

/// Whether a model invocation job may run `model` over a dataset, as the record the FEATURE
/// record reports it in: a job runs the model from the region the model is offered in, and
/// from another region, and each scope is its own answer.
///
/// Read off the batch-inference FEATURE's OWN supported-models lists through the same two
/// readings `batchSupported` answers out of ([`model_batch_supported`],
/// [`model_cross_region_batch_supported`]): the catalog publishes a model's batch inference
/// per region scope and states each scope ONCE, so the two members a summary reports a scope
/// through — whether a job accepts the model in it and whether the feature is offered for the
/// model in it — cannot disagree about it.
#[must_use]
pub fn model_batch_inference_support(model: &FoundationModel) -> BatchInferenceSupport {
    BatchInferenceSupport {
        cross_region: Some(model_cross_region_batch_supported(model)),
        in_region: Some(model_batch_supported(model)),
    }
}

/// The models the batch-inference FEATURE's own supported-models table lists for the region
/// the model is offered in, by `modelId`, in `modelId` order.
///
/// A published per-model list, like every other feature's table: a model in no row is
/// reported as not offered the feature in that scope, which is where a freshly offered model
/// starts. The rows of the models offered no longer are carried too, so the catalogues
/// published over those models keep reporting what was published for them.
pub const BATCH_INFERENCE_FEATURE_IN_REGION: &[&str] = &[
    "amazon.nova-2-lite-v1:0",
    "amazon.titan-embed-image-v1:0",
    "amazon.titan-embed-text-v2:0",
    "anthropic.claude-3-5-sonnet-20240620-v1:0",
    "anthropic.claude-3-5-sonnet-20241022-v2:0",
    "anthropic.claude-3-haiku-20240307-v1:0",
    "anthropic.claude-3-sonnet-20240229-v1:0",
    "cohere.command-light-text-v14",
    "cohere.command-light-text-v14:7:4k",
    "cohere.command-text-v14",
    "cohere.command-text-v14:7:4k",
    "deepseek.r1-v1:0",
    "deepseek.v3-v1:0",
    "deepseek.v3.2",
    "google.gemma-3-12b-it",
    "google.gemma-3-27b-it",
    "google.gemma-3-4b-it",
    "meta.llama3-1-70b-instruct-v1:0",
    "meta.llama3-1-70b-instruct-v1:0:128k",
    "meta.llama3-1-8b-instruct-v1:0",
    "meta.llama3-1-8b-instruct-v1:0:128k",
    "meta.llama3-2-11b-instruct-v1:0",
    "meta.llama3-2-1b-instruct-v1:0",
    "meta.llama3-2-3b-instruct-v1:0",
    "meta.llama3-2-90b-instruct-v1:0",
    "meta.llama3-70b-instruct-v1:0",
    "meta.llama3-8b-instruct-v1:0",
    "minimax.minimax-m2",
    "minimax.minimax-m2.1",
    "minimax.minimax-m2.5",
    "mistral.devstral-2-123b",
    "mistral.magistral-small-2509",
    "mistral.ministral-3-14b-instruct",
    "mistral.ministral-3-3b-instruct",
    "mistral.ministral-3-8b-instruct",
    "mistral.mistral-large-2407-v1:0",
    "mistral.mistral-large-3-675b-instruct",
    "mistral.voxtral-mini-3b-2507",
    "mistral.voxtral-small-24b-2507",
    "moonshot.kimi-k2-thinking",
    "moonshotai.kimi-k2.5",
    "nvidia.nemotron-nano-12b-v2",
    "nvidia.nemotron-nano-3-30b",
    "nvidia.nemotron-nano-9b-v2",
    "nvidia.nemotron-super-3-120b",
    "openai.gpt-oss-120b-1:0",
    "openai.gpt-oss-20b-1:0",
    "openai.gpt-oss-safeguard-120b",
    "openai.gpt-oss-safeguard-20b",
    "qwen.qwen3-235b-a22b-2507-v1:0",
    "qwen.qwen3-32b-v1:0",
    "qwen.qwen3-coder-30b-a3b-v1:0",
    "qwen.qwen3-coder-480b-a35b-v1:0",
    "qwen.qwen3-next-80b-a3b",
    "qwen.qwen3-vl-235b-a22b",
    "writer.palmyra-vision-7b",
    "writer.palmyra-x4-v1:0",
    "writer.palmyra-x5-v1:0",
    "zai.glm-4.7",
    "zai.glm-4.7-flash",
    "zai.glm-5",
];

/// The models the batch-inference feature's own supported-models table lists for ANOTHER
/// region, by `modelId`, in `modelId` order: the cross-region scope's table, which is its own
/// published list for the reason [`BATCH_INFERENCE_FEATURE_IN_REGION`] is.
pub const BATCH_INFERENCE_FEATURE_CROSS_REGION: &[&str] = &[
    "amazon.nova-2-lite-v1:0",
    "amazon.nova-lite-v1:0",
    "amazon.nova-micro-v1:0",
    "amazon.nova-pro-v1:0",
    "anthropic.claude-3-5-sonnet-20240620-v1:0",
    "anthropic.claude-3-5-sonnet-20241022-v2:0",
    "anthropic.claude-3-haiku-20240307-v1:0",
    "anthropic.claude-3-sonnet-20240229-v1:0",
    "anthropic.claude-haiku-4-5-20251001-v1:0",
    "anthropic.claude-opus-4-5-20251101-v1:0",
    "anthropic.claude-opus-4-6-v1",
    "anthropic.claude-opus-5",
    "anthropic.claude-sonnet-4-5-20250929-v1:0",
    "anthropic.claude-sonnet-4-6",
    "cohere.command-light-text-v14",
    "cohere.command-light-text-v14:7:4k",
    "cohere.command-text-v14",
    "cohere.command-text-v14:7:4k",
    "deepseek.r1-v1:0",
    "meta.llama3-1-70b-instruct-v1:0",
    "meta.llama3-1-70b-instruct-v1:0:128k",
    "meta.llama3-1-8b-instruct-v1:0",
    "meta.llama3-1-8b-instruct-v1:0:128k",
    "meta.llama3-2-11b-instruct-v1:0",
    "meta.llama3-2-1b-instruct-v1:0",
    "meta.llama3-2-3b-instruct-v1:0",
    "meta.llama3-2-90b-instruct-v1:0",
    "meta.llama3-3-70b-instruct-v1:0",
    "meta.llama3-3-70b-instruct-v1:0:128k",
    "meta.llama3-70b-instruct-v1:0",
    "meta.llama3-8b-instruct-v1:0",
    "meta.llama4-maverick-17b-instruct-v1:0",
    "meta.llama4-scout-17b-instruct-v1:0",
];

/// The features published for `model` ([`FoundationModel::features_supported`]), as the
/// record a summary reports them in: one member per feature of
/// [`PUBLISHED_FEATURE_VALUES`], naming whether the catalog publishes that feature for the
/// model, beside the two features that follow from what the model IS rather than from a
/// supported-models table — a token count ([`model_count_tokens_supported`]) and Provisioned
/// Throughput ([`supports_provisioned_throughput`], the same fact that decides whether one
/// can be bought over the model) — so a client tests one feature by name.
///
/// The same set the capability members beside it report one by one, so the record and those
/// members cannot disagree: a feature is named supported here exactly while the row
/// publishes it — and a model no feature's supported-models table lists, where a freshly
/// offered model starts, has every member of the record answer no. Batch inference answers
/// with a RECORD of its own ([`model_batch_inference_support`]), out of the feature's own
/// per-scope tables, because it is published per region scope rather than as one bit and in
/// its own right rather than off what a job accepts.
#[must_use]
pub fn model_features_supported(model: &FoundationModel) -> FeaturesSupport {
    let published = |feature: &str| Some(model_publishes_feature(model, feature));
    FeaturesSupport {
        batch_inference: Some(model_batch_inference_support(model)),
        count_tokens: Some(model_count_tokens_supported(model)),
        intelligent_prompt_routing: published(FEATURE_INTELLIGENT_PROMPT_ROUTING),
        latency_optimization: published(FEATURE_LATENCY_OPTIMIZATION),
        prompt_caching: published(FEATURE_PROMPT_CACHING),
        prompt_optimization: Some(model_prompt_optimization_supported(model)),
        provisioned_throughput: Some(supports_provisioned_throughput(model)),
    }
}

/// Whether a prompt may be OPTIMIZED for `model`.
///
/// PUBLISHED per model in the feature's OWN supported-models table
/// ([`PROMPT_OPTIMIZATION_MODELS`]) rather than implied by what the model does or carried on
/// the row beside the features that are: an advanced prompt optimization job rewrites a
/// prompt TEMPLATE for the models it is told to target, and Amazon Bedrock publishes the
/// models it may be asked for one by one — so two models of one provider differ here, a
/// model the table does not list publishes no prompt optimization however conversational it
/// is, and a model that answers a vector or an image is listed where the feature is offered
/// for it.
#[must_use]
pub fn model_prompt_optimization_supported(model: &FoundationModel) -> bool {
    PROMPT_OPTIMIZATION_MODELS.contains(&model.model_id)
}

/// The models a prompt may be optimized for, by `modelId`, in `modelId` order.
///
/// The feature's own supported-models table, as the catalog Amazon Bedrock serves for the
/// region publishes it; a model in no row reports no prompt optimization
/// ([`model_prompt_optimization_supported`]).
pub const PROMPT_OPTIMIZATION_MODELS: &[&str] = &[
    "amazon.nova-2-lite-v1:0",
    "amazon.nova-lite-v1:0",
    "amazon.nova-micro-v1:0",
    "amazon.rerank-v1:0",
    "amazon.titan-embed-g1-text-02",
    "amazon.titan-embed-image-v1",
    "amazon.titan-embed-image-v1:0",
    "amazon.titan-embed-text-v1",
    "amazon.titan-embed-text-v1:2:8k",
    "amazon.titan-embed-text-v2:0",
    "anthropic.claude-fable-5",
    "anthropic.claude-fable-5-1",
    "anthropic.claude-haiku-4-5-20251001-v1:0",
    "anthropic.claude-opus-4-5-20251101-v1:0",
    "anthropic.claude-opus-4-6-v1",
    "anthropic.claude-opus-4-7",
    "anthropic.claude-opus-4-8",
    "anthropic.claude-opus-5",
    "anthropic.claude-opus-5-5",
    "anthropic.claude-sonnet-4-5-20250929-v1:0",
    "anthropic.claude-sonnet-4-6",
    "anthropic.claude-sonnet-5",
    "anthropic.claude-sonnet-5-5",
    "cohere.embed-english-v3",
    "cohere.embed-english-v3:0:512",
    "cohere.embed-multilingual-v3",
    "cohere.embed-multilingual-v3:0:512",
    "cohere.rerank-v3-5:0",
    "deepseek.r1-v1:0",
    "luma.ray-v2:0",
    "meta.llama3-1-70b-instruct-v1:0",
    "meta.llama3-1-70b-instruct-v1:0:128k",
    "meta.llama3-1-8b-instruct-v1:0",
    "meta.llama3-1-8b-instruct-v1:0:128k",
    "meta.llama3-3-70b-instruct-v1:0",
    "meta.llama3-3-70b-instruct-v1:0:128k",
    "meta.llama3-70b-instruct-v1:0",
    "meta.llama3-8b-instruct-v1:0",
    "meta.llama4-maverick-17b-instruct-v1:0",
    "meta.llama4-scout-17b-instruct-v1:0",
    "mistral.mistral-7b-instruct-v0:2",
    "mistral.mistral-large-2402-v1:0",
    "mistral.mistral-large-2407-v1:0",
    "mistral.mixtral-8x7b-instruct-v0:1",
    "mistral.pixtral-large-2502-v1:0",
    "stability.sd3-5-large-v1:0",
    "stability.stable-image-core-v1:1",
    "stability.stable-image-ultra-v1:1",
    "writer.palmyra-x4-v1:0",
    "writer.palmyra-x5-v1:0",
];

/// Whether the tokens of a conversation may be COUNTED for `model`.
///
/// A count is the MODEL's own tokenizer's, so Amazon Bedrock publishes the models it answers
/// one for in that operation's own supported-models table ([`COUNT_TOKENS_MODELS`]) rather
/// than for a whole provider: two models of one provider differ here, and a model the table
/// does not list publishes no count however conversational it is — which is where a freshly
/// offered model starts.
#[must_use]
pub fn model_count_tokens_supported(model: &FoundationModel) -> bool {
    COUNT_TOKENS_MODELS.contains(&model.model_id)
}

/// The models a token count is served for, by `modelId`, in `modelId` order.
///
/// A published per-model list for the reason [`model_count_tokens_supported`] states; a model
/// in no row reports no count.
pub(super) const COUNT_TOKENS_MODELS: &[&str] = &[
    "anthropic.claude-haiku-4-5-20251001-v1:0",
    "anthropic.claude-opus-4-1-20250805-v1:0",
    "anthropic.claude-opus-4-5-20251101-v1:0",
    "anthropic.claude-opus-4-6-v1",
    "anthropic.claude-sonnet-4-5-20250929-v1:0",
    "anthropic.claude-sonnet-4-6",
];

/// What the Converse API supports for `model`, or `None` for a model Converse does not
/// reach at all ([`model_is_conversational`]) — nothing it answers is a WRITTEN turn of a
/// conversation, so the catalog publishes no Converse record for it: neither for a model
/// whose answer is a vector or an image, nor for one that answers by SPEAKING
/// ([`model_speaks`]), whose conversation is carried by a stream in both directions.
///
/// Reported beside `inferenceAPIsSupported` because Converse is the API a conversational
/// client drives the model through, and every member of the record is something that client
/// has to know before it starts a conversation. Each one is read off the row or off what
/// this emulator's inference plane serves, and a member nothing publishes for a model is
/// left absent rather than filled with a value invented for it:
///
/// A member's PRESENCE follows from whether the catalog PUBLISHES a value for it. A member
/// that answers a question EVERY Converse client has to settle before it sends a turn — how
/// large an answer it may ask for, what the turn may attach — is reported for every model
/// the API reaches, with the EMPTY answer of its own type where the model takes no such
/// attachment (the empty list for a format set), because "this model takes none" is a
/// published answer a client can act on. A member that reports what the model's own
/// published ENTRY contributes — the provider-specific fields a request may carry, the stop
/// sequences the line halts at by default, the answer size a request gets when it asks for
/// none — is reported for a model whose entry states it, WHATEVER that entry states: the
/// empty field schema and the empty stop-sequence set are published values of their own,
/// which say the entry was written and adds no field and names no sequence. A model whose
/// entry states none of them carries no such member at all, because the catalog has nothing
/// to report for it — so each of these members is read off its own published per-model table
/// rather than decided from the model's modalities or provider.
///
/// * `streamingSupported` is the model's own `responseStreamingSupported`.
/// * `maxTokensMaximum` is the ceiling published for the model's line
///   ([`model_max_output_tokens`]), which is the ceiling the inference plane caps a
///   generated answer at, and `maxTokensDefault` the size the line answers at when a request
///   asks for none ([`model_max_tokens_default`]); each is absent for a line that publishes
///   no figure of that kind.
/// * `systemRoleSupported` holds of a model Converse reaches: a system role is part of the
///   conversation the API carries rather than of any one model's integration.
/// * `reasoningSupported` is published per model ([`REASONING_MODELS`]) and names where the
///   reasoning arrives as well as whether it is asked for ([`model_reasoning_support`]), so
///   it is reported for a model whose line publishes extended reasoning and for no other: a
///   model that reasons nowhere raises no question about where its reasoning would arrive.
/// * `stopSequencesDefault` is the set of sequences the model's published entry halts at
///   before a request names any ([`model_stop_sequences_default`]) — the empty set for every
///   entry this catalog carries that states one, and absent for an entry that states none.
/// * `userImageTypesSupported` and `userVideoTypesSupported` are the formats a turn may
///   carry TO the model in a modality the model TAKES
///   ([`FoundationModel::input_modalities`]) — the image formats in the order the model's
///   provider line publishes them ([`model_user_image_formats`]) — and
///   `userDocumentTypesSupported` the formats
///   its own published entry, or failing that its provider line, parses
///   ([`model_user_document_formats`]) — each a list that is EMPTY
///   for a model no attachment of that kind reaches, because a document is a FILE a turn
///   carries rather than a modality the model declares.
/// * `additionalRequestFieldsSchema` is the schema of the provider-specific request fields
///   the model's published entry accepts ([`model_additional_request_fields_schema`]) — the
///   empty schema for an entry that documents no such field — and is absent for a model with
///   no entry of its own.
#[must_use]
pub fn model_converse_support(model: &FoundationModel) -> Option<ConverseSupport> {
    if !model_is_conversational(model) {
        return None;
    }
    let takes = |modality: &str| model.input_modalities.contains(&modality);
    let formats = |carried: bool, values: &[&str]| {
        if carried {
            values.iter().map(|value| (*value).to_string()).collect()
        } else {
            Vec::new()
        }
    };
    Some(ConverseSupport {
        supported: Some(true),
        streaming_supported: Some(model.response_streaming_supported),
        additional_request_fields_schema: model_additional_request_fields_schema(model),
        max_tokens_default: model_max_tokens_default(model),
        max_tokens_maximum: model_max_output_tokens(model),
        reasoning_supported: model_reasoning_support(model),
        stop_sequences_default: model_stop_sequences_default(model),
        system_role_supported: Some(true),
        user_document_types_supported: Some(model_user_document_formats(model)),
        user_image_types_supported: Some(formats(
            takes(MODALITY_IMAGE),
            model_user_image_formats(model),
        )),
        user_video_types_supported: Some(formats(takes(MODALITY_VIDEO), CONVERSE_VIDEO_FORMATS)),
    })
}

/// The document formats a turn of a conversation may carry to `model`, EMPTY for a model no
/// document block reaches at all.
///
/// PUBLISHED per model rather than implied by a modality the model takes: `ModelModality`
/// declares no value for a document (`crate::ops::types::MODEL_MODALITY_VALUES` is
/// EMBEDDING/IMAGE/TEXT), and a document block carries a FILE for the model's integration
/// to parse rather than text the model is prompted with — so a model that takes text is not
/// thereby a model a document may be sent to.
///
/// Read per MODEL first and per PROVIDER LINE second, the way a generation ceiling is
/// ([`model_max_output_tokens`]): Amazon Bedrock publishes document chat model by model
/// ("Supported models and model features" in the Amazon Bedrock User Guide), so a provider
/// whose line parses one format set still publishes a model of its own that parses another
/// ([`CONVERSE_MODEL_DOCUMENT_FORMATS`]), and a model its own table does not name reads what
/// its provider line publishes ([`CONVERSE_PROVIDER_DOCUMENT_FORMATS`]).
///
/// A model neither table names publishes no document input, and carries an EMPTY list
/// rather than the whole `DocumentFormat` vocabulary — reporting a format set for it would
/// tell a client a turn may carry a document the model cannot read — and rather than no
/// member at all: what a turn may attach to this model is a question every Converse client
/// settles before it sends one, and for such a model the answer is "no document".
#[must_use]
pub fn model_user_document_formats(model: &FoundationModel) -> Vec<String> {
    CONVERSE_MODEL_DOCUMENT_FORMATS
        .iter()
        .find(|(model_id, _)| *model_id == model.model_id)
        .map(|(_, formats)| *formats)
        .or_else(|| {
            CONVERSE_PROVIDER_DOCUMENT_FORMATS
                .iter()
                .find(|(provider, _)| *provider == model.provider_name)
                .map(|(_, formats)| *formats)
        })
        .map(|formats| formats.iter().map(|format| (*format).to_string()).collect())
        .unwrap_or_default()
}

/// The schema of the PROVIDER-SPECIFIC request fields a Converse request may carry to
/// `model` — what a client builds `additionalModelRequestFields` from — as the JSON-encoded
/// string the Converse record reports it in, or `None` for a model with no published entry
/// of its own.
///
/// Published per MODEL first and per PROVIDER LINE second, the way a generation ceiling is
/// ([`model_max_output_tokens`]): a provider-specific field is part of the provider's own API
/// rather than of the Converse request, so which of its fields a model accepts is published
/// with that model's own entry where that entry departs from its line
/// ([`CONVERSE_ADDITIONAL_REQUEST_FIELD_SCHEMAS`]) — two revisions of one line differ, and an
/// entry that documents no extra field at all publishes the EMPTY schema
/// ([`NO_ADDITIONAL_REQUEST_FIELDS_SCHEMA`]) rather than nothing, because a schema with no
/// property in it says the entry was written and the model takes no provider-specific field,
/// which is an answer a client can act on. A model whose entry does not depart from its line
/// publishes what the LINE publishes — the entry of the same `providerName` and `modelFamily`
/// the table names most recently, and failing that what the provider publishes for every model
/// it serves ([`provider_line_additional_request_fields_schema`]) — and a model neither states
/// a schema for has none to report, so the member is left out for it.
#[must_use]
pub fn model_additional_request_fields_schema(model: &FoundationModel) -> Option<String> {
    CONVERSE_ADDITIONAL_REQUEST_FIELD_SCHEMAS
        .iter()
        .find(|(model_id, _)| *model_id == model.model_id)
        .map(|(_, schema)| (*schema).to_string())
        .or_else(|| {
            line_published_value(CONVERSE_ADDITIONAL_REQUEST_FIELD_SCHEMAS, model)
                .map(ToString::to_string)
        })
        .or_else(|| provider_line_additional_request_fields_schema(model))
}

/// The schema the LINE `model` is served under publishes for every model of it, or `None` for
/// a line that publishes its fields per model alone.
///
/// Of the lines this catalog carries it is the Anthropic Claude line that publishes one set of
/// provider-specific fields for the whole line — the sampling cut-off and the reasoning budget
/// of its own API ([`anthropic_additional_request_fields_schema`]) — bounded by the model's
/// OWN generation ceiling, so a model of the line whose ceiling differs publishes the same
/// fields with its own bound rather than a sibling's. Every other line that publishes one set
/// for the whole line publishes a set that does not depend on the model's ceiling, and states
/// it as written ([`CONVERSE_PROVIDER_REQUEST_FIELD_SCHEMAS`]).
fn provider_line_additional_request_fields_schema(model: &FoundationModel) -> Option<String> {
    if model.provider_name == ANTHROPIC_MODEL_PROVIDER {
        let ceiling = model_max_output_tokens(model)?;
        return Some(anthropic_additional_request_fields_schema(ceiling));
    }
    CONVERSE_PROVIDER_REQUEST_FIELD_SCHEMAS
        .iter()
        .find(|(provider, _)| *provider == model.provider_name)
        .map(|(_, schema)| (*schema).to_string())
}

/// The provider-specific request fields each provider line publishes for every model it
/// serves, by `providerName`, for the lines whose set does not depend on the model's own
/// generation ceiling (the Anthropic Claude line's does, and is built per model above).
///
/// The Kimi line publishes the reasoning its own API lets a request turn ON, as the recorded
/// catalog reports it for the line's entries: one boolean property, off until a request asks
/// for it, and no budget of its own beside it.
///
/// A provider in no row publishes its fields per model alone, and a model of its line whose
/// own entry states no schema reports no such member.
pub(super) const CONVERSE_PROVIDER_REQUEST_FIELD_SCHEMAS: &[(&str, &str)] =
    &[(MOONSHOT_MODEL_PROVIDER, REASONING_TOGGLE_REQUEST_FIELDS_SCHEMA)];

/// The schema of the reasoning a line lets a request turn ON without spending a budget of it:
/// one boolean property inside the reasoning configuration, false until a request asks for it.
pub(super) const REASONING_TOGGLE_REQUEST_FIELDS_SCHEMA: &str =
    r#"{"reasoningConfig":{"enabled":{"type":"boolean","default":false}}}"#;

/// The provider-specific request fields the Anthropic Claude line publishes, as the
/// JSON-encoded schema the Converse record reports: the sampling cut-off `top_k` the line
/// accepts, and the reasoning the line lets a request turn on and spend a budget of.
///
/// The budget's largest value is one token under `max_output_tokens`, the model's own
/// generation ceiling, because the reasoning and the answer it leads to are generated under
/// that one ceiling — so a request that spent the whole ceiling on reasoning would leave the
/// answer nothing.
fn anthropic_additional_request_fields_schema(max_output_tokens: i32) -> String {
    format!(
        concat!(
            r#"{{"top_k":{{"type":"number","default":250,"minimum":0,"maximum":500}},"#,
            r#""reasoningConfig":{{"enabled":{{"type":"boolean","default":false}},"#,
            r#""budgetTokens":{{"type":"integer","default":2048,"minimum":1024,"#,
            r#""maximum":{}}}}}}}"#,
        ),
        max_output_tokens - 1
    )
}

/// The set of stop sequences `model`'s published entry halts a conversation at before a
/// request names any, or `None` for a model whose entry states none.
///
/// Published per MODEL ([`CONVERSE_STOP_SEQUENCES_DEFAULT_MODELS`]) like the field schema
/// beside it, and for the same reason: whether the catalog states a halt set for a model is
/// a fact about that model's entry rather than about its modalities. Every entry
/// this catalog carries that states one states the EMPTY set — a conversation with those
/// models halts at what the REQUEST carries and at nothing else — and that empty set is the
/// published answer, so it is reported rather than suppressed; a model whose entry states no
/// halt set, and whose published LINE states none either, carries no such member at all.
#[must_use]
pub fn model_stop_sequences_default(model: &FoundationModel) -> Option<Vec<String>> {
    (CONVERSE_STOP_SEQUENCES_DEFAULT_MODELS.contains(&model.model_id)
        || line_publishes(CONVERSE_STOP_SEQUENCES_DEFAULT_MODELS, model))
    .then(Vec::new)
}

/// The models whose published entry states the set of stop sequences the model halts at
/// before a request names any, by `modelId`, in `modelId` order.
///
/// The source is the catalog Amazon Bedrock serves for the region: these entries report the
/// member — as the empty set, which is the only halt set this catalog publishes — and the
/// models in no row report none ([`model_stop_sequences_default`]).
pub const CONVERSE_STOP_SEQUENCES_DEFAULT_MODELS: &[&str] = &[
    "anthropic.claude-fable-5",
    "anthropic.claude-fable-5-1",
    "anthropic.claude-opus-4-5-20251101-v1:0",
    "anthropic.claude-opus-4-6-v1",
    "anthropic.claude-opus-4-7",
    "anthropic.claude-opus-4-8",
    "anthropic.claude-opus-5",
    "anthropic.claude-opus-5-5",
    "anthropic.claude-sonnet-4-6",
    "anthropic.claude-sonnet-5",
    "anthropic.claude-sonnet-5-5",
    "deepseek.v3-v1:0",
    "deepseek.v3.2",
    "google.gemma-3-12b-it",
    "google.gemma-3-27b-it",
    "google.gemma-3-4b-it",
    "minimax.minimax-m2",
    "minimax.minimax-m2.1",
    "minimax.minimax-m2.5",
    "mistral.devstral-2-123b",
    "mistral.magistral-small-2509",
    "mistral.ministral-3-14b-instruct",
    "mistral.ministral-3-3b-instruct",
    "mistral.ministral-3-8b-instruct",
    "mistral.mistral-large-3-675b-instruct",
    "mistral.voxtral-mini-3b-2507",
    "mistral.voxtral-small-24b-2507",
    "moonshot.kimi-k2-thinking",
    "moonshotai.kimi-k2.5",
    "moonshotai.kimi-k3",
    "nvidia.nemotron-nano-12b-v2",
    "nvidia.nemotron-nano-3-30b",
    "nvidia.nemotron-nano-9b-v2",
    "nvidia.nemotron-super-3-120b",
    "openai.gpt-5.4",
    "openai.gpt-5.5",
    "openai.gpt-5.6-luna",
    "openai.gpt-5.6-sol",
    "openai.gpt-5.6-terra",
    "openai.gpt-6-astra",
    "openai.gpt-6-luna",
    "openai.gpt-6-sol",
    "openai.gpt-6.1-sol",
    "openai.gpt-oss-safeguard-120b",
    "openai.gpt-oss-safeguard-20b",
    "qwen.qwen3-235b-a22b-2507-v1:0",
    "qwen.qwen3-32b-v1:0",
    "qwen.qwen3-coder-30b-a3b-v1:0",
    "qwen.qwen3-coder-480b-a35b-v1:0",
    "qwen.qwen3-next-80b-a3b",
    "qwen.qwen3-vl-235b-a22b",
    "writer.palmyra-vision-7b",
    "xai.grok-4.6",
    "xai.grok-4.7",
    "zai.glm-4.7",
    "zai.glm-4.7-flash",
    "zai.glm-5",
    "zai.glm-5.3",
];

/// The provider-specific request fields each published model accepts, by `modelId`, as the
/// JSON-encoded schema the Converse record reports.
///
/// Keyed by MODEL rather than by line: a provider-specific field belongs to the provider's
/// own API, but WHICH values of it a model accepts is published with that model's own entry,
/// so two revisions of one line differ — one whose entry publishes the option to spend NO
/// reasoning carries that value in the enum ([`REASONING_EFFORT_WITH_NONE_SCHEMA`]) and one
/// whose entry does not leaves it out ([`REASONING_EFFORT_REQUEST_FIELDS_SCHEMA`]) — and an
/// entry that documents no extra field publishes the empty schema
/// ([`NO_ADDITIONAL_REQUEST_FIELDS_SCHEMA`]), which is a published value of its own. A model
/// in no row has no published entry to report, and the member is left out for it
/// ([`model_additional_request_fields_schema`]).
///
/// In `modelId` order, so a row is looked up where a reader expects it.
pub(super) const CONVERSE_ADDITIONAL_REQUEST_FIELD_SCHEMAS: &[(&str, &str)] = &[
    ("amazon.nova-2-lite-v1:0", NO_ADDITIONAL_REQUEST_FIELDS_SCHEMA),
    (
        "anthropic.claude-fable-5",
        CLAUDE_EFFORT_REQUEST_FIELDS_SCHEMA,
    ),
    (
        "anthropic.claude-fable-5-1",
        CLAUDE_EFFORT_REQUEST_FIELDS_SCHEMA,
    ),
    (
        "anthropic.claude-fable-5-2",
        CLAUDE_EFFORT_REQUEST_FIELDS_SCHEMA,
    ),
    (
        "anthropic.claude-haiku-5-5",
        CLAUDE_EFFORT_REQUEST_FIELDS_SCHEMA,
    ),
    (
        "anthropic.claude-opus-4-6-v1",
        CLAUDE_EFFORT_REQUEST_FIELDS_SCHEMA,
    ),
    (
        "anthropic.claude-opus-4-7",
        CLAUDE_EFFORT_REQUEST_FIELDS_SCHEMA,
    ),
    (
        "anthropic.claude-opus-4-8",
        CLAUDE_EFFORT_REQUEST_FIELDS_SCHEMA,
    ),
    ("anthropic.claude-opus-5", CLAUDE_EFFORT_REQUEST_FIELDS_SCHEMA),
    (
        "anthropic.claude-opus-5-5",
        CLAUDE_EFFORT_REQUEST_FIELDS_SCHEMA,
    ),
    (
        "anthropic.claude-sonnet-4-6",
        CLAUDE_EFFORT_REQUEST_FIELDS_SCHEMA,
    ),
    (
        "anthropic.claude-sonnet-5",
        CLAUDE_EFFORT_REQUEST_FIELDS_SCHEMA,
    ),
    (
        "anthropic.claude-sonnet-5-5",
        CLAUDE_EFFORT_REQUEST_FIELDS_SCHEMA,
    ),
    ("deepseek.v3-v1:0", NO_ADDITIONAL_REQUEST_FIELDS_SCHEMA),
    ("mistral.devstral-2-123b", NO_ADDITIONAL_REQUEST_FIELDS_SCHEMA),
    (
        "mistral.ministral-3-14b-instruct",
        NO_ADDITIONAL_REQUEST_FIELDS_SCHEMA,
    ),
    (
        "mistral.ministral-3-3b-instruct",
        NO_ADDITIONAL_REQUEST_FIELDS_SCHEMA,
    ),
    (
        "mistral.ministral-3-8b-instruct",
        NO_ADDITIONAL_REQUEST_FIELDS_SCHEMA,
    ),
    (
        "mistral.mistral-large-3-675b-instruct",
        NO_ADDITIONAL_REQUEST_FIELDS_SCHEMA,
    ),
    (
        "nvidia.nemotron-nano-12b-v2",
        NO_ADDITIONAL_REQUEST_FIELDS_SCHEMA,
    ),
    (
        "nvidia.nemotron-nano-9b-v2",
        NO_ADDITIONAL_REQUEST_FIELDS_SCHEMA,
    ),
    (
        "nvidia.nemotron-super-3-120b",
        NO_ADDITIONAL_REQUEST_FIELDS_SCHEMA,
    ),
    ("openai.gpt-5.4", REASONING_EFFORT_WITH_NONE_SCHEMA),
    ("openai.gpt-5.5", REASONING_EFFORT_WITH_NONE_SCHEMA),
    ("openai.gpt-5.6-luna", REASONING_EFFORT_WITH_NONE_SCHEMA),
    ("openai.gpt-5.6-sol", REASONING_EFFORT_WITH_NONE_SCHEMA),
    ("openai.gpt-5.6-terra", REASONING_EFFORT_WITH_NONE_SCHEMA),
    ("openai.gpt-6-astra", REASONING_EFFORT_REQUEST_FIELDS_SCHEMA),
    ("openai.gpt-6-luna", REASONING_EFFORT_WITH_NONE_SCHEMA),
    ("openai.gpt-6-sol", REASONING_EFFORT_WITH_NONE_SCHEMA),
    ("openai.gpt-6.1-sol", REASONING_EFFORT_REQUEST_FIELDS_SCHEMA),
    (
        "qwen.qwen3-235b-a22b-2507-v1:0",
        UNSPECIFIED_ADDITIONAL_REQUEST_FIELDS_SCHEMA,
    ),
    (
        "qwen.qwen3-32b-v1:0",
        UNSPECIFIED_ADDITIONAL_REQUEST_FIELDS_SCHEMA,
    ),
    (
        "qwen.qwen3-coder-30b-a3b-v1:0",
        UNSPECIFIED_ADDITIONAL_REQUEST_FIELDS_SCHEMA,
    ),
    (
        "qwen.qwen3-coder-480b-a35b-v1:0",
        UNSPECIFIED_ADDITIONAL_REQUEST_FIELDS_SCHEMA,
    ),
    (
        "qwen.qwen3-next-80b-a3b",
        UNSPECIFIED_ADDITIONAL_REQUEST_FIELDS_SCHEMA,
    ),
    (
        "qwen.qwen3-vl-235b-a22b",
        UNSPECIFIED_ADDITIONAL_REQUEST_FIELDS_SCHEMA,
    ),
    (
        "writer.palmyra-vision-7b",
        NO_ADDITIONAL_REQUEST_FIELDS_SCHEMA,
    ),
];

/// The schema a published entry that documents NO provider-specific request field carries:
/// an object with no property in it, which says the model takes no field of its provider's
/// own beside what the Converse request itself declares.
pub(super) const NO_ADDITIONAL_REQUEST_FIELDS_SCHEMA: &str = "{}";

/// The schema a published entry that states NO schema document at all carries: the empty
/// string.
///
/// A distinct published value from the empty object [`NO_ADDITIONAL_REQUEST_FIELDS_SCHEMA`]:
/// the empty object is a schema that admits no property, while the empty string is the absence
/// of a schema document on an entry that still reports the member — which is what the recorded
/// catalog carries for the Qwen line, and why two entries that both take no provider-specific
/// field can report two different strings here.
pub(super) const UNSPECIFIED_ADDITIONAL_REQUEST_FIELDS_SCHEMA: &str = "";

/// The provider-specific request fields the Claude generation published with an EFFORT control
/// accepts, as the JSON-encoded schema the Converse record reports.
///
/// A generation whose answer is produced under a chosen amount of effort publishes that control
/// INSTEAD of the sampling cut-off and reasoning budget its earlier generations publish
/// ([`anthropic_additional_request_fields_schema`]), and says so in the schema: the effort is an
/// enum-valued property of an output-configuration object, and the entry marks the line's
/// sampling parameter as one a client is not to present.
pub(super) const CLAUDE_EFFORT_REQUEST_FIELDS_SCHEMA: &str = concat!(
    r#"{"output_config":{"effort":{"type":"enum","default":"medium","#,
    r#""enum":["low","medium","high","xhigh","max"]}},"hideSamplingParameter":true}"#
);

/// The schema of the reasoning-effort field a line that lets a caller CHOOSE how much the
/// model reasons accepts: one enum-valued property, whose default is the effort the model
/// spends when a request names none and whose values are the efforts it accepts.
pub(super) const REASONING_EFFORT_REQUEST_FIELDS_SCHEMA: &str = concat!(
    r#"{"reasoning_config":{"type":"enum","default":"medium","#,
    r#""enum":["low","medium","high","xhigh","max"]}}"#
);

/// The same schema for a model whose published entry also lets a caller ask for NO reasoning
/// at all: the effort set carries that value ahead of the graded ones, so a client that reads
/// the schema can turn reasoning off instead of asking for the least of it.
pub(super) const REASONING_EFFORT_WITH_NONE_SCHEMA: &str = concat!(
    r#"{"reasoning_config":{"type":"enum","default":"medium","#,
    r#""enum":["none","low","medium","high","xhigh","max"]}}"#
);

/// Whether EXTENDED REASONING may be asked of `model`, as the record the Converse record
/// reports it in, or `None` for a model whose line publishes none — which the Converse
/// record reports as the member's own absence, because a model that reasons nowhere raises
/// no question about where its reasoning would arrive.
///
/// WHERE the reasoning arrives is published with the line rather than decided here: the
/// Converse API carries a model's reasoning in a block of its own (`ReasoningContentBlock`
/// of the Amazon Bedrock Runtime model, which is what a `Converse` answer carries reasoning
/// in), and a line whose model writes its reasoning INTO the answer text — the thinking
/// lines that stream one text and leave a client to split it — publishes that instead, so
/// the member is read off that line's published entry ([`REASONING_MODELS`]) in ONE lookup.
#[must_use]
pub fn model_reasoning_support(model: &FoundationModel) -> Option<ReasoningSupport> {
    published_reasoning(model).map(|embedded| ReasoningSupport {
        is_supported: Some(true),
        embedded: Some(embedded),
    })
}

/// Whether the reasoning of `model` arrives EMBEDDED in the answer text, or `None` for a
/// model whose line publishes no extended reasoning: the ONE published entry the Converse
/// record answers out of ([`model_reasoning_support`]), so a summary cannot report that a
/// model reasons while leaving where its reasoning arrives unpublished.
fn published_reasoning(model: &FoundationModel) -> Option<bool> {
    REASONING_MODELS
        .iter()
        .find(|(model_id, _)| *model_id == model.model_id)
        .map(|(_, embedded)| *embedded)
        .or_else(|| line_published_value(REASONING_MODELS, model))
}

/// The ceiling on generated tokens published for `model` ("Inference parameters for
/// foundation models" in the Amazon Bedrock User Guide), or `None` for a model nothing
/// publishes one for.
///
/// Read per MODEL first and per PROVIDER LINE second: a provider publishes a figure for
/// each model whose ceiling differs from its line's ([`CONVERSE_MAX_OUTPUT_TOKENS`]) and one
/// figure for the line it serves the rest of its models under
/// ([`CONVERSE_PROVIDER_MAX_OUTPUT_TOKENS`]) — so a model the per-model table does not name
/// is not thereby a model without a ceiling, which is what left a newly published row
/// reporting none.
#[must_use]
pub fn model_max_output_tokens(model: &FoundationModel) -> Option<i32> {
    CONVERSE_MAX_OUTPUT_TOKENS
        .iter()
        .find(|(model_id, _)| *model_id == model.model_id)
        .map(|(_, ceiling)| *ceiling)
        .or_else(|| provider_max_output_tokens(model.provider_name))
}

/// The ceiling `provider_name` publishes for the LINE this catalog carries its models
/// under, or `None` for a provider that publishes a figure per model alone.
fn provider_max_output_tokens(provider_name: &str) -> Option<i32> {
    CONVERSE_PROVIDER_MAX_OUTPUT_TOKENS
        .iter()
        .find(|(provider, _)| *provider == provider_name)
        .map(|(_, ceiling)| *ceiling)
}

/// The size of the answer `model` generates when a Converse request asks for none —
/// `maxTokensDefault` — or `None` for a model whose entry and whose line publish no such
/// figure.
///
/// Read per MODEL first ([`CONVERSE_MAX_TOKENS_DEFAULT`]) and per provider LINE second, the way
/// the ceiling beside it is ([`model_max_output_tokens`]): the default answer size is published
/// with the model's own entry wherever that entry departs from its line — the Claude generation
/// published with an effort control answers at a small default under a far larger ceiling — and
/// the line a model's entry does not depart from publishes it for every model it serves. The
/// Claude line this catalog carries publishes the figure AT the model's own ceiling
/// ([`CONVERSE_PROVIDER_MAX_TOKENS_DEFAULT_AT_CEILING`]): a request that names no size is
/// answered up to as much as the model may be asked for. A model of a line that publishes no
/// default, and whose own entry states none, reports none rather than a figure derived from the
/// ceiling.
#[must_use]
pub fn model_max_tokens_default(model: &FoundationModel) -> Option<i32> {
    if let Some((_, published)) = CONVERSE_MAX_TOKENS_DEFAULT
        .iter()
        .find(|(model_id, _)| *model_id == model.model_id)
    {
        return Some(*published);
    }
    if !CONVERSE_PROVIDER_MAX_TOKENS_DEFAULT_AT_CEILING.contains(&model.provider_name) {
        return None;
    }
    model_max_output_tokens(model)
}

/// The ceiling on generated tokens each model's provider publishes for it, by `modelId`:
/// the largest `maxTokens` a Converse request may ask of the model.
///
/// The same ceiling this emulator's inference plane caps a generated answer at (the
/// `max_output_tokens` of its own model inventory), so a client that reads the ceiling here
/// and then asks for it is served rather than refused. A model whose provider publishes no
/// ceiling is in no row, and its Converse record reports none.
pub(super) const CONVERSE_MAX_OUTPUT_TOKENS: &[(&str, i32)] = &[
    ("amazon.nova-lite-v1:0", 5120),
    ("amazon.nova-micro-v1:0", 5120),
    ("amazon.nova-pro-v1:0", 5120),
    ("amazon.titan-text-lite-v1", 4096),
    ("amazon.titan-text-premier-v1:0", 3072),
    ("anthropic.claude-3-5-sonnet-20240620-v1:0", 8192),
    ("anthropic.claude-3-5-sonnet-20241022-v2:0", 8192),
    ("anthropic.claude-3-haiku-20240307-v1:0", 4096),
    ("anthropic.claude-3-sonnet-20240229-v1:0", 4096),
    ("anthropic.claude-fable-5", CLAUDE_EFFORT_MAX_OUTPUT_TOKENS),
    ("anthropic.claude-fable-5-1", CLAUDE_EFFORT_MAX_OUTPUT_TOKENS),
    ("anthropic.claude-fable-5-2", CLAUDE_EFFORT_MAX_OUTPUT_TOKENS),
    ("anthropic.claude-haiku-5-5", CLAUDE_EFFORT_MAX_OUTPUT_TOKENS),
    ("anthropic.claude-opus-4-1-20250805-v1:0", 32_000),
    ("anthropic.claude-opus-4-6-v1", CLAUDE_EFFORT_MAX_OUTPUT_TOKENS),
    ("anthropic.claude-opus-4-7", CLAUDE_EFFORT_MAX_OUTPUT_TOKENS),
    ("anthropic.claude-opus-4-8", CLAUDE_EFFORT_MAX_OUTPUT_TOKENS),
    ("anthropic.claude-opus-5", CLAUDE_EFFORT_MAX_OUTPUT_TOKENS),
    ("anthropic.claude-opus-5-5", CLAUDE_EFFORT_MAX_OUTPUT_TOKENS),
    ("anthropic.claude-sonnet-4-6", CLAUDE_EFFORT_MAX_OUTPUT_TOKENS),
    ("anthropic.claude-sonnet-5", CLAUDE_EFFORT_MAX_OUTPUT_TOKENS),
    ("anthropic.claude-sonnet-5-5", CLAUDE_EFFORT_MAX_OUTPUT_TOKENS),
    ("cohere.command-light-text-v14", 4096),
    ("cohere.command-text-v14", 4096),
    ("meta.llama3-1-70b-instruct-v1:0", 2048),
    ("meta.llama3-1-70b-instruct-v1:0:128k", 2048),
    ("meta.llama3-1-8b-instruct-v1:0", 2048),
    ("meta.llama3-1-8b-instruct-v1:0:128k", 2048),
    ("meta.llama3-3-70b-instruct-v1:0", 2048),
    ("meta.llama3-3-70b-instruct-v1:0:128k", 2048),
    ("meta.llama3-70b-instruct-v1:0", 2048),
    ("meta.llama3-8b-instruct-v1:0", 2048),
    ("mistral.mistral-7b-instruct-v0:2", 8192),
    ("mistral.mistral-large-2402-v1:0", 8192),
    ("mistral.mistral-large-2407-v1:0", 8192),
    ("mistral.mixtral-8x7b-instruct-v0:1", 4096),
    ("qwen.qwen3-235b-a22b-2507-v1:0", 262_144),
];

/// The generation ceiling published for the Claude generation whose entry carries an EFFORT
/// control ([`CLAUDE_EFFORT_REQUEST_FIELDS_SCHEMA`]), as the recorded catalog reports it: the
/// generation that spends a chosen amount of effort on an answer is published at a larger
/// ceiling than the one before it, and every line of the generation is published at the same
/// figure.
pub(super) const CLAUDE_EFFORT_MAX_OUTPUT_TOKENS: i32 = 128_000;

/// The default answer size published for that same generation: the size a Converse request
/// that names none is answered at.
///
/// A generation whose answer size is chosen by its effort control publishes a SMALL default
/// rather than its own ceiling — a request that names no size gets a short answer and raises
/// the effort to ask for a longer one — which is why a model of it reports its own figure here
/// instead of the figure at the line's ceiling
/// ([`CONVERSE_PROVIDER_MAX_TOKENS_DEFAULT_AT_CEILING`]).
pub(super) const CLAUDE_EFFORT_MAX_TOKENS_DEFAULT: i32 = 4096;

/// The default answer size each model's published entry states, by `modelId`, for a model
/// whose entry states one of its OWN rather than the figure its provider line publishes.
///
/// Read before the per-line figure ([`model_max_tokens_default`]) for the reason the per-model
/// generation ceiling is read before its line's ([`CONVERSE_MAX_OUTPUT_TOKENS`]): the size a
/// request that asks for none is answered at is published with the model's own entry wherever
/// that entry departs from its line, and only a model in no row reads what the line publishes.
///
/// In `modelId` order, so a row is looked up where a reader expects it.
pub(super) const CONVERSE_MAX_TOKENS_DEFAULT: &[(&str, i32)] = &[
    ("anthropic.claude-fable-5", CLAUDE_EFFORT_MAX_TOKENS_DEFAULT),
    (
        "anthropic.claude-fable-5-1",
        CLAUDE_EFFORT_MAX_TOKENS_DEFAULT,
    ),
    (
        "anthropic.claude-fable-5-2",
        CLAUDE_EFFORT_MAX_TOKENS_DEFAULT,
    ),
    (
        "anthropic.claude-haiku-5-5",
        CLAUDE_EFFORT_MAX_TOKENS_DEFAULT,
    ),
    (
        "anthropic.claude-opus-4-6-v1",
        CLAUDE_EFFORT_MAX_TOKENS_DEFAULT,
    ),
    ("anthropic.claude-opus-4-7", CLAUDE_EFFORT_MAX_TOKENS_DEFAULT),
    ("anthropic.claude-opus-4-8", CLAUDE_EFFORT_MAX_TOKENS_DEFAULT),
    ("anthropic.claude-opus-5", CLAUDE_EFFORT_MAX_TOKENS_DEFAULT),
    ("anthropic.claude-opus-5-5", CLAUDE_EFFORT_MAX_TOKENS_DEFAULT),
    (
        "anthropic.claude-sonnet-4-6",
        CLAUDE_EFFORT_MAX_TOKENS_DEFAULT,
    ),
    ("anthropic.claude-sonnet-5", CLAUDE_EFFORT_MAX_TOKENS_DEFAULT),
    (
        "anthropic.claude-sonnet-5-5",
        CLAUDE_EFFORT_MAX_TOKENS_DEFAULT,
    ),
];

/// The ceiling on generated tokens each provider publishes for the LINE this catalog
/// carries its models under, by `providerName`: the largest `maxTokens` a Converse request
/// may ask of a model of that line whose own figure [`CONVERSE_MAX_OUTPUT_TOKENS`] does not
/// name.
///
/// A line's figure is the one its provider publishes for the whole line rather than per
/// model ("Inference parameters for foundation models" in the Amazon Bedrock User Guide
/// states a ceiling per provider line, and names a model of its own only where that model
/// departs from the line) — which is why a row this table covers needs no row of its own.
/// The Claude line is published at a 64,000-token generation ceiling, the Kimi line at 256K and
/// the other two at 128K, as the recorded catalog reports for them.
///
/// A provider that publishes a figure per model and none for the line is in no row, and a
/// model of its line the per-model table does not name reports no ceiling rather than one
/// borrowed from a sibling.
pub(super) const CONVERSE_PROVIDER_MAX_OUTPUT_TOKENS: &[(&str, i32)] = &[
    (ANTHROPIC_MODEL_PROVIDER, 64_000),
    (MOONSHOT_MODEL_PROVIDER, 262_144),
    (NEMOTRON_MODEL_PROVIDER, 131_072),
    (OPENAI_MODEL_PROVIDER, 131_072),
];

/// The provider lines whose published default answer size is the model's OWN generation
/// ceiling, by `providerName`: the lines where a Converse request that names no size is
/// answered up to as much as the model may be asked for.
///
/// Read per provider LINE for the reason [`CONVERSE_PROVIDER_MAX_OUTPUT_TOKENS`] is: what a
/// model generates when a request asks for nothing is published with the line a provider
/// serves its models under rather than invented per model, and the Claude line this catalog
/// carries publishes that figure AT its ceiling, so the two figures a model of it reports are
/// one published value.
///
/// A provider that publishes no default for its line is in no row, and a model of that line
/// reports no `maxTokensDefault` rather than one borrowed from another provider.
pub(super) const CONVERSE_PROVIDER_MAX_TOKENS_DEFAULT_AT_CEILING: &[&str] =
    &[ANTHROPIC_MODEL_PROVIDER];

/// The `providerName` of the Claude lines this catalog carries.
pub(super) const ANTHROPIC_MODEL_PROVIDER: &str = "Anthropic";

/// The `providerName` of the Kimi lines this catalog carries.
pub(super) const MOONSHOT_MODEL_PROVIDER: &str = "Moonshot AI";

/// The `modelFamily` the Opus line's later entries publish.
///
/// A family is BRANDED data carried by the model's own published ENTRY rather than anything
/// derived from the model id or from what the entry's Converse record states: the Claude lines
/// are published as `Claude <line>` up to and including their `4.6` entries
/// (`anthropic.claude-opus-4-6-v1`, `anthropic.claude-sonnet-4-6` and every entry before them,
/// which keep [`BRANDED_OPUS_FAMILY`] and its siblings) and under the LINE NAME ALONE from the
/// entries published after them, which is how the recorded catalog reports each of the two
/// groups. So the family is read per entry, and an entry's Converse record does not decide it:
/// two entries that publish the same effort control sit on either side of that change.
pub(super) const OPUS_LINE_FAMILY: &str = "Opus";

/// The `modelFamily` the Sonnet line's later entries publish ([`OPUS_LINE_FAMILY`]).
pub(super) const SONNET_LINE_FAMILY: &str = "Sonnet";

/// The `modelFamily` the Haiku line's later entries publish ([`OPUS_LINE_FAMILY`]).
pub(super) const HAIKU_LINE_FAMILY: &str = "Haiku";

/// The `modelFamily` the Fable line's later entries publish ([`OPUS_LINE_FAMILY`]). The Fable
/// line is published entirely after that change, so it carries no branded constant of its own.
pub(super) const FABLE_LINE_FAMILY: &str = "Fable";

/// The `modelFamily` the Opus line's EARLIER entries publish: the line name behind the
/// provider's brand, which is what the recorded catalog reports for every Opus entry up to
/// `4.6` ([`OPUS_LINE_FAMILY`] states the change).
pub(super) const BRANDED_OPUS_FAMILY: &str = "Claude Opus";

/// The `modelFamily` the Sonnet line's earlier entries publish ([`BRANDED_OPUS_FAMILY`]).
pub(super) const BRANDED_SONNET_FAMILY: &str = "Claude Sonnet";

/// The `modelFamily` the Haiku line's earlier entries publish ([`BRANDED_OPUS_FAMILY`]).
pub(super) const BRANDED_HAIKU_FAMILY: &str = "Claude Haiku";

/// The `providerName` of the Nemotron lines this catalog carries.
pub(super) const NEMOTRON_MODEL_PROVIDER: &str = "NVIDIA";

/// The models whose provider publishes EXTENDED REASONING for them, by `modelId`, each with
/// WHERE that reasoning arrives: `true` for a line that writes its reasoning into the answer
/// TEXT, `false` for one that answers it in a block of its own.
///
/// Published per model and per LINE, not per provider: a provider publishes reasoning for the
/// lines it serves as reasoning lines and for no other, so two models of
/// one provider — two sizes of one line, or two lines of one generation — differ here, while
/// a later entry of a line that reasons reasons too, and a model whose line is in no row
/// publishes none however conversational it is. The two answers of the
/// second column are two published integrations rather than two implementations of one: a
/// thinking line streams one text with its reasoning inside it and leaves the client to
/// split that text, while every other line answers reasoning beside the text.
///
/// In `modelId` order, so a row is looked up where a reader expects it.
pub(super) const REASONING_MODELS: &[(&str, bool)] = &[
    ("amazon.nova-2-lite-v1:0", false),
    ("anthropic.claude-fable-5", false),
    ("anthropic.claude-fable-5-1", false),
    ("anthropic.claude-haiku-4-5-20251001-v1:0", false),
    ("anthropic.claude-opus-4-1-20250805-v1:0", false),
    ("anthropic.claude-opus-4-5-20251101-v1:0", false),
    ("anthropic.claude-opus-4-6-v1", false),
    ("anthropic.claude-opus-4-7", false),
    ("anthropic.claude-opus-4-8", false),
    ("anthropic.claude-opus-5", false),
    ("anthropic.claude-opus-5-5", false),
    ("anthropic.claude-sonnet-4-5-20250929-v1:0", false),
    ("anthropic.claude-sonnet-4-6", false),
    ("anthropic.claude-sonnet-5", false),
    ("anthropic.claude-sonnet-5-5", false),
    ("deepseek.r1-v1:0", false),
    ("deepseek.v3-v1:0", false),
    ("deepseek.v3.2", false),
    ("minimax.minimax-m2", true),
    ("minimax.minimax-m2.1", true),
    ("minimax.minimax-m2.5", true),
    ("mistral.magistral-small-2509", true),
    ("moonshot.kimi-k2-thinking", true),
    ("moonshotai.kimi-k2.5", false),
    ("moonshotai.kimi-k3", true),
    ("nvidia.nemotron-nano-3-30b", false),
    ("openai.gpt-5.4", false),
    ("openai.gpt-5.5", false),
    ("openai.gpt-5.6-luna", false),
    ("openai.gpt-5.6-sol", false),
    ("openai.gpt-5.6-terra", false),
    ("openai.gpt-6-astra", false),
    ("openai.gpt-6-luna", false),
    ("openai.gpt-6-sol", false),
    ("openai.gpt-6.1-sol", false),
    ("openai.gpt-oss-120b-1:0", false),
    ("openai.gpt-oss-20b-1:0", false),
    ("openai.gpt-oss-safeguard-120b", true),
    ("openai.gpt-oss-safeguard-20b", true),
    ("qwen.qwen3-32b-v1:0", false),
    ("qwen.qwen3-next-80b-a3b", false),
    ("qwen.qwen3-vl-235b-a22b", false),
    ("xai.grok-4.6", true),
    ("xai.grok-4.7", true),
    ("zai.glm-4.7", false),
    ("zai.glm-4.7-flash", false),
    ("zai.glm-5", false),
    ("zai.glm-5.3", true),
];

/// The document formats each provider's Converse integration accepts, by `providerName`:
/// the values of `DocumentFormat` (the Amazon Bedrock Runtime shape a `Converse` document
/// block names its format with, `pdf`/`csv`/`doc`/`docx`/`xls`/`xlsx`/`html`/`txt`/`md`)
/// that the provider's models parse, in the order the provider publishes them.
///
/// What a model with no entry of its own in [`CONVERSE_MODEL_DOCUMENT_FORMATS`] parses: of
/// the providers this catalog carries it is the Anthropic Claude line that is published with
/// document input for its whole line, as PDF. A provider in no row publishes none, so a turn
/// to its models carries no document at all — which is what
/// [`model_user_document_formats`] reports as the empty list.
pub(super) const CONVERSE_PROVIDER_DOCUMENT_FORMATS: &[(&str, &[&str])] =
    &[(DOCUMENT_MODEL_PROVIDER, DOCUMENTS_PDF)];

/// The document formats each published MODEL parses, by `modelId`, for the models whose own
/// published document input is not what their provider line publishes.
///
/// Document chat is published model by model ("Supported models and model features" in the
/// Amazon Bedrock User Guide), so this table is what a model's own entry says and the
/// provider line is only the fallback for a model with no entry: the Amazon Nova lines
/// published with document understanding parse every format a Converse document block may
/// name, while the rest of that provider's models — an embedding model, a model that answers
/// by speaking, the earlier Nova rows — parse none, which is what a provider-keyed table
/// could not state.
///
/// In `modelId` order.
pub(super) const CONVERSE_MODEL_DOCUMENT_FORMATS: &[(&str, &[&str])] = &[
    ("amazon.nova-2-lite-v1:0", DOCUMENTS_EVERY_FORMAT),
    ("amazon.nova-pro-v1:0", DOCUMENTS_EVERY_FORMAT),
];

/// `DocumentFormat` — every format a Converse document block may name (the values of that
/// Amazon Bedrock Runtime shape: pdf, csv, doc, docx, xls, xlsx, html, txt, md), in the
/// order the shape declares them: what a line published with full document understanding
/// parses.
pub(super) const DOCUMENTS_EVERY_FORMAT: &[&str] =
    &["pdf", "csv", "doc", "docx", "xls", "xlsx", "html", "txt", "md"];

/// The `providerName` whose Converse integration parses a document a turn carries.
pub(super) const DOCUMENT_MODEL_PROVIDER: &str = ANTHROPIC_MODEL_PROVIDER;

/// `DocumentFormat` — the one document format a provider line that parses a document is
/// published with.
pub(super) const DOCUMENTS_PDF: &[&str] = &["pdf"];

/// The image formats a turn may carry to a model that takes IMAGE (`ImageFormat` of the
/// Amazon Bedrock Runtime model), in the order Amazon Bedrock publishes them for a user
/// turn — which is the order they are reported in, because a client that takes the FIRST
/// supported format as its default reads a different default from a different order.
pub(super) const CONVERSE_IMAGE_FORMATS: &[&str] = &["jpeg", "png", "gif", "webp"];

/// The same four formats in the order the provider lines of
/// [`CONVERSE_PROVIDER_IMAGE_FORMATS`] publish them in, PNG first — the order `ImageFormat`
/// itself declares them in (`smithy_query(query="shape",shape="ImageFormat",
/// model_path="services/service-com-amazonaws-bedrockruntime-amazonbedrockfrontendservice/\
/// smithy-model/com-amazonaws-bedrockruntime-amazonbedrockfrontendservice.json")`).
pub(super) const CONVERSE_IMAGE_FORMATS_PNG_FIRST: &[&str] = &["png", "jpeg", "gif", "webp"];

/// The order each provider line publishes its user image formats in, by `providerName`, for
/// the lines whose order is not [`CONVERSE_IMAGE_FORMATS`].
///
/// The format SET is the one the Converse API accepts for an image block, but the ORDER is
/// published with the provider's own integration — and it is part of what a summary reports,
/// because a client that takes the first supported format as its default picks whatever the
/// catalog puts first. So it is read per provider line rather than stated once for every
/// model.
pub(super) const CONVERSE_PROVIDER_IMAGE_FORMATS: &[(&str, &[&str])] = &[
    (GEMMA_MODEL_PROVIDER, CONVERSE_IMAGE_FORMATS_PNG_FIRST),
    (NEMOTRON_MODEL_PROVIDER, CONVERSE_IMAGE_FORMATS_PNG_FIRST),
    (QWEN_MODEL_PROVIDER, CONVERSE_IMAGE_FORMATS_PNG_FIRST),
];

/// The `providerName` of the Gemma line this catalog carries.
pub(super) const GEMMA_MODEL_PROVIDER: &str = "Google";

/// The `providerName` of the Qwen lines this catalog carries.
pub(super) const QWEN_MODEL_PROVIDER: &str = "Qwen";

/// The image formats a turn may carry to `model`, in the order its provider line publishes
/// them ([`CONVERSE_PROVIDER_IMAGE_FORMATS`]); the formats are reported for a model that
/// TAKES an image and the empty list for every other, which is what
/// [`model_converse_support`] does with them.
#[must_use]
pub fn model_user_image_formats(model: &FoundationModel) -> &'static [&'static str] {
    CONVERSE_PROVIDER_IMAGE_FORMATS
        .iter()
        .find(|(provider, _)| *provider == model.provider_name)
        .map_or(CONVERSE_IMAGE_FORMATS, |(_, formats)| *formats)
}

/// The video formats a turn may carry to a model that takes video (`VideoFormat` of the
/// Amazon Bedrock Runtime model), in the order Amazon Bedrock publishes them for a user
/// turn: what a line published with video understanding ([`IN_TEXT_IMAGE_AND_VIDEO`])
/// parses, and the empty list for a model that takes no clip.
pub(super) const CONVERSE_VIDEO_FORMATS: &[&str] = &[
    "mkv", "mov", "mp4", "webm", "flv", "mpeg", "mpg", "wmv", "three_gp",
];

/// `ModelModality` — the modality of a model that takes an image.
pub(super) const MODALITY_IMAGE: &str = "IMAGE";

/// The modality of a model that takes or generates a VIDEO clip. `ModelModality` declares no
/// such value in this model copy, while the catalog publishes it for the rows that take a
/// clip and the row that generates one — RECORDED behaviour, not modelled, like the
/// capability members of a summary — so the value is stated here and reported as published.
/// A `byOutputModality` filter still accepts the three values the enum declares and no
/// other, because the validating walk runs on operation INPUTS.
pub(super) const MODALITY_VIDEO: &str = "VIDEO";

/// One catalog row as the `FoundationModelSummary` a `ListFoundationModels` response for
/// `region` carries.
///
/// Lives here rather than in `ops/list_foundation_models.rs` because every member it
/// carries is also a member `GetFoundationModel` reports
/// ([`foundation_model_details`], which is built out of it), and the two must agree about
/// them: a listed summary is the same row the read of that one model finds.
///
/// `modelLifecycle` reports the row's `status`, the row's launch instant
/// ([`FoundationModel::start_of_life_time`], which every offered model has) and, for a
/// deprecated model, the legacy window AWS publishes for it
/// ([`FoundationModel::legacy_window`]): when it entered that state, when it stops being
/// offered to a caller not already using it, and when it stops being available at all. A
/// model still in life reports none of the three, and a deprecated model AWS grants no
/// extended access for reports no `publicExtendedAccessTime`, because an instant nothing
/// publishes is not one to invent.
///
/// `description` is what Amazon Bedrock publishes ABOUT the model rather than a capability of
/// it ([`model_description`]), and it is published for the models whose catalogue entry
/// carries a description page, so it is reported for those rows and dropped from every other.
///
/// The members after `modelLifecycle` are the model's CAPABILITIES. The ones that answer
/// about an INVOCATION of the model — the APIs it is reachable through, the Amazon Bedrock
/// features published for it and the two features reported one by one beside the record —
/// are reported for EVERY offered model, because every offered model can be invoked, so a
/// client that reads one of them always gets an answer. The ones that describe a
/// CONVERSATION with the model or a job built over it — its family line, the batch record
/// and latency-optimized inference — are reported for a model that answers a TURN of a
/// conversation, spoken or written ([`model_answers_a_turn`]), and for no other, while the
/// Converse record describes a WRITTEN conversation and so is reported for a model that
/// answers a written turn ([`model_is_conversational`]) alone; see the capability section
/// above.
#[must_use]
pub fn foundation_model_summary(model: &FoundationModel, region: &str) -> FoundationModelSummary {
    let list = |values: &[&str]| values.iter().map(|value| (*value).to_string()).collect();
    FoundationModelSummary {
        model_arn: foundation_model_arn(region, model.model_id),
        model_id: model.model_id.to_string(),
        model_name: Some(model.model_name.to_string()),
        provider_name: Some(model.provider_name.to_string()),
        input_modalities: Some(list(model.input_modalities)),
        output_modalities: Some(list(model.output_modalities)),
        response_streaming_supported: Some(model.response_streaming_supported),
        customizations_supported: Some(list(model.customizations_supported)),
        inference_types_supported: Some(list(model.inference_types_supported)),
        model_lifecycle: Some(FoundationModelLifecycle {
            status: model.lifecycle_status.to_string(),
            start_of_life_time: published_instant(model.start_of_life_time),
            end_of_life_time: model
                .legacy_window
                .and_then(|window| published_instant(window.end_of_life_at)),
            legacy_time: model
                .legacy_window
                .and_then(|window| published_instant(window.entered_at)),
            public_extended_access_time: model
                .legacy_window
                .and_then(|window| window.public_extended_access_at)
                .and_then(published_instant),
        }),
        model_family: model_answers_a_turn(model).then(|| model.model_family.to_string()),
        inference_apis_supported: Some(model_inference_apis_supported(model)),
        features_supported: Some(model_features_supported(model)),
        guardrails_supported: Some(model_guardrails_supported(model)),
        explicit_prompt_caching: Some(capability_support(model_explicit_prompt_caching(model))),
        intelligent_prompt_routing: Some(capability_support(model_intelligent_prompt_routing(
            model,
        ))),
        latency_optimization_supported: model_answers_a_turn(model)
            .then(|| model_latency_optimization_supported(model)),
        batch_supported: model_answers_a_turn(model).then(|| model_batch_support(model)),
        converse: model_converse_support(model),
        description: model_description(model),
    }
}

/// A PUBLISHED instant of the catalog — one written in this file as the RFC 3339 day AWS
/// publishes for it — as the wire timestamp type the response shapes carry.
///
/// `None` only for a value that is not an instant at all, which no row of
/// [`FOUNDATION_MODELS`] carries: a row's instants are pinned by this crate's own suites, so
/// a misspelled one fails there rather than being reported as an absent date.
///
/// Reached by the catalogues built OVER the models too (`state/foundation_models/
/// published_routing.rs`), whose own instants are the launch instants of the models they
/// are published over.
pub(super) fn published_instant(published: &str) -> Option<::aws_smithy_types::DateTime> {
    ::aws_smithy_types::DateTime::from_str(published, ::aws_smithy_types::date_time::Format::DateTime)
        .ok()
}

/// The published row `model_id` names, read off the catalogues of published models: the
/// models this service offers ([`FOUNDATION_MODELS`]) and the ones it offers no longer whose
/// published routing resources still name them ([`PAST_END_OF_LIFE_MODELS`]).
///
/// A row here is NOT a statement that the model is offered — that question is
/// [`offered_model`]. The catalog is published data, so a row is the same for every account
/// and reachable without a store: this is what the catalogues built OVER the models — the
/// cross-region inference profiles and the default prompt routers — read a target model's
/// published attributes from, rather than carrying a second copy of them, and those resources
/// outlive the offering of the model they name. `None` for an id no row is published under,
/// which is what makes a target model nothing can be published for visible instead of
/// invented.
#[must_use]
pub fn published_row(model_id: &str) -> Option<&'static FoundationModel> {
    offered_model(model_id).or_else(|| past_end_of_life_model(model_id))
}

/// The row of the model `model_id` names if this service OFFERS it: a row of
/// [`FOUNDATION_MODELS`] and of nothing else, so a caller asking whether a model may back a
/// request is never answered with the row of one past its end of life.
#[must_use]
pub fn offered_model(model_id: &str) -> Option<&'static FoundationModel> {
    FOUNDATION_MODELS
        .iter()
        .find(|model| model.model_id == model_id)
}

/// The same catalog row as the `FoundationModelDetails` a `GetFoundationModel` response
/// for `region` carries.
///
/// `FoundationModelDetails` and `FoundationModelSummary` carry the same members, and
/// a read of a model must report what a listing reports for it, so this moves the ONE
/// mapping [`foundation_model_summary`] computes into the shape this response declares
/// rather than computing the members a second time.
#[must_use]
pub fn foundation_model_details(model: &FoundationModel, region: &str) -> FoundationModelDetails {
    let summary = foundation_model_summary(model, region);
    FoundationModelDetails {
        model_arn: summary.model_arn,
        model_id: summary.model_id,
        model_name: summary.model_name,
        provider_name: summary.provider_name,
        input_modalities: summary.input_modalities,
        output_modalities: summary.output_modalities,
        response_streaming_supported: summary.response_streaming_supported,
        customizations_supported: summary.customizations_supported,
        inference_types_supported: summary.inference_types_supported,
        model_lifecycle: summary.model_lifecycle,
        model_family: summary.model_family,
        inference_apis_supported: summary.inference_apis_supported,
        features_supported: summary.features_supported,
        guardrails_supported: summary.guardrails_supported,
        explicit_prompt_caching: summary.explicit_prompt_caching,
        intelligent_prompt_routing: summary.intelligent_prompt_routing,
        latency_optimization_supported: summary.latency_optimization_supported,
        batch_supported: summary.batch_supported,
        converse: summary.converse,
        description: summary.description,
    }
}

// =============================================================================
// The agreement offers of a published model
// =============================================================================

/// `OfferType` — every offer associated with the model.
pub const OFFER_TYPE_ALL: &str = "ALL";

/// `OfferType` — only the offers that are publicly available, as against an offer agreed
/// privately with a provider.
pub const OFFER_TYPE_PUBLIC: &str = "PUBLIC";

/// The `providerName` of the models AWS itself publishes.
///
/// It is the one provider whose models an account reaches without accepting another
/// party's terms, which is what [`model_agreement_offers`] reads it for.
pub const AWS_MODEL_PROVIDER: &str = "Amazon";

/// Whether `model` is offered under an AGREEMENT at all: a set of terms the account accepts
/// before it may use the model.
///
/// A model from a THIRD-PARTY provider is published under that provider's own end-user
/// license agreement, which is the agreement an offer is an offer OF; the models AWS
/// publishes itself ([`AWS_MODEL_PROVIDER`]) are reached without accepting another party's
/// terms, so there is no agreement for an offer of them to be about.
///
/// Stated once here because it decides two things that must not drift apart: which models
/// expose an offer ([`model_agreement_offers`]), and which `modelId` the offers listing can
/// read as the identifier of an agreement-bearing model at all.
#[must_use]
pub fn model_offered_under_agreement(model: &FoundationModel) -> bool {
    model.provider_name != AWS_MODEL_PROVIDER
}

/// The offers associated with `model`, narrowed to `offer_type` when the request names one.
///
/// A model from a THIRD-PARTY provider is offered under that provider's own end-user
/// license agreement, which the account accepts — by the `offerToken` of one of these
/// offers — before it may use the model; the models AWS publishes itself
/// ([`AWS_MODEL_PROVIDER`]) carry no such agreement, so they expose no offer
/// ([`model_offered_under_agreement`]).
///
/// Every offer here is PUBLIC: this emulator holds no privately agreed offer, so
/// [`OFFER_TYPE_ALL`] and [`OFFER_TYPE_PUBLIC`] admit the same one offer per model, and a
/// request naming no `offerType` gets every offer the model has.
///
/// The TERMS the offer is made on — the price of each dimension the model's usage is metered
/// on, the licence document the acceptance binds the account to and the refund policy of
/// those charges — are published for the model the offer is OF
/// ([`model_offer_term_details`]), so a caller that reads a price or a licence before
/// accepting an agreement finds the terms it would be accepting.
#[must_use]
pub fn model_agreement_offers(model: &FoundationModel, offer_type: Option<&str>) -> Vec<Offer> {
    if !model_offered_under_agreement(model) {
        return Vec::new();
    }
    // The one offer a third-party model is published under is PUBLIC, so it is admitted by
    // either value the filter can carry, and by a request that carries no filter at all.
    let admitted = offer_type
        .is_none_or(|wanted| wanted == OFFER_TYPE_ALL || wanted == OFFER_TYPE_PUBLIC);
    if !admitted {
        return Vec::new();
    }
    let offer_id = model_offer_id(model.model_id);
    vec![Offer {
        offer_token: model_offer_token(model.model_id, &offer_id),
        term_details: model_offer_term_details(model),
        offer_id: Some(offer_id),
    }]
}

/// Whether the terms `model` is published under are terms an account can still be asked to
/// accept.
///
/// An OUTSTANDING offer is exactly that statement: a model published under its provider's
/// own end-user license agreement is offered to the account until the account accepts those
/// terms, while a model AWS publishes itself is offered under none and so has no offer to
/// accept ([`model_agreement_offers`]). Read off the same offers a listing reports, so the
/// agreement a read of the model's availability describes is the one a caller can act on.
///
/// PUBLISHED data, like the offers it is read off: it says what the model is offered under
/// and not what any one account has done about it. Whether the account still has to act is
/// that statement narrowed by the acceptances the store holds
/// ([`ComAmazonawsBedrockAmazonbedrockcontrolplaneserviceState::foundation_model_agreement_outstanding`]).
#[must_use]
pub fn model_agreement_outstanding(model: &FoundationModel) -> bool {
    !model_agreement_offers(model, None).is_empty()
}

/// Whether `offer_token` is the token of an offer of `model`: one of the tokens a listing
/// of that model's offers hands out ([`model_agreement_offers`]).
///
/// What `CreateFoundationModelAgreement` reads the member by: an `offerToken` "encapsulates
/// the information for an offer"
/// (`smithy_query(query="doc",shape="CreateFoundationModelAgreementRequest",member="offerToken")`),
/// so the terms a request accepts are the terms of the offer its token names — and a token
/// no offer of that model carries names none of them.
#[must_use]
pub fn names_offer_of_model(model: &FoundationModel, offer_token: &str) -> bool {
    model_agreement_offers(model, None)
        .iter()
        .any(|offer| offer.offer_token == offer_token)
}

/// What this control plane answers for an `offerToken` that names no offer of the model the
/// request named: the token could not be read as an offer of it.
///
/// Stated once beside the offers it is read against, for the reason
/// [`INVALID_MODEL_IDENTIFIER_MESSAGE`] is stated once: one sentence for one class.
pub const INVALID_OFFER_TOKEN_MESSAGE: &str = "The provided offer token is invalid.";

/// What this control plane answers a call on the foundation-model AGREEMENT API — the
/// mutating calls that accept (`CreateFoundationModelAgreement`) and withdraw
/// (`DeleteFoundationModelAgreement`) a model's agreement — made by an account that is not
/// allowed to call that API.
///
/// RECORDED behaviour: Amazon Bedrock names the restricted SURFACE, the Agreement APIs, in
/// this denial, rather than any remediation for model access. That is what distinguishes it
/// from the refusals of the use-case surface itself
/// ([`USE_CASE_FOR_MODEL_ACCESS_NOT_SUBMITTED`], which `GetUseCaseForModelAccess` answers):
/// an account that may not call the Agreement APIs is told which surface is closed to it,
/// because the two have different fixes.
///
/// The only part of the sentence that is not fixed is the CLASS of account the caller is
/// in, which is a fact about the account the call was made for — so this names the account
/// this emulator serves and never the account class any one recorded call was made from.
///
/// The READ side of the same surface is not restricted: the offers of a model's agreement
/// are still listed ([`model_agreement_offers`]) and the model's standing is still reported
/// ([`ComAmazonawsBedrockAmazonbedrockcontrolplaneserviceState::foundation_model_agreement_outstanding`]).
pub const AGREEMENT_API_NOT_ALLOWED_MESSAGE: &str =
    "This account is not allowed to call Agreement APIs";

/// How a request to accept the agreement of a model whose agreement this account already
/// holds is refused: the agreement exists, so there is nothing left for this request to
/// bring about.
///
/// Names the model the request named and nothing else — not the account, not the region:
/// an agreement is held for a model.
#[must_use]
pub fn foundation_model_agreement_conflict_message(model_id: &str) -> String {
    format!("An agreement already exists for the model {model_id}.")
}

/// How a request to DELETE the agreement of a model whose agreement this account does not
/// hold is refused: there is no agreement of that model for this request to delete.
///
/// The counterpart of [`foundation_model_agreement_conflict_message`], worded off the same
/// fact — whether the account holds the agreement of the model the request named — and
/// naming that model and nothing else.
#[must_use]
pub fn foundation_model_agreement_not_found_message(model_id: &str) -> String {
    format!("No agreement exists for the model {model_id}.")
}

/// `AgreementStatus` — the agreement this account needs for the model is in place, which
/// includes a model that needs none.
pub const AGREEMENT_STATUS_AVAILABLE: &str = "AVAILABLE";

/// `AgreementStatus` — the account holds no agreement for the model, so an offer of the
/// model's terms is still outstanding ([`model_agreement_outstanding`]).
pub const AGREEMENT_STATUS_NOT_AVAILABLE: &str = "NOT_AVAILABLE";

/// `AuthorizationStatus` — the account may use the model.
pub const AUTHORIZATION_STATUS_AUTHORIZED: &str = "AUTHORIZED";

/// `AuthorizationStatus` — the account may not use the model, because the terms it is
/// offered under have not been accepted.
pub const AUTHORIZATION_STATUS_NOT_AUTHORIZED: &str = "NOT_AUTHORIZED";

/// `EntitlementAvailability` and `RegionAvailability` both spell their positive value this
/// way: the entitlement the account would use the model under exists, and the model is
/// offered in the region the request addressed.
pub const AVAILABILITY_AVAILABLE: &str = "AVAILABLE";

/// The same value set's negative: no entitlement, or no offering in the region.
pub const AVAILABILITY_NOT_AVAILABLE: &str = "NOT_AVAILABLE";

/// The `offerId` of the public offer of `model_id`.
///
/// Derived from the model the offer is FOR, so the id a listing reports for a model is the
/// same id every later listing reports for it: an offer is not a resource a request brings
/// into being, so nothing about it is per-run.
#[must_use]
pub fn model_offer_id(model_id: &str) -> String {
    use sha2::{Digest, Sha256};
    format!(
        "offer-{}",
        &hex::encode(Sha256::digest(model_id.as_bytes()))[..12]
    )
}

/// The `offerToken` of the offer `offer_id` of `model_id`: the opaque token
/// `CreateFoundationModelAgreement` takes to accept exactly this offer.
///
/// Derived from what the offer IS — the model and the offer id — for the reason
/// [`model_offer_id`] is: the token a listing hands out has to be the token a later
/// agreement call can be checked against, so it is computed from the offer rather than
/// minted per run.
#[must_use]
pub fn model_offer_token(model_id: &str, offer_id: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut digest = Sha256::new();
    digest.update(model_id.as_bytes());
    digest.update(b":");
    digest.update(offer_id.as_bytes());
    hex::encode(digest.finalize())
}

/// What this control plane answers when a `modelId` names no model in the catalog: the
/// identifier could not be resolved to a model.
///
/// Stated once here because every operation that resolves a `BedrockModelId` against the
/// published catalog makes the same refusal for the same reason, and two spellings of it
/// could drift.
#[must_use]
pub fn foundation_model_not_found(identifier: &str) -> String {
    format!("Could not resolve the model from the provided model identifier: {identifier}")
}

/// Why a `modelIdentifier` names no model the catalog offers, and so WHICH refusal the read
/// of it answers.
///
/// Three different faults hide behind "the catalog has no row for it", and Amazon Bedrock
/// tells them apart rather than reporting one of them for all three:
///
/// * a model the service recognises and no longer offers is a resource that EXISTED and is
///   gone: `ResourceNotFoundException` (404), carrying the end-of-life reason;
/// * an ARN naming no model is an ARN to report missing: `ResourceNotFoundException` (404),
///   which is what that error documents itself as ("The specified resource Amazon Resource
///   Name (ARN) was not found");
/// * a bare model id naming no model is a value this service cannot read as a model at all,
///   which is an INPUT fault: `ValidationException` (400) carrying the fixed
///   [`INVALID_MODEL_IDENTIFIER_MESSAGE`].
///
/// Keeping them apart is what lets a caller act on the answer: 400 says "fix the request",
/// where 404 is routinely retried as eventual consistency. It is the same split the
/// inference plane makes for the same member, read here off the published catalog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnofferedFoundationModel {
    /// A model past its end of life ([`is_past_end_of_life`]).
    PastEndOfLife,
    /// A `foundation-model` ARN of this service's namespace naming no model.
    MissingArn,
    /// A bare model id naming no model.
    UnreadableIdentifier,
}

impl UnofferedFoundationModel {
    /// The sentence this refusal carries. Fixed text for the two readings whose fault is
    /// the CLASS of the identifier rather than the value in it; the missing ARN echoes the
    /// ARN the request addressed, because that is the resource it reports absent.
    #[must_use]
    pub fn message(self, identifier: &str) -> String {
        match self {
            Self::PastEndOfLife => FOUNDATION_MODEL_END_OF_LIFE_MESSAGE.to_string(),
            Self::MissingArn => foundation_model_not_found(identifier),
            Self::UnreadableIdentifier => INVALID_MODEL_IDENTIFIER_MESSAGE.to_string(),
        }
    }
}

/// How `identifier` — a `modelIdentifier` the catalog resolved to no offered model
/// ([`FoundationModelCatalog::resolve_base_model`]) — is refused.
///
/// Stated once because the reading belongs to the published CATALOG rather than to one
/// operation: every read that resolves a model identifier against it refuses an identifier
/// it cannot resolve the same way. The two readings that are not about the model's LIFECYCLE
/// are the spelling split every model-identifying member shares
/// ([`unresolved_model`]), read here against the one family this catalogue resolves, so the
/// split exists once.
#[must_use]
pub fn unoffered_foundation_model(identifier: &str) -> UnofferedFoundationModel {
    if is_past_end_of_life(base_model_id_of(identifier)) {
        return UnofferedFoundationModel::PastEndOfLife;
    }
    match unresolved_model(identifier, &[FOUNDATION_MODEL_RESOURCE_TYPE]) {
        UnresolvedModel::MissingResource(_) => UnofferedFoundationModel::MissingArn,
        UnresolvedModel::UnreadableIdentifier => UnofferedFoundationModel::UnreadableIdentifier,
    }
}

/// The resource type a `foundation-model` ARN names, as `FoundationModelArn`'s pattern
/// spells it (`…::foundation-model/<modelId>`) — what tells that spelling of a
/// `modelIdentifier` from the bare model id the same member admits ([`names_arn_of`]).
pub const FOUNDATION_MODEL_RESOURCE_TYPE: &str = "foundation-model";

/// The form the `<modelId>` segment of a `foundation-model` ARN is written in, as
/// `FoundationModelArn`'s own pattern spells it after `…::foundation-model/`
/// (`smithy_query(query="shape",shape="FoundationModelArn")`): a provider token, a `.`, the
/// model's name in up to three further `.`-separated tokens and up to two `:`-separated
/// qualifiers. Anchored, so it describes the WHOLE segment rather than something found in
/// it, and a MODEL CONSTANT like every expression this service holds a value to.
pub const FOUNDATION_MODEL_ID_PATTERN: &str =
    "^[a-z0-9-]{1,63}[.]{1}([a-z0-9-]{1,63}[.]){0,2}[a-z0-9-]{1,63}([:][a-z0-9-]{1,63}){0,2}$";

/// Whether `model_id` is written in the form a Bedrock model id is written in at all
/// ([`FOUNDATION_MODEL_ID_PATTERN`]).
///
/// A question about the VALUE rather than about the catalogue, and asked ahead of it: an id
/// outside that form names no model for a lookup to miss, so what a request carrying one
/// got wrong is the identifier itself rather than which models this account holds. Which
/// model such a form names, if any, is the catalogue's own answer
/// ([`FoundationModelCatalog::resolve_base_model`]).
#[must_use]
pub fn is_foundation_model_id_form(model_id: &str) -> bool {
    ::service_common::unapplied_patterns::modelled_pattern_admits(
        FOUNDATION_MODEL_ID_PATTERN,
        model_id,
    )
}

/// Whether `value` is an ARN of this service naming a `foundation-model` whose `<modelId>`
/// segment carries no Bedrock model id at all ([`is_foundation_model_id_form`]).
///
/// The question a member whose own `@pattern` admits any resource id has to answer about an
/// ARN before it resolves one: a `foundation-model` ARN states WHICH model id it addresses,
/// and that part of it is written in one form, so a segment outside that form is an ARN
/// this service cannot read rather than a model it does not hold. An ARN naming any other
/// resource type, and a value that is no ARN of this service, are values this check has
/// nothing to say about — their own form is stated where that resource type is read.
#[must_use]
pub fn foundation_model_arn_carries_no_model_id(value: &str) -> bool {
    ::service_common::arn::parse_of(value, ARN_NAMESPACE).is_some_and(|arn| {
        arn.resource_type() == FOUNDATION_MODEL_RESOURCE_TYPE
            && arn
                .resource
                .split_once('/')
                .is_none_or(|(_, model_id)| !is_foundation_model_id_form(model_id))
    })
}

/// What this control plane answers for a `foundation-model` ARN whose `<modelId>` segment
/// carries no Bedrock model id ([`foundation_model_arn_carries_no_model_id`]).
///
/// RECORDED behaviour: Amazon Bedrock refuses such a value as INVALID INPUT — the modelled
/// `ValidationException`, 400 — rather than as a resource it does not hold, and the sentence
/// is wholly fixed text, naming neither the ARN, nor the model id in it, nor the member that
/// carried it. It is the same sentence this service answers for every other value it cannot
/// read as the ARN its member names ([`JOB_ARN_INVALID`]), so it is read from there rather
/// than spelled a second time: one wording for one class.
pub const FOUNDATION_MODEL_ARN_INVALID: &str = JOB_ARN_INVALID;

/// What this control plane answers for a model id whose model has reached end of life.
///
/// Taken from the Bedrock Runtime emulator, which states the same refusal for the same
/// class on the inference surface, rather than spelled a second time here: one wording for
/// one sentence, exactly as [`INVALID_MODEL_IDENTIFIER_MESSAGE`] is shared.
pub const FOUNDATION_MODEL_END_OF_LIFE_MESSAGE: &str =
    ::service_com_amazonaws_bedrockruntime_amazonbedrockfrontendservice::state::END_OF_LIFE_MESSAGE;

// =============================================================================
// The published default prompt router catalog
// =============================================================================
//
// Amazon Bedrock publishes the `default` prompt routers itself — `PromptRouterType` is
// `[custom, default]` and `ListPromptRouters$type` DEFAULTS to `default`
// (`smithy_query(query="operation",operation="ListPromptRouters")`) — and there is no
// operation that creates one, so these rows are published data the same way
// [`FOUNDATION_MODELS`] is: the same for every account, written by no handler. A caller
// discovers the routable model sets from them before building a router of its own.
