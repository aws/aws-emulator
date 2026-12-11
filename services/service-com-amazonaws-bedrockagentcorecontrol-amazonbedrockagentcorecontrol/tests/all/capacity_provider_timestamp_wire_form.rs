// SPDX-License-Identifier: CC0-1.0

//! The JSON form every instant a capacity-provider response reports takes on the wire.
//!
//! THE RULE UNDER TEST. On this service's `restJson1` wire the JSON form of a timestamp is
//! the MEMBER's own, not the operation's: a member whose target carries
//! `@timestampFormat("date-time")` is an RFC 3339 / ISO-8601 UTC STRING in every response
//! that reports it, and a member targeting the prelude `smithy.api#Timestamp` keeps the
//! protocol's default form, an epoch-seconds NUMBER. Either way this API reports an instant
//! to at most millisecond precision (see `src/state/wire_timestamps.rs`).
//!
//! WHY THE CAPACITY PROVIDER PINS IT. One resource carries BOTH forms, so a projection that
//! applied one rendering per operation rather than per member cannot pass every row:
//! `GetCapacityProvider.createdAt`/`lastUpdatedAt` and
//! `UpdateCapacityProvider.createdAt`/`lastUpdatedAt` target `DateTimestamp`, which the model
//! marks `@timestampFormat("date-time")`, while `CapacityProviderSummary.lastUpdatedAt` — the
//! element `ListCapacityProviders` pages over — targets `smithy.api#Timestamp` and carries no
//! format override.
//!
//! Sources: `smithy_query(query="operation",
//! operation="GetCapacityProvider,UpdateCapacityProvider")` and
//! `smithy_query(query="shape", shape="CapacityProviderSummary,DateTimestamp")` for every
//! member and format asserted here; `smithy_query(query="doc", shape="UpdatedDescription")`
//! for the PATCH wrapper the update carries.

use std::sync::Arc;
use std::time::{Duration, Instant};

use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region the rows sign for.
const REGION: &str = "us-east-1";

/// The most fractional digits of a second this API reports, in either wire form.
const MAX_FRACTIONAL_DIGITS: usize = 3;

/// How long a row waits for a status the clock owes a provider, and how long it waits between
/// looks. Generous: the CONDITION is polled, never timed, so a loaded host only takes more
/// turns of the loop.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);
const SETTLE_POLL: Duration = Duration::from_millis(25);

/// The wire form a timestamp member takes, as the model names it for that member.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WireForm {
    /// `@timestampFormat("date-time")`: an RFC 3339 / ISO-8601 UTC string.
    DateTimeString,
    /// No override, so `restJson1`'s default: an epoch-seconds number.
    EpochSecondsNumber,
}

fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::default();
    router.register_service(
        service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService::new(engine),
    );
    router
}

fn authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/bedrock-agentcore/\
         aws4_request, SignedHeaders=host, Signature=abc"
    )
}

