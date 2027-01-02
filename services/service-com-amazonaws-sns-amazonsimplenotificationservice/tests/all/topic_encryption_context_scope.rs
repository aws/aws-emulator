// SPDX-License-Identifier: CC0-1.0

//! WHICH TOPIC the data key a publish asks KMS for is bound to, end to end over the wire
//! through the real `MultiServiceRouter` with KMS mounted on the same engine.
//!
//! The RULE asserted here: Amazon SNS asks KMS for that data key on behalf of ONE topic and
//! says which topic in the encryption context the call carries — the entry `aws:sns:topicArn`,
//! whose value is that topic's ARN exactly as every reader of this service reports it, so a
//! FIFO topic's ARN keeps the `.fifo` its name ends with. A statement of the key's policy
//! conditioned on that entry therefore governs the publishes to the topic it names and no
//! others, whichever way round the condition is written.
//!
//! The rows differ along what the rule generalises over: the topic's KIND (a FIFO topic, whose
//! ARN carries a suffix, and a standard topic whose ARN does not), which SIDE of the condition
//! the topic is on (a `Deny` that stands unless the context names the topic, and an `Allow`
//! that applies only when it does), whether the condition names the entry's VALUE or only its
//! NAME (`kms:EncryptionContext:aws:sns:topicArn` against `kms:EncryptionContextKeys`), and
//! which operation does the publishing (`Publish` and `PublishBatch`, both of which write a
//! message to the topic under the same key).
//!
//! The second rule asserted here is how the refusal of a publish a key policy explicitly
//! DENIES reads: this service relays KMS's own answer, which for a decision KMS published the
//! authorization details of is the sentence naming the principal, the action and the key,
//! then the clause pointing at that detail — the console address and the API to read it from,
//! naming the authorization id it is filed under — then the metadata block an AWS error
//! carries. Only the two opaque per-request ids are this run's own; every other character of
//! it is fixed text or comes from the request and the state.

use serde_json::{json, Value};

use crate::sqs_subscription_delivery::{element, emulator, kms, sns, sns_call, Emulator};
use crate::topic_key_policy_authorization::{
    account, account_principal, administers, given_key, statement,
};
use crate::topics_subscriptions_publish::xml_unescape;

/// The Region every call in this suite is signed for, which is the Region the keys and the
/// topics are minted in — and so the Region whose console a refusal's pointer names.
const REGION: &str = "us-east-1";

/// The name of the encryption-context entry a topic's data key is bound to (Amazon SNS
/// Developer Guide, *Encryption at rest*), which this suite writes key-policy conditions
/// against.
const TOPIC_ARN_ENTRY: &str = "aws:sns:topicArn";

/// The condition key naming one entry of a request's encryption context, which a key policy
/// scoping a key to one topic is written over (KMS's own condition keys).
const CONTEXT_VALUE_KEY: &str = "kms:EncryptionContext:aws:sns:topicArn";

/// The condition key naming the KEYS of a request's encryption context, one value per entry
/// (KMS's own condition keys): what a statement written about the ENTRY rather than about its
/// value compares.
const CONTEXT_KEYS_KEY: &str = "kms:EncryptionContextKeys";

/// The status this service answers a refused `KMS*` class with.
const KMS_REFUSAL_STATUS: u16 = 400;

/// The awsQuery error code of the class a withheld data key is refused in
/// (`smithy_query(query="shape", shape="KMSAccessDeniedException")`).
const KMS_ACCESS_DENIED: &str = "KMSAccessDenied";

/// The KMS action a publish to an encrypted topic is first judged under: the data key the
/// message is sealed with is generated as the message is published.
const GENERATE_DATA_KEY_ACTION: &str = "kms:GenerateDataKey";

/// How many digits the `SequenceNumber` of a FIFO publish carries ("the large, non-consecutive
/// number that Amazon SNS assigns to each message", `Publish`'s own documentation of it, which
/// SNS spells in 20 digits).
const SEQUENCE_NUMBER_DIGITS: usize = 20;

/// The suffix a FIFO topic's name — and so its ARN — ends with.
const FIFO_SUFFIX: &str = ".fifo";

