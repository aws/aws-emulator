// SPDX-License-Identifier: CC0-1.0

//! The form a Kinesis resource policy's string-or-array ELEMENTS are stored and reported in, end
//! to end over the wire: `PutResourcePolicy` -> `GetResourcePolicy`.
//!
//! RULE: the IAM JSON policy language types a statement's `Action`/`NotAction`,
//! `Resource`/`NotResource` and each entry of its `Principal`/`NotPrincipal` map ("the identity
//! of the principal and the actions allowed on this resource",
//! `PutResourcePolicyInput$Policy`) as "String or Array of strings", so a list holding exactly
//! one of them and that one alone say the same thing — and Kinesis keeps ONE of the two forms: a
//! one-element list of any of those elements is stored, and read back, as the string it holds.
//! The rest of the submitted document is the caller's own text and round-trips unchanged: the
//! whitespace between its tokens, its member order, its statement count (so a lone statement
//! keeps its one-element `Statement` array), a list of several values or of none, and the list
//! form of every element the language does not type that way (a `Condition` key's values
//! included). The stored form is a FIXED POINT, so a client that reads the policy back to
//! compare it with what it intends to set finds no difference, and putting back what it read
//! stores the same document again.
//!
//! The recorded flows this was derived from attach ONE document whose `Principal.AWS`, or whose
//! `Action`, is a one-element array to a stream and to a registered consumer, and read it back —
//! each one row of the table below. The rows differ along what the rule generalises over: WHICH
//! element carries the list (`Action`, `Resource`, `NotResource`, and the `AWS`, `Service`,
//! `Federated` and `CanonicalUser` entries of `Principal`/`NotPrincipal`), how many
//! values the list holds (one collapses; none and several do not), the form the value is written
//! in (a role ARN, an account id, an account root ARN, the wildcard), the whitespace the
//! document carries, the statement count, and whether an element the language types otherwise
//! carries a one-element list of its own. The resource KIND the ARN names is its own case.
//!
//! The wire harness, the stream builders and the policy helpers are [`crate::stream_tags`]',
//! [`crate::channel_lifecycle`]' and [`crate::resource_policies`]', reused rather than copied.

use serde_json::Value;

use crate::channel_lifecycle::on_demand_stream;
use crate::resource_policies::{get, put, reported_policy};
use crate::stream_tags::{Emulator, REGION};

/// One row: what a failing assertion calls it, the document the attach carries, and the
/// document a read must then report.
struct Row {
    case: &'static str,
    submitted: &'static str,
    stored: &'static str,
}

/// The placeholder every row writes the resource it is attached to as: a resource policy of this
/// service names THAT resource in its statements ([`crate::resource_policy_statement_validation`]
/// walks that rule), and the ARN carries the Region and the account this emulator serves, so it
/// is substituted when the row is attached.
pub(crate) const RESOURCE_PLACEHOLDER: &str = "<RESOURCE-ARN>";

