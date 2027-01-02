// SPDX-License-Identifier: CC0-1.0

//! The HTTP harness every suite in this crate drives the emulator through.
//!
//! Extracted out of `guardrails.rs` so the other suites exercise the SAME dispatch path
//! rather than a second copy of it: one shared engine, one registered service, requests
//! signed the way an SDK signs them and dispatched in-process through the
//! `MultiServiceRouter` the emulator boots.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_bedrock_amazonbedrockcontrolplaneservice as bedrock;

/// The region every request in these suites signs for; it is what the minted ARNs must
/// carry.
pub const REGION: &str = "us-west-2";

/// The canonical emulator account id every ARN carries.
pub const ACCOUNT: &str = "000000000000";

/// One emulator answer: the HTTP status, the `content-type` it was serialized under, the
/// parsed JSON body, and the wire error code when it is a failure.
#[derive(Debug)]
pub struct Reply {
    pub status: u16,
    pub content_type: Option<String>,
    pub body: Value,
    pub error: Option<String>,
}

impl Reply {
    /// The body member `name`, or `Value::Null` when the response omits it.
    pub fn get(&self, name: &str) -> Value {
        self.body.get(name).cloned().unwrap_or(Value::Null)
    }

    /// The body member `name` as a string; panics naming the member when it is absent.
    pub fn text(&self, name: &str) -> String {
        self.get(name)
            .as_str()
            .unwrap_or_else(|| panic!("response has no string member {name}: {:?}", self.body))
            .to_string()
    }

    /// The instant the body member `name` carries, in epoch seconds.
    ///
    /// Every `Timestamp` member of this service's guardrail responses is modelled
    /// `@timestampFormat("date-time")`, so the wire form is an RFC 3339 STRING and this
    /// panics on anything else — including on the epoch NUMBER the protocol default would
    /// have produced.
    pub fn instant(&self, name: &str) -> f64 {
        let value = self.get(name);
        let text = value.as_str().unwrap_or_else(|| {
            panic!(
                "member {name} is modelled @timestampFormat(\"date-time\"), so it must be an \
                 RFC 3339 string, got {value}"
            )
        });
        date_time_seconds(name, text)
    }
}

/// An RFC 3339 date-time as epoch seconds, read with the same codec the wire uses
/// (`aws_smithy_types::date_time::Format::DateTime`).
pub fn date_time_seconds(case: &str, text: &str) -> f64 {
    let parsed = ::aws_smithy_types::DateTime::from_str(
        text,
        ::aws_smithy_types::date_time::Format::DateTime,
    )
    .unwrap_or_else(|error| {
        panic!("case {case}: {text:?} does not parse as an RFC 3339 date-time: {error}")
    });
    parsed.as_secs_f64()
}

/// An RFC 3339 `date-time` as whole milliseconds since the epoch.
///
/// Beside [`date_time_seconds`] because every suite whose rule is about a `lastUpdatedAt`
/// concurrency token reads a reported instant and sends one back at THIS resolution — the
/// finest a client that carries milliseconds can echo — and one rendering of the pair is
/// what keeps those suites reading and writing the same wire form.
pub fn epoch_millis(case: &str, text: &str) -> i64 {
    let parsed = ::aws_smithy_types::DateTime::from_str(
        text,
        ::aws_smithy_types::date_time::Format::DateTime,
    )
    .unwrap_or_else(|error| {
        panic!("case {case:?}: {text:?} does not parse as an RFC 3339 date-time: {error}")
    });
    parsed.secs() * 1_000 + i64::from(parsed.subsec_nanos() / 1_000_000)
}

/// `millis` since the epoch as the `date-time` text a client sends.
pub fn at_millis(case: &str, millis: i64) -> String {
    ::aws_smithy_types::DateTime::from_millis(millis)
        .fmt(::aws_smithy_types::date_time::Format::DateTime)
        .unwrap_or_else(|error| panic!("case {case:?}: {millis} does not render: {error}"))
}

/// The test's own wall clock in epoch seconds, beside [`date_time_seconds`] so a suite that
/// bounds a response's instant against the clock reads it the same way every other suite
/// does: a stamp the emulator reports for a write must fall between the clock before the
/// call and the clock after it.
pub fn wall_clock_seconds() -> f64 {
    ::std::time::SystemTime::now()
        .duration_since(::std::time::UNIX_EPOCH)
        .expect("the test clock is after the epoch")
        .as_secs_f64()
}

/// An identifier as an SDK writes it into a path label: an ARN carries `:` and `/`, and
/// both are percent-encoded so the whole identifier stays ONE path segment.
pub fn label(identifier: &str) -> String {
    identifier
        .replace('%', "%25")
        .replace(':', "%3A")
        .replace('/', "%2F")
}

/// The bare resource id the ARN `arn` carries: the segment after its last `/`.
///
/// The suites' OWN reading of the id inside an identifier, written from the ARN shapes the
/// model spells rather than taken from the handlers, so a row asserting that a response
/// reports an id rather than an identifier checks the rule and not the implementation.
/// Here rather than in one suite because several of them read the same segment.
pub fn job_id_of(arn: &str) -> String {
    arn.rsplit_once('/')
        .unwrap_or_else(|| panic!("{arn:?} must be an ARN carrying its resource id last"))
        .1
        .to_string()
}

/// The `FoundationModelArn` of the base model `model_id` in `region`: a foundation model is
/// published by AWS rather than owned by the account reading it, so the ARN carries an
/// EMPTY account field
/// (`smithy_query(query="shape",shape="FoundationModelDetails")`).
///
/// Here rather than in one suite because three of them compare a response's ARN against
/// it, and the spelling they compare against must be ONE spelling.
pub fn foundation_model_arn(region: &str, model_id: &str) -> String {
    format!("arn:aws:bedrock:{region}::foundation-model/{model_id}")
}

/// The base `modelId` a published `inference-profile` ARN routes to: the
/// `inferenceProfileId` behind its geography prefix (`us.<modelId>`).
///
/// Here rather than in one suite because both the published-catalogue suites read a
/// profile ARN this way, and how a published profile names its model must be ONE reading.
pub fn profile_model_id(profile_arn: &str) -> String {
    profile_arn
        .rsplit_once("inference-profile/")
        .and_then(|(_, id)| id.split_once('.'))
        .map(|(_, model_id)| model_id.to_string())
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------------------
// The published cross-region inference profile catalogue, as the RULE derives it.
// ---------------------------------------------------------------------------------------
//
// Which `SYSTEM_DEFINED` profiles Amazon Bedrock publishes follows from the published MODEL
// rows: one per catalogued model that answers with a turn of TEXT, in each geography that
// holds at least two of the regions that model is offered in. The derivation lives here
// because more than one suite states what the profile listing must hold, and an
// expectation read off that listing constrains nothing — the expected set has to come from
// the model catalogue instead.

/// The geography `region` belongs to, or `None` when no cross-region profile is published
/// there — the crate's own lookup, so a suite's reading of which regions a geography routes
/// within cannot drift from the catalogue's.
pub fn inference_profile_geography_of(
    region: &str,
) -> Option<&'static bedrock::state::InferenceProfileGeography> {
    bedrock::state::inference_profile_geography(region)
}

/// How many regions of `region`'s geography a profile over `model_id` routes to: the
/// regions of that geography which hold a copy of the model — every one of them unless AWS
/// publishes a narrower set for the model (`crate::state`'s `CROSS_REGION_MODELS`), because
/// the model catalogue publishes the same rows in every region it serves.
pub fn routed_region_count(region: &str, model_id: &str) -> usize {
    let Some(geography) = inference_profile_geography_of(region) else {
        return 0;
    };
    bedrock::state::CROSS_REGION_MODELS
        .iter()
        .find(|row| row.model_id == model_id)
        .map_or(geography.regions.len(), |row| {
            geography
                .regions
                .iter()
                .filter(|geography_region| row.regions.contains(*geography_region))
                .count()
        })
}

