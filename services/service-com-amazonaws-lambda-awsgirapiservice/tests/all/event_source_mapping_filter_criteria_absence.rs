// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHEN an event source mapping reports a `FilterCriteria` member at all,
//! across every operation that answers an `EventSourceMappingConfiguration`.
//!
//! RULE: `FilterCriteria` is "an object that defines the filter criteria that determine whether
//! Lambda should process an event" and `FilterCriteria$Filters` is "a list of filters"
//! (`smithy_query(query="shape", shape="FilterCriteria,FilterList")`, neither member required
//! and no minimum on the list), so what the member reports is the filters a mapping CARRIES: a
//! mapping carrying at least one filter reports them as stated, and a mapping carrying none —
//! asked for with criteria stating no `Filters` at all, or with a `Filters` list holding none,
//! which is what "to delete the filter criteria, specify an empty FilterCriteria object"
//! (`UpdateEventSourceMapping$FilterCriteria`) leaves behind — reports the member NOT AT ALL,
//! rather than a structure holding an empty list. The rule holds for every reader of the
//! mapping, because they all report the same stored record: the create, the update, the read,
//! the listing and the delete.
//!
//! Every row drives real HTTP requests through the router and reads the mapping back, so a
//! member that is answered but not stored, or stored but not answered, fails here. The rows
//! differ along what the rule generalises over: the criteria a request states (absent, an
//! object stating no list, a list holding no filter, a list holding a filter with no pattern,
//! one pattern, and several), which is also what makes each of them carried or not.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::event_source_mappings::{
    call, create_function, create_mapping, create_request, get_mapping, given_enabled_mapping,
    list_mappings, router_on, Answer, MAPPINGS_URI, QUEUE_SOURCE,
};

/// A pattern written in the event-pattern language `Filter$Pattern` carries.
const ONE_PATTERN: &str = r#"{"body":{"kind":["order"]}}"#;

/// A second such pattern, so a row can carry more than one filter.
const ANOTHER_PATTERN: &str = r#"{"body":{"kind":["refund"]}}"#;

/// One row: the criteria a request states, and what every reader of the mapping must then
/// report for the member — `None` for criteria that carry no filter at all.
struct Row {
    case: &'static str,
    stated: Option<Value>,
    reported: Option<Value>,
}

/// The table. The rows span the criteria forms a request can state, from the ones that carry no
/// filter (and so leave the mapping with no criteria) to the ones that carry one or more.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "no FilterCriteria member at all",
            stated: None,
            reported: None,
        },
        Row {
            case: "criteria stating no Filters",
            stated: Some(json!({})),
            reported: None,
        },
        Row {
            case: "a Filters list holding no filter",
            stated: Some(json!({ "Filters": [] })),
            reported: None,
        },
        Row {
            case: "a Filters list holding one filter that states no pattern",
            stated: Some(json!({ "Filters": [{}] })),
            reported: Some(json!({ "Filters": [{}] })),
        },
        Row {
            case: "one pattern",
            stated: Some(json!({ "Filters": [{ "Pattern": ONE_PATTERN }] })),
            reported: Some(json!({ "Filters": [{ "Pattern": ONE_PATTERN }] })),
        },
        Row {
            case: "two patterns, in the order they were stated",
            stated: Some(json!({
                "Filters": [{ "Pattern": ONE_PATTERN }, { "Pattern": ANOTHER_PATTERN }],
            })),
            reported: Some(json!({
                "Filters": [{ "Pattern": ONE_PATTERN }, { "Pattern": ANOTHER_PATTERN }],
            })),
        },
    ]
}

/// `DeleteEventSourceMapping` on the mapping `uuid` names.
async fn delete_mapping(router: &MultiServiceRouter, uuid: &str) -> Answer {
    call(
        router,
        "DELETE",
        &format!("{MAPPINGS_URI}/{uuid}"),
        &Value::Null,
    )
    .await
}

/// `UpdateEventSourceMapping` on the mapping `uuid` names.
async fn update_mapping(router: &MultiServiceRouter, uuid: &str, body: &Value) -> Answer {
    call(router, "PUT", &format!("{MAPPINGS_URI}/{uuid}"), body).await
}

