// SPDX-License-Identifier: CC0-1.0

//! What ONE SENDER publishes about the logs it vends, as `DescribeConfigurationTemplates` reports
//! it: the record schema of each of its log types, the kinds of resource and log types it vends at
//! all, and the object layout its deliveries may be partitioned by.
//!
//! The rules under test:
//!
//! * a log type's record schema is published by the SENDING SERVICE, so a template reports it
//!   verbatim — the same field names in the same order with the same `mandatory` flags — at every
//!   destination type that log type is delivered to, and `defaultDeliveryConfigValues.recordFields`
//!   is that schema less the fields the sender publishes as allowed without being delivered by
//!   default, every mandatory field kept (a mandatory field "must be present in the recordFields
//!   parameter");
//! * a sender publishes one template per (kind of resource, log type, delivery destination type)
//!   it vends, at the destination types that sender delivers that log type to and in the order the
//!   model's `DeliveryDestinationType` enum declares them — so a kind of resource whose traces are
//!   the only output it vends to the X-Ray destination publishes that one template beside whatever
//!   log types the same kind of resource delivers to the destinations that receive records;
//! * `allowedSuffixPathFields` is "the list of variable fields that can be used in the suffix path
//!   of a delivery that delivers to an S3 bucket", so a sender publishes its own list and publishes
//!   it on the templates whose delivery writes objects and on no others.
//!
//! The contents of each row are the SENDER's published reference data (recorded AWS behaviour: the
//! model enumerates no template's contents — `smithy_query(query="operation",
//! operation="DescribeConfigurationTemplates")` declares `ConfigurationTemplate` and nothing of
//! what one holds), so every case names the sender it belongs to, and the rows span log sources
//! the report that prompted them did not cite as well as the ones it did. Each case drives the
//! operation over the wire, so a response not assembled from the catalogue cannot pass.

use serde_json::{json, Value};

use crate::harness::Logs;

/// The operation under test.
const DESCRIBE: &str = "DescribeConfigurationTemplates";

/// The largest page the model allows (`DescribeLimit` is `range 1..50`), so a filter's whole slice
/// is read in as few calls as possible.
const MAX_LIMIT: usize = 50;

/// The destination types a log type delivered to the destinations that receive A RECORD is
/// published for, and the one that receives the TRACES a sender vends, in the order the model's
/// `DeliveryDestinationType` enum declares them
/// (`smithy_query(query="shape",shape="DeliveryDestinationType")`).
const RECORD_DESTINATION_TYPES: [&str; 3] = ["S3", "CWL", "FH"];
const TRACE_DESTINATION_TYPES: [&str; 1] = ["XRAY"];

/// The destination type a delivery WRITES OBJECTS to, the only one an S3 object layout applies to.
const OBJECT_DESTINATION_TYPE: &str = "S3";

/// One record field of a published schema: the name a caller restates it by in `recordFields`, and
/// whether a delivery may not drop it (`RecordField$mandatory`).
type Field = (&'static str, bool);

/// One log type whose record schema its sender publishes: the sender, the template key it stands
/// at, the allowed fields in published order, and the fields a delivery that names none carries.
struct Record {
    sender: &'static str,
    service: &'static str,
    log_type: &'static str,
    resource_type: &'static str,
    fields: &'static [Field],
    record_fields: &'static [&'static str],
}

