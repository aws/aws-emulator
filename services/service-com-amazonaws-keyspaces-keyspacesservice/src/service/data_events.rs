// SPDX-License-Identifier: CC0-1.0

//! This front door's DATA leg: the `SELECT` a control-plane READ runs over this service's own
//! catalog, which CloudTrail records as an event of the `Data` category rather than as a
//! management event.
//!
//! Amazon Keyspaces answers a read of what the account holds out of the catalog it publishes as
//! CQL — `SELECT * FROM system_schema_mcs.keyspaces`, `… .tables` and the sibling views
//! ([`super::recorded_cql::CATALOG_KEYSPACE`]) — so one such API call is TWO records, joined by
//! the request id the caller was answered under:
//!
//! * the API call itself, a management event of the account recorded in event history where
//!   `LookupEvents` reports it ([`super::management_events`]); and
//! * the statement it ran, a DATA event of the catalog TABLE it read. A data event is in no
//!   event history ("data events are not logged by default when you create a trail", and a
//!   lookup serves management and Insights events), is not published onto the default event bus,
//!   and is delivered to a trail's BUCKET only while one of that trail's advanced event selectors
//!   admits it — which such a selector states by naming the `Data` category and the TYPE of the
//!   resource the call acted on ([`super::audited_resources::TABLE_RESOURCE_TYPE`]), and may
//!   narrow further by that resource's ARN.
//!
//! This module is the two things that are THIS service's: the record of that statement
//! ([`hold_select_of`]) and the delivery of one record into the account's trails
//! ([`KeyspacesDataEvents`]). Which operations read a catalog view at all is stated once, beside
//! the statements every other call runs ([`super::recorded_cql::catalog_view`]).
//!
//! A statement a CLIENT runs over this service's Cassandra endpoint (`crate::state::cql_plane`)
//! is served by that plane and not through this front door, so nothing here is recorded for one.

use std::sync::Arc;
use std::time::SystemTime;

use service_common::data_events::DataEventDelivery;
use service_common::management_events::{AuditedResource, ServedApiCall};
use service_common::trail_log_files::DeliveredLogFile;

/// Hold the record of the `SELECT` the read `call` ran ([`select_of`]), until the response that
/// answers the call exists — which is the only moment the id the caller was answered under, and so
/// the record's `requestID`, is known
/// ([`service_common::data_events::hold_data_event`]). A call that ran no such statement holds
/// nothing.
pub fn hold_select_of(call: &ServedApiCall) {
    let Some(select) = select_of(call) else {
        return;
    };
    service_common::data_events::hold_data_event(select, SystemTime::now());
}

/// The record of the `SELECT` the read `call` ran, or `None` for a call that ran none.
///
/// Built FROM the management record of the same call, so the two report one caller, one Region,
/// one account and one session, and differ in exactly what the class of event differs in: the
/// statement's own name, the catalog table it read as the event's one resource, and that
/// statement beside the members the call was dispatched with.
///
/// `None` for a call that ran no such statement: one that CHANGES what the account holds (its
/// statement is a data-definition one, reported on its management record), and one this service
/// answered before any handler ran, which reached no catalog at all — a record carrying no
/// `requestParameters` is exactly that call
/// ([`service_common::management_events::recorded_request_parameters`]).
#[must_use]
pub fn select_of(call: &ServedApiCall) -> Option<ServedApiCall> {
    if !call.request_parameters.is_object() {
        return None;
    }
    // The operation that served the call, read off the management record: a READ is recorded
    // under the operation's own modelled name, the statement renaming applying to the calls that
    // run a data-definition statement ([`super::recorded_cql::recorded_event_name`]).
    let operation = call.event_name.as_str();
    let view = super::recorded_cql::catalog_view(operation)?;
    let statement = super::recorded_cql::select_statement(operation, &call.request_parameters)?;
    let mut select = call.clone();
    select.event_name = super::recorded_cql::SELECT_STATEMENT_NAME.to_string();
    // The catalog table the statement read, which is what a trail's selector selects this event
    // by — a table of this account's own Region, named the way every table of this service is
    // ([`crate::state::table_arn`]).
    select.resources = vec![AuditedResource::new(
        super::audited_resources::TABLE_RESOURCE_TYPE,
        crate::state::table_arn(
            &call.aws_region,
            super::recorded_cql::CATALOG_KEYSPACE,
            view,
        ),
    )];
    select.request_parameters =
        reported_with_statement(call.request_parameters.clone(), statement);
    // What the call ANSWERED is the API call's own, reported on its management record: this
    // record reports the statement that was run on the caller's behalf, and a read's answer is
    // the state it reported.
    select.response_elements = None;
    // The statement itself was answered: a `SELECT` over the catalog answers the rows it matched,
    // and what the control plane makes of an empty answer — a resource the account does not hold
    // — is the API call's outcome, carried by the management record of that call.
    select.error_code = None;
    select.error_message = None;
    Some(select)
}