/// The `inferenceProfileId` of every cross-region inference profile Amazon Bedrock must
/// publish in `region`, in id order, derived from what `ListFoundationModels` publishes
/// there and from the rows this service offers no longer whose published profiles outlive
/// them (`crate::state`'s `PAST_END_OF_LIFE_MODELS`).
///
/// A model carries a profile while it ANSWERS WITH A TURN OF TEXT (`outputModalities` is
/// `["TEXT"]`), is one the capability's own supported-models table lists (`crate::state`'s
/// `MODELS_CROSS_REGION_INFERENCE_DOES_NOT_CARRY` names the text models it does not) and is
/// not the `:`-qualified spelling of a model already published — that names the same model,
/// and one model carries one profile per geography.
pub async fn published_profile_ids_by_rule(emu: &Emulator, region: &str) -> Vec<String> {
    let Some(geography) = inference_profile_geography_of(region) else {
        return Vec::new();
    };
    let listing = emu
        .call_in_region(region, "GET", "/foundation-models", None)
        .await;
    assert_eq!(
        listing.status, 200,
        "case {region:?}: ListFoundationModels must answer 200, got {} {:?}",
        listing.status, listing.body
    );
    let mut rows: Vec<(String, Vec<String>)> = listing
        .get("modelSummaries")
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|row| {
            (
                row.get("modelId")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                row.get("outputModalities")
                    .and_then(Value::as_array)
                    .map(|modalities| {
                        modalities
                            .iter()
                            .map(|modality| modality.as_str().unwrap_or_default().to_string())
                            .collect()
                    })
                    .unwrap_or_default(),
            )
        })
        .collect();
    rows.extend(bedrock::state::PAST_END_OF_LIFE_MODELS.iter().map(|model| {
        (
            model.model_id.to_string(),
            model
                .output_modalities
                .iter()
                .map(|modality| (*modality).to_string())
                .collect(),
        )
    }));

    let published: Vec<String> = rows.iter().map(|(model_id, _)| model_id.clone()).collect();
    let mut expected: Vec<String> = rows
        .iter()
        .filter(|(model_id, output_modalities)| {
            output_modalities.len() == 1
                && output_modalities[0] == "TEXT"
                && !bedrock::state::MODELS_CROSS_REGION_INFERENCE_DOES_NOT_CARRY
                    .contains(&model_id.as_str())
                && !qualified_spelling_of_another(model_id, &published)
                && routed_region_count(region, model_id)
                    >= bedrock::state::MIN_CROSS_REGION_ROUTED_REGIONS
        })
        .map(|(model_id, _)| format!("{}.{model_id}", geography.prefix))
        .collect();
    expected.sort();
    expected.dedup();
    expected
}

/// Whether `model_id` is the `:`-qualified spelling of another published model id, read at
/// a `:` boundary so one id is never taken for the prefix of another.
///
/// Deliberately a SECOND reading of the rule the service applies, written from the model
/// ids `ListFoundationModels` reports rather than calling the crate's own predicate: it is
/// the oracle the catalogue is checked against, and an oracle that calls the code under test
/// asserts nothing. It must track the rule — a change to which models carry a published
/// profile has to be made here as well, and the suites fail until it is.
fn qualified_spelling_of_another(model_id: &str, published: &[String]) -> bool {
    let mut candidate = model_id;
    while let Some((base, _)) = candidate.rsplit_once(':') {
        if published.iter().any(|model_id| model_id == base) {
            return true;
        }
        candidate = base;
    }
    false
}

/// The canonical invocation a model's description page carries: the `InvokeModel` request
/// that names the model, which is the same request for every model of the catalogue but the
/// id in it. Written out here rather than read off the handler, so a suite comparing against
/// the projection below asserts the TEMPLATE and not the implementation of it.
pub fn expected_invoke_example(model_id: &str) -> String {
    format!(
        "{{ \"modelId\": \"{model_id}\", \"contentType\": \"application/json\", \
         \"accept\": \"application/json\", \"body\": \"...\" }}"
    )
}

