// SPDX-License-Identifier: CC0-1.0

//! What AppConfig refuses on the INPUT of an extension or environment write, before it
//! resolves anything the request names.
//!
//! Three rules, each driven end to end through the front door every AppConfig client
//! reaches:
//!
//! * an `ExtensionIdentifier` that is no ARN addresses the extension by NAME, and a name is
//!   `Extension$Name`, `length 1..64`
//!   (`smithy_query(query="shape",shape="Extension")`) — so a non-ARN identifier longer than
//!   that names no extension that could exist and is refused 400 by every operation that
//!   takes the member, rather than reported as a missing extension;
//! * an action's `Uri` "can be an Amazon Resource Name (ARN) for one of the following: an
//!   Lambda function, an Amazon Simple Queue Service queue, an Amazon Simple Notification
//!   Service topic, or the Amazon EventBridge default event bus"
//!   (`smithy_query(query="doc",shape="Action",member="Uri")`), and each of those services
//!   addresses its resource by the Region it lives in and the account that owns it — so a
//!   URI naming one of them without both addresses nothing and is refused 400;
//! * a `Monitor` names the role AppConfig reads its alarm under
//!   (`smithy_query(query="doc",shape="Monitor",member="AlarmRoleArn")`), so a monitor
//!   carrying no `AlarmRoleArn` is refused 400 wherever an environment's `Monitors` are set.
//!
//! Each table spans what its rule generalises over — the identifier's three forms and the
//! length either side of the bound, the four services a URI can name and each half of the
//! address, the position of the role-less monitor in the list — and every refused request is
//! followed by a read proving it stored nothing.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::appconfig_workflow::{create_application, create_environment, json_call, router, Answer};
use crate::extensions::create_extension;
use crate::resource_tags::pct;

/// The `Message` AppConfig refuses a name-form `ExtensionIdentifier` past
/// `Extension$Name`'s length with: the subject it was read as and the bound it broke.
const EXTENSION_NAME_TOO_LONG: &str =
    "Extension name failed to satisfy constraint: Member must have length less than or equal \
     to 64";

/// The `Message` AppConfig refuses a `Monitor` carrying no `AlarmRoleArn` with, in the
/// validation envelope every cross-field rule of this service is stated in.
const ALARM_ROLE_REQUIRED: &str =
    "1 validation error detected: Value null at 'alarmRoleArn' failed to satisfy constraint: \
     Member must not be null.";

/// The `Message` AppConfig refuses an action `Uri` that addresses no resource with.
fn uri_refusal(uri: &str) -> String {
    format!("Extension URI {uri} is not a valid ARN.")
}

/// One CloudWatch alarm monitor, with the role AppConfig reads the alarm under when
/// `with_role` asks for it. `AlarmRoleArn`'s `@pattern` wants an IAM role ARN
/// (`smithy_query(query="shape",shape="Monitor")`).
fn monitor(index: usize, with_role: bool) -> Value {
    let mut sent = json!({
        "AlarmArn": format!("arn:aws:cloudwatch:us-east-1:000000000000:alarm:refusals-{index}"),
    });
    if with_role {
        sent["AlarmRoleArn"] = Value::from("arn:aws:iam::000000000000:role/appconfig-monitor");
    }
    sent
}

/// Assert `answer` is the modelled 400 carrying exactly `message`.
fn assert_refused(case: &str, answer: &Answer, message: &str) {
    assert_eq!(
        answer.status,
        400,
        "case {case:?}: expected 400, got {} / {}",
        answer.status,
        String::from_utf8_lossy(&answer.body)
    );
    assert!(
        answer.error_code().contains("BadRequestException"),
        "case {case:?}: expected BadRequestException, got {:?}",
        answer.error_code()
    );
    assert_eq!(
        answer.string("Message").as_deref(),
        Some(message),
        "case {case:?}: expected Message {message:?}, got {:?}",
        answer.string("Message")
    );
}

/// Assert `answer` carries the status an input this rule admits earns, and no refusal
/// message of this rule.
fn assert_admitted(case: &str, answer: &Answer, expected_status: u16, refusal: &str) {
    assert_eq!(
        answer.status,
        expected_status,
        "case {case:?}: expected {expected_status}, got {} / {}",
        answer.status,
        String::from_utf8_lossy(&answer.body)
    );
    assert_ne!(
        answer.string("Message").as_deref(),
        Some(refusal),
        "case {case:?}: the input was admitted, so the refusal must not be stated"
    );
}

