// SPDX-License-Identifier: CC0-1.0

//! What each ROW of the vended-log catalogue publishes, where the row rather than a derivation
//! decides it — as `DescribeConfigurationTemplates` reports it over the wire.
//!
//! The rules under test:
//!
//! * a template for the X-Ray trace destination carries the TRACE: the trace is the one field such
//!   a delivery may not drop and the only one it carries when it names no record fields, and WHICH
//!   fields a caller may name AROUND the trace is the SENDING SERVICE's published data, stated per
//!   row — so two senders' trace templates carry two different allowed-field lists;
//! * a sender that publishes an identifier of its OWN KIND of resource names the sending resource
//!   by that identifier in its record, and offers the same identifier as the variable a caller may
//!   partition its delivered objects by — and holds it back from the default record field list,
//!   exactly as a sender that names the resource by the generic bare id does;
//! * the variables a caller may write into an S3 suffix path are ONE list per sender: every kind of
//!   resource a sender vends logs from publishes the same one;
//! * a service's rows are one per kind of resource it vends logs from, in the order that sender
//!   publishes them, and the record of one kind of resource is the sender's rather than that kind's
//!   unless the sender publishes a schema of its own for it.
//!
//! The catalogue's content is each sending service's published data (recorded AWS behaviour: the
//! model enumerates no template's contents — `smithy_query(query="shape",
//! shape="ConfigurationTemplate")` declares the members and nothing of their values), so each row
//! below names the sender it came from, and the tables span senders the issue that prompted them
//! did not cite (an EventBridge event bus's traces, the AgentCore gateway, memory, payments and
//! tools resources, and the EKS ack, kro and cluster rows).

use serde_json::{json, Value};

use crate::configuration_template_catalogue_content::{key_of, member, slice};
use crate::harness::Logs;

/// The destination type that receives the TRACES a sender vends rather than a record of fields,
/// and the log type vended as traces, as the model's `DeliveryDestinationType` enum and the
/// `PutDeliverySource$logType` catalogue spell them.
const TRACE_DESTINATION_TYPE: &str = "XRAY";
const TRACE_LOG_TYPE: &str = "TRACES";

/// The destination type whose delivery WRITES OBJECTS, the only one an S3 suffix path applies to.
const OBJECT_DESTINATION_TYPE: &str = "S3";

/// The one field a delivery to the trace destination may not drop, and so the one it carries when
/// it names no record fields.
const TRACE_FIELD: &str = "trace";

/// The delimiters a caller may choose between, published by every template.
const DELIMITERS: [&str; 3] = ["\t", " ", ","];

/// The IAM action a template names, without the service prefix it carries.
const DELIVERY_ACTION: &str = "AllowVendedLogDeliveryForResource";

/// The suffix-path variables of a sender that names the sending resource by the GENERIC variable:
/// the account and the Region the delivery is made in, the resource the records came from, and the
/// time partition of the object written.
const RESOURCE_ID_SUFFIX_PATH_FIELDS: [&str; 7] =
    ["accountid", "region", "resource_id", "yyyy", "MM", "dd", "HH"];

/// The position the vended-log envelope names the sending RESOURCE's own identifier at: after the
/// ARN that names the same resource and before the instant of the event.
const RESOURCE_IDENTIFIER_FIELD: usize = 2;

/// The record of the AutoLoop sync: the sender's record with the edge subscription, revision and
/// edge sync configuration of the sync it reports — published by every kind of resource of this
/// sender that vends its informational logs.
const AUTOLOOP_SYNC_FIELDS: [&str; 12] = [
    "timestamp",
    "resource_arn",
    "event_timestamp",
    "log_timestamp",
    "transformer_arn",
    "object_identifier",
    "event_identifier",
    "trace_identifier",
    "edge_subscription_identifier",
    "revision",
    "log_message",
    "edge_sync_configuration_identifier",
];

/// One trace template under test: the sender that publishes it, the kind of resource whose traces
/// it is for, and the fields that sender allows a caller to name in `recordFields`.
struct TraceRow {
    sender: &'static str,
    service: &'static str,
    resource_type: &'static str,
    fields: &'static [(&'static str, bool)],
}

