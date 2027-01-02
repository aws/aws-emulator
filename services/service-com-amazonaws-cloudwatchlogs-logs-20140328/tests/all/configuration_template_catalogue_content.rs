// SPDX-License-Identifier: CC0-1.0

//! What ONE published configuration template says — the content
//! `DescribeConfigurationTemplates` reports for a given (service, log type, resource type,
//! delivery destination type), as against `configuration_templates.rs`, which is about the
//! enumeration, the filters and the paging around it.
//!
//! The rules under test:
//!
//! * the delimiters a caller may choose between are published by EVERY template — they bound the
//!   delivery configuration the sending service accepts rather than any one rendering of the
//!   record, so a log type on offer in a single rendering publishes the same set as one on offer
//!   in all of them, and so does one whose delivery carries no record of fields at all — while
//!   the delimiter a delivery that names none is GIVEN is published where the destination
//!   receives a record;
//! * a log type a sender vends AS TRACES publishes a template for the X-Ray trace destination
//!   too, and what THAT delivery carries is the trace itself — no rendering of a record is on
//!   offer for it, and no default delimiter is published with it;
//! * the record of a log type is the SENDER'S own: the fields it publishes, in the order a
//!   caller restates them in, with the ones a delivery may not drop marked mandatory, and the
//!   ones that are allowed without being delivered when a delivery names none left out of the
//!   default record field list.
//!
//! Every row of the table is one template read off the wire and compared WHOLE, so a member that
//! the catalogue stops publishing, or publishes differently, fails here. The rows span the class
//! the rules generalise over: a record of named fields and a record carrying a nested document, a
//! sender whose every field is optional and one whose every field is mandatory, each kind of
//! destination (the bucket that writes objects, the log group, the stream, the trace
//! destination), a sender that vends traces beside its records and one that vends traces alone, a
//! sender that delivers to a log group ALONE, a service that vends from a second kind of resource,
//! a kind of resource whose record carries fields its sender's other resources do not, and a log
//! type that publishes an S3 Tables datasource.
//!
//! The content of the catalogue is published by each sending service (recorded AWS behaviour:
//! the model enumerates no template's contents), so each row names the sender it came from.

use serde_json::{json, Value};

use crate::harness::Logs;

/// The operation under test.
const DESCRIBE: &str = "DescribeConfigurationTemplates";

/// The largest page the model allows (`DescribeLimit` is `range 1..50`), so a service's whole
/// slice is read in as few calls as possible.
const MAX_LIMIT: usize = 50;

/// The `OutputFormat`s a delivery can be written in, by what RECEIVES it: a destination that
/// writes objects takes the per-record renderings and the two file layouts, a log group takes
/// the per-record renderings, a stream takes those plus the record as the sender sent it, and
/// the trace destination takes none, because it receives the trace rather than a rendering of a
/// record.
const OBJECT_FORMATS: [&str; 4] = ["plain", "json", "w3c", "parquet"];
const LOG_GROUP_FORMATS: [&str; 2] = ["plain", "json"];
const STREAM_FORMATS: [&str; 3] = ["plain", "json", "raw"];

/// The delimiters a caller may choose between, and the one a delivery that names none is given.
const DELIMITERS: [&str; 3] = ["\t", " ", ","];
const DEFAULT_DELIMITER: &str = "";

/// The S3 object layouts the senders below publish: partitioned by the hour, and by the day.
const HOURLY_SUFFIX_PATH: &str = "{region}/{yyyy}/{MM}/{dd}/{HH}/";
const DAILY_SUFFIX_PATH: &str = "{region}/{yyyy}/{MM}/{dd}/";

/// The suffix path variable lists the senders below publish.
const ACCOUNT_SUFFIX_PATH_FIELDS: [&str; 6] = ["accountid", "region", "yyyy", "MM", "dd", "HH"];
const RESOURCE_ID_SUFFIX_PATH_FIELDS: [&str; 7] =
    ["accountid", "region", "resource_id", "yyyy", "MM", "dd", "HH"];

/// The IAM action a template names, without the service prefix it carries.
const DELIVERY_ACTION: &str = "AllowVendedLogDeliveryForResource";

/// The record a delivery to the X-Ray trace destination carries, for the senders that publish the
/// resource ARN beside it: the trace, which such a delivery may not drop, beside the one field the
/// trace is attributed by — not delivered when the delivery names no record fields. WHICH fields a
/// sender allows around the trace is its own published data, so another sender's trace template
/// states its own list; what every one of them shares is the trace itself.
const TRACE_FIELDS: [(&str, bool); 2] = [("resource_arn", false), ("trace", true)];
const TRACE_FIELD: &str = "trace";
const TRACE_RECORD_FIELDS: [&str; 1] = [TRACE_FIELD];

