// SPDX-License-Identifier: CC0-1.0

//! What the published COUNTS of a submitted `Policy` document are, driven over the wire
//! (`POST /` with `X-Amz-Target: AmazonSQS.<OperationName>`) through the shared harness in
//! [`super::support`].
//!
//! The rule under test: **a `Policy` document past a published count is refused before
//! anything is stored, in the one sentence that states the count the document holds and the
//! ceiling it passed** — so a create that submits one leaves no queue behind and a write that
//! submits one leaves the policy in force exactly as it was. The counts are the ones AWS
//! publishes for a queue policy ("The maximum limit is 8,192 bytes, 20 statements, 50
//! principals, or 10 conditions") and the one it publishes for what a single statement may
//! allow ("An Amazon SQS policy can have a maximum of seven actions per statement"). The
//! principal count is of DISTINCT principals, so entries naming one principal twice name it
//! once — which is also how the stored document holds it — while the ACTION count is of the
//! entries the statement writes, so a name repeated and a wildcard entry each count as the
//! entry they are.
//!
//! Which error class carries the sentence belongs to the operation, not to the count:
//! `CreateQueue` models no `OverLimit`, so it answers the parameter-value class, while
//! `SetQueueAttributes` models `OverLimit` ("the specified action violates a limit") and
//! answers it. A statement naming more principals than one may is refused as the ATTRIBUTE
//! VALUE it supplied, on both.
//!
//! The tables span what the rule generalises over: which count the document passes, the
//! operation it is submitted to, the count itself (at the ceiling, one past it and well past
//! it), and — for the principals — whether the entries name distinct principals or repeat
//! them.

use serde_json::{json, Value};

use super::support::{
    account, all_attributes, call, create, create_ok, emulator, error_code, message_of, ok,
    expected_arn,
};

/// The counts AWS publishes for ONE queue policy, written out here rather than imported, so
/// a wrong constant in the service cannot make a row pass. Source: the ceiling AWS publishes
/// for the `Policy` queue attribute — "The maximum limit is 8,192 bytes, 20 statements, 50
/// principals, or 10 conditions".
const MAX_STATEMENTS: usize = 20;
const MAX_PRINCIPALS: usize = 50;
const MAX_CONDITIONS: usize = 10;

/// The actions ONE statement may allow, from the ceiling published with `AddPermission`: "An
/// Amazon SQS policy can have a maximum of seven actions per statement."
const MAX_ACTIONS: usize = 7;

/// The action names a statement of a queue policy may allow, beside the wildcard — enough of
/// them to write a statement at the ceiling and past it. Source: the operations bound to this
/// service, which is what "the name of any action" names
/// (`smithy_query(query="list_operations")`), qualified with the service the policy language
/// names them under.
const POLICY_ACTIONS: &[&str] = &[
    "sqs:SendMessage",
    "sqs:ReceiveMessage",
    "sqs:DeleteMessage",
    "sqs:GetQueueAttributes",
    "sqs:GetQueueUrl",
    "sqs:ListQueueTags",
    "sqs:PurgeQueue",
    "sqs:ChangeMessageVisibility",
    "sqs:SetQueueAttributes",
    "sqs:AddPermission",
    "sqs:RemovePermission",
    "sqs:ListDeadLetterSourceQueues",
];

/// The policy language version a caller writing a document today declares.
const POLICY_VERSION: &str = "2012-10-17";

/// The sentence a count of statements past the ceiling is refused in, spelled out here: it
/// carries no terminal period and names neither the queue nor the attribute.
fn statements_message(were_found: usize) -> String {
    format!("{were_found} statements were found in the submitted policy, max allowed is {MAX_STATEMENTS}")
}

/// The same sentence for the conditions one statement carries.
fn conditions_message(were_found: usize) -> String {
    format!(
        "{were_found} conditions were found in a statement from the submitted policy, max \
         allowed is {MAX_CONDITIONS}"
    )
}

/// The same sentence for the actions one statement allows.
fn actions_message(were_found: usize) -> String {
    format!(
        "{were_found} actions were found in a statement from the submitted policy, max \
         allowed is {MAX_ACTIONS}"
    )
}