/// The trace templates the catalogue publishes, one row per sender that states its own list: a
/// sender that allows the trace ALONE, one that allows the resource ARN beside it, one that allows
/// the record's own ingestion timestamp and the resource ARN in that sender's own spelling, and a
/// fourth sender publishing the same list as the second from a different service.
const TRACE_ROWS: &[TraceRow] = &[
    TraceRow {
        sender: "the agent context service",
        service: "context",
        resource_type: "agent-context",
        fields: &[(TRACE_FIELD, true)],
    },
    TraceRow {
        sender: "Amazon Bedrock (managed-agent project)",
        service: "bedrock",
        resource_type: "project",
        fields: &[("resource_arn", false), (TRACE_FIELD, true)],
    },
    TraceRow {
        sender: "Amazon Bedrock (agentic streaming resource)",
        service: "bedrock",
        resource_type: "agentic-retrieve-stream",
        fields: &[
            ("timestamp", false),
            ("resourceArn", false),
            (TRACE_FIELD, true),
        ],
    },
    TraceRow {
        sender: "Amazon EventBridge (event bus)",
        service: "events",
        resource_type: "event-busv2",
        fields: &[("resource_arn", false), (TRACE_FIELD, true)],
    },
];

/// The fields of one reported template, as `(name, mandatory)` pairs in the order it publishes
/// them.
fn allowed_fields(template: &Value, case: &str) -> Vec<(String, bool)> {
    template
        .get("allowedFields")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case}: a template carries allowedFields, got {template}"))
        .iter()
        .map(|field| {
            (
                member(field, "name"),
                field.get("mandatory").and_then(Value::as_bool) == Some(true),
            )
        })
        .collect()
}