/// One template the catalogue publishes, as a client reads it: the four values that identify it,
/// and every member it carries.
struct Row {
    /// The sender whose published content this row states, for the failure message.
    sender: &'static str,
    service: &'static str,
    log_type: &'static str,
    resource_type: &'static str,
    destination_type: &'static str,
    /// `allowedFields`: every field a caller may name, in order, each with whether a delivery
    /// MUST carry it.
    fields: &'static [(&'static str, bool)],
    /// The allowed fields a delivery that names none does NOT carry, so
    /// `defaultDeliveryConfigValues.recordFields` is the rest of them in the same order.
    not_delivered_by_default: &'static [&'static str],
    /// `allowedOutputFormats`.
    formats: &'static [&'static str],
    /// `allowedSuffixPathFields` and the default `suffixPath`, for a template whose delivery
    /// writes objects; `None` for one whose destination writes none.
    suffix: Option<(&'static [&'static str], &'static str)>,
    /// `s3TablesIntegration`, for a log type AWS publishes an S3 Tables datasource for.
    s3_tables: Option<(&'static str, &'static str)>,
}

impl Row {
    /// `service|logType|resourceType|deliveryDestinationType`, as the catalogue identifies one
    /// template.
    fn key(&self) -> String {
        format!(
            "{}|{}|{}|{}",
            self.service, self.log_type, self.resource_type, self.destination_type
        )
    }

    /// The whole template this row says the operation reports.
    fn expected(&self) -> Value {
        let mut template = json!({
            "service": self.service,
            "logType": self.log_type,
            "resourceType": self.resource_type,
            "deliveryDestinationType": self.destination_type,
            "allowedOutputFormats": self.formats,
            "allowedActionForAllowVendedLogsDeliveryForResource":
                format!("{}:{DELIVERY_ACTION}", self.service),
            "allowedFields": self
                .fields
                .iter()
                .map(|(name, mandatory)| json!({"name": name, "mandatory": mandatory}))
                .collect::<Vec<Value>>(),
        });
        let record_fields: Vec<&str> = self
            .fields
            .iter()
            .filter(|(name, mandatory)| {
                *mandatory || !self.not_delivered_by_default.contains(name)
            })
            .map(|(name, _mandatory)| *name)
            .collect();
        let mut defaults = json!({"recordFields": record_fields});
        // The delimiters a caller may choose between bound the delivery configuration the sender
        // accepts, so every template publishes them; the delimiter a delivery that names none is
        // GIVEN belongs to a delivery that writes a record of fields, and the trace destination is
        // the one that receives no such record.
        template["allowedFieldDelimiters"] = json!(DELIMITERS);
        if self.destination_type != "XRAY" {
            defaults["fieldDelimiter"] = json!(DEFAULT_DELIMITER);
        }
        if let Some((suffix_path_fields, suffix_path)) = self.suffix {
            defaults["s3DeliveryConfiguration"] = json!({
                "suffixPath": suffix_path,
                "enableHiveCompatiblePath": false,
            });
            template["allowedSuffixPathFields"] = json!(suffix_path_fields);
        }
        if let Some((datasource_name, datasource_type)) = self.s3_tables {
            template["s3TablesIntegration"] = json!({
                "datasourceName": datasource_name,
                "datasourceType": datasource_type,
            });
        }
        template["defaultDeliveryConfigValues"] = defaults;
        template
    }
}

/// The record of a DevOps Agent log source: the resource the record came from and the instant of
/// the event, which a delivery of these logs may not drop, and the sender's own family of
/// dimensions, each carried only when the event has it.
const AIDEVOPS_FIELDS: [(&str, bool); 22] = [
    ("timestamp", false),
    ("resource_arn", true),
    ("resource_id", false),
    ("event_timestamp", true),
    ("optional_account_id", false),
    ("optional_agent_space_id", false),
    ("optional_level", false),
    ("optional_association_id", false),
    ("optional_status", false),
    ("optional_webhook_id", false),
    ("optional_mcp_endpoint_url", false),
    ("optional_service_type", false),
    ("optional_service_endpoint_url", false),
    ("optional_service_id", false),
    ("optional_request_id", false),
    ("optional_operation", false),
    ("optional_task_type", false),
    ("optional_task_id", false),
    ("optional_reference", false),
    ("optional_error_type", false),
    ("optional_error_message", false),
    ("optional_details", false),
];