/// The record schemas under test, spanning what the rule generalises over: a fixed-shape line
/// every field of which a delivery carries, a line of the same shape from another kind of log of
/// the same sender, a capability's structured line inside the vended-log envelope its sender
/// attributes it with, the same schema for a second capability of that sender, a record whose
/// logged line is mandatory inside an OPTIONAL envelope, and a record no field of which is
/// mandatory at all.
const RECORDS: &[Record] = &[
    // The health-check entry format an Application Load Balancer writes: the kind of entry, its
    // instant, how long the check took, the target and target group checked, the state it left the
    // target in, and the load balancer and address the check went out from. Every field is
    // mandatory, so a delivery that names no fields carries the whole entry.
    Record {
        sender: "Elastic Load Balancing",
        service: "elasticloadbalancing",
        log_type: "ALB_HEALTH_CHECK_LOGS",
        resource_type: "loadbalancer",
        fields: &[
            ("type", true),
            ("time", true),
            ("latency", true),
            ("target_addr", true),
            ("target_group_id", true),
            ("status", true),
            ("status_code", true),
            ("reason_code", true),
            ("elb", true),
            ("ip_address", true),
        ],
        record_fields: &[
            "type",
            "time",
            "latency",
            "target_addr",
            "target_group_id",
            "status",
            "status_code",
            "reason_code",
            "elb",
            "ip_address",
        ],
    },
    // The connection-log entry format of the same sender, which no report cited: a second
    // fixed-shape line, so the rule is not one row's.
    Record {
        sender: "Elastic Load Balancing",
        service: "elasticloadbalancing",
        log_type: "ALB_CONNECTION_LOGS",
        resource_type: "loadbalancer",
        fields: &[
            ("type", true),
            ("version", true),
            ("time", true),
            ("elb", true),
            ("listener", true),
            ("client_port", true),
            ("destination_port", true),
            ("connection_time", true),
            ("tls_handshake_time", true),
            ("received_bytes", true),
            ("sent_bytes", true),
            ("incoming_tls_alert", true),
            ("chosen_cert_arn", true),
            ("chosen_cert_serial", true),
            ("tls_cipher", true),
            ("tls_protocol_version", true),
            ("tls_keyexchange", true),
            ("domain_name", true),
            ("alpn_fe_protocol", true),
            ("alpn_be_protocol", true),
            ("alpn_client_preference_list", true),
            ("tls_connection_creation_time", true),
            ("tls_verify_status", false),
            ("leaf_client_cert_subject", false),
            ("leaf_client_cert_validity", false),
            ("leaf_client_cert_serial_number", false),
        ],
        record_fields: &[
            "type",
            "version",
            "time",
            "elb",
            "listener",
            "client_port",
            "destination_port",
            "connection_time",
            "tls_handshake_time",
            "received_bytes",
            "sent_bytes",
            "incoming_tls_alert",
            "chosen_cert_arn",
            "chosen_cert_serial",
            "tls_cipher",
            "tls_protocol_version",
            "tls_keyexchange",
            "domain_name",
            "alpn_fe_protocol",
            "alpn_be_protocol",
            "alpn_client_preference_list",
            "tls_connection_creation_time",
            "tls_verify_status",
            "leaf_client_cert_subject",
            "leaf_client_cert_validity",
            "leaf_client_cert_serial_number",
        ],
    },
    // An EKS CAPABILITY's structured line, inside the vended-log envelope the capability attributes
    // its records with: the record's own ingestion timestamp and the bare id of the sending
    // resource are allowed around the ARN and the event instant, and are not delivered when a
    // delivery names no fields.
    Record {
        sender: "Amazon EKS",
        service: "eks",
        log_type: "EKS_CAPABILITY_ARGOCD_COMMITSERVER_LOGS",
        resource_type: "argocd",
        fields: &[
            ("timestamp", false),
            ("resource_arn", true),
            ("resource_id", false),
            ("event_timestamp", true),
            ("stream", false),
            ("level", false),
            ("message", false),
            ("error", false),
            ("version", false),
            ("component", false),
            ("duration", false),
        ],
        record_fields: &[
            "resource_arn",
            "event_timestamp",
            "stream",
            "level",
            "message",
            "error",
            "version",
            "component",
            "duration",
        ],
    },
    // The same schema for another capability of the same sender, which no report cited: the record
    // belongs to the kind of log, not to one capability.
    Record {
        sender: "Amazon EKS",
        service: "eks",
        log_type: "EKS_CAPABILITY_ACK_LOGS",
        resource_type: "ack",
        fields: &[
            ("timestamp", false),
            ("resource_arn", true),
            ("resource_id", false),
            ("event_timestamp", true),
            ("stream", false),
            ("level", false),
            ("message", false),
            ("error", false),
            ("version", false),
            ("component", false),
            ("duration", false),
        ],
        record_fields: &[
            "resource_arn",
            "event_timestamp",
            "stream",
            "level",
            "message",
            "error",
            "version",
            "component",
            "duration",
        ],
    },
    // An AWS Elemental inference FEED: the envelope, the KIND of the sending resource, and the
    // logged line — whose severity and message a delivery may not drop, because the record of these
    // logs IS the logged line. The kind of the sending resource is allowed beside the envelope's
    // own identifiers and, like them, is not delivered when a delivery names no fields.
    Record {
        sender: "AWS Elemental",
        service: "elemental-inference",
        log_type: "APPLICATION_LOGS",
        resource_type: "feed",
        fields: &[
            ("timestamp", false),
            ("resource_arn", true),
            ("resource_id", false),
            ("event_timestamp", true),
            ("resource_type", false),
            ("log_level", true),
            ("message", true),
            ("detail", false),
        ],
        record_fields: &[
            "resource_arn",
            "event_timestamp",
            "log_level",
            "message",
            "detail",
        ],
    },
    // AutoLoop's DATA SYNC ENGINE: the record of a SYNC — the sender's own record plus the edge
    // subscription, revision and edge sync configuration of the sync it reports, which the kinds of
    // resource that vend its error logs have nothing to report for. No field of it is mandatory — a
    // delivery that restates any part of it is still delivering these logs — and it names the
    // sending resource by its ARN alone, so this sender publishes no bare resource id to leave out
    // of a default list.
    Record {
        sender: "AutoLoop",
        service: "autoloop",
        log_type: "INFO_LOGS",
        resource_type: "datasyncengine",
        fields: &[
            ("timestamp", false),
            ("resource_arn", false),
            ("event_timestamp", false),
            ("log_timestamp", false),
            ("transformer_arn", false),
            ("object_identifier", false),
            ("event_identifier", false),
            ("trace_identifier", false),
            ("edge_subscription_identifier", false),
            ("revision", false),
            ("log_message", false),
            ("edge_sync_configuration_identifier", false),
        ],
        record_fields: &[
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
        ],
    },
];

