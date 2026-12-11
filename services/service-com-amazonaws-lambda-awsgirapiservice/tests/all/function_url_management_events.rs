// SPDX-License-Identifier: CC0-1.0

//! What the records of this service's FUNCTION URL calls are published under, and that a
//! refused call is published too.
//!
//! RULE: the `eventName` of a management event is the operation's name as the API publishes
//! it — the API date of the operation's own HTTP binding is part of that name only for the
//! generations of this service whose published names carry it, so a call of a later
//! generation is recorded under the modelled operation name alone and a lookup filtering on
//! that name finds it. A call the service REFUSED is recorded under the same name as a
//! served one, with the fault shape as its `errorCode` and the refusal the caller was given
//! as its `errorMessage`; and every record says WHEN the call was served.
//!
//! The table spans the whole function-URL family — a create, a read, a write, a list and a
//! delete — plus the create the service refused as a conflict, and holds the oldest
//! generation's own call (the `CreateFunction` that owns these URLs) against the other half
//! of the rule, so the suite covers both sides of the line the date stops being part of a
//! published name at rather than the one create that motivated it.
//!
//! Every call goes over the wire through the same router the production emulator uses (the
//! harness `function_lifecycle.rs` publishes); the records are read back out of the SHARED
//! log in the engine the service was built from — the one store CloudTrail's `LookupEvents`
//! reads, and `eventName` is what its `EventName` lookup attribute filters on.

use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::{json, Value};

use crate::function_lifecycle::{
    create_function, json_call, make_activation_due, make_update_due, package_bytes, router_on,
    zip_file, ROLE,
};
/// The readers of the shared management-event log, stated once for this test target by the
/// suite that holds the whole record contract (`management_event_recording.rs`) rather than
/// copied here.
use crate::management_event_recording::{at, records, records_of};

/// The function every call below addresses.
const FUNCTION: &str = "url-audited";

/// Every `eventName` the log holds, which is what a failing assertion below reports.
fn recorded_names(engine: &Arc<engine::InMemoryEngine>) -> BTreeSet<String> {
    records(engine)
        .iter()
        .filter_map(|event| event.get("eventName").and_then(Value::as_str))
        .map(ToString::to_string)
        .collect()
}

