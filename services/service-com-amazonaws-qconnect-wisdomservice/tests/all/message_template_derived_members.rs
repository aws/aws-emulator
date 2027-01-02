// SPDX-License-Identifier: CC0-1.0

//! The members a message-template projection DERIVES rather than echoes, over the paths the
//! other message-template suites do not drive.
//!
//! Every assertion goes over the wire through the same [`Emulator`] harness the rest of this
//! crate drives the production router with, so a response that is not computed from persisted
//! state cannot pass.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one request:
//!
//! * RULE 1 — `channel` is the channel the template's immutable `channelSubtype` is delivered
//!   on: an email template on the EMAIL channel, the conversational subtypes (SMS and WhatsApp
//!   Business, which Amazon Connect carries as chat contacts) on CHAT, and a push template,
//!   which is delivered to a mobile application rather than as a conversational contact, on
//!   NOTIFICATION. Every projection that declares the member derives it the same way, which
//!   this suite pins on the LISTING — `ListMessageTemplates` reports a
//!   `MessageTemplateSummary` per template (`smithy_query(query="shape",
//!   shape="MessageTemplateSummary")` declares `channel` beside the required
//!   `channelSubtype`) — beside the create that minted each row.
//! * RULE 2 — `attributeTypes` are the categories of the variables the template's stored
//!   CONTENT names, so two templates carrying the SAME `defaultAttributes` and different
//!   content report different lists: a default value for a variable no content names is no
//!   attribute the template contains.
//! * RULE 3 — `RenderMessageTemplate` always reports `attachments`, as the EMPTY list for a
//!   template that holds none, whichever copy of the template the request addressed.
//!
//! `tests/all/message_template_wire_form.rs` pins RULE 2 across the categories the model
//! declares and RULE 1 across the data shapes; `tests/all/message_template_render_attachments.rs`
//! pins what a render reports once files ARE uploaded.

use serde_json::{json, Value};

use super::message_template::{
    content_for, content_naming, expected_channel, whatsapp_source_configuration, CHANNEL_SUBTYPES,
};
use super::resource_tags::{label, Emulator, Reply};

/// The managed qualifiers a message-template label may carry
/// (`smithy_query(query="doc",shape="GetMessageTemplate")`: "either an actual version number
/// or an Amazon Q Connect managed qualifier $ACTIVE_VERSION | $LATEST").
const QUALIFIER_LATEST: &str = "$LATEST";
const QUALIFIER_ACTIVE: &str = "$ACTIVE_VERSION";

/// The message-template calls this suite makes. An inherent impl in this module, each method
/// under a name of its own, as the sibling suites name theirs.
impl Emulator {
    /// A knowledge base of the type that holds message templates
    /// (`smithy_query(query="shape",shape="KnowledgeBaseType")` declares `MESSAGE_TEMPLATES`),
    /// answering with the id its create minted.
    async fn derived_knowledge_base(&self, name: &str) -> String {
        let reply = self
            .send(
                "POST",
                "/knowledgeBases",
                Some(json!({
                    "name": format!("message-template-derived-{name}"),
                    "knowledgeBaseType": "MESSAGE_TEMPLATES",
                })),
            )
            .await;
        assert_eq!(
            reply.status, 200,
            "case {name:?}: the knowledge base this suite nests under must be created, got HTTP \
             {} with body {}",
            reply.status, reply.body
        );
        reply.string("/knowledgeBase/knowledgeBaseId")
    }

    async fn derived_create(&self, knowledge_base: &str, body: Value) -> Reply {
        self.send(
            "POST",
            &format!("/knowledgeBases/{}/messageTemplates", label(knowledge_base)),
            Some(body),
        )
        .await
    }

    async fn derived_read(&self, knowledge_base: &str, message_template: &str) -> Reply {
        self.send(
            "GET",
            &format!(
                "/knowledgeBases/{}/messageTemplates/{}",
                label(knowledge_base),
                label(message_template)
            ),
            None,
        )
        .await
    }

    async fn derived_list(&self, knowledge_base: &str) -> Reply {
        self.send(
            "GET",
            &format!("/knowledgeBases/{}/messageTemplates", label(knowledge_base)),
            None,
        )
        .await
    }

    async fn derived_publish(&self, knowledge_base: &str, message_template: &str) -> Reply {
        self.send(
            "POST",
            &format!(
                "/knowledgeBases/{}/messageTemplates/{}/versions",
                label(knowledge_base),
                label(message_template)
            ),
            Some(json!({})),
        )
        .await
    }