/// The record of an AutoLoop subscription's logs: every field optional, the logged line
/// included.
const AUTOLOOP_FIELDS: [(&str, bool); 9] = [
    ("timestamp", false),
    ("resource_arn", false),
    ("event_timestamp", false),
    ("log_timestamp", false),
    ("transformer_arn", false),
    ("object_identifier", false),
    ("event_identifier", false),
    ("trace_identifier", false),
    ("log_message", false),
];

/// The record of an AgentCore resource's logs: the vended-log envelope the resource attributes
/// its records with, the dimensions of the call it served, and the OpenTelemetry log record it
/// emitted.
const AGENTCORE_FIELDS: [(&str, bool); 23] = [
    ("timestamp", false),
    ("resource_arn", true),
    ("resource_id", false),
    ("event_timestamp", true),
    ("request_id", false),
    ("trace_id", false),
    ("span_id", false),
    ("operation_name", false),
    ("operation_type", false),
    ("start_time", false),
    ("end_time", false),
    ("duration_ms", false),
    ("account_id", false),
    ("request", false),
    ("response", false),
    ("resource", false),
    ("attributes", false),
    ("timeUnixNano", false),
    ("severityNumber", false),
    ("severityText", false),
    ("body", false),
    ("traceId", false),
    ("spanId", false),
];

