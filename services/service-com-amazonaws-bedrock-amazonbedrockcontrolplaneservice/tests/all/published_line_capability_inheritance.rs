// SPDX-License-Identifier: CC0-1.0

//! A capability a published LINE states is reported for every entry of that line.
//!
//! # The rule under test
//!
//! Amazon Bedrock publishes a model's capabilities with the LINE its provider serves the model
//! under, so the entries of one line do not differ about whether a capability is published at
//! all: a later entry of a line that halts at a default set of stop sequences halts at one, a
//! later entry of a line that reasons reasons, and a later entry of a line the
//! OpenAI-compatible endpoints serve is served on them. A model reports a capability member as
//! unpublished only where its OWN entry states none AND its line states none either — never
//! because the catalog's per-model table names an earlier entry of the line and not this one.
//!
//! The capability members are RECORDED behaviour: the on-disk model declares none of them
//! (`smithy_query(query="shape", shape="com.amazonaws.bedrock#FoundationModelSummary")` lists
//! modelArn/modelId/modelName/providerName/inputModalities/outputModalities/
//! responseStreamingSupported/customizationsSupported/inferenceTypesSupported/modelLifecycle),
//! and the recorded `ListFoundationModels` body is where each member's presence comes from.
//!
//! # What the tables below generalise over
//!
//! The first table spans entries of five published lines of four providers — a line whose
//! earlier entries publish a reasoning integration, one whose earlier entries are served on
//! both OpenAI-compatible endpoints, and one whose provider is on neither endpoint — and the
//! second spans models whose line publishes none of it, so the reading does not spread to a
//! line that states nothing. The third test holds the rule over EVERY entry of the published
//! catalogue, and the fourth reads one model back through `GetFoundationModel`, so the listing
//! and the read cannot disagree.
//!
//! `unpublished_converse_members_are_absent.rs` pins which members a model's OWN entry states;
//! this suite is about the entries of one line agreeing with each other.

use serde_json::Value;
use service_com_amazonaws_bedrock_amazonbedrockcontrolplaneservice as bedrock;

use bedrock::state::{FoundationModel, FOUNDATION_MODELS};

use crate::support::{emulator, label, Emulator, Reply, REGION};

/// The path `ListFoundationModels` is bound to, and the prefix `GetFoundationModel` reads one
/// model under (`smithy_query(query="operation",operation="ListFoundationModels")`).
const PATH: &str = "/foundation-models";

/// The graded reasoning efforts the GPT-6 line's named entries accept, as the line publishes
/// them: the effort an answer is produced under, without the option to ask for none.
const REASONING_EFFORT_FIELDS: &str = concat!(
    r#"{"reasoning_config":{"type":"enum","default":"medium","#,
    r#""enum":["low","medium","high","xhigh","max"]}}"#
);

/// The reasoning the Kimi line lets a request turn ON, which that line publishes for every
/// model it serves: one boolean property, off until a request asks for it.
const REASONING_TOGGLE_FIELDS: &str =
    r#"{"reasoningConfig":{"enabled":{"type":"boolean","default":false}}}"#;

/// The effort control the Claude generation published with one states for itself.
const CLAUDE_EFFORT_FIELDS: &str = concat!(
    r#"{"output_config":{"effort":{"type":"enum","default":"medium","#,
    r#""enum":["low","medium","high","xhigh","max"]}},"hideSamplingParameter":true}"#
);

/// One row of the table: an entry of a line, and what that line publishes.
struct LineCase {
    /// The `modelId` the listing carries the summary under.
    model_id: &'static str,
    /// What this row contributes.
    note: &'static str,
    /// Whether the line is served on Amazon Bedrock's OpenAI-compatible endpoints.
    on_open_ai_endpoints: bool,
    /// The schema of the provider-specific request fields the model's own entry or its line
    /// states, or `None` for a line that states none: a line that states none publishes no
    /// such member for any of its entries.
    field_schema: Option<&'static str>,
}

/// Entries whose own id no per-model table names, each on a line whose earlier entries the
/// tables do name.
const INHERITING_CASES: &[LineCase] = &[
    LineCase {
        model_id: "openai.gpt-6.2-astra",
        note: "a later entry of a line served on both OpenAI-compatible endpoints",
        on_open_ai_endpoints: true,
        field_schema: Some(REASONING_EFFORT_FIELDS),
    },
    LineCase {
        model_id: "openai.gpt-6.3-astra",
        note: "the latest entry of that same line, published after it again",
        on_open_ai_endpoints: true,
        field_schema: Some(REASONING_EFFORT_FIELDS),
    },
    LineCase {
        model_id: "openai.gpt-6.1-terra",
        note: "a second name of that line published on the same day as a named entry",
        on_open_ai_endpoints: true,
        field_schema: Some(REASONING_EFFORT_FIELDS),
    },
    LineCase {
        model_id: "zai.glm-5.4",
        note: "a later entry of another provider's line, whose named entries differ about \
               where the reasoning arrives, and which states no field schema",
        on_open_ai_endpoints: true,
        field_schema: None,
    },
    LineCase {
        model_id: "moonshotai.kimi-k3.1",
        note: "a later entry of a thinking line, whose reasoning arrives in the answer text \
               and whose provider line states one field set for every model it serves",
        on_open_ai_endpoints: true,
        field_schema: Some(REASONING_TOGGLE_FIELDS),
    },
    LineCase {
        model_id: "anthropic.claude-fable-5-2",
        note: "a later entry of a line whose provider is on neither OpenAI-compatible endpoint",
        on_open_ai_endpoints: false,
        field_schema: Some(CLAUDE_EFFORT_FIELDS),
    },
];