/// The WHOLE projection of the published catalog row `model` that a listing
/// (`ListFoundationModels`) and a read (`GetFoundationModel`) must both report for it in
/// `region`: the ten members `FoundationModelSummary`/`FoundationModelDetails` declare
/// (`smithy_query(query="shape",shape="FoundationModelSummary")`) and the capability
/// members a catalog listing reports beside them.
///
/// Computed HERE from the row's own published attributes rather than by asking the service
/// for them, so it is an independent statement of the rule a summary must satisfy:
///
/// * The capability metadata splits by what it answers about. What answers about an
///   INVOCATION of the model — `inferenceAPIsSupported`, `featuresSupported` and the two
///   features reported one by one beside it (`explicitPromptCaching`,
///   `intelligentPromptRouting`) — is reported for EVERY offered model, because every
///   offered model can be invoked. What describes a CONVERSATION with the model, or a job
///   built over one — `modelFamily`, `batchSupported` and `latencyOptimizationSupported` —
///   is reported for a model that ANSWERS A TURN of a conversation, spoken (SPEECH) or
///   written (TEXT), and for no other; `converse` describes a WRITTEN conversation, so it is
///   reported for a model whose turn is TEXT alone.
/// * `modelFamily` is the row's family.
/// * `inferenceAPIsSupported` is the RECORD of the invocation APIs the model is reachable
///   through, one member per API naming the calling modes that API offers for it. What
///   decides every SYNC mode is whether the answer arrives in one piece as the response to
///   the call: a model that answers by SPEAKING is reached through a stream, and a model
///   whose answer is a clip written to Amazon S3 is reached by starting an ASYNCHRONOUS
///   invocation. So `invokeModel` answers in one piece for every model that neither speaks
///   nor generates a clip and streams where the row streams, `converse` answers in one piece
///   for a model whose turn is TEXT and streams a turn for any model that answers a turn at
///   all and streams it, each of the two OpenAI-compatible endpoints answers for the models
///   Amazon Bedrock publishes it for, `invokeModel.bidirectionalStreaming` answers for a
///   model whose turn is SPEECH each way, and `asyncInvoke` answers for the row whose answer
///   is a clip.
/// * `guardrailsSupported` holds of a model whose turn is TEXT — a guardrail decides about
///   the written text a turn carries and the text the model answers — and of the IMAGE models
///   Amazon Bedrock's own guardrail table publishes it for, a generated image being content
///   a policy decides about too.
/// * `featuresSupported` names each Amazon Bedrock feature the row publishes support for,
///   beside the two that follow from what the model IS: `countTokens`, published for the
///   family a token count is served for, and `provisionedThroughput`,
///   which the inference types the row is offered under decide;
///   `explicitPromptCaching`, `intelligentPromptRouting`, `latencyOptimizationSupported`
///   and `batchSupported` each report that one feature — each is a published per-model
///   fact, so a model no feature's supported-models table lists supports none of them. A
///   capability is reported as the RECORD naming what is supported: batch inference's
///   `batchSupported` record answers for the base model, for another region and for a
///   customization of the model (that last one only where the model accepts a
///   customization at all), and its `featuresSupported.batchInference` record answers per
///   region scope.
/// * `converse` reports what a conversation may carry to the model and ask of it: a format
///   set per modality the model takes, the document formats its own published entry or its
///   provider line publishes (empty for a model no document reaches), what its own published
///   entry or the entry of its LINE states about a request — the schema of the
///   provider-specific fields it accepts and the stop sequences it halts at before a request
///   names any, each reported for a model whose entry or line states it and each empty where
///   that entry adds none — the answer size its
///   line generates by default and the ceiling it generates at, and — for a model whose line
///   publishes extended reasoning, and for no other — whether reasoning may be asked for and
///   where it arrives.
///
/// Here rather than in one suite because the listing suite, the read suite and the
/// capability suite all compare a response against it, and the projection they compare
/// against must be ONE projection.
pub fn expected_foundation_model_projection(
    model: &bedrock::state::FoundationModel,
    region: &str,
) -> Value {
    // A spoken turn is carried by the stream the model is driven through rather than by the
    // written-conversation surfaces, so a model that answers by SPEAKING takes part in a
    // conversation without taking part in a written one.
    let speaks = model.output_modalities.contains(&"SPEECH");
    let conversational = model.output_modalities.contains(&"TEXT") && !speaks;
    let answers_a_turn = conversational || speaks;
    let published = |feature: &str| model.features_supported.contains(&feature);
    let takes = |modality: &str| model.input_modalities.contains(&modality);

    let apis = json!({
        // A clip is what an asynchronous invocation generates and writes to Amazon S3, so the
        // row published with a VIDEO answer is reachable that way and no other row is.
        "asyncInvoke": model.output_modalities.contains(&"VIDEO"),
        "converse": {
            "streaming": answers_a_turn && model.response_streaming_supported,
            "sync": conversational,
        },
        "invokeModel": {
            "bidirectionalStreaming": takes("SPEECH") && speaks,
            "responseStreaming": model.response_streaming_supported,
            "sync": !speaks && !model.output_modalities.contains(&"VIDEO"),
        },
        "openAiChatCompletions": expected_open_ai_chat_completions(model),
        "openAiResponses": expected_open_ai_responses(model),
    });

    let mut lifecycle = json!({
        "status": model.lifecycle_status,
        // Every offered model has launched, so its projection carries its launch instant.
        "startOfLifeTime": model.start_of_life_time,
    });
    // The legacy window AWS publishes, for a deprecated model and for no other — and inside
    // it, the instant the model stops being offered to a caller not already using it, for a
    // deprecated model AWS grants that extended access for and for no other.
    if let Some(window) = model.legacy_window {
        lifecycle["legacyTime"] = json!(window.entered_at);
        lifecycle["endOfLifeTime"] = json!(window.end_of_life_at);
        if let Some(extended) = window.public_extended_access_at {
            lifecycle["publicExtendedAccessTime"] = json!(extended);
        }
    }

    let mut projection = json!({
        "modelArn": foundation_model_arn(region, model.model_id),
        "modelId": model.model_id,
        "modelName": model.model_name,
        "providerName": model.provider_name,
        "inputModalities": model.input_modalities,
        "outputModalities": model.output_modalities,
        "responseStreamingSupported": model.response_streaming_supported,
        "customizationsSupported": model.customizations_supported,
        "inferenceTypesSupported": model.inference_types_supported,
        "modelLifecycle": lifecycle,
        "guardrailsSupported": expected_guardrails_supported(model),
    });

    // What answers about an INVOCATION of the model is reported for every offered model,
    // because every offered model can be invoked.
    projection["inferenceAPIsSupported"] = apis;
    projection["featuresSupported"] = json!({
        // Batch inference is published per region scope, so it answers with a record — and
        // each scope has its own supported-models table, so one scope's answer is not the
        // other's.
        "batchInference": {
            "crossRegion": expected_batch_inference_cross_region(model),
            "inRegion": expected_batch_inference_in_region(model),
        },
        "countTokens": expected_count_tokens_supported(model),
        "intelligentPromptRouting": published("INTELLIGENT_PROMPT_ROUTING"),
        "latencyOptimization": published("LATENCY_OPTIMIZATION"),
        "promptCaching": published("PROMPT_CACHING"),
        // Prompt optimization has a supported-models table of its own, so it is published
        // for the model one by one rather than carried on the row beside the features that
        // are.
        "promptOptimization": expected_prompt_optimization_supported(model),
        // Reserved capacity may be bought for a model the catalogue offers it under, which
        // is the same fact that decides whether a purchase over the model is accepted.
        "provisionedThroughput": model.inference_types_supported.contains(&"PROVISIONED"),
    });
    projection["explicitPromptCaching"] = json!({ "isSupported": published("PROMPT_CACHING") });
    projection["intelligentPromptRouting"] =
        json!({ "isSupported": published("INTELLIGENT_PROMPT_ROUTING") });

    // What Amazon Bedrock publishes ABOUT the model rather than as a capability of it,
    // carried by the entry of a model the catalogue publishes a description page for and by
    // no other row: the prose and the context window that page states, beside the model's own
    // release date (its launch instant) and an invocation of its own id.
    if let Some(page) = bedrock::state::published_description(model.model_id) {
        let mut description = json!({
            "fullDescription": page.full_description,
            "shortDescription": page.short_description,
            "modelAttributes": page.model_attributes,
            "invokeExample": expected_invoke_example(model.model_id),
            "releaseDate": model.start_of_life_time,
        });
        if let Some(window) = page.max_context_window {
            description["maxContextWindow"] = json!(window);
        }
        projection["description"] = description;
    }

    if !answers_a_turn {
        return projection;
    }

    // What describes a conversation with the model, or a job built over one, is reported for
    // a model that answers a TURN of one, spoken or written.
    projection["modelFamily"] = json!(model.model_family);
    projection["latencyOptimizationSupported"] = json!(published("LATENCY_OPTIMIZATION"));
    // Whether a job may run the model in a region scope is published by that scope's own
    // supported-models list and by nothing else, so these members answer out of the same
    // lists `featuresSupported.batchInference` above does.
    projection["batchSupported"] = json!({
        "baseModelSupported": expected_batch_inference_in_region(model),
        "crossRegionSupported": expected_batch_inference_cross_region(model),
        "customModelSupported":
            expected_batch_inference_in_region(model) && !model.customizations_supported.is_empty(),
    });

    if !conversational {
        return projection;
    }

    // The formats a turn may carry TO the model, per attachment kind: one modality's format
    // set when the model takes that modality, and empty when it does not.
    let formats = |carried: bool, values: &'static [&'static str]| {
        if carried {
            values.to_vec()
        } else {
            Vec::new()
        }
    };
    let mut converse = json!({
        "supported": true,
        "streamingSupported": model.response_streaming_supported,
        "systemRoleSupported": true,
        "userImageTypesSupported": formats(takes("IMAGE"), expected_user_image_formats(model)),
        // A clip is one of the attachments a turn may carry, so the formats are reported for
        // a row published with video understanding and the list is empty for every other.
        "userVideoTypesSupported": formats(takes("VIDEO"), VIDEO_FORMATS),
        // A document is a FILE a turn carries rather than a modality the model declares, so
        // the formats are published per provider line — and EMPTY, not absent, for a model
        // no document block reaches: what a turn may attach has the empty answer for it.
        "userDocumentTypesSupported": expected_user_document_formats(model),
    });
    // What the model's own published ENTRY contributes to a request is reported for a model
    // whose entry states it, whatever it states: the empty field schema and the empty
    // stop-sequence set are published values of their own. A model whose entry states neither
    // carries no such member at all.
    if let Some(schema) = expected_additional_request_fields_schema(model) {
        converse["additionalRequestFieldsSchema"] = json!(schema);
    }
    if bedrock::state::CONVERSE_STOP_SEQUENCES_DEFAULT_MODELS.contains(&model.model_id)
        || expected_line_publishes(bedrock::state::CONVERSE_STOP_SEQUENCES_DEFAULT_MODELS, model)
    {
        converse["stopSequencesDefault"] = json!(Vec::<&str>::new());
    }
    // Reasoning names whether it may be asked for and WHERE it arrives, and it is reported
    // for a model whose line publishes extended reasoning and for no other.
    if let Some(embedded) = expected_reasoning_embedded(model) {
        converse["reasoningSupported"] = json!({ "isSupported": true, "embedded": embedded });
    }
    if let Some(ceiling) = expected_max_output_tokens(model) {
        converse["maxTokensMaximum"] = json!(ceiling);
    }
    if let Some(default) = expected_max_tokens_default(model) {
        converse["maxTokensDefault"] = json!(default);
    }

    projection["converse"] = converse;
    projection
}

/// The document formats the catalogue publishes for the row, EMPTY for a model no document
/// block reaches — stated HERE rather than read off the service, for the same reason as the
/// reasoning set below.
///
/// Amazon Bedrock publishes document chat per MODEL ("Supported models and model features"
/// in the Amazon Bedrock User Guide) rather than for every model a prompt is given to: the
/// Amazon Nova rows published with document understanding parse every format a Converse
/// document block may name, the Anthropic Claude line is published with PDF for the whole
/// line, and every other row parses none. What a turn may attach is a question every
/// Converse client settles, so the member is a list that is empty for a model no document
/// reaches rather than a member left out.
pub fn expected_user_document_formats(
    model: &bedrock::state::FoundationModel,
) -> &'static [&'static str] {
    /// Every value of `DocumentFormat`, the Amazon Bedrock Runtime shape a Converse document
    /// block names its format with, in the order that shape declares them.
    const EVERY_DOCUMENT_FORMAT: &[&str] =
        &["pdf", "csv", "doc", "docx", "xls", "xlsx", "html", "txt", "md"];
    /// The rows published with full document understanding, by `modelId`.
    const DOCUMENT_UNDERSTANDING_MODELS: &[&str] = &["amazon.nova-2-lite-v1:0", "amazon.nova-pro-v1:0"];
    if DOCUMENT_UNDERSTANDING_MODELS.contains(&model.model_id) {
        EVERY_DOCUMENT_FORMAT
    } else if model.provider_name == "Anthropic" {
        &["pdf"]
    } else {
        &[]
    }
}