/// One kind of resource and log type a sender vends, and the destination types it is delivered to.
struct Vended {
    sender: &'static str,
    service: &'static str,
    resource_type: &'static str,
    log_type: &'static str,
    destination_types: &'static [&'static str],
}

/// The log sources under test, spanning what the rule generalises over: a kind of resource that
/// vends one log type to the destinations that receive records, a second kind of resource of the
/// same sender vending another log type, a kind of resource that vends a log type its sender
/// delivers only to the destinations that receive records and one whose traces go there too, and
/// a kind of resource whose traces go to the X-Ray destination ALONE beside the record log types
/// the same kind of resource also vends.
const VENDED: &[Vended] = &[
    Vended {
        sender: "AutoLoop",
        service: "autoloop",
        resource_type: "datasyncengine",
        log_type: "INFO_LOGS",
        destination_types: &RECORD_DESTINATION_TYPES,
    },
    Vended {
        sender: "AutoLoop",
        service: "autoloop",
        resource_type: "dataconnector",
        log_type: "ERROR_LOGS",
        destination_types: &RECORD_DESTINATION_TYPES,
    },
    Vended {
        sender: "Amazon Bedrock",
        service: "bedrock",
        resource_type: "knowledge-base",
        log_type: "TRACES",
        destination_types: &RECORD_DESTINATION_TYPES,
    },
    Vended {
        sender: "Amazon Bedrock",
        service: "bedrock",
        resource_type: "agentic-retrieve-stream",
        log_type: "RUNTIME_LOGS",
        destination_types: &RECORD_DESTINATION_TYPES,
    },
    Vended {
        sender: "Amazon EventBridge",
        service: "events",
        resource_type: "subscriber",
        log_type: "TRACES",
        destination_types: &TRACE_DESTINATION_TYPES,
    },
    Vended {
        sender: "Amazon EventBridge",
        service: "events",
        resource_type: "subscriber",
        log_type: "INFO_LOGS",
        destination_types: &RECORD_DESTINATION_TYPES,
    },
];

/// Every template a filter selects, read page by page the way a client reads them.
async fn slice(logs: &Logs, filter: &Value) -> Vec<Value> {
    let mut templates: Vec<Value> = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let mut body = filter.clone();
        body["limit"] = json!(MAX_LIMIT);
        if let Some(token) = &token {
            body["nextToken"] = json!(token);
        }
        let response = logs.ok(DESCRIBE, &body).await;
        templates.extend(
            response
                .get("configurationTemplates")
                .and_then(Value::as_array)
                .unwrap_or_else(|| {
                    panic!("case {body}: the response carries configurationTemplates, got {response}")
                })
                .clone(),
        );
        match response.get("nextToken").and_then(Value::as_str) {
            Some(next) => token = Some(next.to_string()),
            None => break,
        }
    }
    templates
}

