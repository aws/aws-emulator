// SPDX-License-Identifier: CC0-1.0

//! Which resource-based policy DOCUMENTS this service attaches, end to end over the wire:
//! `PutResourcePolicy` -> `GetResourcePolicy`.
//!
//! RULE: a `Policy` is an authorization document this service would have to enforce on one of
//! ITS resources ("It must include the identity of the principal and the actions allowed on this
//! resource", `PutResourcePolicyInput$Policy`), so a document outside what it can enforce is
//! refused with the modelled `InvalidArgumentException` and NOTHING is attached — the resource
//! still reads as the empty document. What it can enforce: every statement declares the elements
//! a grant needs (a policy version, an effect, an action, a principal and the resource the grant
//! is about) and none of the elements it cannot enumerate a grant from (the action's
//! complement); every action it names is one of this service's own, named in full rather than by
//! a wildcard; and the resource it names is the resource the document is attached to.
//!
//! The refusal states WHICH clause was broken: the element's own name for a missing or
//! prohibited one, the language's sentence for a version string outside the versions it defines,
//! and — for what a statement SAYS — the place that statement begins at in the document as it was
//! sent, with the fault that statement earns.
//!
//! The recorded flow this was derived from attaches fourteen such documents to one stream and
//! reads the stream's policy back after each. The rows below span what the rule generalises
//! over: which clause the document breaks, which element carries the fault, which statement of a
//! document carries it, how the document is written (one line and several), and which resource
//! KIND the ARN names.
//!
//! Every case drives the real awsJson1_1 request path, so the statuses, codes and messages
//! asserted here are the ones a client sees.

use serde_json::{json, Value};

use crate::channel_lifecycle::on_demand_stream;
use crate::resource_policies::{assert_refused, get, put, reported_policy};
use crate::stream_tags::{Emulator, REGION};

/// The modelled error a document this service cannot attach is refused with.
const INVALID_ARGUMENT: &str = "InvalidArgumentException";

/// What a read reports for a resource carrying no policy, which every refused attach leaves
/// behind.
const EMPTY_DOCUMENT: &str = "{}";

/// The fixed text every sentence this validation states opens with, written out here rather than
/// borrowed from the crate so the wording itself is what these cases pin.
const PREFIX: &str = "Policy validation error: ";

/// A document that IS attached, naming `arn` as the resource its one statement is about.
fn well_formed(arn: &str) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": "Readers",
            "Effect": "Allow",
            "Principal": { "AWS": "arn:aws:iam::111122223333:root" },
            "Action": ["kinesis:GetRecords", "kinesis:GetShardIterator"],
            "Resource": arn,
        }],
    })
}

/// The sentence a document missing the element `element` earns.
fn missing(element: &str) -> String {
    format!("{PREFIX}Missing required field {element}")
}

/// The sentence a statement whose fault is `fault` earns, naming where that statement begins in
/// `policy` as it was sent: the 1-based line its opening brace sits on and the 1-based column
/// inside that line.
fn invalid_statement(policy: &str, fault: &str) -> String {
    let opening = policy
        .find("\"Statement\"")
        .and_then(|at| policy[at..].find('{').map(|brace| at + brace))
        .unwrap_or_default();
    let line = policy[..opening].matches('\n').count() + 1;
    let column = policy[..opening]
        .rfind('\n')
        .map_or(opening, |newline| opening - newline - 1)
        + 1;
    format!("{PREFIX}Resource policy contains invalid statement at line {line}, column {column}: {fault}")
}

/// The fault a statement naming actions this service cannot grant from a resource policy earns.
fn invalid_actions(actions: &[&str]) -> String {
    format!(
        "The resource policy cannot contain invalid actions: [{}].",
        actions.join(", ")
    )
}

/// One row: what a failing assertion calls it, the document sent, and the sentence it earns.
struct Refused {
    case: &'static str,
    policy: String,
    says: String,
}