/// The sentence a count of principals past the ceiling is refused in: the count-and-ceiling
/// clause stands where this service names the parameter whose value it refused.
fn principals_message(were_found: usize) -> String {
    format!(
        "Invalid value for the parameter {were_found} principals were found in a statement \
         from the submitted policy, max allowed is {MAX_PRINCIPALS}."
    )
}

/// A document whose one statement names `principals`.
fn with_principals(arn: &str, principals: Vec<String>) -> String {
    document(json!([{
        "Sid": "ManyPrincipals",
        "Effect": "Allow",
        "Principal": {"AWS": principals},
        "Action": "sqs:SendMessage",
        "Resource": arn,
    }]))
}

/// A document whose one statement allows `actions`, written as the element a policy member
/// states its values in: the value alone for one action, the list for several.
fn with_actions(arn: &str, actions: &[&str]) -> String {
    let allowed = match actions {
        [only] => json!(only),
        several => json!(several),
    };
    document(json!([{
        "Sid": "ManyActions",
        "Effect": "Allow",
        "Principal": {"AWS": format!("arn:aws:iam::{}:root", account())},
        "Action": allowed,
        "Resource": arn,
    }]))
}

/// `count` action ENTRIES: the published names, written again once they run out, since what
/// the ceiling counts is the entries a statement writes rather than the names they resolve to.
fn action_entries(count: usize) -> Vec<&'static str> {
    POLICY_ACTIONS.iter().copied().cycle().take(count).collect()
}

/// A document carrying `count` statements, each labelled apart.
fn with_statements(arn: &str, count: usize) -> String {
    let statements: Vec<Value> = (0..count)
        .map(|index| {
            json!({
                "Sid": format!("statement-{index}"),
                "Effect": "Allow",
                "Principal": {"AWS": format!("arn:aws:iam::{}:root", account())},
                "Action": "sqs:SendMessage",
                "Resource": arn,
            })
        })
        .collect();
    document(json!(statements))
}

/// A document whose one statement carries `count` conditions, each over its own key of the
/// one condition-key family a request answers per tag the principal carries.
fn with_conditions(arn: &str, count: usize) -> String {
    let keys: ::serde_json::Map<String, Value> = (0..count)
        .map(|index| (format!("aws:PrincipalTag/key-{index}"), json!("value")))
        .collect();
    document(json!([{
        "Sid": "ManyConditions",
        "Effect": "Allow",
        "Principal": {"AWS": format!("arn:aws:iam::{}:root", account())},
        "Action": "sqs:SendMessage",
        "Resource": arn,
        "Condition": {"StringEquals": Value::Object(keys)},
    }]))
}

/// The document `statements` make up.
fn document(statements: Value) -> String {
    json!({"Version": POLICY_VERSION, "Statement": statements}).to_string()
}

/// `count` principals naming `count` DISTINCT accounts, each by that account's root user —
/// the form a principal is stored in, so no two of these are one principal.
fn distinct_principals(count: usize) -> Vec<String> {
    (0..count)
        .map(|index| format!("arn:aws:iam::{:012}:root", 100_000_000_000u64 + index as u64))
        .collect()
}