/// The templates one (service, log type, kind of resource) publishes, in published order.
async fn templates_of(
    logs: &Logs,
    service: &str,
    log_type: &str,
    resource_type: &str,
) -> Vec<Value> {
    slice(
        logs,
        &json!({
            "service": service,
            "logTypes": [log_type],
            "resourceTypes": [resource_type],
        }),
    )
    .await
}

/// A string member of a reported template.
fn member(template: &Value, name: &str) -> String {
    template
        .get(name)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("a reported template carries {name}, got {template}"))
        .to_string()
}

/// What identifies one reported template: `service|logType|resourceType|deliveryDestinationType`.
fn key_of(template: &Value) -> String {
    [
        member(template, "service"),
        member(template, "logType"),
        member(template, "resourceType"),
        member(template, "deliveryDestinationType"),
    ]
    .join("|")
}

/// The allowed fields of a reported template, as (name, mandatory) pairs in reported order.
fn allowed_fields(template: &Value, case: &str) -> Vec<(String, bool)> {
    template
        .get("allowedFields")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case}: a template carries allowedFields, got {template}"))
        .iter()
        .map(|field| {
            let name = field
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("case {case}: an allowed field carries a name, got {field}"))
                .to_string();
            let mandatory = field
                .get("mandatory")
                .and_then(Value::as_bool)
                .unwrap_or_else(|| {
                    panic!("case {case}: an allowed field carries its mandatory flag, got {field}")
                });
            (name, mandatory)
        })
        .collect()
}

/// The string list a reported template publishes under `name`, or `None` where it publishes none.
fn list(template: &Value, name: &str) -> Option<Vec<String>> {
    template.get(name).and_then(Value::as_array).map(|values| {
        values
            .iter()
            .map(|value| value.as_str().unwrap_or_default().to_string())
            .collect()
    })
}

/// Each log type reports the record its SENDER publishes — the same names in the same order with
/// the same mandatory flags — at every destination type it is delivered to, and a delivery that
/// names no record fields carries that schema less the fields allowed without being delivered.
#[tokio::test]
async fn each_log_type_reports_the_record_its_sender_publishes() {
    let logs = Logs::new();

    for record in RECORDS {
        let source = format!(
            "{} {}|{}|{}",
            record.sender, record.service, record.log_type, record.resource_type
        );
        let templates =
            templates_of(&logs, record.service, record.log_type, record.resource_type).await;
        assert!(
            !templates.is_empty(),
            "case {source}: the catalogue publishes templates for this log source, got none"
        );

        let expected: Vec<(String, bool)> = record
            .fields
            .iter()
            .map(|(name, mandatory)| ((*name).to_string(), *mandatory))
            .collect();
        let expected_record_fields: Vec<String> = record
            .record_fields
            .iter()
            .map(|name| (*name).to_string())
            .collect();

        for template in &templates {
            let case = format!("{} {}", record.sender, key_of(template));
            let reported = allowed_fields(template, &case);
            assert_eq!(
                reported, expected,
                "case {case}: expected the allowed fields {expected:?}, got {reported:?}"
            );

            let defaults = template
                .get("defaultDeliveryConfigValues")
                .unwrap_or_else(|| {
                    panic!("case {case}: a template carries defaultDeliveryConfigValues, got {template}")
                });
            let reported_record_fields = list(defaults, "recordFields").unwrap_or_else(|| {
                panic!("case {case}: the defaults carry recordFields, got {defaults}")
            });
            assert_eq!(
                reported_record_fields, expected_record_fields,
                "case {case}: expected the default record fields {expected_record_fields:?}, got \
                 {reported_record_fields:?}"
            );

            // Every field a delivery may not drop "must be present in the recordFields parameter",
            // so it is carried whether or not the sender delivers the rest by default.
            for (name, mandatory) in &reported {
                assert!(
                    !mandatory || reported_record_fields.contains(name),
                    "case {case}: the mandatory field {name:?} is carried by a delivery that names \
                     none, got {reported_record_fields:?}"
                );
            }
        }
    }
}