/// The schema of the provider-specific request fields the row's published entry accepts, as
/// the JSON-encoded string the Converse record reports it in — stated HERE rather than read
/// off the service, for the same reason as the reasoning set below.
///
/// Published per MODEL where a model's entry departs from its line and per LINE otherwise: a
/// provider-specific field belongs to the provider's own API, but which VALUES of it a model
/// accepts is published with that model's own entry, so two revisions of one line differ —
/// one published with the option to spend no reasoning carries that value in the effort enum
/// and one published without it leaves it out. The Anthropic Claude line publishes one field
/// set for every model it serves, bounded by the model's OWN generation ceiling. A model
/// neither states a schema for reports no such member at all.
pub fn expected_additional_request_fields_schema(
    model: &bedrock::state::FoundationModel,
) -> Option<String> {
    /// The graded reasoning efforts a model may be asked for.
    const REASONING_EFFORT: &str = concat!(
        r#"{"reasoning_config":{"type":"enum","default":"medium","#,
        r#""enum":["low","medium","high","xhigh","max"]}}"#
    );
    /// The same efforts beside the option to ask for NO reasoning at all.
    const REASONING_EFFORT_WITH_NONE: &str = concat!(
        r#"{"reasoning_config":{"type":"enum","default":"medium","#,
        r#""enum":["none","low","medium","high","xhigh","max"]}}"#
    );
    /// The schema a published entry that documents NO provider-specific request field
    /// carries: an object with no property in it, which says the model takes no field of its
    /// provider's own beside what the Converse request declares.
    const NO_REQUEST_FIELD: &str = "{}";
    /// The schema a published entry that states NO schema document at all carries: the empty
    /// string, a published value distinct from the empty object above.
    const UNSPECIFIED_REQUEST_FIELDS: &str = "";
    /// The output-configuration effort control the Claude generation published with one
    /// carries INSTEAD of its line's sampling cut-off and reasoning budget.
    const CLAUDE_EFFORT: &str = concat!(
        r#"{"output_config":{"effort":{"type":"enum","default":"medium","#,
        r#""enum":["low","medium","high","xhigh","max"]}},"hideSamplingParameter":true}"#
    );
    /// The schema each model's own published entry carries, by `modelId`, in `modelId`
    /// order; a model in no row has no published entry to report one from.
    const PUBLISHED_REQUEST_FIELD_SCHEMAS: &[(&str, &str)] = &[
        ("amazon.nova-2-lite-v1:0", NO_REQUEST_FIELD),
        ("anthropic.claude-fable-5", CLAUDE_EFFORT),
        ("anthropic.claude-fable-5-1", CLAUDE_EFFORT),
        ("anthropic.claude-fable-5-2", CLAUDE_EFFORT),
        ("anthropic.claude-haiku-5-5", CLAUDE_EFFORT),
        ("anthropic.claude-opus-4-6-v1", CLAUDE_EFFORT),
        ("anthropic.claude-opus-4-7", CLAUDE_EFFORT),
        ("anthropic.claude-opus-4-8", CLAUDE_EFFORT),
        ("anthropic.claude-opus-5", CLAUDE_EFFORT),
        ("anthropic.claude-opus-5-5", CLAUDE_EFFORT),
        ("anthropic.claude-sonnet-4-6", CLAUDE_EFFORT),
        ("anthropic.claude-sonnet-5", CLAUDE_EFFORT),
        ("anthropic.claude-sonnet-5-5", CLAUDE_EFFORT),
        ("deepseek.v3-v1:0", NO_REQUEST_FIELD),
        ("mistral.devstral-2-123b", NO_REQUEST_FIELD),
        ("mistral.ministral-3-14b-instruct", NO_REQUEST_FIELD),
        ("mistral.ministral-3-3b-instruct", NO_REQUEST_FIELD),
        ("mistral.ministral-3-8b-instruct", NO_REQUEST_FIELD),
        ("mistral.mistral-large-3-675b-instruct", NO_REQUEST_FIELD),
        ("nvidia.nemotron-nano-12b-v2", NO_REQUEST_FIELD),
        ("nvidia.nemotron-nano-9b-v2", NO_REQUEST_FIELD),
        ("nvidia.nemotron-super-3-120b", NO_REQUEST_FIELD),
        ("openai.gpt-5.4", REASONING_EFFORT_WITH_NONE),
        ("openai.gpt-5.5", REASONING_EFFORT_WITH_NONE),
        ("openai.gpt-5.6-luna", REASONING_EFFORT_WITH_NONE),
        ("openai.gpt-5.6-sol", REASONING_EFFORT_WITH_NONE),
        ("openai.gpt-5.6-terra", REASONING_EFFORT_WITH_NONE),
        ("openai.gpt-6-astra", REASONING_EFFORT),
        ("openai.gpt-6-luna", REASONING_EFFORT_WITH_NONE),
        ("openai.gpt-6-sol", REASONING_EFFORT_WITH_NONE),
        ("openai.gpt-6.1-sol", REASONING_EFFORT),
        ("qwen.qwen3-235b-a22b-2507-v1:0", UNSPECIFIED_REQUEST_FIELDS),
        ("qwen.qwen3-32b-v1:0", UNSPECIFIED_REQUEST_FIELDS),
        ("qwen.qwen3-coder-30b-a3b-v1:0", UNSPECIFIED_REQUEST_FIELDS),
        ("qwen.qwen3-coder-480b-a35b-v1:0", UNSPECIFIED_REQUEST_FIELDS),
        ("qwen.qwen3-next-80b-a3b", UNSPECIFIED_REQUEST_FIELDS),
        ("qwen.qwen3-vl-235b-a22b", UNSPECIFIED_REQUEST_FIELDS),
        ("writer.palmyra-vision-7b", NO_REQUEST_FIELD),
    ];
    PUBLISHED_REQUEST_FIELD_SCHEMAS
        .iter()
        .find(|(model_id, _)| *model_id == model.model_id)
        .map(|(_, schema)| (*schema).to_string())
        .or_else(|| {
            expected_line_value(PUBLISHED_REQUEST_FIELD_SCHEMAS, model).map(ToString::to_string)
        })
        .or_else(|| expected_line_request_fields_schema(model))
}

/// The field set the LINE the row is served under publishes for every model of it, bounded by
/// that model's own generation ceiling where the line's set is bounded by one, or `None` for a
/// line that publishes its fields per model alone — stated HERE beside the per-model table
/// above.
///
/// Of the lines this catalogue carries it is the Anthropic Claude line and the Kimi line that
/// publish one set for the whole line: the Claude line states the sampling cut-off its API
/// accepts and the reasoning budget a request may spend, which stops one token under the
/// ceiling because the reasoning and the answer it leads to are generated under that one
/// ceiling; the Kimi line states the reasoning a request may turn ON, with no budget beside it.
pub fn expected_line_request_fields_schema(
    model: &bedrock::state::FoundationModel,
) -> Option<String> {
    /// The reasoning a line lets a request turn on without spending a budget of it.
    const REASONING_TOGGLE: &str =
        r#"{"reasoningConfig":{"enabled":{"type":"boolean","default":false}}}"#;
    if model.provider_name == "Moonshot AI" {
        return Some(REASONING_TOGGLE.to_string());
    }
    if model.provider_name != "Anthropic" {
        return None;
    }
    let ceiling = expected_max_output_tokens(model)?;
    Some(format!(
        concat!(
            r#"{{"top_k":{{"type":"number","default":250,"minimum":0,"maximum":500}},"#,
            r#""reasoningConfig":{{"enabled":{{"type":"boolean","default":false}},"#,
            r#""budgetTokens":{{"type":"integer","default":2048,"minimum":1024,"#,
            r#""maximum":{}}}}}}}"#,
        ),
        ceiling - 1
    ))
}

/// The image formats a turn may carry to a model that takes IMAGE (`ImageFormat` of the
/// Amazon Bedrock Runtime model), in the published order: the format a client that takes
/// the first supported one as its default would pick comes first.
const IMAGE_FORMATS: &[&str] = &["jpeg", "png", "gif", "webp"];

/// The clip formats a turn may carry to a model that takes VIDEO (`VideoFormat` of the
/// Amazon Bedrock Runtime model), in the order Amazon Bedrock publishes them for a user turn.
const VIDEO_FORMATS: &[&str] = &[
    "mkv", "mov", "mp4", "webm", "flv", "mpeg", "mpg", "wmv", "three_gp",
];

/// The same four formats in the order the provider lines that publish PNG first do.
const IMAGE_FORMATS_PNG_FIRST: &[&str] = &["png", "jpeg", "gif", "webp"];

/// The order the row's provider line publishes its user image formats in — stated HERE
/// rather than read off the service, for the same reason as the reasoning set below.
///
/// The format SET is what the Converse API accepts for an image block, but the ORDER is
/// published with the provider's own integration, and a client that takes the first
/// supported format as its default reads a different default from a different order; of the
/// provider lines this catalogue carries it is the NVIDIA Nemotron, Google Gemma and Qwen
/// lines that publish PNG first.
pub fn expected_user_image_formats(
    model: &bedrock::state::FoundationModel,
) -> &'static [&'static str] {
    /// The providers whose lines publish their image formats PNG first.
    const PNG_FIRST_PROVIDERS: &[&str] = &["Google", "NVIDIA", "Qwen"];
    if PNG_FIRST_PROVIDERS.contains(&model.provider_name) {
        IMAGE_FORMATS_PNG_FIRST
    } else {
        IMAGE_FORMATS
    }
}