/// A count past a published count is refused ON THE CREATE as the parameter-value fault this
/// operation documents, and the queue is not created; a count AT the ceiling is served.
#[tokio::test]
async fn a_create_is_refused_for_a_policy_past_a_published_count() {
    // (case, the document for the queue at `arn`, the refusal: `None` when the create is
    // served, else (the error code, the message))
    type Row = (&'static str, fn(&str) -> String, Option<(&'static str, fn() -> String)>);
    let rows: &[Row] = &[
        (
            "statements at the ceiling",
            |arn| with_statements(arn, MAX_STATEMENTS),
            None,
        ),
        (
            "one statement past the ceiling",
            |arn| with_statements(arn, MAX_STATEMENTS + 1),
            Some(("InvalidParameterValue", || statements_message(MAX_STATEMENTS + 1))),
        ),
        (
            "well past the statement ceiling",
            |arn| with_statements(arn, MAX_STATEMENTS + 9),
            Some(("InvalidParameterValue", || statements_message(MAX_STATEMENTS + 9))),
        ),
        (
            "conditions at the ceiling",
            |arn| with_conditions(arn, MAX_CONDITIONS),
            None,
        ),
        (
            "one condition past the ceiling",
            |arn| with_conditions(arn, MAX_CONDITIONS + 1),
            Some(("InvalidParameterValue", || conditions_message(MAX_CONDITIONS + 1))),
        ),
        (
            "principals at the ceiling",
            |arn| with_principals(arn, distinct_principals(MAX_PRINCIPALS)),
            None,
        ),
        (
            "one principal past the ceiling",
            |arn| with_principals(arn, distinct_principals(MAX_PRINCIPALS + 1)),
            Some(("InvalidAttributeValue", || principals_message(MAX_PRINCIPALS + 1))),
        ),
        (
            "well past the principal ceiling",
            |arn| with_principals(arn, distinct_principals(MAX_PRINCIPALS + 5)),
            Some(("InvalidAttributeValue", || principals_message(MAX_PRINCIPALS + 5))),
        ),
    ];

    for (index, (case, build, refusal)) in rows.iter().enumerate() {
        let router = emulator();
        let name = format!("policy-count-create-{index}");
        let arn = expected_arn(&name);
        let attributes = json!({"Policy": build(&arn)});
        let (status, parsed) = create(&router, &name, &attributes).await;

        let Some((code, message)) = refusal else {
            assert_eq!(
                status, 200,
                "case {case}: a document inside every published count must be served, got \
                 {status} with {parsed}"
            );
            continue;
        };
        assert_eq!(
            (status, error_code(&parsed).as_str(), message_of(&parsed)),
            (400, *code, message()),
            "case {case}: expected the count and the ceiling, got {status} with {parsed}"
        );
        // A refused create leaves no queue behind, so the name resolves to nothing.
        let (status, parsed) = call(&router, "GetQueueUrl", &json!({"QueueName": name})).await;
        assert_eq!(
            (
                status,
                error_code(&parsed).as_str(),
                message_of(&parsed).as_str()
            ),
            (400, "QueueDoesNotExist", "The specified queue does not exist."),
            "case {case}: a refused create must leave no queue, got {status} with {parsed}"
        );
    }
}