/// Models whose line states none of these capabilities, where the member stays absent and the
/// endpoints stay unserved.
const UNPUBLISHED_CASES: &[LineCase] = &[
    LineCase {
        model_id: "amazon.nova-pro-v1:0",
        note: "a model AWS publishes itself, on a line no capability table names",
        on_open_ai_endpoints: false,
        field_schema: None,
    },
    LineCase {
        model_id: "meta.llama3-1-8b-instruct-v1:0",
        note: "a text-only line of a third party, named by no capability table either",
        on_open_ai_endpoints: false,
        field_schema: None,
    },
];

async fn list(emu: &Emulator) -> Reply {
    emu.call_in_region(REGION, "GET", PATH, None).await
}

fn summaries(listing: &Reply) -> Vec<Value> {
    assert_eq!(
        listing.status, 200,
        "ListFoundationModels must answer 200, got {} {:?}",
        listing.status, listing.body
    );
    listing
        .get("modelSummaries")
        .as_array()
        .cloned()
        .unwrap_or_else(|| {
            panic!(
                "modelSummaries must be a present array, got {:?}",
                listing.body
            )
        })
}

/// The summary of `model_id`, or a panic naming the model that is missing.
fn summary_of<'rows>(rows: &'rows [Value], model_id: &str) -> &'rows Value {
    rows.iter()
        .find(|row| row.get("modelId").and_then(Value::as_str) == Some(model_id))
        .unwrap_or_else(|| panic!("the listing must carry the published model {model_id:?}"))
}

/// Whether `summary` reports the Converse member `member`.
fn converse_member(summary: &Value, member: &str) -> Option<Value> {
    summary
        .get("converse")
        .and_then(|converse| converse.get(member))
        .cloned()
}

/// Whether `summary` reports the model as served on the OpenAI-compatible endpoint `member`.
fn open_ai_endpoint(summary: &Value, member: &str) -> Option<bool> {
    summary
        .get("inferenceAPIsSupported")
        .and_then(|apis| apis.get(member))
        .and_then(Value::as_bool)
}

/// The catalog row of `model_id`.
fn row(model_id: &str) -> &'static FoundationModel {
    FOUNDATION_MODELS
        .iter()
        .find(|model| model.model_id == model_id)
        .unwrap_or_else(|| panic!("the catalogue must carry the published model {model_id:?}"))
}

/// Whether any OTHER entry of `model`'s line — same `providerName`, same `modelFamily` — is
/// reported with the Converse member `member`.
fn line_reports_converse(rows: &[Value], model: &FoundationModel, member: &str) -> bool {
    line_entries(model).any(|entry| {
        converse_member(summary_of(rows, entry.model_id), member)
            .is_some_and(|value| !value.is_null())
    })
}

/// Whether any OTHER entry of `model`'s line is reported as served on `member`.
fn line_reports_endpoint(rows: &[Value], model: &FoundationModel, member: &str) -> bool {
    line_entries(model)
        .any(|entry| open_ai_endpoint(summary_of(rows, entry.model_id), member) == Some(true))
}

/// The catalogue's other entries of `model`'s line published no later than `model` itself: a
/// capability a line gains is published from the entry that gained it onwards, so an entry is
/// read off its predecessors and not off its successors.
fn line_entries(model: &'_ FoundationModel) -> impl Iterator<Item = &'static FoundationModel> + '_ {
    FOUNDATION_MODELS.iter().filter(move |entry| {
        entry.model_id != model.model_id
            && entry.provider_name == model.provider_name
            && entry.model_family == model.model_family
            && entry.start_of_life_time <= model.start_of_life_time
    })
}