/// The documents the rule is checked over, each naming the resource it is attached to as
/// [`RESOURCE_PLACEHOLDER`]. Every principal named in them is CALLER DATA — the accounts are the
/// ones AWS's own policy documentation writes its examples with (`111122223333`,
/// `444455556666`), and no resource of this emulator has to exist for a policy to name them.
fn rows() -> Vec<Row> {
    vec![
        // The recorded shape: one statement whose `Principal.AWS` is a one-element array
        // holding a role ARN, and whose `Action` list holds two actions.
        Row {
            case: "a one-element AWS list holding a role ARN",
            submitted: r#"{"Version":"2012-10-17","Statement":[{"Sid":"ReaderDescribesStream","Effect":"Allow","Principal":{"AWS":["arn:aws:iam::111122223333:role/reader"]},"Action":["kinesis:DescribeStreamSummary","kinesis:ListShards"],"Resource":"<RESOURCE-ARN>"}]}"#,
            stored: r#"{"Version":"2012-10-17","Statement":[{"Sid":"ReaderDescribesStream","Effect":"Allow","Principal":{"AWS":"arn:aws:iam::111122223333:role/reader"},"Action":["kinesis:DescribeStreamSummary","kinesis:ListShards"],"Resource":"<RESOURCE-ARN>"}]}"#,
        },
        // The same list holding the OTHER spellings a principal may be written in: the bare
        // account id, the account's root ARN, and the wildcard.
        Row {
            case: "a one-element AWS list holding a bare account id",
            submitted: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"AWS":["111122223333"]},"Action":"kinesis:GetRecords","Resource":"<RESOURCE-ARN>"}]}"#,
            stored: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"AWS":"111122223333"},"Action":"kinesis:GetRecords","Resource":"<RESOURCE-ARN>"}]}"#,
        },
        Row {
            case: "a one-element AWS list holding an account root ARN",
            submitted: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"AWS":["arn:aws:iam::444455556666:root"]},"Action":"kinesis:GetRecords","Resource":"<RESOURCE-ARN>"}]}"#,
            stored: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"AWS":"arn:aws:iam::444455556666:root"},"Action":"kinesis:GetRecords","Resource":"<RESOURCE-ARN>"}]}"#,
        },
        Row {
            case: "a one-element AWS list holding the wildcard",
            submitted: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"AWS":["*"]},"Action":"kinesis:GetRecords","Resource":"<RESOURCE-ARN>"}]}"#,
            stored: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"AWS":"*"},"Action":"kinesis:GetRecords","Resource":"<RESOURCE-ARN>"}]}"#,
        },
        // Every entry the principal map may carry, each typed "String or Array of strings" by
        // the policy language.
        Row {
            case: "a one-element list under each principal type",
            submitted: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"AWS":["arn:aws:iam::111122223333:role/reader"],"Service":["firehose.amazonaws.com"],"Federated":["accounts.google.com"],"CanonicalUser":["79a59df900b949e55d96a1e698fbacedfd6e09d98eacf8f8d5218e7cd47ef2be"]},"Action":"kinesis:GetRecords","Resource":"<RESOURCE-ARN>"}]}"#,
            stored: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"AWS":"arn:aws:iam::111122223333:role/reader","Service":"firehose.amazonaws.com","Federated":"accounts.google.com","CanonicalUser":"79a59df900b949e55d96a1e698fbacedfd6e09d98eacf8f8d5218e7cd47ef2be"},"Action":"kinesis:GetRecords","Resource":"<RESOURCE-ARN>"}]}"#,
        },
        // The COMPLEMENT spelling names a principal exactly as the plain one does, beside the
        // principal the statement grants to.
        Row {
            case: "a one-element list under NotPrincipal",
            submitted: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"AWS":"*"},"NotPrincipal":{"AWS":["arn:aws:iam::111122223333:role/reader"]},"Action":["kinesis:DescribeStream"],"Resource":"<RESOURCE-ARN>"}]}"#,
            stored: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"AWS":"*"},"NotPrincipal":{"AWS":"arn:aws:iam::111122223333:role/reader"},"Action":"kinesis:DescribeStream","Resource":"<RESOURCE-ARN>"}]}"#,
        },
        // A list of SEVERAL principals says something a bare string cannot, so it keeps its
        // list form.
        Row {
            case: "a principal list of two keeps its list form",
            submitted: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"AWS":["arn:aws:iam::111122223333:root","arn:aws:iam::444455556666:root"]},"Action":"kinesis:GetRecords","Resource":"<RESOURCE-ARN>"}]}"#,
            stored: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"AWS":["arn:aws:iam::111122223333:root","arn:aws:iam::444455556666:root"]},"Action":"kinesis:GetRecords","Resource":"<RESOURCE-ARN>"}]}"#,
        },
        // A principal already written as the string, beside an `Action` list of one that
        // collapses, and a statement whose every element is already the stored form.
        Row {
            case: "a one-element Action list beside a principal already written as the string",
            submitted: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"AWS":"arn:aws:iam::111122223333:root"},"Action":["kinesis:GetRecords"],"Resource":"<RESOURCE-ARN>"},{"Effect":"Deny","Principal":"*","Action":"kinesis:DeleteStream","Resource":"<RESOURCE-ARN>"}]}"#,
            stored: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"AWS":"arn:aws:iam::111122223333:root"},"Action":"kinesis:GetRecords","Resource":"<RESOURCE-ARN>"},{"Effect":"Deny","Principal":"*","Action":"kinesis:DeleteStream","Resource":"<RESOURCE-ARN>"}]}"#,
        },
        // The recorded shape of this issue's flow: a lone `Action` array with the principal and
        // the resource already written as strings.
        Row {
            case: "a one-element Action list alone in the document",
            submitted: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"AWS":"arn:aws:iam::111122223333:root"},"Action":["kinesis:DescribeStreamSummary"],"Resource":"<RESOURCE-ARN>"}]}"#,
            stored: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"AWS":"arn:aws:iam::111122223333:root"},"Action":"kinesis:DescribeStreamSummary","Resource":"<RESOURCE-ARN>"}]}"#,
        },
        // Every other element the language types as "String or Array of strings" collapses the
        // same way — the resource lists and the complement spellings of both.
        Row {
            case: "a one-element Resource list",
            submitted: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"AWS":["arn:aws:iam::111122223333:role/reader"]},"Action":["kinesis:GetRecords"],"Resource":["<RESOURCE-ARN>"],"Condition":{"StringEquals":{"aws:SourceVpce":["vpce-0a1b2c3d"]}}}]}"#,
            stored: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"AWS":"arn:aws:iam::111122223333:role/reader"},"Action":"kinesis:GetRecords","Resource":"<RESOURCE-ARN>","Condition":{"StringEquals":{"aws:SourceVpce":["vpce-0a1b2c3d"]}}}]}"#,
        },
        // The complement spelling of the resource collapses the same way. (`NotAction` has no
        // row: a resource policy of this service may not carry it at all, which is
        // [`crate::resource_policy_statement_validation`]'s rule.)
        Row {
            case: "a one-element NotResource list",
            submitted: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"AWS":"*"},"Action":["kinesis:GetRecords","kinesis:ListShards"],"Resource":"<RESOURCE-ARN>","NotResource":["<RESOURCE-ARN>"]}]}"#,
            stored: r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"AWS":"*"},"Action":["kinesis:GetRecords","kinesis:ListShards"],"Resource":"<RESOURCE-ARN>","NotResource":"<RESOURCE-ARN>"}]}"#,
        },
        // Two statements, each carrying its own principal form: a collapse in one leaves the
        // other alone, and the statement count never changes.
        Row {
            case: "two statements, one collapsing and one not",
            submitted: r#"{"Version":"2012-10-17","Statement":[{"Sid":"Readers","Effect":"Allow","Principal":{"AWS":["arn:aws:iam::111122223333:role/reader"]},"Action":"kinesis:GetRecords","Resource":"<RESOURCE-ARN>"},{"Sid":"Writers","Effect":"Allow","Principal":{"AWS":["arn:aws:iam::111122223333:role/writer","arn:aws:iam::444455556666:role/writer"]},"Action":"kinesis:PutRecord","Resource":"<RESOURCE-ARN>"}]}"#,
            stored: r#"{"Version":"2012-10-17","Statement":[{"Sid":"Readers","Effect":"Allow","Principal":{"AWS":"arn:aws:iam::111122223333:role/reader"},"Action":"kinesis:GetRecords","Resource":"<RESOURCE-ARN>"},{"Sid":"Writers","Effect":"Allow","Principal":{"AWS":["arn:aws:iam::111122223333:role/writer","arn:aws:iam::444455556666:role/writer"]},"Action":"kinesis:PutRecord","Resource":"<RESOURCE-ARN>"}]}"#,
        },
        // A pretty-printed document: its whitespace is the caller's own and survives, while the
        // whitespace INSIDE the collapsed list goes with the brackets it sat in.
        Row {
            case: "pretty-printed text keeps its whitespace and still collapses",
            submitted: "{\n  \"Version\": \"2012-10-17\",\n  \"Statement\": [\n    {\n      \"Effect\": \"Allow\",\n      \"Principal\": {\n        \"AWS\": [\n          \"arn:aws:iam::111122223333:role/reader\"\n        ]\n      },\n      \"Action\": [\n        \"kinesis:ListShards\"\n      ],\n      \"Resource\": \"<RESOURCE-ARN>\"\n    }\n  ]\n}\n",
            stored: "{\n  \"Version\": \"2012-10-17\",\n  \"Statement\": [\n    {\n      \"Effect\": \"Allow\",\n      \"Principal\": {\n        \"AWS\": \"arn:aws:iam::111122223333:role/reader\"\n      },\n      \"Action\": \"kinesis:ListShards\",\n      \"Resource\": \"<RESOURCE-ARN>\"\n    }\n  ]\n}\n",
        },
        // A principal whose own text carries something that LOOKS like a list: it is a string
        // value, so nothing inside it is read as a principal list.
        Row {
            case: "text inside a string is never read as a principal list",
            submitted: r#"{"Version":"2012-10-17","Statement":[{"Sid":"\"AWS\":[\"spoofed\"]","Effect":"Allow","Principal":{"AWS":["arn:aws:iam::111122223333:root"]},"Action":"kinesis:GetRecords","Resource":"<RESOURCE-ARN>"}]}"#,
            stored: r#"{"Version":"2012-10-17","Statement":[{"Sid":"\"AWS\":[\"spoofed\"]","Effect":"Allow","Principal":{"AWS":"arn:aws:iam::111122223333:root"},"Action":"kinesis:GetRecords","Resource":"<RESOURCE-ARN>"}]}"#,
        },
    ]
}