/// A topic called `name`, encrypted under the key `master_key_id` names: its ARN. A name
/// ending in [`FIFO_SUFFIX`] is created as a FIFO topic, which is the kind whose ARN carries
/// that suffix.
async fn given_topic(emulator: &Emulator, name: &str, master_key_id: &str) -> String {
    let mut params: Vec<(&str, &str)> = vec![
        ("Name", name),
        ("Attributes.entry.1.key", "KmsMasterKeyId"),
        ("Attributes.entry.1.value", master_key_id),
    ];
    if name.ends_with(FIFO_SUFFIX) {
        params.push(("Attributes.entry.2.key", "FifoTopic"));
        params.push(("Attributes.entry.2.value", "true"));
    }
    element(&sns(emulator, "CreateTopic", &params).await, "TopicArn")
}

/// What one publishing call answered: its HTTP status, the awsQuery error code (`""` on a
/// success envelope), the refusal sentence it carries (`""` on a success) and the
/// `SequenceNumber` a FIFO publish reports (`""` where the envelope carries none).
struct Answered {
    status: u16,
    code: String,
    message: String,
    sequence_number: String,
}

/// Publish one message to `topic` through the operation `action` names, carrying the FIFO
/// ordering parameters a FIFO topic requires of every publish.
///
/// `deduplication_id` differs per call, so a second publish to the same group is a message of
/// its own rather than a duplicate of the first.
async fn publish(
    emulator: &Emulator,
    action: &str,
    topic: &str,
    deduplication_id: &str,
) -> Answered {
    let fifo = topic.ends_with(FIFO_SUFFIX);
    let mut params: Vec<(&str, &str)> = match action {
        "PublishBatch" => vec![
            ("TopicArn", topic),
            ("PublishBatchRequestEntries.member.1.Id", "one"),
            ("PublishBatchRequestEntries.member.1.Message", "a message"),
        ],
        _ => vec![("TopicArn", topic), ("Message", "a message")],
    };
    if fifo {
        match action {
            "PublishBatch" => {
                params.push(("PublishBatchRequestEntries.member.1.MessageGroupId", "g1"));
                params.push((
                    "PublishBatchRequestEntries.member.1.MessageDeduplicationId",
                    deduplication_id,
                ));
            }
            _ => {
                params.push(("MessageGroupId", "g1"));
                params.push(("MessageDeduplicationId", deduplication_id));
            }
        }
    }
    let (status, text) = sns_call(emulator, action, &params).await;
    if status == 200 {
        return Answered {
            status,
            code: String::new(),
            message: String::new(),
            sequence_number: if fifo {
                element(&text, "SequenceNumber")
            } else {
                String::new()
            },
        };
    }
    Answered {
        status,
        code: xml_unescape(&element(&text, "Code")),
        message: xml_unescape(&element(&text, "Message")),
        sequence_number: String::new(),
    }
}

/// What a publish to one of the row's topics must answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expected {
    /// The condition holds for this topic's context, so the data key is generated and the
    /// message is accepted.
    Served,
    /// It does not, so the publish is refused.
    Denied,
}

/// One row: the key policy under test, and what each of the two topics on that key must
/// answer.
struct Row {
    case: &'static str,
    /// The statements the key's whole policy holds, built from the two topic ARNs.
    policy: fn(&str, &str) -> Vec<Value>,
    /// What a publish to the FIFO topic must answer.
    fifo: Expected,
    /// What a publish to the unsuffixed sibling must answer.
    standard: Expected,
}