/// The document the data event reports, with the `SELECT` the call ran added to the members the
/// call was dispatched with, under the member a Keyspaces record carries a statement at
/// ([`super::recorded_cql::RAW_QUERY_MEMBER`]) — the same member the management record of a
/// schema change carries its own statement at.
fn reported_with_statement(rendered: serde_json::Value, statement: String) -> serde_json::Value {
    let mut reported = rendered;
    match reported.as_object_mut() {
        Some(members) => {
            members.insert(
                super::recorded_cql::RAW_QUERY_MEMBER.to_string(),
                serde_json::Value::String(statement),
            );
            reported
        }
        // An input that rendered to no document at all carries the statement alone: there are no
        // members to add it to.
        None => serde_json::json!({ super::recorded_cql::RAW_QUERY_MEMBER: statement }),
    }
}

/// What this service contributes to the delivery of one of its data events: the log files the
/// account's trails deliver it as.
///
/// Holds the shared engine — the trails the delivery is decided by are read from CloudTrail's own
/// registry in that engine — so it is generic over the engine type exactly as the service is.
pub struct KeyspacesDataEvents<Eng> {
    engine: Arc<Eng>,
}

impl<Eng: Send + Sync + 'static> KeyspacesDataEvents<Eng> {
    /// Build the deliverer from the shared engine.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: Send + Sync + 'static> DataEventDelivery for KeyspacesDataEvents<Eng> {
    fn delivered(
        &self,
        call: ServedApiCall,
        served_at: SystemTime,
        answered_as: &str,
    ) -> Vec<DeliveredLogFile> {
        // Decided against the trails of the account that are logging AS THIS CALL IS SERVED, read
        // from CloudTrail's own registry through the one shared seam — so a trail whose selectors
        // were replaced a moment ago decides this call by its new set.
        ::service_common::delivering_trails::data_event_log_files(
            &*self.engine,
            call,
            served_at,
            answered_as,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use serde_json::{json, Value};
    use service_common::data_events::{
        DataEventFieldSelector, DataEventSelector, EVENT_CATEGORY_FIELD, RESOURCES_TYPE_FIELD,
    };
    use service_common::management_events::{
        data_event_log_files_of, DeliveringTrail, ManagementEventClass, EVENT_CATEGORY_DATA,
        PRINCIPAL_TYPE_IAM_USER,
    };

    /// The Region every call below was served in, and the Region the trail is homed in.
    const REGION: &str = "us-west-2";

    /// The id the caller of the call below was answered under, which joins the two records of
    /// that one call.
    const REQUEST_ID: &str = "11111111-2222-3333-4444-555555555555";

    /// The management record of one served call, as the shared recorder builds it: everything
    /// below reads the fields this module derives a data event from.
    fn served(operation: &str, request_parameters: Value) -> ServedApiCall {
        ServedApiCall {
            event_name: operation.to_string(),
            event_source: super::super::management_events::EVENT_SOURCE.to_string(),
            aws_region: REGION.to_string(),
            read_only: true,
            access_key_id: Some("AKIDEXAMPLE".to_string()),
            user_name: None,
            principal_type: PRINCIPAL_TYPE_IAM_USER.to_string(),
            principal_id: None,
            identity_provider: None,
            invoked_by: None,
            session: None,
            account_id: ::engine::emulator_account_id().to_string(),
            user_agent: None,
            transport: None,
            resources: Vec::new(),
            request_parameters,
            response_elements: None,
            additional_event_data: None,
            error_code: None,
            error_message: None,
        }
    }

    /// The catalog table a record names, as the `<type> <ARN>` pair CloudTrail identifies a
    /// resource by.
    fn named_catalog_table(view: &str) -> String {
        format!(
            "{} {}",
            super::super::audited_resources::TABLE_RESOURCE_TYPE,
            crate::state::table_arn(REGION, super::super::recorded_cql::CATALOG_KEYSPACE, view)
        )
    }

    /// The resources a record names, as those same pairs.
    fn named(resources: &[AuditedResource]) -> Vec<String> {
        resources
            .iter()
            .map(|resource| format!("{} {}", resource.resource_type, resource.resource_name))
            .collect()
    }

    /// RULE: a call that REPORTS what the account holds was answered by running a `SELECT` over
    /// this service's published catalog, and that statement is a data event named `Select`,
    /// carrying the catalog table it read as its one resource and the statement beside the
    /// members the call was dispatched with; a call that runs no such statement is no data event
    /// at all.
    ///
    /// The rows span what the rule generalises over: each class of resource a read reports
    /// (keyspace, table, type, auto scaling settings, tags), a read of ONE resource against an
    /// enumeration of many, the two forms a read addresses its resource in (by name and by ARN),
    /// a call that CHANGES what the account holds, and a call answered before any handler ran.
    #[test]
    fn a_read_is_the_select_it_ran_over_this_services_catalog() {
        let table_arn = crate::state::table_arn(REGION, "shop", "orders");
        /// One row: the case, the management record of the served call, and the catalog view its
        /// statement read with the statement itself — `None` for a call that runs none.
        type Row = (&'static str, ServedApiCall, Option<(&'static str, &'static str)>);
        let rows: Vec<Row> = vec![
            (
                "a read of one keyspace",
                served("GetKeyspace", json!({"keyspaceName": "shop"})),
                Some((
                    "keyspaces",
                    "SELECT * FROM \"system_schema_mcs\".\"keyspaces\" \
                     WHERE \"keyspace_name\" = 'shop'",
                )),
            ),
            (
                "an enumeration of every keyspace",
                served("ListKeyspaces", json!({})),
                Some((
                    "keyspaces",
                    "SELECT * FROM \"system_schema_mcs\".\"keyspaces\"",
                )),
            ),
            (
                "a read of one table",
                served(
                    "GetTable",
                    json!({"keyspaceName": "shop", "tableName": "orders"}),
                ),
                Some((
                    "tables",
                    "SELECT * FROM \"system_schema_mcs\".\"tables\" \
                     WHERE \"keyspace_name\" = 'shop' AND \"table_name\" = 'orders'",
                )),
            ),
            (
                "an enumeration of one keyspace's tables",
                served("ListTables", json!({"keyspaceName": "shop"})),
                Some((
                    "tables",
                    "SELECT * FROM \"system_schema_mcs\".\"tables\" \
                     WHERE \"keyspace_name\" = 'shop'",
                )),
            ),
            (
                "a read of one user-defined type",
                served(
                    "GetType",
                    json!({"keyspaceName": "shop", "typeName": "address"}),
                ),
                Some((
                    "types",
                    "SELECT * FROM \"system_schema_mcs\".\"types\" \
                     WHERE \"keyspace_name\" = 'shop' AND \"type_name\" = 'address'",
                )),
            ),
            (
                "a read of a table's auto scaling settings",
                served(
                    "GetTableAutoScalingSettings",
                    json!({"keyspaceName": "shop", "tableName": "orders"}),
                ),
                Some((
                    "autoscaling",
                    "SELECT * FROM \"system_schema_mcs\".\"autoscaling\" \
                     WHERE \"keyspace_name\" = 'shop' AND \"table_name\" = 'orders'",
                )),
            ),
            (
                "a read of the tags of a resource addressed by its ARN",
                served("ListTagsForResource", json!({"resourceArn": table_arn})),
                Some((
                    "tags",
                    "SELECT * FROM \"system_schema_mcs\".\"tags\" \
                     WHERE \"keyspace_name\" = 'shop' AND \"table_name\" = 'orders'",
                )),
            ),
            (
                "a create, which ran a data-definition statement instead",
                served("CreateKeyspace", json!({"keyspaceName": "shop"})),
                None,
            ),
            (
                "a call answered before any handler ran",
                served("GetKeyspace", Value::Null),
                None,
            ),
        ];
        for (case, call, expected) in rows {
            let select = select_of(&call);
            let Some((view, statement)) = expected else {
                assert!(
                    select.is_none(),
                    "case {case:?}: expected no data event at all, got {:?}",
                    select.map(|select| select.request_parameters)
                );
                continue;
            };
            let select = select.unwrap_or_else(|| panic!("case {case:?}: expected a data event"));
            assert_eq!(
                select.event_name,
                super::super::recorded_cql::SELECT_STATEMENT_NAME,
                "case {case:?}: expected the statement's own name, got {:?}",
                select.event_name
            );
            assert_eq!(
                named(&select.resources),
                vec![named_catalog_table(view)],
                "case {case:?}: expected the catalog table {view:?} named, got {:?}",
                select.resources
            );
            assert_eq!(
                select.request_parameters[super::super::recorded_cql::RAW_QUERY_MEMBER],
                json!(statement),
                "case {case:?}: expected the statement {statement:?}, got {}",
                select.request_parameters
            );
            assert!(
                select.read_only,
                "case {case:?}: a read's statement only reports, got {select:?}"
            );
        }
    }

    /// RULE: the data event of a read is delivered into the bucket of every trail whose advanced
    /// event selectors admit it — the `Data` category, the table resource type and the statement's
    /// event name — and into no other, carrying the id the CALLER was answered under so the
    /// client holding a response finds the log file of its own call.
    ///
    /// The rows differ along which field a trail's selector pins and which value it pins it to,
    /// which is what decides whether that trail receives the record at all.
    #[test]
    fn the_select_reaches_the_trail_whose_selectors_admit_it() {
        let call = served("GetKeyspace", json!({"keyspaceName": "shop"}));
        let select = select_of(&call).expect("a read holds a data event");
        let trails = vec![
            trail("admitting", vec![
                equals(EVENT_CATEGORY_FIELD, EVENT_CATEGORY_DATA),
                equals(
                    RESOURCES_TYPE_FIELD,
                    super::super::audited_resources::TABLE_RESOURCE_TYPE,
                ),
                equals("eventName", super::super::recorded_cql::SELECT_STATEMENT_NAME),
            ]),
            trail("another-resource-type", vec![
                equals(EVENT_CATEGORY_FIELD, EVENT_CATEGORY_DATA),
                equals(RESOURCES_TYPE_FIELD, "AWS::S3::Object"),
            ]),
            trail("another-event-name", vec![
                equals(EVENT_CATEGORY_FIELD, EVENT_CATEGORY_DATA),
                equals(
                    RESOURCES_TYPE_FIELD,
                    super::super::audited_resources::TABLE_RESOURCE_TYPE,
                ),
                equals("eventName", "Insert"),
            ]),
        ];
        let delivered = data_event_log_files_of(
            &trails,
            select,
            ::std::time::SystemTime::now(),
            REQUEST_ID,
        );
        let buckets: Vec<String> = delivered.iter().map(|file| file.bucket.clone()).collect();
        assert_eq!(
            buckets,
            vec!["admitting".to_string()],
            "expected only the trail whose selectors admit the statement, got {buckets:?}"
        );
        let record = delivered
            .first()
            .and_then(|file| file.records.first())
            .expect("the admitting trail holds one record");
        for (member, expected) in [
            (
                "eventName",
                json!(super::super::recorded_cql::SELECT_STATEMENT_NAME),
            ),
            (
                "eventSource",
                json!(super::super::management_events::EVENT_SOURCE),
            ),
            ("eventCategory", json!(EVENT_CATEGORY_DATA)),
            ("managementEvent", json!(false)),
            ("readOnly", json!(true)),
            ("awsRegion", json!(REGION)),
            (
                "recipientAccountId",
                json!(::engine::emulator_account_id()),
            ),
            ("requestID", json!(REQUEST_ID)),
        ] {
            assert_eq!(
                record[member], expected,
                "expected {member} {expected}, got {record}"
            );
        }
        assert!(
            record.get("errorCode").is_none(),
            "a statement that was answered carries no errorCode, got {record}"
        );
    }

    /// One trail of the account, delivering into the bucket of its own name while `fields` admit
    /// an event.
    fn trail(bucket: &str, fields: Vec<DataEventFieldSelector>) -> DeliveringTrail {
        DeliveringTrail {
            trail_arn: format!("arn:aws:cloudtrail:{REGION}:000000000000:trail/{bucket}"),
            home_region: REGION.to_string(),
            s3_bucket_name: bucket.to_string(),
            s3_key_prefix: None,
            multi_region: false,
            global_service_events: false,
            management_events: false,
            event_class: ManagementEventClass::All,
            management_event_selectors: Vec::new(),
            data_event_selectors: vec![DataEventSelector {
                field_selectors: fields,
            }],
        }
    }

    /// One field selector stating `Equals` over one value, which is the only operator the
    /// category and the resource type take.
    fn equals(field: &str, value: &str) -> DataEventFieldSelector {
        DataEventFieldSelector {
            field: field.to_string(),
            equals: vec![value.to_string()],
            ..DataEventFieldSelector::default()
        }
    }
}