/// The document `arn`'s policy reads as, asserting the read was served.
async fn read_policy(emulator: &Emulator, case: &str, arn: &str) -> String {
    let (status, response) = get(emulator, REGION, arn).await;
    reported_policy(case, status, &response)
}

/// Attach `policy` to `arn`, asserting the attach was served at all.
async fn attach(emulator: &Emulator, case: &str, arn: &str, policy: &str) {
    let (status, response) = put(emulator, REGION, arn, policy).await;
    assert_eq!(
        status, 200,
        "case {case}: expected PutResourcePolicy to answer 200, got {status} with body \
         {response}"
    );
}

/// Every document of the table is attached to one stream in turn, and each read reports it with
/// its one-element principal lists written as the principals they name and every other byte as
/// the attach carried it. The reported document is a fixed point: putting it back stores the
/// very same bytes, and the parsed document says what the submitted one said.
#[tokio::test]
async fn a_lone_principal_is_reported_as_the_principal_it_names() {
    let emulator = Emulator::new();
    let arn = on_demand_stream(&emulator, "policy-principal-form").await;

    for Row {
        case,
        submitted,
        stored,
    } in rows()
    {
        // The resource the row names is the one it is attached to, which is why the rows write
        // it as a placeholder ([`RESOURCE_PLACEHOLDER`]).
        let submitted = &submitted.replace(RESOURCE_PLACEHOLDER, &arn);
        let stored = &stored.replace(RESOURCE_PLACEHOLDER, &arn);
        attach(&emulator, case, &arn, submitted).await;
        let reported = read_policy(&emulator, case, &arn).await;
        assert_eq!(
            reported, *stored,
            "case {case}: expected the stored form of the submitted document, got {reported:?}"
        );

        // Collapsing a one-element list changes nothing the policy language reads: the
        // document still names the very same principals, actions and statements.
        let submitted_values: Value = serde_json::from_str(submitted)
            .unwrap_or_else(|error| panic!("case {case}: the submitted row must be JSON: {error}"));
        let reported_values: Value = serde_json::from_str(&reported).unwrap_or_else(|error| {
            panic!("case {case}: the reported document must be JSON: {error}")
        });
        assert_eq!(
            statement_count(&reported_values),
            statement_count(&submitted_values),
            "case {case}: the statement count must not change, got {reported:?}"
        );
        assert_eq!(
            principals(&reported_values),
            principals(&submitted_values),
            "case {case}: the principals named must not change, got {reported:?}"
        );

        // A client that puts back what it read stores the same document again.
        attach(&emulator, case, &arn, &reported).await;
        let again = read_policy(&emulator, case, &arn).await;
        assert_eq!(
            again, *stored,
            "case {case}: the stored form must be a fixed point, got {again:?}"
        );
    }
}