    async fn derived_activate(&self, knowledge_base: &str, message_template: &str) -> Reply {
        self.send(
            "POST",
            &format!(
                "/knowledgeBases/{}/messageTemplates/{}/activate",
                label(knowledge_base),
                label(message_template)
            ),
            Some(json!({ "versionNumber": 1 })),
        )
        .await
    }

    async fn derived_render(
        &self,
        knowledge_base: &str,
        message_template: &str,
        attributes: Value,
    ) -> Reply {
        self.send(
            "POST",
            &format!(
                "/knowledgeBases/{}/messageTemplates/{}/render",
                label(knowledge_base),
                label(message_template)
            ),
            Some(json!({ "attributes": attributes })),
        )
        .await
    }
}

/// RULE 1: one row per `ChannelSubtype` the model declares, asserted on the create that
/// minted the template and on the summary the listing reports for it.
#[tokio::test]
async fn channel_is_the_channel_the_subtype_is_delivered_on() {
    let emulator = Emulator::new();
    let knowledge_base_id = emulator.derived_knowledge_base("channel").await;

    let mut expected_by_name: Vec<(String, &'static str)> = Vec::new();
    for (channel_subtype, member) in CHANNEL_SUBTYPES {
        let expected = expected_channel(channel_subtype);
        let name = format!("channel-{member}");
        let mut body = json!({
            "name": name,
            "channelSubtype": channel_subtype,
            "content": content_for(channel_subtype),
        });
        if channel_subtype == "WHATSAPP" {
            // The one subtype whose create takes a source configuration
            // (`smithy_query(query="doc",shape="CreateMessageTemplateRequest",
            // member="sourceConfiguration")`: "Only set this argument for WHATSAPP channel
            // subtype").
            body["sourceConfiguration"] = whatsapp_source_configuration();
        }
        let created = emulator.derived_create(&knowledge_base_id, body).await;
        assert_eq!(
            created.status, 200,
            "case {channel_subtype:?}: expected HTTP 200 from the create, got HTTP {} with body \
             {}",
            created.status, created.body
        );
        assert_eq!(
            created.field("/messageTemplate/channel").cloned(),
            Some(json!(expected)),
            "case {channel_subtype:?}: the create must report channel {expected:?}, got {:?}",
            created.field("/messageTemplate/channel")
        );
        expected_by_name.push((name, expected));
    }

    let listed = emulator.derived_list(&knowledge_base_id).await;
    assert_eq!(
        listed.status, 200,
        "expected HTTP 200 from the listing, got HTTP {} with body {}",
        listed.status, listed.body
    );
    let summaries = listed
        .field("/messageTemplateSummaries")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for (name, expected) in expected_by_name {
        let summary = summaries
            .iter()
            .find(|summary| summary.get("name") == Some(&json!(name)))
            .unwrap_or_else(|| {
                panic!("case {name:?}: the listing must report the template, got {summaries:?}")
            });
        assert_eq!(
            summary.get("channel").cloned(),
            Some(json!(expected)),
            "case {name:?}: the listing's summary must report channel {expected:?}, got {summary:?}"
        );
    }
}

/// RULE 2: every row carries the SAME `defaultAttributes` and differs only in the variables
/// its content names, so the list can only follow the content.
#[tokio::test]
async fn attribute_types_follow_the_content_not_the_default_attributes() {
    let emulator = Emulator::new();
    let knowledge_base_id = emulator.derived_knowledge_base("attribute-types").await;

    // One set of default VALUES, held by every row: a value for a variable the content never
    // names is no attribute the template contains.
    let defaults = json!({
        "systemAttributes": { "name": "Contact" },
        "agentAttributes": { "firstName": "Ada" },
        "customerProfileAttributes": { "firstName": "Grace", "accountNumber": "A-1" },
        "customAttributes": { "orderId": "A-2" },
    });

    let rows: [(&str, Vec<&str>, Vec<&str>); 5] = [
        ("content naming no variable", Vec::new(), Vec::new()),
        (
            "content naming a customer-profile variable",
            vec!["Customer.AccountNumber"],
            vec!["CUSTOMER_PROFILE"],
        ),
        (
            "content naming an agent variable",
            vec!["Agent.FirstName"],
            vec!["AGENT"],
        ),
        (
            "content naming a variable the custom map declares",
            vec!["orderId"],
            vec!["CUSTOM"],
        ),
        (
            "content naming one variable of three categories",
            vec!["System.Name", "Customer.FirstName", "orderId"],
            vec!["SYSTEM", "CUSTOMER_PROFILE", "CUSTOM"],
        ),
    ];

    for (index, (case, variables, expected)) in rows.into_iter().enumerate() {
        let content = if variables.is_empty() {
            content_for("SMS")
        } else {
            content_naming("SMS", &variables)
        };
        let created = emulator
            .derived_create(
                &knowledge_base_id,
                json!({
                    "name": format!("attribute-types-{index}"),
                    "channelSubtype": "SMS",
                    "content": content,
                    "defaultAttributes": defaults.clone(),
                }),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected HTTP 200 from the create, got HTTP {} with body {}",
            created.status, created.body
        );
        let message_template_id = created.string("/messageTemplate/messageTemplateId");
        let read = emulator
            .derived_read(&knowledge_base_id, &message_template_id)
            .await;
        for (reader, reply) in [("the create", &created), ("the read", &read)] {
            assert_eq!(
                reply.field("/messageTemplate/attributeTypes").cloned(),
                Some(json!(expected)),
                "case {case:?} reported by {reader}: expected attributeTypes {expected:?}, got \
                 {:?}",
                reply.field("/messageTemplate/attributeTypes")
            );
            assert_eq!(
                reply.field("/messageTemplate/defaultAttributes").cloned(),
                Some(defaults.clone()),
                "case {case:?} reported by {reader}: the default attribute VALUES are echoed \
                 unchanged, got {:?}",
                reply.field("/messageTemplate/defaultAttributes")
            );
        }
    }
}

/// RULE 3: a render of a template that holds no attachment reports the empty list, whichever
/// copy of the template the label addressed — the working copy, a numbered version or the
/// activated one.
#[tokio::test]
async fn a_render_always_reports_the_attachments_it_would_deliver() {
    let emulator = Emulator::new();
    let knowledge_base_id = emulator.derived_knowledge_base("attachments").await;

    let created = emulator
        .derived_create(
            &knowledge_base_id,
            json!({
                "name": "render-attachments",
                "channelSubtype": "SMS",
                "content": content_naming("SMS", &["Customer.FirstName"]),
            }),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "expected HTTP 200 from the create, got HTTP {} with body {}",
        created.status, created.body
    );
    let message_template_id = created.string("/messageTemplate/messageTemplateId");
    let published = emulator
        .derived_publish(&knowledge_base_id, &message_template_id)
        .await;
    assert_eq!(
        published.status, 200,
        "expected HTTP 200 from the version publish, got HTTP {} with body {}",
        published.status, published.body
    );
    let activated = emulator
        .derived_activate(&knowledge_base_id, &message_template_id)
        .await;
    assert_eq!(
        activated.status, 200,
        "expected HTTP 200 from the activation, got HTTP {} with body {}",
        activated.status, activated.body
    );

    // One row per form a render may address the template in, paired with the attributes the
    // request carries — a render that fills the template's one variable and one that fills
    // nothing report the same attachments, since attachments are no part of the substitution.
    let rows: [(&str, String, Value); 4] = [
        (
            "the bare id",
            message_template_id.clone(),
            json!({ "customerProfileAttributes": { "firstName": "Grace" } }),
        ),
        (
            "the working copy",
            format!("{message_template_id}:{QUALIFIER_LATEST}"),
            json!({ "customerProfileAttributes": { "firstName": "Grace" } }),
        ),
        (
            "a numbered version",
            format!("{message_template_id}:1"),
            json!({}),
        ),
        (
            "the activated version",
            format!("{message_template_id}:{QUALIFIER_ACTIVE}"),
            json!({}),
        ),
    ];

    for (case, addressed, attributes) in rows {
        let rendered = emulator
            .derived_render(&knowledge_base_id, &addressed, attributes)
            .await;
        assert_eq!(
            rendered.status, 200,
            "case {case:?}: expected HTTP 200 from the render, got HTTP {} with body {}",
            rendered.status, rendered.body
        );
        assert_eq!(
            rendered.field("/attachments"),
            Some(&json!([])),
            "case {case:?}: a template holding no attachment renders the empty list, got {:?}",
            rendered.field("/attachments")
        );
    }
}