/// The string list a reported template carries at `name`, empty where it publishes none.
fn list(value: &Value, name: &str) -> Vec<String> {
    value
        .get(name)
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .map(|entry| entry.as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// The template one row names, read off the service's own slice of the catalogue.
async fn template_of(logs: &Logs, service: &str, key: &str, case: &str) -> Value {
    let reported = slice(logs, &json!({ "service": service })).await;
    reported
        .iter()
        .find(|template| key_of(template) == key)
        .unwrap_or_else(|| {
            let keys: Vec<String> = reported.iter().map(key_of).collect();
            panic!("case {case}: the catalogue publishes {key}, got {keys:?}")
        })
        .clone()
}

/// Every trace template carries the trace, and the fields it allows around it are the ones its own
/// sender publishes.
#[tokio::test]
async fn a_trace_template_carries_the_trace_and_the_fields_its_sender_publishes_around_it() {
    let logs = Logs::new();
    for row in TRACE_ROWS {
        let key = format!(
            "{}|{TRACE_LOG_TYPE}|{}|{TRACE_DESTINATION_TYPE}",
            row.service, row.resource_type
        );
        let case = format!("{} {key}", row.sender);
        let template = template_of(&logs, row.service, &key, &case).await;

        let expected: Vec<(String, bool)> = row
            .fields
            .iter()
            .map(|(name, mandatory)| ((*name).to_string(), *mandatory))
            .collect();
        let fields = allowed_fields(&template, &case);
        assert_eq!(
            fields, expected,
            "case {case}: expected the allowed fields {expected:?}, got {fields:?}"
        );

        // The trace is what such a delivery carries, so it is the one field it may not drop and
        // the one it carries when it names none.
        let mandatory: Vec<String> = fields
            .iter()
            .filter(|(_name, mandatory)| *mandatory)
            .map(|(name, _mandatory)| name.clone())
            .collect();
        assert_eq!(
            mandatory,
            vec![TRACE_FIELD.to_string()],
            "case {case}: expected the trace as the one mandatory field, got {mandatory:?}"
        );
        let defaults = template
            .get("defaultDeliveryConfigValues")
            .unwrap_or_else(|| panic!("case {case}: a template carries defaults, got {template}"));
        assert_eq!(
            list(defaults, "recordFields"),
            vec![TRACE_FIELD.to_string()],
            "case {case}: expected the trace as the only default record field, got {defaults}"
        );
        assert_eq!(
            defaults.get("fieldDelimiter"),
            None,
            "case {case}: no default delimiter is published for a trace delivery, got {defaults}"
        );
        assert_eq!(
            defaults.get("s3DeliveryConfiguration"),
            None,
            "case {case}: a trace delivery writes no objects, so no object layout is published, got {defaults}"
        );

        // No rendering of a record is on offer for a trace delivery, while the delimiters a caller
        // may choose between bound every delivery this sender accepts.
        assert_eq!(
            list(&template, "allowedOutputFormats"),
            Vec::<String>::new(),
            "case {case}: a trace delivery carries the trace, so it is on offer in no rendering, got {template}"
        );
        assert_eq!(
            template.get("allowedFieldDelimiters"),
            Some(&json!(DELIMITERS)),
            "case {case}: expected the delimiters {DELIMITERS:?}, got {template}"
        );
        assert_eq!(
            template.get("allowedSuffixPathFields"),
            None,
            "case {case}: no suffix path applies where the delivery writes no objects, got {template}"
        );
        let expected_action = format!("{}:{DELIVERY_ACTION}", row.service);
        assert_eq!(
            member(&template, "allowedActionForAllowVendedLogsDeliveryForResource"),
            expected_action,
            "case {case}: expected the action {expected_action}, got {template}"
        );
    }
}

/// An AgentCore kind of resource and the identifier this sender names it by: four kinds whose own
/// identifier it publishes, and two it names by the generic bare id.
const AGENTCORE_RESOURCE_KINDS: [(&str, &str); 6] = [
    ("workload-identity", "workload_identity_id"),
    ("gateway", "gateway_id"),
    ("memory", "memory_id"),
    ("runtime", "runtime_id"),
    ("payments", "resource_id"),
    ("tools", "resource_id"),
];

/// A sender that publishes an identifier of its own kind of resource names the sending resource by
/// it — in the record and in the suffix-path variables alike — and holds it back from the default
/// record field list.
#[tokio::test]
async fn a_resource_kind_with_its_own_identifier_is_named_by_it_in_the_record_and_the_suffix_path() {
    let logs = Logs::new();
    let service = "bedrock-agentcore";
    for (resource_type, identifier) in AGENTCORE_RESOURCE_KINDS {
        let key = format!("{service}|APPLICATION_LOGS|{resource_type}|{OBJECT_DESTINATION_TYPE}");
        let case = format!("Amazon Bedrock AgentCore {key}");
        let template = template_of(&logs, service, &key, &case).await;

        let fields = allowed_fields(&template, &case);
        let named = fields
            .get(RESOURCE_IDENTIFIER_FIELD)
            .unwrap_or_else(|| panic!("case {case}: the record names the sending resource, got {fields:?}"));
        assert_eq!(
            named.0, identifier,
            "case {case}: expected the record to name the resource by {identifier}, got {:?}",
            named.0
        );

        // The same identifier is the variable a caller may partition the delivered objects by.
        let suffix_path_fields = list(&template, "allowedSuffixPathFields");
        assert_eq!(
            suffix_path_fields.get(RESOURCE_IDENTIFIER_FIELD).map(String::as_str),
            Some(identifier),
            "case {case}: expected {identifier} among the suffix path variables, got {suffix_path_fields:?}"
        );

        // The identifier of the sending resource and the record's own ingestion timestamp are
        // allowed without being delivered, whatever the sender spells the identifier as.
        let defaults = template
            .get("defaultDeliveryConfigValues")
            .unwrap_or_else(|| panic!("case {case}: a template carries defaults, got {template}"));
        let record_fields = list(defaults, "recordFields");
        for held_back in ["timestamp", identifier] {
            assert!(
                !record_fields.contains(&held_back.to_string()),
                "case {case}: {held_back} is allowed without being delivered, got {record_fields:?}"
            );
        }
        let allowed: Vec<String> = fields
            .iter()
            .map(|(name, _mandatory)| name.clone())
            .collect();
        let expected: Vec<String> = allowed
            .iter()
            .filter(|name| name.as_str() != "timestamp" && name.as_str() != identifier)
            .cloned()
            .collect();
        assert_eq!(
            record_fields, expected,
            "case {case}: expected the rest of the allowed fields as the default list, got {record_fields:?}"
        );
    }
}

/// The variables a caller may write into an S3 suffix path are ONE list per sender: every kind of
/// resource the EKS sender vends logs from — each capability and the cluster itself — publishes the
/// same one.
#[tokio::test]
async fn one_senders_kinds_of_resource_publish_one_suffix_path_variable_list() {
    let logs = Logs::new();
    let templates = slice(&logs, &json!({"service": "eks"})).await;
    assert!(
        !templates.is_empty(),
        "the catalogue publishes EKS templates, got none"
    );
    let mut object_templates = 0_usize;
    let mut resource_types: Vec<String> = Vec::new();
    for template in &templates {
        let case = key_of(template);
        if !resource_types.contains(&member(template, "resourceType")) {
            resource_types.push(member(template, "resourceType"));
        }
        if member(template, "deliveryDestinationType") != OBJECT_DESTINATION_TYPE {
            assert_eq!(
                template.get("allowedSuffixPathFields"),
                None,
                "case {case}: no suffix path applies where the delivery writes no objects, got {template}"
            );
            continue;
        }
        object_templates = object_templates.saturating_add(1);
        assert_eq!(
            list(template, "allowedSuffixPathFields"),
            RESOURCE_ID_SUFFIX_PATH_FIELDS
                .iter()
                .map(|field| (*field).to_string())
                .collect::<Vec<String>>(),
            "case {case}: expected the one list this sender publishes {RESOURCE_ID_SUFFIX_PATH_FIELDS:?}, got {template}"
        );
    }
    assert!(
        object_templates > 1 && resource_types.len() > 1,
        "more than one kind of resource of this sender writes objects, got {object_templates} \
         object templates over {resource_types:?}"
    );
}

/// The kinds of resource AutoLoop vends logs from, in the order this sender publishes them, with
/// the log type each of them sends.
const AUTOLOOP_ROWS: [(&str, &str); 4] = [
    ("subscription", "ERROR_LOGS"),
    ("dataconnector", "ERROR_LOGS"),
    ("datasyncengine", "INFO_LOGS"),
    ("edgegateway", "INFO_LOGS"),
];

/// The destination types that receive a RECORD, in the order the model's `DeliveryDestinationType`
/// enum declares them (`smithy_query(query="shape",shape="DeliveryDestinationType")` answers
/// `[S3, CWL, FH, XRAY]`).
const RECORD_DESTINATION_TYPES: [&str; 3] = ["S3", "CWL", "FH"];

/// A service publishes one row per kind of resource it vends logs from, in its own order, and the
/// kinds of resource that send one log type publish that sender's record for it.
#[tokio::test]
async fn a_services_rows_are_one_per_kind_of_resource_in_the_order_it_publishes_them() {
    let logs = Logs::new();
    let service = "autoloop";
    let templates = slice(&logs, &json!({ "service": service })).await;
    let published: Vec<String> = templates.iter().map(key_of).collect();
    let expected: Vec<String> = AUTOLOOP_ROWS
        .iter()
        .flat_map(|(resource_type, log_type)| {
            RECORD_DESTINATION_TYPES
                .iter()
                .map(move |destination_type| {
                    format!("{service}|{log_type}|{resource_type}|{destination_type}")
                })
        })
        .collect();
    assert!(
        published.starts_with(&expected),
        "case {service}: expected the rows {expected:?} in that order, got {published:?}"
    );

    // The record of the informational logs is the SENDER's record of a sync, published by each
    // kind of resource that sends them.
    for (resource_type, log_type) in AUTOLOOP_ROWS {
        if log_type != "INFO_LOGS" {
            continue;
        }
        let key = format!("{service}|{log_type}|{resource_type}|{OBJECT_DESTINATION_TYPE}");
        let case = format!("AutoLoop {key}");
        let template = templates
            .iter()
            .find(|template| key_of(template) == key)
            .unwrap_or_else(|| panic!("case {case}: the catalogue publishes {key}, got {published:?}"));
        let fields: Vec<String> = allowed_fields(template, &case)
            .into_iter()
            .map(|(name, _mandatory)| name)
            .collect();
        assert_eq!(
            fields,
            AUTOLOOP_SYNC_FIELDS
                .iter()
                .map(|field| (*field).to_string())
                .collect::<Vec<String>>(),
            "case {case}: expected this sender's sync record {AUTOLOOP_SYNC_FIELDS:?}, got {fields:?}"
        );
    }
}
