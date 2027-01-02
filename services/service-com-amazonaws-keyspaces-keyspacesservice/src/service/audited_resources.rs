// SPDX-License-Identifier: CC0-1.0

//! The RESOURCE a control-plane call of this service acted on, as the record of that call names
//! it.
//!
//! A CloudTrail record reports the resources its call acted on as `(type, ARN)` pairs, and that
//! list is what joins a record to the thing it changed: a lookup by `ResourceName` or
//! `ResourceType` filters on it, a trail's advanced event selector can condition on
//! `resources.type`, and every consumer that reviews access per resource reads it. So a record
//! of a call that addressed ONE resource names that resource, and one that addressed a
//! collection names none.
//!
//! What a record of this service names, per class of call:
//!
//! * a keyspace call — its create, alter, drop and read — names the keyspace
//!   ([`KEYSPACE_RESOURCE_TYPE`]);
//! * a table call — its create, alter, drop, restore and reads — names the table
//!   ([`TABLE_RESOURCE_TYPE`]), which is the one Amazon Keyspaces type an advanced event
//!   selector admits in a `resources.type` condition;
//! * a user-defined type's create, drop and read names the KEYSPACE that holds the type,
//!   because that is the resource this API reports for a type: `CreateType`, `DeleteType` and
//!   `GetType` each answer with `keyspaceArn` and no operation of this service answers a type's
//!   own ARN, so a record naming one would name an ARN no caller ever saw;
//! * a call that addresses a resource by its ARN — the two tag operations and the tag read —
//!   names the resource that ARN names, under the type of the FORM it takes
//!   (`crate::state::parse_resource_arn`), a CDC stream included
//!   ([`STREAM_RESOURCE_TYPE`]);
//! * an enumeration names none: `ListKeyspaces`, `ListTables` and `ListTypes` address a
//!   collection rather than one resource.
//!
//! Every ARN is the one this service's own reader answers for that resource
//! (`crate::state::keyspace_arn`, `crate::state::table_arn`), so the ARN a record names is the
//! ARN the call itself returned. A request that names no resource at all — a member absent, or
//! carrying no text, or an ARN of no form this service has a resource for — names none rather
//! than one nothing resolves, which is the same fail-closed direction the sibling streams API
//! takes for its data events.

use serde_json::Value;
use service_common::management_events::{recorded_member_name, AuditedResource};

use crate::state::{keyspace_arn, parse_resource_arn, table_arn, ResourceRef};

/// The type a KEYSPACE is named by in a record's `resources`, which is the type
/// CloudFormation names an Amazon Keyspaces keyspace by.
pub const KEYSPACE_RESOURCE_TYPE: &str = "AWS::Cassandra::Keyspace";

/// The type a TABLE is named by in a record's `resources`, and in an advanced event selector's
/// `resources.type` field (the one Amazon Keyspaces type CloudTrail admits there, as
/// `service-com-amazonaws-cloudtrail-cloudtrail-20131101`'s own catalog of those types states).
pub const TABLE_RESOURCE_TYPE: &str = "AWS::Cassandra::Table";

/// The type a table's CDC STREAM is named by — the taggable resource a stream ARN addresses,
/// spelled as the sibling streams API spells it
/// (`service-com-amazonaws-keyspacesstreams-keyspacesstreams`'s own data-event records).
pub const STREAM_RESOURCE_TYPE: &str = "AWS::Cassandra::Stream";

/// How a request of one operation names the resource its call acts on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Addressed {
    /// The keyspace the `keyspaceName` member names.
    Keyspace,
    /// The table the `keyspaceName` and `tableName` members name.
    Table,
    /// The table a restore WRITES, which its own pair of members names.
    RestoredTable,
    /// The resource the `resourceArn` member names, whatever form that ARN takes.
    Arn,
}