/// Every document class this validation refuses, each otherwise the document [`well_formed`]
/// builds for `arn`.
fn refused_documents(arn: &str) -> Vec<Refused> {
    let without = |element: &str| {
        let mut document = well_formed(arn);
        document["Statement"][0]
            .as_object_mut()
            .expect("the statement")
            .remove(element);
        document.to_string()
    };
    let with_action = |action: Value| {
        let mut document = well_formed(arn);
        document["Statement"][0]["Action"] = action;
        document.to_string()
    };
    let no_version = {
        let mut document = well_formed(arn);
        document
            .as_object_mut()
            .expect("the document")
            .remove("Version");
        document.to_string()
    };
    let unknown_version = {
        let mut document = well_formed(arn);
        document["Version"] = json!("2012-10-18");
        document.to_string()
    };
    let empty_statement = json!({ "Version": "2012-10-17", "Statement": [] }).to_string();
    let not_action = {
        let mut document = well_formed(arn);
        document["Statement"][0]["NotAction"] = json!(["kinesis:PutRecord"]);
        document.to_string()
    };
    let empty_action = with_action(json!([]));
    let foreign = with_action(json!(["logs:PutLogEvents"]));
    let resource_wildcard = {
        let mut document = well_formed(arn);
        document["Statement"][0]["Resource"] = json!("*");
        document.to_string()
    };
    let second_statement_at_fault = {
        let mut document = well_formed(arn);
        let mut second = document["Statement"][0].clone();
        second["Sid"] = json!("Writers");
        second["Action"] = json!("kinesis:Put*");
        document["Statement"] = json!([document["Statement"][0].clone(), second]);
        document.to_string()
    };
    let over_several_lines = serde_json::to_string_pretty(&{
        let mut document = well_formed(arn);
        document["Statement"][0]["Resource"] = json!("*");
        document
    })
    .expect("a document renders");
    let every_action = with_action(json!(["kinesis:*"]));
    let action_prefix = with_action(json!("kinesis:Get*"));
    let any_action = with_action(json!(["*"]));
    vec![
        Refused {
            case: "no version element",
            says: missing("Version"),
            policy: no_version,
        },
        Refused {
            case: "a version the language does not define",
            says: format!("{PREFIX}The policy must contain a valid version string"),
            policy: unknown_version,
        },
        Refused {
            case: "a statement list holding no statement",
            says: format!("{PREFIX}Could not parse the policy: Statement is empty!"),
            policy: empty_statement,
        },
        Refused {
            case: "a statement declaring no effect",
            says: missing("Effect"),
            policy: without("Effect"),
        },
        Refused {
            case: "a statement naming no action",
            says: missing("Action"),
            policy: without("Action"),
        },
        Refused {
            case: "a statement whose action list is empty",
            says: format!("{PREFIX}Missing required field Action cannot be empty!"),
            policy: empty_action,
        },
        Refused {
            case: "a statement naming no principal",
            says: missing("Principal"),
            policy: without("Principal"),
        },
        Refused {
            case: "a statement naming no resource",
            says: missing("Resource"),
            policy: without("Resource"),
        },
        Refused {
            case: "a statement carrying the action's complement",
            says: format!("{PREFIX}Has prohibited field NotAction"),
            policy: not_action,
        },
        Refused {
            case: "every action of this service",
            says: invalid_statement(&every_action, &invalid_actions(&["kinesis:*"])),
            policy: every_action,
        },
        Refused {
            case: "a prefix of this service's actions",
            says: invalid_statement(&action_prefix, &invalid_actions(&["kinesis:Get*"])),
            policy: action_prefix,
        },
        Refused {
            case: "every action there is",
            says: invalid_statement(&any_action, &invalid_actions(&["*"])),
            policy: any_action,
        },
        Refused {
            case: "another service's action",
            says: invalid_statement(
                &foreign,
                "Action field includes AWS services that are inconsistent with specified vendor",
            ),
            policy: foreign,
        },
        Refused {
            case: "a resource other than the one it is attached to",
            says: invalid_statement(
                &resource_wildcard,
                "The resource policy's resource must be the same as the resource ARN.",
            ),
            policy: resource_wildcard,
        },
        Refused {
            // The fault in the SECOND statement: the location names where the document's
            // statements begin, and the fault is the one that statement earns.
            case: "a wildcard action in the second statement",
            says: invalid_statement(
                &second_statement_at_fault,
                &invalid_actions(&["kinesis:Put*"]),
            ),
            policy: second_statement_at_fault,
        },
        Refused {
            // The same fault in a document written over SEVERAL LINES: the location is read off
            // the text as it was sent, so the line is the line the statement sits on.
            case: "a document written over several lines",
            says: invalid_statement(
                &over_several_lines,
                "The resource policy's resource must be the same as the resource ARN.",
            ),
            policy: over_several_lines,
        },
    ]
}

/// Every refused document leaves the resource carrying NO policy: the attach is refused with the
/// sentence its own clause earns, and the read that follows reports the empty document.
#[tokio::test]
async fn a_document_this_service_cannot_enforce_is_refused_and_attaches_nothing() {
    let emulator = Emulator::new();
    let arn = on_demand_stream(&emulator, "policy-statement-validation").await;

    for Refused { case, policy, says } in refused_documents(&arn) {
        let (status, response) = put(&emulator, REGION, &arn, &policy).await;
        assert_refused(case, status, &response, INVALID_ARGUMENT, &says);

        let (status, read) = get(&emulator, REGION, &arn).await;
        assert_eq!(
            reported_policy(case, status, &read),
            EMPTY_DOCUMENT,
            "case {case}: a refused attach must leave the resource carrying no policy, got {read}"
        );
    }
}