/// Each (kind of resource, log type) a sender vends publishes one template per destination type
/// that sender delivers it to, in the order the model's enum declares them — and the same templates
/// are reported when the whole sender is selected, so the filtered projection holds.
#[tokio::test]
async fn each_kind_of_resource_and_log_type_a_sender_vends_publishes_its_own_templates() {
    let logs = Logs::new();

    for vended in VENDED {
        let case = format!(
            "{} {}|{}|{}",
            vended.sender, vended.service, vended.log_type, vended.resource_type
        );
        let templates =
            templates_of(&logs, vended.service, vended.log_type, vended.resource_type).await;
        let reported: Vec<String> = templates
            .iter()
            .map(|template| member(template, "deliveryDestinationType"))
            .collect();
        assert_eq!(
            reported, vended.destination_types,
            "case {case}: expected the destination types {:?}, got {reported:?}",
            vended.destination_types
        );

        let expected_keys: Vec<String> = vended
            .destination_types
            .iter()
            .map(|destination_type| {
                format!(
                    "{}|{}|{}|{destination_type}",
                    vended.service, vended.log_type, vended.resource_type
                )
            })
            .collect();
        let whole_sender: Vec<String> = slice(&logs, &json!({"service": vended.service}))
            .await
            .iter()
            .map(key_of)
            .collect();
        for key in &expected_keys {
            assert!(
                whole_sender.contains(key),
                "case {case}: the sender's own page publishes {key:?}, got {whole_sender:?}"
            );
        }
    }
}

/// The variables a delivery may partition its objects by are the SENDER's own published list, and
/// they are published on the templates whose delivery writes objects and on no others.
#[tokio::test]
async fn the_suffix_path_variables_a_sender_publishes_travel_with_its_object_templates() {
    let logs = Logs::new();

    // (the sender, service, log type, kind of resource, the variables it publishes)
    let cases: [(&str, &str, &str, &str, &[&str]); 3] = [
        // This sender names the sending resource by its id and its kind, the two identifiers its
        // own record names it by.
        (
            "AWS Elemental",
            "elemental-inference",
            "APPLICATION_LOGS",
            "feed",
            &[
                "accountid",
                "region",
                "resource_id",
                "resource_type",
                "yyyy",
                "MM",
                "dd",
                "HH",
            ],
        ),
        // A capability's records name the sending resource by the generic variable, the one list
        // this sender publishes for every kind of resource it vends logs from.
        (
            "Amazon EKS",
            "eks",
            "EKS_CAPABILITY_ARGOCD_COMMITSERVER_LOGS",
            "argocd",
            &["accountid", "region", "resource_id", "yyyy", "MM", "dd", "HH"],
        ),
        // A sender that publishes no variable naming the sending resource at all.
        (
            "AutoLoop",
            "autoloop",
            "INFO_LOGS",
            "datasyncengine",
            &["accountid", "region", "yyyy", "MM", "dd", "HH"],
        ),
    ];

    for (sender, service, log_type, resource_type, published) in cases {
        let source = format!("{sender} {service}|{log_type}|{resource_type}");
        let templates = templates_of(&logs, service, log_type, resource_type).await;
        assert!(
            !templates.is_empty(),
            "case {source}: the catalogue publishes templates for this log source, got none"
        );
        let mut object_templates = 0_usize;
        for template in &templates {
            let case = format!("{sender} {}", key_of(template));
            let reported = list(template, "allowedSuffixPathFields");
            if member(template, "deliveryDestinationType") == OBJECT_DESTINATION_TYPE {
                object_templates = object_templates.saturating_add(1);
                let expected: Vec<String> =
                    published.iter().map(|name| (*name).to_string()).collect();
                assert_eq!(
                    reported.as_ref(),
                    Some(&expected),
                    "case {case}: expected the suffix path variables {expected:?}, got {reported:?}"
                );
            } else {
                assert!(
                    reported.is_none(),
                    "case {case}: an object layout is published only where a delivery writes \
                     objects, got {reported:?}"
                );
            }
        }
        assert_eq!(
            object_templates, 1,
            "case {source}: this log source publishes one template whose delivery writes objects, \
             got {object_templates}"
        );
    }
}