/// The rows, each a key policy written over the encryption-context entry and what it admits.
/// `fifo_arn` and `standard_arn` are the two topics' ARNs, which differ only in the suffix.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a Deny that stands unless the context names the FIFO topic",
            policy: |fifo_arn, _| {
                vec![
                    administers(&account()),
                    statement(
                        "Deny",
                        account_principal(&account()),
                        json!(["kms:GenerateDataKey*", "kms:Decrypt"]),
                        "*",
                        Some(json!({
                            "StringNotEquals": {CONTEXT_VALUE_KEY: fifo_arn},
                        })),
                    ),
                ]
            },
            fifo: Expected::Served,
            standard: Expected::Denied,
        },
        Row {
            case: "a Deny that stands unless the context names the unsuffixed topic",
            policy: |_, standard_arn| {
                vec![
                    administers(&account()),
                    statement(
                        "Deny",
                        account_principal(&account()),
                        json!(["kms:GenerateDataKey*", "kms:Decrypt"]),
                        "*",
                        Some(json!({
                            "StringNotEquals": {CONTEXT_VALUE_KEY: standard_arn},
                        })),
                    ),
                ]
            },
            fifo: Expected::Denied,
            standard: Expected::Served,
        },
        Row {
            case: "an Allow that applies only where the context names the FIFO topic",
            policy: |fifo_arn, _| {
                vec![statement(
                    "Allow",
                    account_principal(&account()),
                    json!("kms:*"),
                    "*",
                    Some(json!({"StringEquals": {CONTEXT_VALUE_KEY: fifo_arn}})),
                )]
            },
            fifo: Expected::Served,
            standard: Expected::Denied,
        },
        Row {
            case: "an Allow scoped to the entry's NAME rather than its value",
            policy: |_, _| {
                vec![statement(
                    "Allow",
                    account_principal(&account()),
                    json!("kms:*"),
                    "*",
                    Some(json!({
                        "ForAnyValue:StringEquals": {CONTEXT_KEYS_KEY: [TOPIC_ARN_ENTRY]},
                    })),
                )]
            },
            fifo: Expected::Served,
            standard: Expected::Served,
        },
        Row {
            case: "an Allow scoped to an entry name no publish carries",
            policy: |_, _| {
                vec![statement(
                    "Allow",
                    account_principal(&account()),
                    json!("kms:*"),
                    "*",
                    Some(json!({
                        "ForAnyValue:StringEquals": {CONTEXT_KEYS_KEY: ["aws:sqs:arn"]},
                    })),
                )]
            },
            fifo: Expected::Denied,
            standard: Expected::Denied,
        },
    ]
}

#[tokio::test]
async fn a_publish_names_its_own_topic_in_the_data_keys_encryption_context() {
    let emulator = emulator();

    for (index, row) in rows().into_iter().enumerate() {
        // The two topics are made on a key whose policy still admits the account everything,
        // so creating them is never what the row's own document decides.
        let key = given_key(&emulator, vec![administers(&account())]).await;
        let base = format!("context-scope-{index:02}");
        let fifo_topic = given_topic(&emulator, &format!("{base}{FIFO_SUFFIX}"), &key).await;
        let standard_topic = given_topic(&emulator, &base, &key).await;
        assert_eq!(
            fifo_topic,
            format!("{standard_topic}{FIFO_SUFFIX}"),
            "case {:?}: the two topics must differ only in the FIFO suffix, got {fifo_topic:?} \
             beside {standard_topic:?}",
            row.case
        );

        // The document under test replaces it, once both topics exist.
        kms(
            &emulator,
            "PutKeyPolicy",
            &json!({
                "KeyId": key,
                "PolicyName": "default",
                "Policy": json!({
                    "Version": "2012-10-17",
                    "Statement": (row.policy)(&fifo_topic, &standard_topic),
                })
                .to_string(),
                "BypassPolicyLockoutSafetyCheck": true,
            }),
        )
        .await;

        for (topic, expected) in [(&fifo_topic, row.fifo), (&standard_topic, row.standard)] {
            // Both publishing operations seal their messages under the same key and ask for
            // the same context, so one document decides both.
            for (attempt, action) in ["Publish", "PublishBatch"].into_iter().enumerate() {
                let case = format!("{} / {topic} / {action}", row.case);
                let answered = publish(&emulator, action, topic, &format!("d{attempt}")).await;
                match expected {
                    Expected::Served => {
                        assert_eq!(
                            (answered.status, answered.code.as_str()),
                            (200, ""),
                            "case {case:?}: expected the publish to be served, got {} / {:?}",
                            answered.status,
                            answered.message
                        );
                        if topic.ends_with(FIFO_SUFFIX) {
                            assert!(
                                answered.sequence_number.len() == SEQUENCE_NUMBER_DIGITS
                                    && answered
                                        .sequence_number
                                        .bytes()
                                        .all(|digit| digit.is_ascii_digit()),
                                "case {case:?}: expected a {SEQUENCE_NUMBER_DIGITS}-digit \
                                 SequenceNumber, got {:?}",
                                answered.sequence_number
                            );
                        }
                    }
                    Expected::Denied => {
                        assert_eq!(
                            (answered.status, answered.code.as_str()),
                            (KMS_REFUSAL_STATUS, KMS_ACCESS_DENIED),
                            "case {case:?}: expected the publish to be refused, got {} / {:?}",
                            answered.status,
                            answered.message
                        );
                        assert!(
                            answered.message.contains(&key),
                            "case {case:?}: expected the refusal to name the key it is about, \
                             got {:?}",
                            answered.message
                        );
                    }
                }
            }
        }
    }
}