/// [`AGENTCORE_FIELDS`] with the identifier of the sending resource's OWN KIND in place of the
/// generic bare id: an AgentCore record names the resource it came from by the identifier of that
/// kind of resource — the same variable the row publishes for an S3 suffix path.
const fn agentcore_fields_named_by(
    resource_identifier: &'static str,
) -> [(&'static str, bool); 23] {
    let mut fields = AGENTCORE_FIELDS;
    fields[2] = (resource_identifier, false);
    fields
}

/// The AgentCore record of the two kinds of resource under test here.
const AGENTCORE_RUNTIME_FIELDS: [(&str, bool); 23] = agentcore_fields_named_by("runtime_id");
const AGENTCORE_WORKLOAD_IDENTITY_FIELDS: [(&str, bool); 23] =
    agentcore_fields_named_by("workload_identity_id");

/// The record of an ECS cluster's action logs: the action itself is a nested document, so the
/// only rendering on offer is the structured one — and the delimiters are published all the
/// same.
const ECS_ACTION_FIELDS: [(&str, bool); 6] = [
    ("timestamp", false),
    ("resourceArn", true),
    ("actionSourceId", true),
    ("logLevel", true),
    ("eventTimestamp", true),
    ("detail", true),
];

/// The record of an EKS capability's logs: the vended-log envelope the capability attributes its
/// records with, then the capability's own structured line — not the cluster controller's
/// reconciliation dimensions, and unlike the cluster, whose records carry neither the record's
/// own ingestion timestamp nor a bare resource id.
const EKS_CAPABILITY_FIELDS: [(&str, bool); 11] = [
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
];

/// The suffix path variables the EKS sender publishes: the account, the Region, the generic
/// variable naming the resource the records came from, then the time partition.
const EKS_SUFFIX_PATH_FIELDS: [&str; 7] =
    ["accountid", "region", "resource_id", "yyyy", "MM", "dd", "HH"];

/// The record of an Application Load Balancer's connection logs: the connection-log entry
/// format, every column of which a delivery of these logs carries.
const ALB_CONNECTION_FIELDS: [(&str, bool); 26] = [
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
];

/// The record of a WorkMail organization's access-control logs: one access decision. The bare id
/// of the organization is allowed without being delivered when a delivery names no record
/// fields, because the organization ARN beside it already names the organization.
const WORKMAIL_ACCESS_CONTROL_FIELDS: [(&str, bool); 13] = [
    ("timestamp", false),
    ("organization_arn", true),
    ("organization_id", false),
    ("event_timestamp", true),
    ("request_id", true),
    ("user_id", true),
    ("impersonator_id", false),
    ("protocol", true),
    ("source_ip", true),
    ("user_agent", false),
    ("scope", true),
    ("rule_id", false),
    ("access_granted", true),
];

/// The fields a sender that publishes no list of its own leaves out of the default record field
/// list: the record's own ingestion timestamp and the bare id of the sending resource, which the
/// resource ARN beside it already names.
const FIELDS_NOT_DELIVERED_BY_DEFAULT: [&str; 2] = ["timestamp", "resource_id"];

/// The record of a Config CONFIGURATION RECORDER's configuration-item logs: the envelope the
/// record is attributed by, and the configuration item itself, which a delivery may not drop.
const CONFIG_FIELDS: [(&str, bool); 5] = [
    ("timestamp", false),
    ("resourceArn", false),
    ("resource_id", false),
    ("event_timestamp", false),
    ("message", true),
];

/// The record of a GameLift Servers GAME SESSION QUEUE's queue-placement logs: the envelope, the
/// ARN and the event instant of which a delivery may not drop, and the placement the line is
/// about.
const GAMELIFT_FIELDS: [(&str, bool); 7] = [
    ("timestamp", false),
    ("resource_arn", true),
    ("event_timestamp", true),
    ("placement_id", false),
    ("event_type", false),
    ("summary", false),
    ("data", false),
];

/// The record of an EC2 INSTANCE's console logs: the envelope, and the console line a delivery
/// may not drop.
const EC2_CONSOLE_FIELDS: [(&str, bool); 5] = [
    ("timestamp", false),
    ("resource_arn", true),
    ("resource_id", false),
    ("event_timestamp", true),
    ("message", true),
];

/// The record of an EventBridge EVENT SOURCE's informational logs: the instant the message was
/// handled, the source it came from and the event itself.
const EVENTS_EVENT_SOURCE_FIELDS: [(&str, bool); 8] = [
    ("timestamp", false),
    ("message_timestamp_ms", false),
    ("resource_arn", false),
    ("event_id", false),
    ("message_type", false),
    ("log_level", false),
    ("details", false),
    ("error", false),
];

/// The record of the AutoLoop DATA SYNC ENGINE's informational logs: the sender's record plus the
/// dimensions of the SYNC, which the kinds of resource that vend its error logs do not report — so
/// a kind of resource whose records carry fields the sender's others do not publishes its own
/// schema.
const AUTOLOOP_DATA_SYNC_FIELDS: [(&str, bool); 12] = [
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
];

/// The table: one row per published template under test.
fn rows() -> Vec<Row> {
    vec![
        // A sender whose record a delivery may not drop the resource or the event instant of,
        // delivered to a bucket.
        Row {
            sender: "DevOps Agent",
            service: "aidevops",
            log_type: "APPLICATION_LOGS",
            resource_type: "agent-space",
            destination_type: "S3",
            fields: &AIDEVOPS_FIELDS,
            not_delivered_by_default: &FIELDS_NOT_DELIVERED_BY_DEFAULT,
            formats: &OBJECT_FORMATS,
            suffix: Some((&RESOURCE_ID_SUFFIX_PATH_FIELDS, HOURLY_SUFFIX_PATH)),
            s3_tables: None,
        },
        // A sender whose every field is optional, and which names the sending resource by its
        // ARN alone — so it publishes no bare resource id and no suffix path variable for one.
        Row {
            sender: "AutoLoop",
            service: "autoloop",
            log_type: "ERROR_LOGS",
            resource_type: "subscription",
            destination_type: "S3",
            fields: &AUTOLOOP_FIELDS,
            not_delivered_by_default: &FIELDS_NOT_DELIVERED_BY_DEFAULT,
            formats: &OBJECT_FORMATS,
            suffix: Some((&ACCOUNT_SUFFIX_PATH_FIELDS, HOURLY_SUFFIX_PATH)),
            s3_tables: None,
        },
        // A sender whose vended traces go to the X-Ray trace destination ALONE: the one template
        // published for that log type is the trace destination's, and what it carries is the
        // trace.
        Row {
            sender: "Amazon EventBridge",
            service: "events",
            log_type: "TRACES",
            resource_type: "event-busv2",
            destination_type: "XRAY",
            fields: &TRACE_FIELDS,
            not_delivered_by_default: &["resource_arn"],
            formats: &[],
            suffix: None,
            s3_tables: None,
        },
        // A sender that delivers the records of its traces to the destinations that receive
        // RECORDS instead: the trace log type is published for those, carrying the sender's own
        // record, and no X-Ray template stands beside them.
        Row {
            sender: "Amazon Bedrock AgentCore",
            service: "bedrock-agentcore",
            log_type: "TRACES",
            resource_type: "runtime",
            destination_type: "CWL",
            fields: &AGENTCORE_RUNTIME_FIELDS,
            not_delivered_by_default: &["timestamp", "runtime_id"],
            formats: &LOG_GROUP_FORMATS,
            suffix: None,
            s3_tables: None,
        },
        Row {
            sender: "Amazon Bedrock AgentCore",
            service: "bedrock-agentcore",
            log_type: "TRACES",
            resource_type: "runtime",
            destination_type: "FH",
            fields: &AGENTCORE_RUNTIME_FIELDS,
            not_delivered_by_default: &["timestamp", "runtime_id"],
            formats: &STREAM_FORMATS,
            suffix: None,
            s3_tables: None,
        },
        Row {
            sender: "Amazon Bedrock AgentCore",
            service: "bedrock-agentcore",
            log_type: "APPLICATION_LOGS",
            resource_type: "workload-identity",
            destination_type: "S3",
            fields: &AGENTCORE_WORKLOAD_IDENTITY_FIELDS,
            not_delivered_by_default: &["timestamp", "workload_identity_id"],
            formats: &OBJECT_FORMATS,
            suffix: Some((
                &[
                    "accountid",
                    "region",
                    "workload_identity_id",
                    "yyyy",
                    "MM",
                    "dd",
                    "HH",
                ],
                HOURLY_SUFFIX_PATH,
            )),
            s3_tables: None,
        },
        // A record carrying a NESTED DOCUMENT: on offer in the structured rendering alone, and
        // still publishing the delimiters a caller may choose between.
        Row {
            sender: "Amazon ECS",
            service: "ecs",
            log_type: "ACTION_LOGS",
            resource_type: "cluster",
            destination_type: "S3",
            fields: &ECS_ACTION_FIELDS,
            not_delivered_by_default: &FIELDS_NOT_DELIVERED_BY_DEFAULT,
            formats: &["json"],
            suffix: Some((&ACCOUNT_SUFFIX_PATH_FIELDS, HOURLY_SUFFIX_PATH)),
            s3_tables: None,
        },
        Row {
            sender: "Amazon ECS",
            service: "ecs",
            log_type: "ACTION_LOGS",
            resource_type: "cluster",
            destination_type: "CWL",
            fields: &ECS_ACTION_FIELDS,
            not_delivered_by_default: &FIELDS_NOT_DELIVERED_BY_DEFAULT,
            formats: &["json"],
            suffix: None,
            s3_tables: None,
        },
        Row {
            sender: "Amazon ECS",
            service: "ecs",
            log_type: "ACTION_LOGS",
            resource_type: "cluster",
            destination_type: "FH",
            fields: &ECS_ACTION_FIELDS,
            not_delivered_by_default: &FIELDS_NOT_DELIVERED_BY_DEFAULT,
            formats: &["json"],
            suffix: None,
            s3_tables: None,
        },
        // A capability's logs are the CAPABILITY's own records.
        Row {
            sender: "Amazon EKS",
            service: "eks",
            log_type: "EKS_CAPABILITY_ARGOCD_COMMITSERVER_LOGS",
            resource_type: "argocd",
            destination_type: "S3",
            fields: &EKS_CAPABILITY_FIELDS,
            not_delivered_by_default: &FIELDS_NOT_DELIVERED_BY_DEFAULT,
            formats: &OBJECT_FORMATS,
            suffix: Some((&EKS_SUFFIX_PATH_FIELDS, HOURLY_SUFFIX_PATH)),
            s3_tables: None,
        },
        Row {
            sender: "Amazon EKS",
            service: "eks",
            log_type: "EKS_CAPABILITY_ACK_LOGS",
            resource_type: "ack",
            destination_type: "CWL",
            fields: &EKS_CAPABILITY_FIELDS,
            not_delivered_by_default: &FIELDS_NOT_DELIVERED_BY_DEFAULT,
            formats: &LOG_GROUP_FORMATS,
            suffix: None,
            s3_tables: None,
        },
        // A record every field of which is mandatory, with the S3 Tables datasource its sender
        // publishes, partitioned by the DAY.
        Row {
            sender: "Elastic Load Balancing",
            service: "elasticloadbalancing",
            log_type: "ALB_CONNECTION_LOGS",
            resource_type: "loadbalancer",
            destination_type: "S3",
            fields: &ALB_CONNECTION_FIELDS,
            not_delivered_by_default: &FIELDS_NOT_DELIVERED_BY_DEFAULT,
            formats: &OBJECT_FORMATS,
            suffix: Some((&ACCOUNT_SUFFIX_PATH_FIELDS, DAILY_SUFFIX_PATH)),
            s3_tables: Some(("aws_alb", "connection")),
        },
        // Another resource whose logs are vended as traces alone.
        Row {
            sender: "Amazon EventBridge",
            service: "events",
            log_type: "TRACES",
            resource_type: "event-busv2",
            destination_type: "XRAY",
            fields: &TRACE_FIELDS,
            not_delivered_by_default: &["resource_arn"],
            formats: &[],
            suffix: None,
            s3_tables: None,
        },
        // A sender that leaves its OWN name for the sending resource out of the default record
        // field list, delivered to a log group.
        Row {
            sender: "Amazon WorkMail",
            service: "workmail",
            log_type: "ACCESS_CONTROL_LOGS",
            resource_type: "organization",
            destination_type: "CWL",
            fields: &WORKMAIL_ACCESS_CONTROL_FIELDS,
            not_delivered_by_default: &["timestamp", "organization_id"],
            formats: &LOG_GROUP_FORMATS,
            suffix: None,
            s3_tables: None,
        },
        Row {
            sender: "Amazon WorkMail",
            service: "workmail",
            log_type: "ACCESS_CONTROL_LOGS",
            resource_type: "organization",
            destination_type: "S3",
            fields: &WORKMAIL_ACCESS_CONTROL_FIELDS,
            not_delivered_by_default: &["timestamp", "organization_id"],
            formats: &OBJECT_FORMATS,
            suffix: Some((&ACCOUNT_SUFFIX_PATH_FIELDS, HOURLY_SUFFIX_PATH)),
            s3_tables: None,
        },
        // A sender that delivers to a LOG GROUP ALONE and binds its records to an S3 Tables
        // datasource: no object layout is published for it, because it writes no objects, and a
        // delivery that names no record fields carries the configuration item alone.
        Row {
            sender: "Config",
            service: "config",
            log_type: "AWS_CONFIG_CONFIGURATION_ITEM_LOGS",
            resource_type: "configuration-recorder",
            destination_type: "CWL",
            fields: &CONFIG_FIELDS,
            not_delivered_by_default: &[
                "timestamp",
                "resourceArn",
                "resource_id",
                "event_timestamp",
            ],
            formats: &LOG_GROUP_FORMATS,
            suffix: None,
            s3_tables: Some(("aws_config", "configuration_item")),
        },
        // One record at two destination types: the record is the SENDER's whatever receives it,
        // and the object layout is published only where the delivery writes objects.
        Row {
            sender: "Amazon GameLift Servers",
            service: "gamelift",
            log_type: "QUEUE_PLACEMENT_LOGS",
            resource_type: "gamesessionqueue",
            destination_type: "S3",
            fields: &GAMELIFT_FIELDS,
            not_delivered_by_default: &FIELDS_NOT_DELIVERED_BY_DEFAULT,
            formats: &OBJECT_FORMATS,
            suffix: Some((&ACCOUNT_SUFFIX_PATH_FIELDS, HOURLY_SUFFIX_PATH)),
            s3_tables: None,
        },
        Row {
            sender: "Amazon GameLift Servers",
            service: "gamelift",
            log_type: "QUEUE_PLACEMENT_LOGS",
            resource_type: "gamesessionqueue",
            destination_type: "CWL",
            fields: &GAMELIFT_FIELDS,
            not_delivered_by_default: &FIELDS_NOT_DELIVERED_BY_DEFAULT,
            formats: &LOG_GROUP_FORMATS,
            suffix: None,
            s3_tables: None,
        },
        // A second kind of resource of a service that already vends another log type from another
        // kind of resource.
        Row {
            sender: "Amazon EC2",
            service: "ec2",
            log_type: "CONSOLE_LOGS",
            resource_type: "instance",
            destination_type: "S3",
            fields: &EC2_CONSOLE_FIELDS,
            not_delivered_by_default: &FIELDS_NOT_DELIVERED_BY_DEFAULT,
            formats: &OBJECT_FORMATS,
            suffix: Some((&ACCOUNT_SUFFIX_PATH_FIELDS, HOURLY_SUFFIX_PATH)),
            s3_tables: None,
        },
        Row {
            sender: "Amazon EC2",
            service: "ec2",
            log_type: "CONSOLE_LOGS",
            resource_type: "instance",
            destination_type: "CWL",
            fields: &EC2_CONSOLE_FIELDS,
            not_delivered_by_default: &FIELDS_NOT_DELIVERED_BY_DEFAULT,
            formats: &LOG_GROUP_FORMATS,
            suffix: None,
            s3_tables: None,
        },
        // A record whose instant is the millisecond the message was handled rather than a
        // record-ingestion timestamp.
        Row {
            sender: "Amazon EventBridge",
            service: "events",
            log_type: "INFO_LOGS",
            resource_type: "event-sourcev2",
            destination_type: "S3",
            fields: &EVENTS_EVENT_SOURCE_FIELDS,
            not_delivered_by_default: &FIELDS_NOT_DELIVERED_BY_DEFAULT,
            formats: &OBJECT_FORMATS,
            suffix: Some((&ACCOUNT_SUFFIX_PATH_FIELDS, HOURLY_SUFFIX_PATH)),
            s3_tables: None,
        },
        // Another sender whose vended traces go to the X-Ray destination ALONE, from a kind of
        // resource that vends nothing else.
        Row {
            sender: "Amazon Bedrock",
            service: "bedrock",
            log_type: "TRACES",
            resource_type: "project",
            destination_type: "XRAY",
            fields: &TRACE_FIELDS,
            not_delivered_by_default: &["resource_arn"],
            formats: &[],
            suffix: None,
            s3_tables: None,
        },
        // A kind of resource whose record carries fields the sender's other kinds of resource do
        // not: the schema is published per log type, not per service.
        Row {
            sender: "AutoLoop",
            service: "autoloop",
            log_type: "INFO_LOGS",
            resource_type: "datasyncengine",
            destination_type: "S3",
            fields: &AUTOLOOP_DATA_SYNC_FIELDS,
            not_delivered_by_default: &FIELDS_NOT_DELIVERED_BY_DEFAULT,
            formats: &OBJECT_FORMATS,
            suffix: Some((&ACCOUNT_SUFFIX_PATH_FIELDS, HOURLY_SUFFIX_PATH)),
            s3_tables: None,
        },
    ]
}

/// Every template the request's filters select, read page by page the way a client reads them.
///
/// Shared with the sibling suites that read the same catalogue off the wire, so one suite's
/// reading of a page is the reading every one of them asserts against.
pub(crate) async fn slice(logs: &Logs, filter: &Value) -> Vec<Value> {
    let mut templates: Vec<Value> = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let mut body = filter.clone();
        body["limit"] = json!(MAX_LIMIT);
        if let Some(token) = &token {
            body["nextToken"] = json!(token);
        }
        let response = logs.ok(DESCRIBE, &body).await;
        let page = response
            .get("configurationTemplates")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {filter}: the response carries configurationTemplates, got {response}"))
            .clone();
        templates.extend(page);
        match response.get("nextToken").and_then(Value::as_str) {
            Some(next) => token = Some(next.to_string()),
            None => break,
        }
    }
    templates
}