#[tokio::test]
async fn a_later_entry_reports_what_its_line_publishes() {
    let emu = emulator();
    let listed = summaries(&list(&emu).await);

    for case in INHERITING_CASES {
        let model_id = case.model_id;
        let note = case.note;
        let summary = summary_of(&listed, model_id);

        // The halt set the line states is the empty one every entry of this catalogue that
        // states one states, and the line's reasoning integration is reported as a record.
        assert_eq!(
            converse_member(summary, "stopSequencesDefault"),
            Some(Value::Array(Vec::new())),
            "case {model_id:?} ({note}): an entry of a line that states a halt set reports it, \
             got {summary:?}"
        );
        let reasoning = converse_member(summary, "reasoningSupported").unwrap_or_else(|| {
            panic!(
                "case {model_id:?} ({note}): an entry of a line that reasons reports the \
                 reasoning record, got {summary:?}"
            )
        });
        assert_eq!(
            reasoning.get("isSupported").and_then(Value::as_bool),
            Some(true),
            "case {model_id:?} ({note}): the reasoning record of a reasoning line reports it as \
             supported, got {reasoning:?}"
        );
        assert!(
            reasoning.get("embedded").is_some_and(Value::is_boolean),
            "case {model_id:?} ({note}): the record names WHERE the reasoning arrives, got \
             {reasoning:?}"
        );

        // And the provider-specific fields the line accepts are reported as the schema that
        // line states, for a line that states one and for no other.
        assert_eq!(
            converse_member(summary, "additionalRequestFieldsSchema")
                .as_ref()
                .and_then(Value::as_str),
            case.field_schema,
            "case {model_id:?} ({note}): converse.additionalRequestFieldsSchema follows the \
             line, expected {:?}, got {summary:?}",
            case.field_schema
        );

        for member in ["openAiChatCompletions", "openAiResponses"] {
            assert_eq!(
                open_ai_endpoint(summary, member),
                Some(case.on_open_ai_endpoints),
                "case {model_id:?} ({note}): inferenceAPIsSupported.{member} follows the line, \
                 expected {}, got {summary:?}",
                case.on_open_ai_endpoints
            );
        }
    }
}

#[tokio::test]
async fn a_model_whose_line_states_none_reports_none() {
    let emu = emulator();
    let listed = summaries(&list(&emu).await);

    for case in UNPUBLISHED_CASES {
        let model_id = case.model_id;
        let note = case.note;
        let summary = summary_of(&listed, model_id);
        let model = row(model_id);

        for member in ["stopSequencesDefault", "reasoningSupported"] {
            assert!(
                !line_reports_converse(&listed, model, member),
                "case {model_id:?} ({note}): this row is only about a line that states no \
                 {member}, and an entry of its line reports one"
            );
            assert_eq!(
                converse_member(summary, member),
                None,
                "case {model_id:?} ({note}): converse.{member} stays absent for a model whose \
                 entry and whose line state none, got {summary:?}"
            );
        }

        for member in ["openAiChatCompletions", "openAiResponses"] {
            assert_eq!(
                open_ai_endpoint(summary, member),
                Some(false),
                "case {model_id:?} ({note}): inferenceAPIsSupported.{member} is false for a \
                 model whose line the endpoint does not serve, got {summary:?}"
            );
        }
    }
}

#[tokio::test]
async fn no_entry_of_a_line_disagrees_with_its_siblings() {
    let emu = emulator();
    let listed = summaries(&list(&emu).await);
    let mut inherited = 0_usize;

    for model in FOUNDATION_MODELS {
        let model_id = model.model_id;
        let summary = summary_of(&listed, model_id);
        // A model the Converse API does not reach carries no Converse record at all, which is
        // a question about the model rather than about its line.
        if summary.get("converse").is_some() {
            for member in ["stopSequencesDefault", "reasoningSupported"] {
                if line_reports_converse(&listed, model, member) {
                    inherited += 1;
                    assert!(
                        converse_member(summary, member)
                            .is_some_and(|value| !value.is_null()),
                        "case {model_id:?}: an entry of a line that states converse.{member} \
                         reports it, got {summary:?}"
                    );
                }
            }
        }

        for member in ["openAiChatCompletions", "openAiResponses"] {
            if line_reports_endpoint(&listed, model, member) {
                inherited += 1;
                assert_eq!(
                    open_ai_endpoint(summary, member),
                    Some(true),
                    "case {model_id:?}: an entry of a line the {member} endpoint serves is \
                     served on it, got {summary:?}"
                );
            }
        }
    }

    assert!(
        inherited > 0,
        "the catalogue must carry lines whose capabilities more than one entry reports, got \
         {inherited} such members over {} entries",
        FOUNDATION_MODELS.len()
    );
}

#[tokio::test]
async fn the_read_of_one_model_reports_what_the_listing_does() {
    let emu = emulator();
    let listed = summaries(&list(&emu).await);
    let case = INHERITING_CASES[0].model_id;
    let listed_summary = summary_of(&listed, case).clone();

    let read = emu
        .call_in_region(REGION, "GET", &format!("{PATH}/{}", label(case)), None)
        .await;
    assert_eq!(
        read.status, 200,
        "case {case:?}: GetFoundationModel must answer 200, got {} {:?}",
        read.status, read.body
    );
    assert_eq!(
        read.get("modelDetails"),
        listed_summary,
        "case {case:?}: the read of a model reports what the listing reports for it, got {:?}",
        read.body
    );
}