/// How many statements a document holds, however its `Statement` element is written: a lone
/// statement object counts as one, exactly as a one-element array of it does.
fn statement_count(document: &Value) -> usize {
    match document.get("Statement") {
        Some(Value::Array(statements)) => statements.len(),
        Some(_) => 1,
        None => 0,
    }
}

/// Every principal each statement of `document` names, as the policy language reads them: one
/// entry per statement, principal type and value, so a list of one and the bare string read
/// alike.
fn principals(document: &Value) -> Vec<(usize, String, Vec<String>)> {
    let statements = match document.get("Statement") {
        Some(Value::Array(statements)) => statements.clone(),
        Some(statement) => vec![statement.clone()],
        None => Vec::new(),
    };
    let mut named = Vec::new();
    for (index, statement) in statements.iter().enumerate() {
        for element in ["Principal", "NotPrincipal"] {
            match statement.get(element) {
                Some(Value::String(wildcard)) => {
                    named.push((index, element.to_string(), vec![wildcard.clone()]));
                }
                Some(Value::Object(types)) => {
                    for (kind, value) in types {
                        named.push((index, format!("{element}.{kind}"), strings(value)));
                    }
                }
                _ => {}
            }
        }
    }
    named
}

/// The values a "String or Array of strings" element names: the one string it holds, or every
/// string its list holds.
fn strings(value: &Value) -> Vec<String> {
    match value {
        Value::String(one) => vec![one.clone()],
        Value::Array(many) => many
            .iter()
            .map(|entry| entry.as_str().unwrap_or_default().to_string())
            .collect(),
        _ => Vec::new(),
    }
}