/// The operations of this service whose records name a resource, each with the way its request
/// names it.
///
/// The ONE catalog: [`audited_resources`] resolves every call through it, and this crate's own
/// tests read it rather than a second copy, so an operation added here is covered by both. An
/// operation that is not here addresses a collection rather than one resource, and its record
/// names none.
pub const ADDRESSED_RESOURCES: &[(&str, Addressed)] = &[
    ("CreateKeyspace", Addressed::Keyspace),
    ("UpdateKeyspace", Addressed::Keyspace),
    ("DeleteKeyspace", Addressed::Keyspace),
    ("GetKeyspace", Addressed::Keyspace),
    // A user-defined type's calls name the keyspace this API reports for a type.
    ("CreateType", Addressed::Keyspace),
    ("DeleteType", Addressed::Keyspace),
    ("GetType", Addressed::Keyspace),
    ("CreateTable", Addressed::Table),
    ("UpdateTable", Addressed::Table),
    ("DeleteTable", Addressed::Table),
    ("GetTable", Addressed::Table),
    ("GetTableAutoScalingSettings", Addressed::Table),
    ("RestoreTable", Addressed::RestoredTable),
    ("TagResource", Addressed::Arn),
    ("UntagResource", Addressed::Arn),
    ("ListTagsForResource", Addressed::Arn),
];

/// How the request of `operation` names the resource its call acts on, or `None` for a call
/// whose record names none.
fn addressing(operation: &str) -> Option<Addressed> {
    ADDRESSED_RESOURCES
        .iter()
        .find(|(named, _)| *named == operation)
        .map(|(_, addressed)| *addressed)
}

/// The resources a call of `operation` acted on, read off the document its record carries and
/// placed in `region` — the pairs CloudTrail reports in the record's `resources`.
#[must_use]
pub fn audited_resources(
    operation: &str,
    request_parameters: &Value,
    region: &str,
) -> Vec<AuditedResource> {
    let named = match addressing(operation) {
        Some(Addressed::Keyspace) => member(request_parameters, "keyspaceName").map(|keyspace| {
            AuditedResource::new(KEYSPACE_RESOURCE_TYPE, keyspace_arn(region, &keyspace))
        }),
        Some(Addressed::Table) => {
            addressed_table(request_parameters, region, "keyspaceName", "tableName")
        }
        Some(Addressed::RestoredTable) => addressed_table(
            request_parameters,
            region,
            "targetKeyspaceName",
            "targetTableName",
        ),
        Some(Addressed::Arn) => member(request_parameters, "resourceArn").and_then(named_by_arn),
        None => None,
    };
    named.into_iter().collect()
}

/// The table the members `keyspace_member` and `table_member` name, in `region`.
fn addressed_table(
    request_parameters: &Value,
    region: &str,
    keyspace_member: &str,
    table_member: &str,
) -> Option<AuditedResource> {
    let keyspace = member(request_parameters, keyspace_member)?;
    let table = member(request_parameters, table_member)?;
    Some(AuditedResource::new(
        TABLE_RESOURCE_TYPE,
        table_arn(region, &keyspace, &table),
    ))
}

/// The resource `resource_arn` names, under the type of the form it takes, or `None` for an
/// ARN this service has no resource form for.
///
/// The ARN is reported exactly as the request carried it: it IS the resource's name, and a
/// re-rendered one could name a different Region or account than the caller addressed.
fn named_by_arn(resource_arn: String) -> Option<AuditedResource> {
    let resource_type = match parse_resource_arn(&resource_arn)? {
        ResourceRef::Keyspace { .. } => KEYSPACE_RESOURCE_TYPE,
        ResourceRef::Table { .. } => TABLE_RESOURCE_TYPE,
        ResourceRef::Stream { .. } => STREAM_RESOURCE_TYPE,
    };
    Some(AuditedResource::new(resource_type, resource_arn))
}