/// What identifies one reported template.
pub(crate) fn key_of(template: &Value) -> String {
    [
        member(template, "service"),
        member(template, "logType"),
        member(template, "resourceType"),
        member(template, "deliveryDestinationType"),
    ]
    .join("|")
}

/// One string member of a reported template, empty where the catalogue publishes none.
///
/// Shared with the sibling suites that read the same catalogue off the wire, so one suite's
/// reading of a member is the reading every one of them asserts against.
pub(crate) fn member(template: &Value, name: &str) -> String {
    template
        .get(name)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// Each published template under test is reported WHOLE as its sender publishes it.
#[tokio::test]
async fn each_published_template_carries_what_its_sender_publishes() {
    let logs = Logs::new();
    for row in rows() {
        let key = row.key();
        let case = format!("{} {key}", row.sender);
        let reported = slice(&logs, &json!({"service": row.service})).await;
        let template = reported
            .iter()
            .find(|template| key_of(template) == key)
            .unwrap_or_else(|| {
                let keys: Vec<String> = reported.iter().map(key_of).collect();
                panic!("case {case}: the catalogue publishes this template, got {keys:?}")
            });
        assert_eq!(
            *template,
            row.expected(),
            "case {case}: expected {}, got {template}",
            row.expected()
        );
    }
}

/// The trace destination is published a template by the log types whose SENDER delivers its
/// traces there and by no other, and every one of those templates carries the trace itself rather
/// than the sender's record of named fields.
#[tokio::test]
async fn the_trace_destination_is_published_for_the_traces_log_type_alone() {
    let logs = Logs::new();
    let traces = slice(&logs, &json!({"deliveryDestinationTypes": ["XRAY"]})).await;
    assert!(
        !traces.is_empty(),
        "the trace destination is published templates, got none"
    );
    let expected_mandatory = vec![TRACE_FIELD.to_string()];
    for template in &traces {
        let case = key_of(template);
        assert_eq!(
            template.get("logType").and_then(Value::as_str),
            Some("TRACES"),
            "case {case}: only a log type vended as traces is published for the trace destination"
        );
        // WHICH fields a sender allows around the trace is its own published data, so what every
        // trace template shares is that the trace is the one field a delivery may not drop.
        let mandatory: Vec<String> = template
            .get("allowedFields")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case}: a template carries allowedFields, got {template}"))
            .iter()
            .filter(|field| field.get("mandatory") == Some(&json!(true)))
            .map(|field| member(field, "name"))
            .collect();
        assert_eq!(
            mandatory, expected_mandatory,
            "case {case}: expected the trace as the one mandatory field, got {template}"
        );
        assert_eq!(
            template.get("allowedOutputFormats"),
            Some(&json!([])),
            "case {case}: no rendering of a record is on offer for a trace delivery, got {template}"
        );
        assert_eq!(
            template.get("allowedFieldDelimiters"),
            Some(&json!(DELIMITERS)),
            "case {case}: the delimiters a caller may choose between are published by every \
             template, the trace destination's included, got {template}"
        );
        let defaults = template
            .get("defaultDeliveryConfigValues")
            .unwrap_or_else(|| panic!("case {case}: a template carries defaults, got {template}"));
        assert_eq!(
            defaults.get("recordFields"),
            Some(&json!(TRACE_RECORD_FIELDS)),
            "case {case}: expected the default record fields {TRACE_RECORD_FIELDS:?}, got {defaults}"
        );
        assert_eq!(
            defaults.get("fieldDelimiter"),
            None,
            "case {case}: no default delimiter is published for a trace delivery, got {defaults}"
        );
    }

    // Every log type vended as traces publishes one where its sender delivers traces to that
    // destination.
    let all = slice(&logs, &json!({})).await;
    let trace_log_types: Vec<String> = all
        .iter()
        .filter(|template| template.get("logType").and_then(Value::as_str) == Some("TRACES"))
        .map(|template| {
            format!(
                "{}|{}",
                template
                    .get("service")
                    .and_then(Value::as_str)
                    .unwrap_or_default(),
                template
                    .get("resourceType")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
            )
        })
        .collect();
    let with_trace_destination: Vec<String> = traces
        .iter()
        .map(|template| {
            format!(
                "{}|{}",
                template
                    .get("service")
                    .and_then(Value::as_str)
                    .unwrap_or_default(),
                template
                    .get("resourceType")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
            )
        })
        .collect();
    // A trace template belongs to a log type vended as traces; which of those publish one is the
    // SENDER's published data, so a log type whose sender delivers the records of its traces to
    // the destinations that receive records publishes none.
    for sender in &with_trace_destination {
        assert!(
            trace_log_types.contains(sender),
            "case {sender}: a trace template belongs to a log type vended as traces, got {trace_log_types:?}"
        );
    }
}