/// The rule holds for every resource kind a `ResourceARN` may name, not for a data stream
/// alone: a registered consumer's policy is stored and reported in the same form, and each
/// resource keeps its own document.
#[tokio::test]
async fn a_consumers_policy_keeps_the_same_principal_form() {
    let emulator = Emulator::new();
    let stream = on_demand_stream(&emulator, "policy-principal-form-consumer").await;
    let registered = emulator
        .ok(
            "consumer",
            "RegisterStreamConsumer",
            &serde_json::json!({ "StreamARN": stream, "ConsumerName": "principal-form" }),
        )
        .await;
    let consumer = registered
        .get("Consumer")
        .and_then(|consumer| consumer.get("ConsumerARN"))
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("the registration must carry a ConsumerARN, got {registered}"))
        .to_string();

    let row = &rows()[0];
    let submitted = row.submitted.replace(RESOURCE_PLACEHOLDER, &consumer);
    let stored = row.stored.replace(RESOURCE_PLACEHOLDER, &consumer);
    attach(&emulator, "consumer", &consumer, &submitted).await;
    let reported = read_policy(&emulator, "consumer", &consumer).await;
    assert_eq!(
        reported, stored,
        "case consumer: expected the stored form of the submitted document, got {reported:?}"
    );

    // The stream it was registered with carries its own document, in that same form.
    let stream_document = format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Principal":{{"AWS":["arn:aws:iam::444455556666:role/writer"]}},"Action":"kinesis:PutRecord","Resource":"{stream}"}}]}}"#
    );
    attach(&emulator, "stream", &stream, &stream_document).await;
    let reported = read_policy(&emulator, "stream", &stream).await;
    assert_eq!(
        reported,
        format!(
            r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Principal":{{"AWS":"arn:aws:iam::444455556666:role/writer"}},"Action":"kinesis:PutRecord","Resource":"{stream}"}}]}}"#
        ),
        "case stream: expected the stored form of the stream's own document, got {reported:?}"
    );
    let consumer_again = read_policy(&emulator, "consumer after the stream's attach", &consumer).await;
    assert_eq!(
        consumer_again, stored,
        "case consumer: the stream's own attach must leave the consumer's document alone, got \
         {consumer_again:?}"
    );
}