/// The documents this service DOES attach, over every resource kind a `ResourceARN` may name: a
/// stream and a consumer registered with it each take their own, and each read reports what was
/// attached.
#[tokio::test]
async fn a_document_this_service_can_enforce_is_attached_to_every_resource_kind() {
    let emulator = Emulator::new();
    let stream = on_demand_stream(&emulator, "policy-statement-accepted").await;
    let registered = emulator
        .ok(
            "consumer",
            "RegisterStreamConsumer",
            &json!({ "StreamARN": stream, "ConsumerName": "statement-validation" }),
        )
        .await;
    let consumer = registered
        .get("Consumer")
        .and_then(|consumer| consumer.get("ConsumerARN"))
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("the registration must carry a ConsumerARN, got {registered}"))
        .to_string();

    for (case, arn) in [("a stream", &stream), ("a registered consumer", &consumer)] {
        // (case, the document sent, the document a read then reports). The rows differ along the
        // policy version declared, how the elements are written (one value or a list of them),
        // the case the effect is written in, the statement count, and the whitespace the document
        // carries. A document is reported BYTE FOR BYTE apart from what this service keeps in one
        // form of its own — a one-element list of a string-or-array element, and the effect, whose
        // spelling is the one the policy language defines
        // ([`crate::resource_policy_principal_form`] walks the collapse).
        let documents: Vec<(&str, String, String)> = vec![
            (
                "the document as written",
                well_formed(arn).to_string(),
                well_formed(arn).to_string(),
            ),
            ("the legacy policy version", {
                let mut document = well_formed(arn);
                document["Version"] = json!("2008-10-17");
                document.to_string()
            }, {
                let mut document = well_formed(arn);
                document["Version"] = json!("2008-10-17");
                document.to_string()
            }),
            ("one action written as the value itself", {
                let mut document = well_formed(arn);
                document["Statement"][0]["Action"] = json!("kinesis:DescribeStreamSummary");
                document.to_string()
            }, {
                let mut document = well_formed(arn);
                document["Statement"][0]["Action"] = json!("kinesis:DescribeStreamSummary");
                document.to_string()
            }),
            ("an effect written in lower case", {
                let mut document = well_formed(arn);
                document["Statement"][0]["Effect"] = json!("allow");
                document.to_string()
            }, well_formed(arn).to_string()),
            ("the other effect, in upper case", {
                let mut document = well_formed(arn);
                document["Statement"][0]["Effect"] = json!("DENY");
                document.to_string()
            }, {
                let mut document = well_formed(arn);
                document["Statement"][0]["Effect"] = json!("Deny");
                document.to_string()
            }),
            // A list of ONE value of an element the policy language types as "String or Array
            // of strings" is reported as that string, which is
            // [`crate::resource_policy_principal_form`]'s rule.
            ("the resource written as a list of one", {
                let mut document = well_formed(arn);
                document["Statement"][0]["Resource"] = json!([arn]);
                document.to_string()
            }, well_formed(arn).to_string()),
            ("two statements, each about this resource", {
                let mut document = well_formed(arn);
                let mut second = document["Statement"][0].clone();
                second["Sid"] = json!("Writers");
                second["Effect"] = json!("Deny");
                second["Action"] = json!("kinesis:PutRecord");
                document["Statement"] = json!([document["Statement"][0].clone(), second]);
                document.to_string()
            }, {
                let mut document = well_formed(arn);
                let mut second = document["Statement"][0].clone();
                second["Sid"] = json!("Writers");
                second["Effect"] = json!("Deny");
                second["Action"] = json!("kinesis:PutRecord");
                document["Statement"] = json!([document["Statement"][0].clone(), second]);
                document.to_string()
            }),
            (
                "a document written over several lines",
                serde_json::to_string_pretty(&well_formed(arn)).expect("a document renders"),
                serde_json::to_string_pretty(&well_formed(arn)).expect("a document renders"),
            ),
        ];
        for (document_case, policy, reported) in documents {
            let label = format!("{case}: {document_case}");
            let (status, response) = put(&emulator, REGION, arn, &policy).await;
            assert_eq!(
                status, 200,
                "case {label}: expected the attach to be served, got {status} with body \
                 {response}"
            );
            let (status, read) = get(&emulator, REGION, arn).await;
            assert_eq!(
                reported_policy(&label, status, &read),
                reported,
                "case {label}: expected the document the attach carried, got {read}"
            );
        }
    }
}