/// The same counts on the WRITE: the document-level counts are refused under the limit class
/// this operation models (`OverLimit`, HTTP 403), a statement's principals as the attribute
/// value, and the policy in force is left exactly as it was.
#[tokio::test]
async fn a_write_is_refused_for_a_policy_past_a_published_count() {
    // (case, the document, the status and error code, the message)
    type Row = (
        &'static str,
        fn(&str) -> String,
        (u16, &'static str),
        fn() -> String,
    );
    let rows: &[Row] = &[
        (
            "one statement past the ceiling",
            |arn| with_statements(arn, MAX_STATEMENTS + 1),
            (403, "OverLimit"),
            || statements_message(MAX_STATEMENTS + 1),
        ),
        (
            "well past the statement ceiling",
            |arn| with_statements(arn, MAX_STATEMENTS + 4),
            (403, "OverLimit"),
            || statements_message(MAX_STATEMENTS + 4),
        ),
        (
            "one condition past the ceiling",
            |arn| with_conditions(arn, MAX_CONDITIONS + 1),
            (403, "OverLimit"),
            || conditions_message(MAX_CONDITIONS + 1),
        ),
        (
            "one principal past the ceiling",
            |arn| with_principals(arn, distinct_principals(MAX_PRINCIPALS + 1)),
            (400, "InvalidAttributeValue"),
            || principals_message(MAX_PRINCIPALS + 1),
        ),
    ];

    for (index, (case, build, (status_wanted, code), message)) in rows.iter().enumerate() {
        let router = emulator();
        let name = format!("policy-count-write-{index}");
        let url = create_ok(&router, &name, &json!({})).await;
        let arn = expected_arn(&name);
        // The policy in force before the refused write: one the service stores, so the row
        // asserts the refusal changed nothing rather than that the queue has no policy.
        let held = with_statements(&arn, 1);
        let _ = ok(
            &router,
            "SetQueueAttributes",
            json!({"QueueUrl": &url, "Attributes": {"Policy": held}}),
        )
        .await;
        let before = all_attributes(&router, &url).await.get("Policy").cloned();
        assert!(
            before.is_some(),
            "case {case}: the queue must hold the policy the setup wrote"
        );

        let (status, parsed) = call(
            &router,
            "SetQueueAttributes",
            &json!({"QueueUrl": &url, "Attributes": {"Policy": build(&arn)}}),
        )
        .await;
        assert_eq!(
            (status, error_code(&parsed).as_str(), message_of(&parsed)),
            (*status_wanted, *code, message()),
            "case {case}: expected the count and the ceiling, got {status} with {parsed}"
        );
        assert_eq!(
            all_attributes(&router, &url).await.get("Policy").cloned(),
            before,
            "case {case}: a refused write must leave the policy as it was"
        );
    }
}

/// One row of the action-count table: the entries one statement's action element names, and
/// the count a refusal reports — `None` where the statement is inside the ceiling and the
/// document is stored.
struct ActionRow {
    case: &'static str,
    entries: Vec<&'static str>,
    refused_at: Option<usize>,
}

/// The ACTIONS one statement allows are counted as the ENTRIES it writes — a repeated name and
/// a wildcard entry each count as the entry they are — and a statement past that ceiling is
/// refused under each operation's own class for a published limit: the parameter-value fault
/// on the create, which leaves no queue behind, and `OverLimit` on the write, which leaves the
/// policy in force as it was.
#[tokio::test]
async fn a_statement_past_the_action_ceiling_is_refused_on_both_calls() {
    let send = "sqs:SendMessage";
    let rows: Vec<ActionRow> = vec![
        ActionRow {
            case: "one action, written as the value alone",
            entries: vec![send],
            refused_at: None,
        },
        ActionRow {
            case: "distinct actions at the ceiling",
            entries: action_entries(MAX_ACTIONS),
            refused_at: None,
        },
        ActionRow {
            case: "entries at the ceiling, all of them the same name",
            entries: (0..MAX_ACTIONS).map(|_| send).collect(),
            refused_at: None,
        },
        ActionRow {
            case: "one entry past the ceiling",
            entries: action_entries(MAX_ACTIONS + 1),
            refused_at: Some(MAX_ACTIONS + 1),
        },
        ActionRow {
            case: "eight entries of which four are repeats",
            entries: vec![
                send,
                "sqs:ReceiveMessage",
                send,
                "sqs:DeleteMessage",
                send,
                "sqs:GetQueueUrl",
                send,
                "sqs:PurgeQueue",
            ],
            refused_at: Some(8),
        },
        ActionRow {
            case: "eight wildcard entries, which are not collapsed either",
            entries: (0..8).map(|_| "sqs:*").collect(),
            refused_at: Some(8),
        },
        ActionRow {
            case: "well past the ceiling",
            entries: action_entries(MAX_ACTIONS + 13),
            refused_at: Some(MAX_ACTIONS + 13),
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        // The CREATE: a statement past the ceiling is the parameter-value fault this
        // operation documents, and no queue is created for it.
        let router = emulator();
        let name = format!("policy-actions-create-{index}");
        let arn = expected_arn(&name);
        let document = with_actions(&arn, &row.entries);
        let (status, parsed) = create(&router, &name, &json!({"Policy": &document})).await;
        match row.refused_at {
            None => assert_eq!(
                status, 200,
                "case {}: a statement inside the ceiling must be served, got {status} with \
                 {parsed}",
                row.case
            ),
            Some(were_found) => {
                assert_eq!(
                    (status, error_code(&parsed).as_str(), message_of(&parsed)),
                    (400, "InvalidParameterValue", actions_message(were_found)),
                    "case {}: expected the count and the ceiling, got {status} with {parsed}",
                    row.case
                );
                let (status, parsed) =
                    call(&router, "GetQueueUrl", &json!({"QueueName": &name})).await;
                assert_eq!(
                    (status, error_code(&parsed).as_str(), message_of(&parsed)),
                    (
                        400,
                        "QueueDoesNotExist",
                        "The specified queue does not exist.".to_string()
                    ),
                    "case {}: a refused create must leave no queue, got {status} with {parsed}",
                    row.case
                );
            }
        }

        // The WRITE: the same statement against a queue that already holds a policy, which
        // this operation reports as the limit class it models and leaves in force.
        let router = emulator();
        let name = format!("policy-actions-write-{index}");
        let url = create_ok(&router, &name, &json!({})).await;
        let arn = expected_arn(&name);
        let held = with_statements(&arn, 1);
        let _ = ok(
            &router,
            "SetQueueAttributes",
            json!({"QueueUrl": &url, "Attributes": {"Policy": held}}),
        )
        .await;
        let before = all_attributes(&router, &url).await.get("Policy").cloned();
        assert!(
            before.is_some(),
            "case {}: the queue must hold the policy the setup wrote",
            row.case
        );

        let document = with_actions(&arn, &row.entries);
        let (status, parsed) = call(
            &router,
            "SetQueueAttributes",
            &json!({"QueueUrl": &url, "Attributes": {"Policy": &document}}),
        )
        .await;
        let stored = all_attributes(&router, &url).await.get("Policy").cloned();
        match row.refused_at {
            None => {
                assert_eq!(
                    status, 200,
                    "case {}: a statement inside the ceiling must be stored, got {status} with \
                     {parsed}",
                    row.case
                );
                // The document the queue reports states the very entries the call wrote: the
                // count is not collapsed on the way in either.
                let reported = stored
                    .as_deref()
                    .map(|stored| {
                        serde_json::from_str::<Value>(stored).unwrap_or_else(|error| {
                            panic!(
                                "case {}: the stored policy is not a document: {stored} \
                                 ({error})",
                                row.case
                            )
                        })
                    })
                    .unwrap_or(Value::Null);
                let expected: Value = serde_json::from_str(&document)
                    .expect("the document the row supplied is a document");
                assert_eq!(
                    reported["Statement"][0]["Action"], expected["Statement"][0]["Action"],
                    "case {}: expected the action element the call wrote, got {reported}",
                    row.case
                );
            }
            Some(were_found) => {
                assert_eq!(
                    (status, error_code(&parsed).as_str(), message_of(&parsed)),
                    (403, "OverLimit", actions_message(were_found)),
                    "case {}: expected the count and the ceiling, got {status} with {parsed}",
                    row.case
                );
                assert_eq!(
                    stored, before,
                    "case {}: a refused write must leave the policy as it was",
                    row.case
                );
            }
        }
    }
}

/// The principal count is of DISTINCT principals: entries naming one principal over and over
/// name it once, so a document whose entry count is past the ceiling and whose distinct count
/// is not is served — and the stored document holds each principal once, in the spelling this
/// service stores it in.
#[tokio::test]
async fn repeated_principal_entries_name_one_principal() {
    let router = emulator();
    let root = format!("arn:aws:iam::{}:root", account());

    // (case, the entries one statement names, the `Principal.AWS` the queue reports back)
    let rows: Vec<(&str, Vec<String>, Value)> = vec![
        (
            "sixty entries naming this one account, in both spellings",
            (0..30)
                .flat_map(|_| [root.clone(), account().to_string()])
                .collect(),
            json!(root),
        ),
        (
            "sixty entries naming fifty distinct principals",
            distinct_principals(MAX_PRINCIPALS)
                .into_iter()
                .chain(distinct_principals(10))
                .collect(),
            json!(distinct_principals(MAX_PRINCIPALS)),
        ),
        (
            "fifty entries, each a principal of its own",
            distinct_principals(MAX_PRINCIPALS),
            json!(distinct_principals(MAX_PRINCIPALS)),
        ),
    ];

    for (index, (case, entries, reported)) in rows.into_iter().enumerate() {
        let name = format!("policy-distinct-{index}");
        let arn = expected_arn(&name);
        let url = create_ok(
            &router,
            &name,
            &json!({"Policy": with_principals(&arn, entries)}),
        )
        .await;
        let stored = all_attributes(&router, &url)
            .await
            .get("Policy")
            .cloned()
            .unwrap_or_else(|| panic!("case {case}: the queue reports no Policy"));
        let parsed: Value = serde_json::from_str(&stored)
            .unwrap_or_else(|_| panic!("case {case}: the stored policy is not a document"));
        assert_eq!(
            parsed["Statement"][0]["Principal"]["AWS"], reported,
            "case {case}: expected the distinct principals, got {stored}"
        );
    }
}