async fn send(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(Bytes::new, |value| {
        Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
    });
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", authorization())
        .header("host", "bedrock-agentcore-control.us-east-1.amazonaws.com");
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request.body(payload).expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

fn text(body: &Value, member: &str) -> String {
    body.get(member)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The permissions configuration a create carries, inside `RoleArn`'s own grammar.
fn permissions_configuration() -> Value {
    json!({"capacityProviderOperatorRoleArn":
        "arn:aws:iam::000000000000:role/AgentCoreCapacityProvider"})
}

/// The compute configuration a create carries, as one union member with every value inside
/// its own modelled constraint.
fn compute_configuration(idle_timeout: i64) -> Value {
    json!({
        "ec2Configuration": {
            "launchTemplateSource": {
                "launchParameters": {
                    "operatingSystem": "LINUX_X86_64",
                    "instanceRequirements": {"allowedInstanceTypes": ["m5.large"]},
                    "monitoring": "DETAILED"
                }
            },
            "vpcConfiguration": {
                "subnets": ["subnet-0123456789abcdef0"],
                "securityGroups": ["sg-0123456789abcdef0"]
            },
            "lifecycleConfiguration": {"idleInstanceTimeout": idle_timeout},
            "rootVolume": {"volumeType": "gp3", "iops": 3000, "throughput": 125}
        }
    })
}

/// The fractional-second digits a rendered instant carries: the digits that follow the
/// decimal point, in an epoch-seconds number and in the seconds field of an RFC 3339
/// date-time alike (the latter's zone designator ends them).
fn fractional_digits(rendered: &str) -> usize {
    rendered
        .split_once('.')
        .map(|(_, tail)| tail.chars().take_while(|digit| digit.is_ascii_digit()).count())
        .unwrap_or_default()
}

/// Assert `value` is the wire form `expected` names, and that it carries no more precision
/// than this API reports.
///
/// The instant itself comes from this process's clock, so what is under test is the JSON TYPE
/// and the lexical form — never a particular instant.
fn assert_wire_form(case: &str, member: &str, value: &Value, expected: WireForm) {
    match expected {
        WireForm::DateTimeString => {
            let rendered = value.as_str().unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected {member} as an RFC 3339 string, got {value} \
                     ({value:?})"
                )
            });
            let parsed = DateTime::from_str(rendered, Format::DateTime).unwrap_or_else(|error| {
                panic!("case {case:?}: {member} {rendered:?} does not parse as RFC 3339 ({error})")
            });
            assert!(
                rendered.ends_with('Z'),
                "case {case:?}: expected {member} in UTC with a Z designator, got {rendered:?}"
            );
            assert!(
                parsed.secs() > 0,
                "case {case:?}: expected {member} to name an instant after the epoch, got \
                 {rendered:?}"
            );
            assert!(
                fractional_digits(rendered) <= MAX_FRACTIONAL_DIGITS,
                "case {case:?}: expected {member} with at most {MAX_FRACTIONAL_DIGITS} \
                 fractional digits, got {rendered:?}"
            );
        }
        WireForm::EpochSecondsNumber => {
            let seconds = value.as_f64().unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected {member} as an epoch-seconds number, got {value} \
                     ({value:?})"
                )
            });
            assert!(
                seconds > 0.0,
                "case {case:?}: expected {member} to name an instant after the epoch, got \
                 {seconds}"
            );
            let rendered = value.to_string();
            assert!(
                fractional_digits(&rendered) <= MAX_FRACTIONAL_DIGITS,
                "case {case:?}: expected {member} with at most {MAX_FRACTIONAL_DIGITS} \
                 fractional digits, got {rendered}"
            );
        }
    }
}

/// Create one capacity provider and answer with the id it minted.
async fn create_provider(router: &MultiServiceRouter, name: &str, idle_timeout: i64) -> String {
    let body = json!({
        "name": name,
        "permissionsConfiguration": permissions_configuration(),
        "computeConfiguration": compute_configuration(idle_timeout)
    });
    let (status, created) = send(router, "PUT", "/capacity-providers", Some(&body)).await;
    assert_eq!(
        status, 202,
        "case {name:?}: expected HTTP 202 from CreateCapacityProvider, got {status} ({created})"
    );
    text(&created, "capacityProviderId")
}

/// Read the provider until it reports `status`, or the deadline passes. Polls the CONDITION;
/// the span a transition takes is the emulator's, not this test's.
async fn read_until_status(router: &MultiServiceRouter, id: &str, status: &str) -> Value {
    let started = Instant::now();
    loop {
        let (code, fetched) = send(router, "GET", &format!("/capacity-providers/{id}"), None).await;
        assert_eq!(
            code, 200,
            "case {id:?}: expected HTTP 200 from GetCapacityProvider, got {code} ({fetched})"
        );
        if text(&fetched, "status") == status || started.elapsed() >= SETTLE_DEADLINE {
            assert_eq!(
                text(&fetched, "status"),
                status,
                "case {id:?}: expected the provider to report {status}, got {fetched}"
            );
            return fetched;
        }
        tokio::time::sleep(SETTLE_POLL).await;
    }
}