/// The catalogue's other entries of the LINE the row is published under — the models offered
/// under the same `providerName` and `modelFamily` that launched no later than it does — most
/// recently published first.
///
/// Stated HERE beside the published tables above because a capability Amazon Bedrock publishes
/// with a LINE is published for the entries of that line from the entry that gained it onwards:
/// a per-model table that names an earlier entry of a line states the capability for the
/// entries published after it as well, and for no entry published before it.
pub fn expected_line_entries(
    model: &bedrock::state::FoundationModel,
) -> Vec<&'static bedrock::state::FoundationModel> {
    let mut entries: Vec<&'static bedrock::state::FoundationModel> =
        bedrock::state::FOUNDATION_MODELS
            .iter()
            .filter(|entry| {
                entry.model_id != model.model_id
                    && entry.provider_name == model.provider_name
                    && entry.model_family == model.model_family
                    && entry.start_of_life_time <= model.start_of_life_time
            })
            .collect();
    entries.sort_by(|left, right| right.start_of_life_time.cmp(left.start_of_life_time));
    entries
}

/// What `rows` states for the entry of the row's line it names most recently, or `None` for a
/// line the table names nowhere ([`expected_line_entries`]).
pub fn expected_line_value<T: Copy>(
    rows: &[(&str, T)],
    model: &bedrock::state::FoundationModel,
) -> Option<T> {
    expected_line_entries(model).into_iter().find_map(|entry| {
        rows.iter()
            .find(|(model_id, _)| *model_id == entry.model_id)
            .map(|(_, value)| *value)
    })
}

/// Whether `ids` names any entry of the row's line ([`expected_line_entries`]).
pub fn expected_line_publishes(ids: &[&str], model: &bedrock::state::FoundationModel) -> bool {
    expected_line_entries(model)
        .into_iter()
        .any(|entry| ids.contains(&entry.model_id))
}

/// Whether Amazon Bedrock serves the row on its OpenAI-compatible CHAT COMPLETIONS
/// endpoint, read off the PUBLISHED table of the models that endpoint serves.
///
/// Read off the published data rather than restated here because it is a per-model list
/// rather than a rule: what the suites assert is that the projection reports what the
/// catalogue PUBLISHES for the model, so the published table is the statement, and the
/// per-model values of the few rows the reports name are pinned case by case by
/// `foundation_model_capability_member_shapes.rs`. What must not be read off the service is
/// the projection itself, and this is not it — an endpoint derived from the model's provider,
/// as it once was, disagrees with this table.
///
/// A row the table does not name reads its LINE ([`expected_line_publishes`]): the endpoint is
/// published for a line, so it serves the entries of that line published after the one the
/// table names.
pub fn expected_open_ai_chat_completions(model: &bedrock::state::FoundationModel) -> bool {
    bedrock::state::OPENAI_CHAT_COMPLETIONS_MODELS.contains(&model.model_id)
        || expected_line_publishes(bedrock::state::OPENAI_CHAT_COMPLETIONS_MODELS, model)
}

/// Whether Amazon Bedrock serves the row on its OpenAI-compatible RESPONSES endpoint, read
/// off that endpoint's own published table for the reason
/// [`expected_open_ai_chat_completions`] is: the two endpoints are two surfaces, each
/// published for the models it serves.
pub fn expected_open_ai_responses(model: &bedrock::state::FoundationModel) -> bool {
    bedrock::state::OPENAI_RESPONSES_MODELS.contains(&model.model_id)
        || expected_line_publishes(bedrock::state::OPENAI_RESPONSES_MODELS, model)
}