/// The text a record's `request_parameters` carries at the modelled member `name`, as the
/// request wrote it.
fn member(request_parameters: &Value, name: &str) -> Option<String> {
    request_parameters
        .get(recorded_member_name(name))
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(ToString::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    use serde_json::json;

    /// The Region every call below is served in, and so the Region the resources it names are
    /// placed in.
    const REGION: &str = "us-west-2";

    /// The resources as the `<type> <arn>` pairs they name — the SET of them, which is what the
    /// rule is about.
    fn named(resources: &[AuditedResource]) -> Vec<String> {
        resources
            .iter()
            .map(|resource| format!("{} {}", resource.resource_type, resource.resource_name))
            .collect()
    }

    /// The pairs `expected` names, in the same rendering.
    fn pairs(expected: &[(&str, String)]) -> Vec<String> {
        expected
            .iter()
            .map(|(resource_type, arn)| format!("{resource_type} {arn}"))
            .collect()
    }

    /// One row of the table below: the case, the operation, the document its record carries,
    /// and the `(type, ARN)` pairs that record must name.
    type Row = (
        &'static str,
        &'static str,
        Value,
        Vec<(&'static str, String)>,
    );

    /// RULE: a record names the resource its call addressed, by the ARN this API reports for
    /// that resource and under that resource's own type; a call that addresses a collection,
    /// or that names no resource at all, names none.
    ///
    /// The rows span what the rule generalises over: each kind of resource (keyspace, table,
    /// user-defined type, CDC stream), each class of call over it (create, alter, drop,
    /// restore, read, tag), each FORM a request names a resource in (the member pair, the
    /// restore's own pair, an ARN), the enumerations, and every way a request can name no
    /// resource.
    #[test]
    fn a_record_names_the_resource_its_call_addressed() {
        let keyspace = keyspace_arn(REGION, "shop");
        let table = table_arn(REGION, "shop", "orders");
        let stream = format!("{table}/stream/2026-01-01T00:00:00.000");

        let rows: Vec<Row> = vec![
            (
                "a keyspace created",
                "CreateKeyspace",
                json!({"keyspaceName": "shop", "tags": [{"key": "env", "value": "prod"}]}),
                vec![(KEYSPACE_RESOURCE_TYPE, keyspace.clone())],
            ),
            (
                "a keyspace altered",
                "UpdateKeyspace",
                json!({"keyspaceName": "shop"}),
                vec![(KEYSPACE_RESOURCE_TYPE, keyspace.clone())],
            ),
            (
                "a keyspace dropped",
                "DeleteKeyspace",
                json!({"keyspaceName": "shop"}),
                vec![(KEYSPACE_RESOURCE_TYPE, keyspace.clone())],
            ),
            (
                "a keyspace read",
                "GetKeyspace",
                json!({"keyspaceName": "shop"}),
                vec![(KEYSPACE_RESOURCE_TYPE, keyspace.clone())],
            ),
            (
                "a table created",
                "CreateTable",
                json!({"keyspaceName": "shop", "tableName": "orders"}),
                vec![(TABLE_RESOURCE_TYPE, table.clone())],
            ),
            (
                "a table altered",
                "UpdateTable",
                json!({"keyspaceName": "shop", "tableName": "orders"}),
                vec![(TABLE_RESOURCE_TYPE, table.clone())],
            ),
            (
                "a table dropped",
                "DeleteTable",
                json!({"keyspaceName": "shop", "tableName": "orders"}),
                vec![(TABLE_RESOURCE_TYPE, table.clone())],
            ),
            (
                "a table read",
                "GetTable",
                json!({"keyspaceName": "shop", "tableName": "orders"}),
                vec![(TABLE_RESOURCE_TYPE, table.clone())],
            ),
            (
                "a table's scaling settings read",
                "GetTableAutoScalingSettings",
                json!({"keyspaceName": "shop", "tableName": "orders"}),
                vec![(TABLE_RESOURCE_TYPE, table.clone())],
            ),
            (
                "a table restored, which names the table the restore WROTE",
                "RestoreTable",
                json!({
                    "sourceKeyspaceName": "shop",
                    "sourceTableName": "archive",
                    "targetKeyspaceName": "shop",
                    "targetTableName": "orders",
                }),
                vec![(TABLE_RESOURCE_TYPE, table.clone())],
            ),
            (
                "a type created, which names the keyspace this API reports for a type",
                "CreateType",
                json!({"keyspaceName": "shop", "typeName": "address"}),
                vec![(KEYSPACE_RESOURCE_TYPE, keyspace.clone())],
            ),
            (
                "a type dropped",
                "DeleteType",
                json!({"keyspaceName": "shop", "typeName": "address"}),
                vec![(KEYSPACE_RESOURCE_TYPE, keyspace.clone())],
            ),
            (
                "a type read",
                "GetType",
                json!({"keyspaceName": "shop", "typeName": "address"}),
                vec![(KEYSPACE_RESOURCE_TYPE, keyspace.clone())],
            ),
            (
                "a keyspace tagged by its ARN",
                "TagResource",
                json!({"resourceArn": keyspace, "tags": [{"key": "team", "value": "a"}]}),
                vec![(KEYSPACE_RESOURCE_TYPE, keyspace.clone())],
            ),
            (
                "a table untagged by its ARN",
                "UntagResource",
                json!({"resourceArn": table, "tags": [{"key": "team", "value": "a"}]}),
                vec![(TABLE_RESOURCE_TYPE, table.clone())],
            ),
            (
                "a CDC stream's tags read by its ARN",
                "ListTagsForResource",
                json!({"resourceArn": stream}),
                vec![(STREAM_RESOURCE_TYPE, stream.clone())],
            ),
            (
                "an enumeration of the account's keyspaces",
                "ListKeyspaces",
                json!({}),
                Vec::new(),
            ),
            (
                "an enumeration of a keyspace's tables",
                "ListTables",
                json!({"keyspaceName": "shop"}),
                Vec::new(),
            ),
            (
                "an enumeration of a keyspace's types",
                "ListTypes",
                json!({"keyspaceName": "shop"}),
                Vec::new(),
            ),
            (
                "a table call carrying no table",
                "CreateTable",
                json!({"keyspaceName": "shop"}),
                Vec::new(),
            ),
            (
                "a keyspace call carrying no name",
                "GetKeyspace",
                json!({}),
                Vec::new(),
            ),
            (
                "a member carrying no text",
                "GetKeyspace",
                json!({"keyspaceName": ""}),
                Vec::new(),
            ),
            (
                "a member carrying a value of another type",
                "GetKeyspace",
                json!({"keyspaceName": 7}),
                Vec::new(),
            ),
            (
                "an ARN of no Amazon Keyspaces resource form",
                "TagResource",
                json!({"resourceArn": "arn:aws:cassandra:us-west-2:000000000000:/nothing"}),
                Vec::new(),
            ),
            (
                "an ARN of another service",
                "TagResource",
                json!({"resourceArn": "arn:aws:s3:::bucket"}),
                Vec::new(),
            ),
            (
                "an operation of no such name",
                "NoSuchOperation",
                json!({"keyspaceName": "shop"}),
                Vec::new(),
            ),
        ];

        for (case, operation, request_parameters, expected) in rows {
            let actual = audited_resources(operation, &request_parameters, REGION);
            assert_eq!(
                named(&actual),
                pairs(&expected),
                "case {case:?}: expected the record to name {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: every operation the catalog names reports exactly one resource, of the type the
    /// way its request addresses that resource implies — so the type a consumer filters on is
    /// the resource's own, for every operation of this service that addresses one.
    #[test]
    fn every_catalogued_operation_names_a_resource_of_its_type() {
        // One request carrying every way a catalogued operation can name its resource: each row
        // reads the members its own addressing names, and the ARN form here is a table's.
        let request = json!({
            "keyspaceName": "shop",
            "tableName": "orders",
            "targetKeyspaceName": "shop",
            "targetTableName": "orders",
            "resourceArn": table_arn(REGION, "shop", "orders"),
        });
        for (operation, addressed) in ADDRESSED_RESOURCES {
            let expected = match addressed {
                Addressed::Keyspace => KEYSPACE_RESOURCE_TYPE,
                // Including the ARN row, whose request names a table above.
                Addressed::Table | Addressed::RestoredTable | Addressed::Arn => {
                    TABLE_RESOURCE_TYPE
                }
            };
            let actual = audited_resources(operation, &request, REGION);
            assert_eq!(
                actual
                    .first()
                    .map(|resource| resource.resource_type.as_str()),
                Some(expected),
                "case {operation:?}: expected one {expected} resource, got {actual:?}"
            );
            assert_eq!(
                actual.len(),
                1,
                "case {operation:?}: expected exactly one resource, got {actual:?}"
            );
        }
    }
}