/// The delimiters a caller may choose between are published for EVERY template, whatever
/// renderings its record is on offer in and whatever receives it; the delimiter a delivery that
/// names none is given is published where the destination receives a RECORD.
#[tokio::test]
async fn every_record_delivery_publishes_the_delimiters_whatever_its_renderings() {
    let logs = Logs::new();
    let templates = slice(&logs, &json!({})).await;
    assert!(
        templates.len() > MAX_LIMIT,
        "the whole catalogue is under test, got {} templates",
        templates.len()
    );
    let mut single_rendering = 0_usize;
    for template in &templates {
        let case = key_of(template);
        let receives_records =
            template.get("deliveryDestinationType").and_then(Value::as_str) != Some("XRAY");
        let formats = template
            .get("allowedOutputFormats")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case}: a template carries allowedOutputFormats, got {template}"));
        if receives_records && formats.len() == 1 {
            single_rendering = single_rendering.saturating_add(1);
        }
        let delimiters = template.get("allowedFieldDelimiters");
        let default_delimiter = template
            .get("defaultDeliveryConfigValues")
            .and_then(|defaults| defaults.get("fieldDelimiter"));
        assert_eq!(
            delimiters,
            Some(&json!(DELIMITERS)),
            "case {case}: expected the delimiters {DELIMITERS:?} on every template, got \
             {delimiters:?}"
        );
        assert_eq!(
            default_delimiter,
            receives_records
                .then(|| json!(DEFAULT_DELIMITER))
                .as_ref(),
            "case {case}: expected the default delimiter {DEFAULT_DELIMITER:?} exactly where the \
             destination receives a record, got {default_delimiter:?}"
        );
    }
    assert!(
        single_rendering > 0,
        "a log type on offer in ONE rendering is under test, got none of {} templates",
        templates.len()
    );
}