/// Every capacity-provider projection renders each instant in the form the model names for
/// that MEMBER: the read and the update answer as RFC 3339 strings, the listing's summary as
/// an epoch-seconds number — one resource, two forms, so no per-operation rendering can
/// satisfy all the rows.
///
/// The rows differ along what the rule generalises over: the operation reporting the member
/// (a read, a write answer, a list element), the member itself, and the declared format.
#[tokio::test]
async fn each_capacity_provider_instant_takes_its_members_declared_wire_form() {
    let router = router();
    let id = create_provider(&router, "wireFormProvider", 900).await;

    // An update is served once the create's own transition is through, so the row that
    // asserts the update's answer waits for the condition first.
    let fetched = read_until_status(&router, &id, "READY").await;

    let (status, updated) = send(
        &router,
        "PUT",
        &format!("/capacity-providers/{id}"),
        Some(&json!({"description": {"optionalValue": "the provider this suite reads back"}})),
    )
    .await;
    assert_eq!(
        status, 202,
        "case \"the update\": expected HTTP 202 from UpdateCapacityProvider, got {status} \
         ({updated})"
    );

    let (status, listed) = send(&router, "POST", "/capacity-providers", None).await;
    assert_eq!(
        status, 200,
        "case \"the listing\": expected HTTP 200 from ListCapacityProviders, got {status} \
         ({listed})"
    );
    let summary = listed
        .get("capacityProviders")
        .and_then(Value::as_array)
        .and_then(|summaries| {
            summaries
                .iter()
                .find(|summary| text(summary, "capacityProviderId") == id)
                .cloned()
        })
        .unwrap_or_else(|| panic!("case \"the listing\": the provider is listed, got {listed}"));

    // (case, the body reporting the member, the member, the form the model names)
    let rows: [(&str, &Value, &str, WireForm); 5] = [
        (
            "GetCapacityProvider.createdAt",
            &fetched,
            "createdAt",
            WireForm::DateTimeString,
        ),
        (
            "GetCapacityProvider.lastUpdatedAt",
            &fetched,
            "lastUpdatedAt",
            WireForm::DateTimeString,
        ),
        (
            "UpdateCapacityProvider.createdAt",
            &updated,
            "createdAt",
            WireForm::DateTimeString,
        ),
        (
            "UpdateCapacityProvider.lastUpdatedAt",
            &updated,
            "lastUpdatedAt",
            WireForm::DateTimeString,
        ),
        (
            "ListCapacityProviders element lastUpdatedAt",
            &summary,
            "lastUpdatedAt",
            WireForm::EpochSecondsNumber,
        ),
    ];

    for (case, body, member, expected) in rows {
        let value = body
            .get(member)
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: the response reports {member}, got {body}"));
        assert_wire_form(case, member, &value, expected);
    }
}

/// The form does not depend on the provider's lifecycle either: a provider read while the
/// create's transition is still owed reports the same wire forms as one past it, and so does
/// the answer of a second update.
///
/// The rows differ in the status the provider is in and in how many updates have touched it.
#[tokio::test]
async fn the_wire_form_holds_in_every_status_the_provider_reports() {
    let router = router();
    let id = create_provider(&router, "transientProvider", 60).await;

    // Straight after the create, before the clock owes the provider anything.
    let (status, creating) = send(&router, "GET", &format!("/capacity-providers/{id}"), None).await;
    assert_eq!(
        (status, text(&creating, "status").as_str()),
        (200, "CREATING"),
        "case \"straight after the create\": got {status} ({creating})"
    );
    for member in ["createdAt", "lastUpdatedAt"] {
        let value = creating.get(member).cloned().unwrap_or_else(|| {
            panic!("case \"straight after the create\": the read reports {member}, got {creating}")
        });
        assert_wire_form(
            "straight after the create",
            member,
            &value,
            WireForm::DateTimeString,
        );
    }

    read_until_status(&router, &id, "READY").await;
    for round in ["the first update", "the second update"] {
        let (status, updated) = send(
            &router,
            "PUT",
            &format!("/capacity-providers/{id}"),
            Some(&json!({"description": {"optionalValue": round}})),
        )
        .await;
        assert_eq!(
            status, 202,
            "case {round:?}: expected HTTP 202 from UpdateCapacityProvider, got {status} \
             ({updated})"
        );
        for member in ["createdAt", "lastUpdatedAt"] {
            let value = updated.get(member).cloned().unwrap_or_else(|| {
                panic!("case {round:?}: the update answer reports {member}, got {updated}")
            });
            assert_wire_form(round, member, &value, WireForm::DateTimeString);
        }
        // The update's own transition has to be through before the next one is served.
        read_until_status(&router, &id, "READY").await;
    }
}