#[tokio::test]
async fn an_explicitly_denied_publish_relays_kmss_whole_refusal() {
    let emulator = emulator();
    let key = given_key(&emulator, vec![administers(&account())]).await;
    let topic = given_topic(&emulator, "denied-publish", &key).await;
    // The document AWS documents for confining a key to one topic, written for ANOTHER topic's
    // ARN: every publish to this topic is then denied by the statement itself.
    kms(
        &emulator,
        "PutKeyPolicy",
        &json!({
            "KeyId": key,
            "PolicyName": "default",
            "Policy": json!({
                "Version": "2012-10-17",
                "Statement": [
                    administers(&account()),
                    statement(
                        "Deny",
                        account_principal(&account()),
                        json!(["kms:GenerateDataKey*", "kms:Decrypt"]),
                        "*",
                        Some(json!({
                            "StringNotEquals": {CONTEXT_VALUE_KEY: format!("{topic}{FIFO_SUFFIX}")},
                        })),
                    ),
                ],
            })
            .to_string(),
            "BypassPolicyLockoutSafetyCheck": true,
        }),
    )
    .await;

    let answered = publish(&emulator, "Publish", &topic, "d0").await;
    assert_eq!(
        (answered.status, answered.code.as_str()),
        (KMS_REFUSAL_STATUS, KMS_ACCESS_DENIED),
        "expected the publish to be refused, got {} / {:?}",
        answered.status,
        answered.message
    );

    // The whole message, asserted part by part: the fixed text is KMS's own, and every
    // variable part but the two per-request ids comes from the request and the state.
    let principal = ::service_common::caller_principal::ambient_user_arn();
    let sentence = format!(
        "User: {principal} is not authorized to perform: {GENERATE_DATA_KEY_ACTION} on resource: \
         {key} with an explicit deny in a resource-based policy. Go to \
         https://{REGION}.console.aws.amazon.com/iam/home?region={REGION}#/authorization-details/"
    );
    let rest = answered
        .message
        .strip_prefix(sentence.as_str())
        .unwrap_or_else(|| {
            panic!(
                "expected the refusal to open with {sentence:?}, got {:?}",
                answered.message
            )
        });
    let pointer_tail = " for complete details, or call the GetRequestAuthorizationDetails API \
                        with the following authorization id: ";
    let (authorization_id, rest) = rest.split_once(pointer_tail).unwrap_or_else(|| {
        panic!(
            "expected the pointer at the decision's detail to carry {pointer_tail:?}, got {:?}",
            answered.message
        )
    });
    assert!(
        !authorization_id.is_empty()
            && authorization_id
                .bytes()
                .all(|character| character.is_ascii_lowercase() || character.is_ascii_digit()),
        "expected an opaque authorization id in the console address, got \
         {authorization_id:?} in {:?}",
        answered.message
    );
    let block = format!(
        "{authorization_id} (Service: AWSKMS; Status Code: {KMS_REFUSAL_STATUS}; Error Code: \
         AccessDeniedException; Request ID: "
    );
    let request_id = rest
        .strip_prefix(block.as_str())
        .and_then(|tail| tail.strip_suffix("; Proxy: null)"))
        .unwrap_or_else(|| {
            panic!(
                "expected the refusal to name the id a second time and close with the metadata \
                 block ({block:?}…\"; Proxy: null)\"), got {:?}",
                answered.message
            )
        });
    assert!(
        !request_id.is_empty(),
        "expected the refused call's own request id, got {:?}",
        answered.message
    );
}