/// What an operation taking an `ExtensionIdentifier` answers for an identifier that names no
/// extension: the lookups say so, the listing reports an empty page.
#[derive(Debug, Clone, Copy)]
enum WhenUnknown {
    /// `ResourceNotFoundException`, HTTP 404.
    NotFound,
    /// An empty page, HTTP 200.
    EmptyPage,
}

/// Every operation that takes an `ExtensionIdentifier` refuses a name-form identifier past
/// `Extension$Name`'s bound, and refuses NOTHING inside it.
#[tokio::test]
async fn an_over_long_extension_identifier_is_refused_wherever_the_member_is_taken() {
    let shared = router();
    let application = create_application(&shared, "identifier-bounds").await;
    let application_arn =
        engine::emulator_arn("appconfig", "us-east-1", &format!("application/{application}"));

    // Rows differ along the FORM of the identifier and its length either side of the bound.
    // An ARN is far longer than a name may be and is still resolved, which is what makes the
    // rule about the name form rather than about length alone.
    let at_bound = "n".repeat(64);
    let past_bound = "n".repeat(65);
    let far_past_bound = "n".repeat(2048);
    let long_arn = format!(
        "arn:aws:appconfig:us-east-1:000000000000:extension/abc1234/1/{}",
        "p".repeat(64)
    );
    let rows: Vec<(&str, String, bool)> = vec![
        ("the id form", "abc1234".to_string(), false),
        ("a short name", "no-such-extension".to_string(), false),
        ("a name at the inclusive bound", at_bound, false),
        ("a name one character past the bound", past_bound, true),
        (
            "a name at the identifier's own upper bound",
            far_past_bound,
            true,
        ),
        ("an ARN longer than a name may be", long_arn, false),
    ];

    for (case, identifier, refused) in &rows {
        // One row per operation that takes the member, each with the answer an identifier
        // naming no extension earns from it.
        let calls: Vec<(&str, Answer, WhenUnknown)> = vec![
            (
                "GetExtension",
                json_call(
                    &shared,
                    "GET",
                    &format!("/extensions/{}", pct(identifier)),
                    &Value::Null,
                )
                .await,
                WhenUnknown::NotFound,
            ),
            (
                "DeleteExtension",
                json_call(
                    &shared,
                    "DELETE",
                    &format!("/extensions/{}", pct(identifier)),
                    &Value::Null,
                )
                .await,
                WhenUnknown::NotFound,
            ),
            (
                "UpdateExtension",
                json_call(
                    &shared,
                    "PATCH",
                    &format!("/extensions/{}", pct(identifier)),
                    &json!({ "Description": "patched" }),
                )
                .await,
                WhenUnknown::NotFound,
            ),
            (
                "ListExtensionAssociations",
                json_call(
                    &shared,
                    "GET",
                    &format!("/extensionassociations?extension_identifier={}", pct(identifier)),
                    &Value::Null,
                )
                .await,
                WhenUnknown::EmptyPage,
            ),
            (
                "CreateExtensionAssociation",
                json_call(
                    &shared,
                    "POST",
                    "/extensionassociations",
                    &json!({
                        "ExtensionIdentifier": identifier,
                        "ResourceIdentifier": application_arn,
                    }),
                )
                .await,
                WhenUnknown::NotFound,
            ),
        ];
        for (operation, answer, when_unknown) in calls {
            let case = format!("{operation} with {case}");
            if *refused {
                assert_refused(&case, &answer, EXTENSION_NAME_TOO_LONG);
            } else {
                let expected = match when_unknown {
                    WhenUnknown::NotFound => 404,
                    WhenUnknown::EmptyPage => 200,
                };
                assert_admitted(&case, &answer, expected, EXTENSION_NAME_TOO_LONG);
            }
        }
    }

    // The bound refuses nothing an extension can actually be addressed by: a created
    // extension still reads back by its name.
    let created = create_extension(
        &shared,
        &json!({
            "Name": "readable",
            "Actions": { "ON_DEPLOYMENT_COMPLETE": [{
                "Name": "notify",
                "Uri": "arn:aws:sqs:us-east-1:000000000000:refusals",
            }] },
        }),
        None,
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "the extension under test must be created, got {} / {}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    let read = json_call(&shared, "GET", "/extensions/readable", &Value::Null).await;
    assert_eq!(
        read.status,
        200,
        "an extension addressed by its name must read back, got {} / {}",
        read.status,
        String::from_utf8_lossy(&read.body)
    );
}

/// An action `Uri` naming one of the four services an action's target lives in has to
/// address a resource there, on the create path and on the update path alike.
#[tokio::test]
async fn an_action_uri_that_addresses_no_target_is_refused_and_stores_nothing() {
    let shared = router();

    // The URI a stored extension keeps while every refused write is attempted against it.
    let kept = "arn:aws:lambda:us-east-1:000000000000:function:kept";
    let created = create_extension(
        &shared,
        &json!({
            "Name": "uri-bounds",
            "Actions": { "PRE_START_DEPLOYMENT": [{ "Name": "gate", "Uri": kept }] },
        }),
        None,
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "the extension under test must be created, got {} / {}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );

    // Rows span the four services the member documents, each addressed completely and with
    // each half of its address missing, plus URIs this rule is not about.
    let rows: &[(&str, &str, bool)] = &[
        (
            "a function",
            "arn:aws:lambda:us-east-1:000000000000:function:gate",
            false,
        ),
        (
            "a function with no Region",
            "arn:aws:lambda::000000000000:function:gate",
            true,
        ),
        (
            "a function with no account",
            "arn:aws:lambda:us-east-1::function:gate",
            true,
        ),
        (
            "a queue",
            "arn:aws:sqs:us-east-1:000000000000:observations",
            false,
        ),
        (
            "a queue with neither Region nor account",
            "arn:aws:sqs:::observations",
            true,
        ),
        (
            "a topic",
            "arn:aws:sns:us-east-1:000000000000:releases",
            false,
        ),
        (
            "a topic with no account",
            "arn:aws:sns:us-east-1::releases",
            true,
        ),
        (
            "the default event bus",
            "arn:aws:events:us-east-1:000000000000:event-bus/default",
            false,
        ),
        (
            "the default event bus with no Region",
            "arn:aws:events::000000000000:event-bus/default",
            true,
        ),
        // Not this rule's subject: neither names a service an action's target lives in.
        (
            "an ARN of no target service",
            "arn:aws:appconfig:::function:gate",
            false,
        ),
        ("a URL", "https://example.test/hook", false),
    ];

    for (index, (case, uri, refused)) in rows.iter().enumerate() {
        let create = create_extension(
            &shared,
            &json!({
                "Name": format!("uri-{index}"),
                "Actions": { "ON_DEPLOYMENT_START": [{ "Name": "act", "Uri": uri }] },
            }),
            None,
        )
        .await;
        let update = json_call(
            &shared,
            "PATCH",
            "/extensions/uri-bounds",
            &json!({ "Actions": { "ON_DEPLOYMENT_START": [{ "Name": "act", "Uri": uri }] } }),
        )
        .await;
        if *refused {
            assert_refused(&format!("CreateExtension with {case}"), &create, &uri_refusal(uri));
            assert_refused(&format!("UpdateExtension with {case}"), &update, &uri_refusal(uri));
            // Neither write landed: the extension the update named still holds the URI it
            // was created with, and the create minted nothing to read.
            let read = json_call(&shared, "GET", "/extensions/uri-bounds", &Value::Null).await;
            assert_eq!(
                read.json()["Actions"]["PRE_START_DEPLOYMENT"][0]["Uri"].as_str(),
                Some(kept),
                "case {case:?}: the refused update must store nothing, got {}",
                read.json()
            );
            let missing = json_call(
                &shared,
                "GET",
                &format!("/extensions/uri-{index}"),
                &Value::Null,
            )
            .await;
            assert_eq!(
                missing.status,
                404,
                "case {case:?}: the refused create must store nothing, got {} / {}",
                missing.status,
                String::from_utf8_lossy(&missing.body)
            );
        } else {
            assert_admitted(
                &format!("CreateExtension with {case}"),
                &create,
                201,
                &uri_refusal(uri),
            );
            assert_admitted(
                &format!("UpdateExtension with {case}"),
                &update,
                200,
                &uri_refusal(uri),
            );
            // What was admitted is what is stored, read back through the reader.
            let read = json_call(
                &shared,
                "GET",
                &format!("/extensions/uri-{index}"),
                &Value::Null,
            )
            .await;
            assert_eq!(
                read.json()["Actions"]["ON_DEPLOYMENT_START"][0]["Uri"].as_str(),
                Some(*uri),
                "case {case:?}: the stored action must carry the URI the create sent, got {}",
                read.json()
            );
            // The admitted update replaced the whole `ActionsMap` of the extension the
            // refused rows read, so the baseline it holds is put back for them.
            let restored = json_call(
                &shared,
                "PATCH",
                "/extensions/uri-bounds",
                &json!({
                    "Actions": { "PRE_START_DEPLOYMENT": [{ "Name": "gate", "Uri": kept }] },
                }),
            )
            .await;
            assert_eq!(
                restored.status,
                200,
                "case {case:?}: the baseline must be restored, got {} / {}",
                restored.status,
                String::from_utf8_lossy(&restored.body)
            );
        }
    }
}

/// Every `Monitor` an environment is given has to name the role AppConfig reads its alarm
/// under, on the create path and on the update path alike.
#[tokio::test]
async fn a_monitor_without_its_alarm_role_is_refused_and_stores_nothing() {
    let shared = router();
    let application = create_application(&shared, "monitor-roles").await;
    let environment = create_environment(&shared, &application, "patched").await;
    let base = vec![monitor(0, true)];
    let settled = json_call(
        &shared,
        "PATCH",
        &format!("/applications/{application}/environments/{environment}"),
        &json!({ "Monitors": base }),
    )
    .await;
    assert_eq!(
        settled.status,
        200,
        "the environment under test must carry its monitor, got {} / {}",
        settled.status,
        String::from_utf8_lossy(&settled.body)
    );

    // Rows differ along WHICH monitor of the list leaves the member unset, and along how
    // many monitors the list holds — up to the modelled `MonitorList` maximum of five.
    let rows: Vec<(&str, Vec<Value>, bool)> = vec![
        ("no monitors at all", Vec::new(), false),
        ("one monitor with its role", vec![monitor(1, true)], false),
        (
            "five monitors, all with their roles",
            (1..=5).map(|index| monitor(index, true)).collect(),
            false,
        ),
        ("one monitor with no role", vec![monitor(1, false)], true),
        (
            "two monitors, the first of them with no role",
            vec![monitor(1, false), monitor(2, true)],
            true,
        ),
        (
            "five monitors, the last of them with no role",
            (1..=5).map(|index| monitor(index, index != 5)).collect(),
            true,
        ),
    ];

    for (index, (case, monitors, refused)) in rows.iter().enumerate() {
        let create = json_call(
            &shared,
            "POST",
            &format!("/applications/{application}/environments"),
            &json!({ "Name": format!("monitored-{index}"), "Monitors": monitors }),
        )
        .await;
        let update = json_call(
            &shared,
            "PATCH",
            &format!("/applications/{application}/environments/{environment}"),
            &json!({ "Monitors": monitors }),
        )
        .await;
        if *refused {
            assert_refused(&format!("CreateEnvironment with {case}"), &create, ALARM_ROLE_REQUIRED);
            assert_refused(&format!("UpdateEnvironment with {case}"), &update, ALARM_ROLE_REQUIRED);
            // The refused update left the environment holding the monitor it already had.
            let read = read_monitors(&shared, &application, &environment).await;
            assert_eq!(
                read, base,
                "case {case:?}: the refused update must store nothing, got {read:?}"
            );
        } else {
            assert_admitted(
                &format!("CreateEnvironment with {case}"),
                &create,
                201,
                ALARM_ROLE_REQUIRED,
            );
            assert_admitted(
                &format!("UpdateEnvironment with {case}"),
                &update,
                200,
                ALARM_ROLE_REQUIRED,
            );
            // What was admitted is what is stored, read back through `GetEnvironment`.
            let read = read_monitors(&shared, &application, &environment).await;
            assert_eq!(
                &read, monitors,
                "case {case:?}: the stored monitors must be the ones the update sent, got \
                 {read:?}"
            );
            // Put the baseline back for the rows that follow.
            let restored = json_call(
                &shared,
                "PATCH",
                &format!("/applications/{application}/environments/{environment}"),
                &json!({ "Monitors": base }),
            )
            .await;
            assert_eq!(
                restored.status,
                200,
                "case {case:?}: the baseline must be restored, got {} / {}",
                restored.status,
                String::from_utf8_lossy(&restored.body)
            );
        }
    }
}

/// The `Monitors` an environment reports through `GetEnvironment`; an empty list is left off
/// the wire, exactly as every read of this resource reports it.
async fn read_monitors(
    router: &MultiServiceRouter,
    application: &str,
    environment: &str,
) -> Vec<Value> {
    let read = json_call(
        router,
        "GET",
        &format!("/applications/{application}/environments/{environment}"),
        &Value::Null,
    )
    .await;
    assert_eq!(
        read.status,
        200,
        "GetEnvironment must answer 200, got {} / {}",
        read.status,
        String::from_utf8_lossy(&read.body)
    );
    read.json()
        .get("Monitors")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}