/// RULE: every call of the function-URL generation is recorded under its modelled operation
/// name, with no API date and no revision marker — while the generation that publishes its
/// date keeps it — and a refused create is recorded beside the served one with its fault.
#[tokio::test]
async fn a_function_url_call_is_recorded_under_the_published_operation_name() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let package = package_bytes(64);

    let created = create_function(
        &router,
        &json!({
            "FunctionName": FUNCTION,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": "index.handler",
            "Code": { "ZipFile": zip_file(&package) },
        }),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "setup: CreateFunction must succeed, got {} with {}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    make_activation_due(&engine);

    let url = format!("/2021-10-31/functions/{FUNCTION}/url");
    let urls = format!("/2021-10-31/functions/{FUNCTION}/urls");
    // (case, operation, method, uri, body, status): the whole family, the create's
    // DUPLICATE among them, which the service refuses as a conflict.
    let calls: Vec<(&str, &str, &str, String, Value, u16)> = vec![
        (
            "the create of the one function URL",
            "CreateFunctionUrlConfig",
            "POST",
            url.clone(),
            json!({ "AuthType": "NONE" }),
            201,
        ),
        (
            "the read of that configuration",
            "GetFunctionUrlConfig",
            "GET",
            url.clone(),
            Value::Null,
            200,
        ),
        (
            "a write on that configuration",
            "UpdateFunctionUrlConfig",
            "PUT",
            url.clone(),
            json!({ "AuthType": "AWS_IAM" }),
            200,
        ),
        (
            "the list of the function's URL configurations",
            "ListFunctionUrlConfigs",
            "GET",
            urls,
            Value::Null,
            200,
        ),
        (
            "a second create of the same function URL, which is a conflict",
            "CreateFunctionUrlConfig",
            "POST",
            url.clone(),
            json!({ "AuthType": "NONE" }),
            409,
        ),
        (
            "the delete of that configuration",
            "DeleteFunctionUrlConfig",
            "DELETE",
            url,
            Value::Null,
            204,
        ),
    ];

    let mut refusal_message = None;
    for (case, operation, method, uri, body, status) in &calls {
        make_update_due(&engine);
        let answered = json_call(&router, method, uri, body).await;
        assert_eq!(
            answered.status, *status,
            "case {case:?}: expected HTTP {status}, got {} with {}",
            answered.status,
            String::from_utf8_lossy(&answered.body)
        );
        if *status == 409 {
            assert_eq!(
                answered.error_code().rsplit('#').next(),
                Some("ResourceConflictException"),
                "case {case:?}: expected the conflict fault, got {}",
                String::from_utf8_lossy(&answered.body)
            );
            refusal_message = answered.string("Message").or_else(|| answered.string("message"));
        }
        // The record is looked up by the MODELLED operation name, which is the whole point:
        // a lookup filtering on `EventName` names the operation, not a wire target.
        let found = records_of(&engine, operation);
        assert!(
            !found.is_empty(),
            "case {case:?}: a lookup by EventName {operation:?} must report this call; the \
             names recorded so far are {:?}",
            recorded_names(&engine)
        );
        // Every record of a call says WHEN it was served, in the instant form a reader
        // parses: the field is read, not timed — nothing here asserts what the clock says.
        for record in &found {
            let stamped = at(record, "/eventTime").unwrap_or_default();
            assert!(
                ::aws_smithy_types::DateTime::from_str(
                    &stamped,
                    ::aws_smithy_types::date_time::Format::DateTime
                )
                .is_ok(),
                "case {case:?}: expected the record to carry the instant it was served as an \
                 ISO-8601 designator, got {stamped:?} in {record}"
            );
        }
    }

    // The create was called twice, so event history holds BOTH calls under the one
    // published name: the served one and the one the service refused.
    let creates = records_of(&engine, "CreateFunctionUrlConfig");
    assert_eq!(
        creates.len(),
        2,
        "case the two creates: expected both the served and the refused call under one \
         published name, got {creates:?}"
    );
    assert_eq!(
        at(&creates[0], "/errorCode"),
        None,
        "case the served create: a call the service served carries no errorCode, got {}",
        creates[0]
    );
    assert_eq!(
        at(&creates[1], "/errorCode").as_deref(),
        Some("ResourceConflictException"),
        "case the refused create: expected the fault shape as the record's errorCode, got {}",
        creates[1]
    );
    let refusal_message = refusal_message.filter(|message| !message.is_empty());
    assert!(
        refusal_message.is_some(),
        "case the refused create: the caller must be told why the create was refused, got no \
         message at all"
    );
    assert_eq!(
        at(&creates[1], "/errorMessage"),
        refusal_message,
        "case the refused create: expected the record to carry the refusal the caller was \
         given ({refusal_message:?}), got {}",
        creates[1]
    );

    // The other half of the rule, on the same log: the generation whose published names
    // carry their API date still carries it.
    let names = recorded_names(&engine);
    assert!(
        names.contains("CreateFunction20150331"),
        "case the oldest generation: its published name carries its API date, got {names:?}"
    );
    for operation in [
        "CreateFunctionUrlConfig",
        "GetFunctionUrlConfig",
        "UpdateFunctionUrlConfig",
        "ListFunctionUrlConfigs",
        "DeleteFunctionUrlConfig",
    ] {
        assert!(
            !names
                .iter()
                .any(|name| name.starts_with(operation) && name.as_str() != operation),
            "case {operation:?}: no record carries a version segment after the published \
             operation name, got {names:?}"
        );
    }
}