/// Assert that `answer` reports exactly `expected` for the member, naming the case and what it
/// answered instead.
fn assert_reports(case: &str, label: &str, answer: &Answer, expected: Option<&Value>) {
    let reported = answer.json().get("FilterCriteria").cloned();
    assert_eq!(
        reported.as_ref(),
        expected,
        "case {case:?}: {label} must report {expected:?} for FilterCriteria, got {}",
        answer.text()
    );
}

/// Every row: the create, the read and the listing report the member exactly when the mapping
/// carries a filter, and the delete reports the same record on its way out.
#[tokio::test]
async fn every_reader_reports_the_member_only_for_criteria_carrying_a_filter() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    for (index, row) in rows().iter().enumerate() {
        let case = row.case;
        let function = format!("esm-criteria-absence-{index}");
        create_function(&router, &function).await;
        let extras = match &row.stated {
            Some(stated) => json!({ "FilterCriteria": stated }),
            None => json!({}),
        };
        let created = create_mapping(
            &router,
            &create_request(&function, Some(QUEUE_SOURCE), &extras),
        )
        .await;
        assert_eq!(
            created.status,
            202,
            "case {case:?}: CreateEventSourceMapping must answer 202, got {} {}",
            created.status,
            created.text()
        );
        assert_reports(case, "the create", &created, row.reported.as_ref());

        let uuid = created
            .string("UUID")
            .unwrap_or_else(|| panic!("case {case:?}: no UUID in {}", created.text()));

        let read = get_mapping(&router, &uuid).await;
        assert_eq!(
            read.status,
            200,
            "case {case:?}: GetEventSourceMapping must answer 200, got {} {}",
            read.status,
            read.text()
        );
        assert_reports(case, "the read", &read, row.reported.as_ref());

        let listed = list_mappings(&router, &format!("FunctionName={function}")).await;
        let entry = listed
            .mappings()
            .into_iter()
            .find(|mapping| mapping.get("UUID").and_then(Value::as_str) == Some(uuid.as_str()))
            .unwrap_or_else(|| panic!("case {case:?}: the listing omits {uuid}: {}", listed.text()));
        assert_eq!(
            entry.get("FilterCriteria"),
            row.reported.as_ref(),
            "case {case:?}: the listing must report {:?} for FilterCriteria, got {}",
            row.reported,
            listed.text()
        );

        let deleted = delete_mapping(&router, &uuid).await;
        assert_eq!(
            deleted.status,
            202,
            "case {case:?}: DeleteEventSourceMapping must answer 202, got {} {}",
            deleted.status,
            deleted.text()
        );
        assert_reports(case, "the delete", &deleted, row.reported.as_ref());
    }
}

/// Every row: an update that leaves a mapping carrying no filter answers with no member and is
/// read back with none, whichever criteria the mapping carried before it, and an update to
/// criteria carrying a filter reports them as stated.
#[tokio::test]
async fn an_update_to_criteria_carrying_no_filter_leaves_the_member_absent() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    // The criteria every updated mapping starts from, so a mapping that was filtered is shown to
    // stop being filtered.
    let seeded = json!({ "Filters": [{ "Pattern": ONE_PATTERN }] });

    for (index, row) in rows().iter().enumerate() {
        // An update states the member or omits it; omitting it changes nothing, which is its own
        // suite's rule, so the rows that state nothing are driven through the create above.
        let Some(stated) = row.stated.as_ref() else {
            continue;
        };
        let case = row.case;
        let function = format!("esm-criteria-update-absence-{index}");
        create_function(&router, &function).await;
        // The update is accepted only once the mapping is past the window its own create
        // opened, so each row starts from a mapping that is already polling.
        let uuid = given_enabled_mapping(
            &router,
            case,
            &create_request(
                &function,
                Some(QUEUE_SOURCE),
                &json!({ "FilterCriteria": seeded }),
            ),
        )
        .await;
        let carried = get_mapping(&router, &uuid).await;
        assert_reports(case, "the mapping as created", &carried, Some(&seeded));

        let updated = update_mapping(&router, &uuid, &json!({ "FilterCriteria": stated })).await;
        assert_eq!(
            updated.status,
            202,
            "case {case:?}: UpdateEventSourceMapping must answer 202, got {} {}",
            updated.status,
            updated.text()
        );
        assert_reports(case, "the update", &updated, row.reported.as_ref());

        let read = get_mapping(&router, &uuid).await;
        assert_reports(case, "the read after the update", &read, row.reported.as_ref());
    }
}