/// Where the reasoning of the row arrives when its line publishes extended reasoning —
/// `Some(true)` for a line that writes its reasoning into the answer TEXT, `Some(false)` for
/// one that answers it in a block of its own — and `None` for a model whose line publishes
/// none. Stated HERE rather than read off the service: the suites assert that the summary
/// reports what the catalogue publishes, so the published set has to be stated independently
/// of the one the handler reads, or a wrong row in it is never caught.
///
/// The reasoning lines of each provider the catalogue carries, in `modelId` order: a
/// provider publishes reasoning for the lines it serves as reasoning models and for no
/// other, so two models of one provider differ here.
pub fn expected_reasoning_embedded(model: &bedrock::state::FoundationModel) -> Option<bool> {
    const PUBLISHED_REASONING_MODELS: &[(&str, bool)] = &[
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
    PUBLISHED_REASONING_MODELS
        .iter()
        .find(|(model_id, _)| *model_id == model.model_id)
        .map(|(_, embedded)| *embedded)
        .or_else(|| {
            // A Converse capability is published for the entries of the line the Converse API
            // REACHES: a model that answers by SPEAKING takes part in no written conversation,
            // so no Converse record and no member of one is published for it, whatever its
            // line states.
            if model.output_modalities.contains(&"SPEECH") {
                return None;
            }
            expected_line_value(PUBLISHED_REASONING_MODELS, model)
        })
}

/// Whether the catalogue publishes extended reasoning for the row at all
/// ([`expected_reasoning_embedded`] carries where it then arrives).
pub fn expected_reasoning_supported(model: &bedrock::state::FoundationModel) -> bool {
    expected_reasoning_embedded(model).is_some()
}

/// The ceiling on generated tokens the catalogue publishes for the row, if it publishes one
/// — stated HERE for the same reason as the reasoning set above.
///
/// The figures each provider publishes for the model ("Inference parameters for foundation
/// models" in the Amazon Bedrock User Guide), which are the figures this emulator's
/// inference plane caps a generated answer at for the same model; a model whose provider
/// publishes no ceiling is in no row, and no ceiling is reported for it.
pub fn expected_max_output_tokens(model: &bedrock::state::FoundationModel) -> Option<i32> {
    const PUBLISHED_MAX_OUTPUT_TOKENS: &[(&str, i32)] = &[
        ("amazon.nova-lite-v1:0", 5120),
        ("amazon.nova-micro-v1:0", 5120),
        ("amazon.nova-pro-v1:0", 5120),
        ("amazon.titan-text-lite-v1", 4096),
        ("amazon.titan-text-premier-v1:0", 3072),
        ("anthropic.claude-3-5-sonnet-20240620-v1:0", 8192),
        ("anthropic.claude-3-5-sonnet-20241022-v2:0", 8192),
        ("anthropic.claude-3-haiku-20240307-v1:0", 4096),
        ("anthropic.claude-3-sonnet-20240229-v1:0", 4096),
        ("anthropic.claude-fable-5", 128_000),
        ("anthropic.claude-fable-5-1", 128_000),
        ("anthropic.claude-fable-5-2", 128_000),
        ("anthropic.claude-haiku-5-5", 128_000),
        ("anthropic.claude-opus-4-1-20250805-v1:0", 32_000),
        ("anthropic.claude-opus-4-6-v1", 128_000),
        ("anthropic.claude-opus-4-7", 128_000),
        ("anthropic.claude-opus-4-8", 128_000),
        ("anthropic.claude-opus-5", 128_000),
        ("anthropic.claude-opus-5-5", 128_000),
        ("anthropic.claude-sonnet-4-6", 128_000),
        ("anthropic.claude-sonnet-5", 128_000),
        ("anthropic.claude-sonnet-5-5", 128_000),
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
    /// The ceiling each provider publishes for the LINE this catalogue carries its other
    /// models under: a model the per-model table does not name reads its line's figure.
    const PUBLISHED_LINE_MAX_OUTPUT_TOKENS: &[(&str, i32)] = &[
        ("Anthropic", 64_000),
        ("Moonshot AI", 262_144),
        ("NVIDIA", 131_072),
        ("OpenAI", 131_072),
    ];
    PUBLISHED_MAX_OUTPUT_TOKENS
        .iter()
        .find(|(model_id, _)| *model_id == model.model_id)
        .map(|(_, ceiling)| *ceiling)
        .or_else(|| {
            PUBLISHED_LINE_MAX_OUTPUT_TOKENS
                .iter()
                .find(|(provider, _)| *provider == model.provider_name)
                .map(|(_, ceiling)| *ceiling)
        })
}

/// The size of the answer the row generates when a Converse request asks for none
/// (`maxTokensDefault`), or `None` for an entry and a line that publish no such figure —
/// stated HERE for the same reason as the ceiling above.
///
/// Published with the model's own entry where that entry departs from its line and per LINE
/// otherwise: the Claude generation published with an effort control answers at a small default
/// under a far larger ceiling, while the rest of the Claude line publishes the default AT the
/// model's own ceiling — a request that names no size is answered up to as much as the model
/// may be asked for.
pub fn expected_max_tokens_default(model: &bedrock::state::FoundationModel) -> Option<i32> {
    /// The default answer size each model's own published entry states, by `modelId`.
    const PUBLISHED_MAX_TOKENS_DEFAULT: &[(&str, i32)] = &[
        ("anthropic.claude-fable-5", 4096),
        ("anthropic.claude-fable-5-1", 4096),
        ("anthropic.claude-fable-5-2", 4096),
        ("anthropic.claude-haiku-5-5", 4096),
        ("anthropic.claude-opus-4-6-v1", 4096),
        ("anthropic.claude-opus-4-7", 4096),
        ("anthropic.claude-opus-4-8", 4096),
        ("anthropic.claude-opus-5", 4096),
        ("anthropic.claude-opus-5-5", 4096),
        ("anthropic.claude-sonnet-4-6", 4096),
        ("anthropic.claude-sonnet-5", 4096),
        ("anthropic.claude-sonnet-5-5", 4096),
    ];
    /// The provider lines whose published default answer size is the model's own ceiling.
    const DEFAULT_AT_CEILING_LINES: &[&str] = &["Anthropic"];
    if let Some((_, published)) = PUBLISHED_MAX_TOKENS_DEFAULT
        .iter()
        .find(|(model_id, _)| *model_id == model.model_id)
    {
        return Some(*published);
    }
    if !DEFAULT_AT_CEILING_LINES.contains(&model.provider_name) {
        return None;
    }
    expected_max_output_tokens(model)
}

/// Whether a prompt may be optimized for the row, read off the PUBLISHED table of the models
/// that feature is offered for, for the reason [`expected_open_ai_chat_completions`] is read
/// off its endpoint's table: it is a per-model list rather than a rule.
pub fn expected_prompt_optimization_supported(model: &bedrock::state::FoundationModel) -> bool {
    bedrock::state::PROMPT_OPTIMIZATION_MODELS.contains(&model.model_id)
}

/// Whether a guardrail may be applied to the row.
///
/// A guardrail decides about CONTENT — the written text a turn carries and the written text
/// the model answers — so it applies to a model whose turn is that text; beside those, Amazon
/// Bedrock publishes guardrail support for the IMAGE models its own table lists, which is a
/// per-model list read off the published data rather than a rule.
pub fn expected_guardrails_supported(model: &bedrock::state::FoundationModel) -> bool {
    let speaks = model.output_modalities.contains(&"SPEECH");
    (model.output_modalities.contains(&"TEXT") && !speaks)
        || bedrock::state::GUARDRAIL_IMAGE_MODELS.contains(&model.model_id)
}

/// Whether batch inference is published for the row in the region it is offered in: the
/// in-region scope's own supported-models list, which is the ONE statement of that fact —
/// both `featuresSupported.batchInference.inRegion` and
/// `batchSupported.baseModelSupported` report it, so they answer alike.
///
/// Read off the published list for the reason [`expected_open_ai_chat_completions`] is: it is
/// a per-model list rather than a rule, and what the suites assert is that the projection
/// reports what the catalogue publishes.
pub fn expected_batch_inference_in_region(model: &bedrock::state::FoundationModel) -> bool {
    bedrock::state::BATCH_INFERENCE_FEATURE_IN_REGION.contains(&model.model_id)
}

/// The same for the CROSS-REGION scope, which that feature publishes a table of its own for.
pub fn expected_batch_inference_cross_region(model: &bedrock::state::FoundationModel) -> bool {
    bedrock::state::BATCH_INFERENCE_FEATURE_CROSS_REGION.contains(&model.model_id)
}

/// Whether a token count is served for the row, read off the PUBLISHED table of the models
/// a count is answered for: a count is the MODEL's own tokenizer's, so Amazon Bedrock
/// publishes that operation's own supported-models list model by model rather than for a
/// whole provider — two models of one provider differ here.
pub fn expected_count_tokens_supported(model: &bedrock::state::FoundationModel) -> bool {
    /// The models a token count is answered for, by `modelId`, in `modelId` order.
    const COUNT_TOKENS_MODELS: &[&str] = &[
        "anthropic.claude-haiku-4-5-20251001-v1:0",
        "anthropic.claude-opus-4-1-20250805-v1:0",
        "anthropic.claude-opus-4-5-20251101-v1:0",
        "anthropic.claude-opus-4-6-v1",
        "anthropic.claude-sonnet-4-5-20250929-v1:0",
        "anthropic.claude-sonnet-4-6",
    ];
    COUNT_TOKENS_MODELS.contains(&model.model_id)
}

/// The bare error code out of an `__type` / `x-amzn-errortype` value, which may carry a
/// namespace or a URL beside it.
pub fn error_code(raw: &str) -> &str {
    let without_url = raw.split(':').next().unwrap_or(raw);
    without_url.rsplit('#').next().unwrap_or(without_url)
}

/// Store the build workflow an admitted `StartAutomatedReasoningPolicyBuildWorkflow` would
/// have written `created_ago` ago, and hand back its `buildWorkflowId`.
///
/// The record is built out of the state helpers the start itself uses
/// ([`bedrock::state::mint_build_workflow_id`] and the status constants), so a seeded
/// workflow is the workflow a start would have left — and seeding is what lets a row fix the
/// instant a workflow was started, and so the order a listing must walk, or the status a
/// request must find it in, without sleeping for either. `tweak` is where a row differs from
/// that baseline.
///
/// Here rather than in one suite because two of them seed this record, and ONE rendering of
/// it is what keeps them from drifting apart when
/// [`bedrock::state::AutomatedReasoningPolicyBuildWorkflowRecord`] gains a field.
pub fn seed_build_workflow(
    emu: &Emulator,
    policy_arn: &str,
    workflow_type: &str,
    created_ago: Duration,
    tweak: impl FnOnce(&mut bedrock::state::AutomatedReasoningPolicyBuildWorkflowRecord),
) -> String {
    let state = bedrock::state::service_state(&*emu.engine)
        .expect("the shared engine carries this service's store");
    let now = SystemTime::now();
    let created_at = now - created_ago;
    let mut store = state.lock();
    let id = store.mint_build_workflow_id(now);
    let mut record = bedrock::state::AutomatedReasoningPolicyBuildWorkflowRecord {
        policy_arn: policy_arn.to_string(),
        id: id.clone(),
        workflow_type: workflow_type.to_string(),
        status: bedrock::state::BUILD_WORKFLOW_STATUS_SCHEDULED,
        preprocessing_due_at: None,
        building_due_at: None,
        testing_due_at: None,
        completed_due_at: None,
        cancelled_due_at: None,
        documents: Vec::new(),
        definition: None,
        annotations: Vec::new(),
        annotations_updated_at: created_at,
        scenarios: Vec::new(),
        build_log: Vec::new(),
        created_at,
        updated_at: created_at,
    };
    // The whole progression the start arms, on the timeline of the instant this workflow is
    // seeded as having been started at — so a workflow seeded long enough ago is as terminal
    // as one a start left that long ago, and one seeded moments ago is as scheduled.
    arm_build_workflow(&mut record, created_at);
    tweak(&mut record);
    store
        .automated_reasoning_policy_build_workflows
        .insert((policy_arn.to_string(), id.clone()), record);
    id
}

/// Arm every status transition the clock owes `record`, as though its build had been started
/// at `start_time` — the very clock
/// `StartAutomatedReasoningPolicyBuildWorkflow` arms
/// ([`bedrock::state::AutomatedReasoningPolicyBuildWorkflowClock`]), so a seeded workflow
/// progresses exactly as a started one does.
pub fn arm_build_workflow(
    record: &mut bedrock::state::AutomatedReasoningPolicyBuildWorkflowRecord,
    start_time: SystemTime,
) {
    let clock = bedrock::state::AutomatedReasoningPolicyBuildWorkflowClock::armed_at(start_time);
    record.preprocessing_due_at = Some(clock.preprocessing_at);
    record.building_due_at = Some(clock.building_at);
    record.testing_due_at = Some(clock.testing_at);
    record.completed_due_at = Some(clock.completed_at);
}

/// Age the stored build workflow `(policy_arn, build_workflow_id)` names by `by`, as though
/// it had been started that much earlier: its own timeline is untouched and only how much of
/// it has elapsed changes, so a rule about a span of wall-clock time needs no sleep.
///
/// Here rather than in one suite because four of them carry a workflow past a stage of its
/// build, and ONE shift of its instants is what keeps them from drifting apart when
/// [`bedrock::state::AutomatedReasoningPolicyBuildWorkflowRecord`] gains another due instant.
pub fn age_build_workflow(emu: &Emulator, policy_arn: &str, build_workflow_id: &str, by: Duration) {
    let state = bedrock::state::service_state(&*emu.engine)
        .expect("the shared engine carries this service's store");
    let mut store = state.lock();
    let record = store
        .automated_reasoning_policy_build_workflows
        .get_mut(&(policy_arn.to_string(), build_workflow_id.to_string()))
        .unwrap_or_else(|| {
            panic!("the store must hold the build workflow {build_workflow_id} of {policy_arn}")
        });
    record.created_at -= by;
    record.updated_at -= by;
    for due in [
        &mut record.preprocessing_due_at,
        &mut record.building_due_at,
        &mut record.testing_due_at,
        &mut record.completed_due_at,
        &mut record.cancelled_due_at,
    ] {
        if let Some(instant) = due.as_mut() {
            *instant -= by;
        }
    }
}

/// Age the stored model customization job `arn` names by `by`, as though it had been
/// submitted that much earlier: its own timeline is untouched and only how much of it has
/// elapsed changes, so a rule about a span of wall-clock time needs no sleep — neither the
/// job's own completion nor the custom model that completion brings into being.
///
/// Here rather than in one suite because two of them age this record (the job suite, for the
/// job's own status, and the custom-model deletion suite, for the model a completed job
/// produced), and ONE shift of a job's instants is what keeps them from drifting apart when
/// [`bedrock::state::ModelCustomizationJobRecord`] gains another due instant.
pub fn age_model_customization_job(emu: &Emulator, arn: &str, by: Duration) {
    let state = bedrock::state::service_state(&*emu.engine)
        .expect("the shared engine carries this service's store");
    let mut store = state.lock();
    let job = store
        .model_customization_jobs
        .get_mut(arn)
        .unwrap_or_else(|| panic!("the store must hold the job {arn}"));
    job.created_at -= by;
    job.last_modified_at -= by;
    if let Some(instant) = job.completed_due_at.as_mut() {
        *instant -= by;
    }
}

/// Age the stored evaluation job `arn` names by `by`, as though it had been submitted that
/// much earlier: its own timeline is untouched and only how much of it has elapsed changes,
/// so a rule about a span of wall-clock time needs no sleep.
///
/// Beside [`age_model_customization_job`] for the reason that one is here: ONE shift of a
/// job's instants is what keeps the suites that age this record from drifting apart when
/// [`bedrock::state::EvaluationJobRecord`] gains another due instant.
pub fn age_evaluation_job(emu: &Emulator, arn: &str, by: Duration) {
    let state = bedrock::state::service_state(&*emu.engine)
        .expect("the shared engine carries this service's store");
    let mut store = state.lock();
    let job = store
        .evaluation_jobs
        .get_mut(arn)
        .unwrap_or_else(|| panic!("the store must hold the evaluation job {arn}"));
    job.created_at -= by;
    job.last_modified_at -= by;
    for due in [&mut job.completed_due_at, &mut job.deleted_due_at] {
        if let Some(instant) = due.as_mut() {
            *instant -= by;
        }
    }
}

/// Age the stored advanced prompt optimization job `arn` names by `by`, as though it had been
/// submitted that much earlier: its own timeline is untouched and only how much of it has
/// elapsed changes, so a rule about a span of wall-clock time needs no sleep.
///
/// Beside [`age_evaluation_job`] for the reason that one is here: ONE shift of a job's
/// instants is what keeps the suites that age this record from drifting apart when
/// [`bedrock::state::AdvancedPromptOptimizationJobRecord`] gains another due instant.
pub fn age_advanced_prompt_optimization_job(emu: &Emulator, arn: &str, by: Duration) {
    let state = bedrock::state::service_state(&*emu.engine)
        .expect("the shared engine carries this service's store");
    let mut store = state.lock();
    let job = store
        .advanced_prompt_optimization_jobs
        .get_mut(arn)
        .unwrap_or_else(|| {
            panic!("the store must hold the advanced prompt optimization job {arn}")
        });
    job.created_at -= by;
    job.last_modified_at -= by;
    if let Some(instant) = job.deleted_due_at.as_mut() {
        *instant -= by;
    }
}

/// The emulator under test: one shared engine, one registered service, dispatched
/// in-process.
pub struct Emulator {
    router: smithy_server_runtime::MultiServiceRouter,
    /// The very engine the registered service holds, so a suite whose rule is about a span
    /// of WALL-CLOCK time can read the store the handlers write and age a record it holds
    /// instead of sleeping for that span. Requests still travel through
    /// [`Self::call_in_region`]; this is never a second store.
    pub engine: Arc<engine::InMemoryEngine>,
}

/// One document a client FETCHED at an address a response ANNOUNCED: the status it was
/// answered with, the media type it is served as, and its bytes.
pub struct Fetched {
    pub status: u16,
    pub content_type: String,
    pub body: Vec<u8>,
}

impl Fetched {
    /// The document as text, for one served as a page.
    #[must_use]
    pub fn as_text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

pub fn emulator() -> Emulator {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = smithy_server_runtime::MultiServiceRouter::new();
    router.register_service(bedrock::EmulatedService::new(Arc::clone(&engine)));
    Emulator { router, engine }
}

/// The same emulator with the Bedrock Runtime DATA plane mounted beside this control plane
/// on the one shared engine, exactly as `core/router` assembles them.
///
/// The form a suite drives when its rule spans the two planes — an account-enforced
/// guardrail this control plane installs and that data plane applies — so the request that
/// installs a configuration and the invocation that is evaluated against it travel through
/// ONE emulator. The two services are told apart by the path space their own models
/// publish, so [`Emulator::call`] reaches either.
pub fn emulator_with_inference() -> Emulator {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = smithy_server_runtime::MultiServiceRouter::new();
    router.register_service(bedrock::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        ::service_com_amazonaws_bedrockruntime_amazonbedrockfrontendservice::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    Emulator { router, engine }
}

/// The same emulator with CloudWatch Logs and IAM mounted beside this control plane on the
/// one shared engine, exactly as `core/router` assembles them.
///
/// The form a suite drives when its rule spans this service and the services that OWN the
/// resources a request names — the log group a model invocation logging destination writes
/// into, the role it writes under — so the question this control plane puts over its
/// in-process callback reaches those very stores. Requests to the other two go through
/// [`Emulator::call_awsjson`] (CloudWatch Logs) and [`Emulator::engine`] (the IAM records a
/// suite seeds).
pub fn emulator_with_logs_and_iam() -> Emulator {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = smithy_server_runtime::MultiServiceRouter::new();
    router.register_service(bedrock::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        ::service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        ::service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    Emulator { router, engine }
}

/// The same emulator with the Bedrock Runtime DATA plane, CloudWatch Logs and IAM mounted
/// beside this control plane on the one shared engine, exactly as `core/router` assembles
/// them.
///
/// The form a suite drives when its rule spans the WHOLE path of a model invocation logging
/// configuration whose destination is a log group: the put resolves the group and the role
/// against the services that own them, the inference that follows is served by the data
/// plane, and the record it delivers is read back out of CloudWatch Logs' own store — so one
/// emulator carries the configuration, the invocation and the log event it produced.
pub fn emulator_with_inference_logs_and_iam() -> Emulator {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = smithy_server_runtime::MultiServiceRouter::new();
    router.register_service(bedrock::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        ::service_com_amazonaws_bedrockruntime_amazonbedrockfrontendservice::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        ::service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        ::service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    Emulator { router, engine }
}

/// The same emulator with AWS KMS mounted beside this control plane on the one shared
/// engine, exactly as `core/router` assembles them.
///
/// The form a suite drives when its rule is about the KMS key a request names: the key and
/// the alias that names it are resources of THAT service, minted through its own API, so
/// what this control plane resolves a `kmsKeyId` against is a key AWS KMS really holds.
/// Requests to it go through [`Emulator::call_awsjson`].
pub fn emulator_with_kms() -> Emulator {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = smithy_server_runtime::MultiServiceRouter::new();
    router.register_service(bedrock::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        ::service_com_amazonaws_kms_trentservice::EmulatedService::new(Arc::clone(&engine)),
    );
    Emulator { router, engine }
}

/// The same emulator with AWS KMS, AWS IAM and AWS STS mounted beside this control plane on
/// the one shared engine, exactly as `core/router` assembles them.
///
/// The form a suite drives when its rule is about WHO may use the KMS key a request names: the
/// key and its key policy are resources of KMS, the role and its identity-based policies are
/// IAM's, and the session a request is signed with is STS's — so the authorization decision
/// this control plane has KMS take on a caller's behalf rests on documents those services
/// really hold. Requests to AWS KMS go through [`Emulator::call_awsjson`], and a request this
/// control plane is to decide for a principal other than the account's own published credential
/// through [`Emulator::call_as`].
pub fn emulator_with_kms_and_iam() -> Emulator {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = smithy_server_runtime::MultiServiceRouter::new();
    router.register_service(bedrock::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        ::service_com_amazonaws_kms_trentservice::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        ::service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    Emulator { router, engine }
}

/// The same emulator with Amazon S3 and AWS KMS mounted beside this control plane on the one
/// shared engine, exactly as `core/router` assembles them.
///
/// The form a suite drives when its rule is about the DESTINATION resources a request names —
/// the Amazon S3 bucket retained data is delivered into and the AWS KMS key it is encrypted
/// under — so what this control plane resolves them against are resources those services
/// really hold. Requests to Amazon S3 go through [`Emulator::call_s3`] and to AWS KMS through
/// [`Emulator::call_awsjson`].
pub fn emulator_with_objects_and_keys() -> Emulator {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = smithy_server_runtime::MultiServiceRouter::new();
    router.register_service(bedrock::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(::service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        ::service_com_amazonaws_kms_trentservice::EmulatedService::new(Arc::clone(&engine)),
    );
    Emulator { router, engine }
}

impl Emulator {
    /// One request signed for [`REGION`], the region these suites address.
    pub async fn call(&self, method: &str, path: &str, body: Option<Value>) -> Reply {
        self.call_in_region(REGION, method, path, body).await
    }

    /// One request signed for `region`.
    ///
    /// The region a request addresses travels in its SigV4 credential scope, and a
    /// service reads it from there (`crate::state::request_region`), so a suite whose
    /// rule is about that region — an ARN compared against it, an ARN minted with it —
    /// drives this form and the rest keep [`call`](Self::call).
    pub async fn call_in_region(
        &self,
        region: &str,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> Reply {
        self.call_with_headers(region, method, path, body, &[])
            .await
    }

    /// One request signed for `region`, carrying `headers` beside the ones every request
    /// here carries.
    ///
    /// The form a suite drives for an input member bound to a HEADER rather than to the
    /// body — an `@idempotencyToken` the model binds to `x-amz-client-token`, say — so
    /// such a member travels where the wire puts it.
    pub async fn call_with_headers(
        &self,
        region: &str,
        method: &str,
        path: &str,
        body: Option<Value>,
        headers: &[(&str, &str)],
    ) -> Reply {
        let payload = body.map_or_else(Vec::new, |value| {
            serde_json::to_vec(&value).expect("a serializable request body")
        });
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://bedrock.{region}.amazonaws.com{path}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/bedrock/\
                     aws4_request, SignedHeaders=host, Signature=00"
                ),
            )
            .header("content-type", "application/json");
        let request = headers
            .iter()
            .fold(request, |request, (name, value)| {
                request.header(*name, *value)
            })
            .body(bytes::Bytes::from(payload))
            .expect("a well-formed request");

        let response = self.router.dispatch(request).await;
        reply_of(response)
    }

    /// Fetch `url` the way a client holding an ANNOUNCED address does: no credential, no
    /// target header, just the address this emulator published — which is how a browser,
    /// probe or test opens a document a response handed it the address of.
    ///
    /// Here rather than in one suite because the router is this harness's own, and a document
    /// this emulator serves at its front door is fetched the same way wherever it is asserted.
    pub async fn fetch(&self, method: &str, url: &str) -> Fetched {
        let without_scheme = url.split_once("://").map_or(url, |(_scheme, rest)| rest);
        let (host, path) = match without_scheme.find('/') {
            Some(at) => (&without_scheme[..at], &without_scheme[at..]),
            None => (without_scheme, "/"),
        };
        let request = http::Request::builder()
            .method(method)
            .uri(path)
            .header("host", host)
            .body(bytes::Bytes::new())
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        Fetched {
            status: response.status().as_u16(),
            content_type: response
                .headers()
                .get("content-type")
                .and_then(|value| value.to_str().ok())
                .unwrap_or_default()
                .to_string(),
            body: response.body().to_vec(),
        }
    }

    /// One control-plane call signed with `access_key_id`, which is what names the principal
    /// the request speaks for.
    ///
    /// The form a suite drives when its rule turns on WHO is calling: every other call of this
    /// harness is signed with the account's own published credential, which holds no
    /// identity-based policies, while a rule about a caller's permissions needs a session whose
    /// policies the stores hold.
    pub async fn call_as(
        &self,
        access_key_id: &str,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> Reply {
        let payload = body.map_or_else(Vec::new, |value| {
            serde_json::to_vec(&value).expect("a serializable request body")
        });
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://bedrock.{REGION}.amazonaws.com{path}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{REGION}/bedrock/\
                     aws4_request, SignedHeaders=host, Signature=00"
                ),
            )
            .header("content-type", "application/json")
            .body(bytes::Bytes::from(payload))
            .expect("a well-formed request");
        reply_of(self.router.dispatch(request).await)
    }

    /// One awsJson1.1 call to ANOTHER emulated service mounted beside this one — `POST /`
    /// with `target` in `x-amz-target`, which is how an RPC-protocol service addresses its
    /// operation.
    ///
    /// The form a suite drives to stage a resource in the service that OWNS it, so what this
    /// control plane then resolves over its in-process callback is a resource that service
    /// really holds. `signing_name` travels in the SigV4 credential scope, which is what
    /// routes the request to that service.
    pub async fn call_awsjson(&self, signing_name: &str, target: &str, body: Value) -> Reply {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", target)
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/\
                     aws4_request, SignedHeaders=host, Signature=00"
                ),
            )
            .body(bytes::Bytes::from(
                serde_json::to_vec(&body).expect("a serializable request body"),
            ))
            .expect("a well-formed request");
        reply_of(self.router.dispatch(request).await)
    }

    /// One PATH-STYLE request to the emulator's Amazon S3 front door — `PUT /<bucket>` is a
    /// `CreateBucket` — so the bucket and the key live in the URI and the body is the object's
    /// own bytes rather than a modelled input. The credential scope names `s3`, which is what
    /// routes the request to the object store, and `us-east-1`, the one Region whose
    /// `CreateBucket` needs no `LocationConstraint` of its own — the same scope this crate's
    /// other object-store suites stage their buckets through.
    pub async fn call_s3(&self, method: &str, path: &str, body: &[u8]) -> Reply {
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://s3.{REGION}.amazonaws.com{path}"))
            .header("host", format!("s3.{REGION}.amazonaws.com"))
            .header(
                "authorization",
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/s3/aws4_request, \
                 SignedHeaders=host, Signature=00",
            )
            .body(bytes::Bytes::copy_from_slice(body))
            .expect("a well-formed request");
        reply_of(self.router.dispatch(request).await)
    }
}

/// One emulator answer, read off the HTTP response: the status, the `content-type`, the
/// parsed body and the wire error code, wherever the protocol put it (`x-amzn-errortype`, or
/// the body's `__type`).
///
/// One reading for every call above, so a suite driving this service and a suite driving a
/// service mounted beside it decode an answer the same way.
fn reply_of(response: http::Response<bytes::Bytes>) -> Reply {
    let status = response.status().as_u16();
    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let header_error = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .map(|value| error_code(value).to_string());
    let body: Value = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    let error = header_error.or_else(|| {
        body.get("__type")
            .and_then(Value::as_str)
            .map(|value| error_code(value).to_string())
    });
    Reply {
        status,
        content_type,
        body,
        error,
    }
}

impl Emulator {

    pub async fn create(&self, body: Value) -> Reply {
        self.call("POST", "/guardrails", Some(body)).await
    }

    pub async fn get(&self, identifier: &str, version: Option<&str>) -> Reply {
        let identifier = label(identifier);
        let path = match version {
            Some(version) => format!("/guardrails/{identifier}?guardrailVersion={version}"),
            None => format!("/guardrails/{identifier}"),
        };
        self.call("GET", &path, None).await
    }

    pub async fn list(&self, query: &str) -> Reply {
        let path = if query.is_empty() {
            "/guardrails".to_string()
        } else {
            format!("/guardrails?{query}")
        };
        self.call("GET", &path, None).await
    }

    pub async fn update(&self, identifier: &str, body: Value) -> Reply {
        let identifier = label(identifier);
        self.call("PUT", &format!("/guardrails/{identifier}"), Some(body))
            .await
    }

    pub async fn create_version(&self, identifier: &str, body: Value) -> Reply {
        let identifier = label(identifier);
        self.call("POST", &format!("/guardrails/{identifier}"), Some(body))
            .await
    }

    pub async fn delete(&self, identifier: &str, version: Option<&str>) -> Reply {
        let identifier = label(identifier);
        let path = match version {
            Some(version) => format!("/guardrails/{identifier}?guardrailVersion={version}"),
            None => format!("/guardrails/{identifier}"),
        };
        self.call("DELETE", &path, None).await
    }

    /// Create a guardrail with only the required members and hand back its id.
    pub async fn create_named(&self, name: &str) -> String {
        let reply = self
            .create(json!({
                "name": name,
                "blockedInputMessaging": "blocked in",
                "blockedOutputsMessaging": "blocked out",
            }))
            .await;
        assert_eq!(
            reply.status, 202,
            "case {name}: CreateGuardrail must answer 202, got {} {:?}",
            reply.status, reply.body
        );
        reply.text("guardrailId")
    }
}
