// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the SENTENCE an operation on a resource OF a function answers when
//! the `FunctionName`/`Qualifier` pair it was given reaches nothing, and for the ARN a
//! refusal that names the function carries.
//!
//! The rule under test: **a 404's message belongs to the resource the OPERATION is asked
//! about, not to the resolution it ran.** Three of them here:
//!
//! 1. an operation asked for a resource OF a qualifier that has none to act on answers THAT
//!    resource's sentence whether the function, the qualifier or only the resource is
//!    missing, because all three are the same condition for it: the read and the delete of an
//!    asynchronous-invocation configuration name the configuration
//!    (`The function <ARN>:<qualifier> doesn't have an EventInvokeConfig`), while the read and
//!    the delete of a function URL, and the write of a function's recursive-loop setting,
//!    answer Lambda's canonical sentence, which names no resource at all;
//! 2. an operation whose subject IS the function AT a version names the ARN the request
//!    ADDRESSED: the fixed `Function not found: ` followed by the function's ARN in this
//!    endpoint's Region, qualified by exactly the qualifier the pair named — the unpublished
//!    version's own label included where a caller spelled it out — and unqualified only where
//!    the pair named no qualifier at all;
//! 3. the `function:` resource type is an OPTIONAL group of every one of these members'
//!    patterns (`smithy_query(query="operation", operation="PutFunctionRecursionConfig")`:
//!    `…(\d{12}:)?(function:)?([a-zA-Z0-9-_]+)$`), so a full ARN that leaves it out reaches
//!    the same function as one that carries it.
//!
//! The rows differ along what the rules generalise over: WHICH operation asked (seven, across
//! five API dates and four methods); WHAT is missing (a function nothing created, a version
//! nobody published, an alias the function does not have, a function that exists and holds
//! none of the resource); WHICH documented `FunctionName` form named it (bare name, the
//! `function:` prefix form, the partial ARN, the full ARN, the full ARN with no resource
//! type); WHERE the qualifier travels (the `Qualifier` parameter, the `name:qualifier` suffix,
//! nowhere); and WHICH qualifier it is (an alias name, a version number, the unpublished
//! version named explicitly). Two controls keep the table honest: a pair that DOES resolve is
//! served by the operations whose subject is the function, and every documented form of one
//! name writes and reads back the same function's setting.
//!
//! Nothing here waits on a clock: every answer is produced on the request path.

use std::sync::Arc;

use serde_json::{json, Value};

use crate::event_source_mappings::{call, create_function, router_on, Answer};

/// The Region the shared harness's credential scope names, which is the one this endpoint
/// serves.
const REGION: &str = "us-east-1";

/// The account id every emulator ARN carries (`engine::EMULATOR_ACCOUNT_ID`).
const ACCOUNT: &str = "000000000000";

/// The label the unpublished version is stored and spelled under.
const LATEST: &str = "$LATEST";

/// The wire error code every row's refusal carries (each operation's modelled
/// `ResourceNotFoundException`, `httpError` 404).
const NOT_FOUND: &str = "ResourceNotFoundException";

/// Lambda's canonical sentence for a resource that does not exist: the WHOLE message, naming
/// neither the resource kind nor the identifier the request carried.
const CANONICAL_NOT_FOUND: &str = "The resource you requested does not exist.";

/// The fixed text of the sentence that names the function it could not find.
const NOT_FOUND_PREFIX: &str = "Function not found: ";

/// The function this suite holds, so a row can address a version and an alias it does not
/// have, and a resource nobody created on it.
const HELD: &str = "subres-held";

/// A name no function of this store is held under.
const ABSENT: &str = "subres-absent";

/// An alias name no function of this suite ever created.
const MISSING_ALIAS: &str = "staging";

/// A version number no function of this suite ever published.
const MISSING_VERSION: &str = "9";

/// The unqualified ARN of `name` in this endpoint's Region, as every emulator ARN spells one.
fn function_arn(name: &str) -> String {
    format!("arn:aws:lambda:{REGION}:{ACCOUNT}:function:{name}")
}

/// Which sentence an operation words for a pair that reached no resource.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sentence {
    /// The asynchronous-invocation configuration's own, naming the ARN the pair addressed.
    Configuration,
    /// [`CANONICAL_NOT_FOUND`], naming nothing of the request.
    Canonical,
    /// [`NOT_FOUND_PREFIX`] followed by the ARN the pair addressed.
    AddressedFunction,
}

/// What an operation's own `Qualifier` member admits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Addressing {
    /// No `Qualifier` member at all: the identifier is an `UnqualifiedFunctionName`.
    FunctionOnly,
    /// `Qualifier` (`^(|[a-zA-Z0-9$_-]+)$`), which admits every version, alias and `$LATEST`.
    AnyQualifier,
    /// `FunctionUrlQualifier` (`^((?!^\d+$)^[0-9a-zA-Z-_]+$)$`,
    /// `smithy_query(query="shape", shape="FunctionUrlQualifier")`), which admits an alias
    /// name but neither a pure version number nor `$LATEST`.
    UrlQualifier,
}

/// One operation under test, with the URI it is bound at and the sentence it words.
struct Operation {
    name: &'static str,
    method: &'static str,
    /// The operation's bound URI up to the `{FunctionName}` label.
    prefix: &'static str,
    /// What follows that label in the same URI.
    suffix: &'static str,
    /// The request body, for the one operation that takes one.
    body: Option<&'static str>,
    sentence: Sentence,
    addressing: Addressing,
    /// Whether this operation still refuses a pair that DOES resolve to a version: the four
    /// operations on a resource nobody created on it do, while the ones whose subject is the
    /// function itself serve the resolved version.
    refuses_when_resolved: bool,
}

impl Operation {
    /// This operation addressed at the pair `reference`/`qualifier`.
    fn uri(&self, reference: &str, qualifier: Option<&str>) -> String {
        let query = qualifier.map_or_else(String::new, |named| format!("?Qualifier={named}"));
        format!("{}/{reference}{}{query}", self.prefix, self.suffix)
    }

    /// The body this operation sends, as JSON.
    fn body(&self) -> Value {
        self.body.map_or(Value::Null, |body| {
            serde_json::from_str(body).unwrap_or(Value::Null)
        })
    }

    /// Whether this operation's `Qualifier` member admits the qualifier a row names.
    fn admits(&self, named: Option<&str>) -> bool {
        match (self.addressing, named) {
            (_, None) => true,
            (Addressing::FunctionOnly, Some(_)) => false,
            (Addressing::AnyQualifier, Some(_)) => true,
            (Addressing::UrlQualifier, Some(named)) => {
                named != LATEST && !named.bytes().all(|byte| byte.is_ascii_digit())
            }
        }
    }
}

/// The seven operations under test, each with the sentence its own resource gets.
const OPERATIONS: &[Operation] = &[
    Operation {
        name: "GetFunctionEventInvokeConfig",
        method: "GET",
        prefix: "/2019-09-25/functions",
        suffix: "/event-invoke-config",
        body: None,
        sentence: Sentence::Configuration,
        addressing: Addressing::AnyQualifier,
        refuses_when_resolved: true,
    },
    Operation {
        name: "DeleteFunctionEventInvokeConfig",
        method: "DELETE",
        prefix: "/2019-09-25/functions",
        suffix: "/event-invoke-config",
        body: None,
        sentence: Sentence::Configuration,
        addressing: Addressing::AnyQualifier,
        refuses_when_resolved: true,
    },
    Operation {
        name: "GetFunctionUrlConfig",
        method: "GET",
        prefix: "/2021-10-31/functions",
        suffix: "/url",
        body: None,
        sentence: Sentence::Canonical,
        addressing: Addressing::UrlQualifier,
        refuses_when_resolved: true,
    },
    Operation {
        name: "DeleteFunctionUrlConfig",
        method: "DELETE",
        prefix: "/2021-10-31/functions",
        suffix: "/url",
        body: None,
        sentence: Sentence::Canonical,
        addressing: Addressing::UrlQualifier,
        refuses_when_resolved: true,
    },
    Operation {
        name: "PutFunctionRecursionConfig",
        method: "PUT",
        prefix: "/2024-08-31/functions",
        suffix: "/recursion-config",
        body: Some(r#"{"RecursiveLoop":"Terminate"}"#),
        sentence: Sentence::Canonical,
        addressing: Addressing::FunctionOnly,
        refuses_when_resolved: false,
    },
    Operation {
        name: "GetFunctionConfiguration",
        method: "GET",
        prefix: "/2015-03-31/functions",
        suffix: "/configuration",
        body: None,
        sentence: Sentence::AddressedFunction,
        addressing: Addressing::AnyQualifier,
        refuses_when_resolved: false,
    },
    Operation {
        name: "GetRuntimeManagementConfig",
        method: "GET",
        prefix: "/2021-07-20/functions",
        suffix: "/runtime-management-config",
        body: None,
        sentence: Sentence::AddressedFunction,
        addressing: Addressing::AnyQualifier,
        refuses_when_resolved: false,
    },
];

/// One row: the pair a request addresses, and what it reaches.
struct Target {
    label: &'static str,
    /// The `FunctionName` the request carries.
    reference: String,
    /// The `Qualifier` query parameter, when the row sends one.
    qualifier: Option<&'static str>,
    /// The function the reference names, which every expected ARN is built from.
    function: &'static str,
    /// The qualifier the pair NAMES — from the reference or from the parameter — and `None`
    /// where it names none.
    named: Option<&'static str>,
    /// Whether the pair resolves to a version this store holds, so only the resource OF it is
    /// missing.
    resolves: bool,
}

/// Every row of the table; see the module documentation for the dimensions.
fn targets() -> Vec<Target> {
    vec![
        Target {
            label: "a function nothing created, named bare",
            reference: ABSENT.to_string(),
            qualifier: None,
            function: ABSENT,
            named: None,
            resolves: false,
        },
        Target {
            label: "a function nothing created, in the function: prefix form",
            reference: format!("function:{ABSENT}"),
            qualifier: None,
            function: ABSENT,
            named: None,
            resolves: false,
        },
        Target {
            label: "a function nothing created, as a partial ARN",
            reference: format!("{ACCOUNT}:function:{ABSENT}"),
            qualifier: None,
            function: ABSENT,
            named: None,
            resolves: false,
        },
        Target {
            label: "a function nothing created, as a full ARN of this Region",
            reference: function_arn(ABSENT),
            qualifier: None,
            function: ABSENT,
            named: None,
            resolves: false,
        },
        Target {
            label: "a function nothing created, as a full ARN carrying no resource type",
            reference: format!("arn:aws:lambda:{REGION}:{ACCOUNT}:{ABSENT}"),
            qualifier: None,
            function: ABSENT,
            named: None,
            resolves: false,
        },
        Target {
            label: "a function nothing created, the unpublished version named explicitly",
            reference: ABSENT.to_string(),
            qualifier: Some(LATEST),
            function: ABSENT,
            named: Some(LATEST),
            resolves: false,
        },
        Target {
            label: "a function nothing created, an alias in the Qualifier parameter",
            reference: ABSENT.to_string(),
            qualifier: Some(MISSING_ALIAS),
            function: ABSENT,
            named: Some(MISSING_ALIAS),
            resolves: false,
        },
        Target {
            label: "a function nothing created, an alias inside the FunctionName",
            reference: format!("{ABSENT}:{MISSING_ALIAS}"),
            qualifier: None,
            function: ABSENT,
            named: Some(MISSING_ALIAS),
            resolves: false,
        },
        Target {
            label: "a function nothing created, a version in the Qualifier parameter",
            reference: ABSENT.to_string(),
            qualifier: Some(MISSING_VERSION),
            function: ABSENT,
            named: Some(MISSING_VERSION),
            resolves: false,
        },
        Target {
            label: "an alias the held function does not have",
            reference: HELD.to_string(),
            qualifier: Some(MISSING_ALIAS),
            function: HELD,
            named: Some(MISSING_ALIAS),
            resolves: false,
        },
        Target {
            label: "a version the held function never published",
            reference: HELD.to_string(),
            qualifier: Some(MISSING_VERSION),
            function: HELD,
            named: Some(MISSING_VERSION),
            resolves: false,
        },
        Target {
            label: "the held function's unpublished version, holding none of the resources",
            reference: HELD.to_string(),
            qualifier: None,
            function: HELD,
            named: None,
            resolves: true,
        },
        Target {
            label: "the held function's unpublished version named explicitly",
            reference: HELD.to_string(),
            qualifier: Some(LATEST),
            function: HELD,
            named: Some(LATEST),
            resolves: true,
        },
    ]
}

/// The ARN a refusal that names the function carries: the function's own ARN qualified by
/// exactly the qualifier the pair named, and unqualified only where it named none.
fn addressed_arn(function: &str, named: Option<&str>) -> String {
    match named {
        Some(named) => format!("{}:{named}", function_arn(function)),
        None => function_arn(function),
    }
}

/// The whole message `operation` must answer for `row`.
fn expected_message(operation: &Operation, row: &Target) -> String {
    match operation.sentence {
        Sentence::Configuration => format!(
            "The function {}:{} doesn't have an EventInvokeConfig",
            function_arn(row.function),
            row.named.unwrap_or(LATEST)
        ),
        Sentence::Canonical => CANONICAL_NOT_FOUND.to_string(),
        Sentence::AddressedFunction => {
            format!("{NOT_FOUND_PREFIX}{}", addressed_arn(row.function, row.named))
        }
    }
}

/// The rule: each operation words the sentence of the resource IT is asked about, and the
/// refusals that name the function carry the qualifier the pair named.
#[tokio::test]
async fn each_operation_words_the_sentence_of_the_resource_it_was_asked_about() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    create_function(&router, HELD).await;

    for row in targets() {
        for operation in OPERATIONS {
            if !operation.admits(row.named) {
                continue;
            }
            let answer: Answer = call(
                &router,
                operation.method,
                &operation.uri(&row.reference, row.qualifier),
                &operation.body(),
            )
            .await;
            let case = format!("{} on {}", operation.name, row.label);

            // The control half: a pair that resolves is SERVED by the operations whose
            // subject is the function itself, so the refusals below are about the resource
            // each operation was asked for rather than about the resolution.
            if row.resolves && !operation.refuses_when_resolved {
                assert!(
                    answer.status < 400,
                    "case {case:?}: a pair that resolves must be served, got {} {}",
                    answer.status,
                    answer.text()
                );
                continue;
            }

            let expected = expected_message(operation, &row);
            assert_eq!(
                answer.status,
                404,
                "case {case:?}: expected the modelled 404, got {} {}",
                answer.status,
                answer.text()
            );
            assert!(
                answer.error_code().contains(NOT_FOUND),
                "case {case:?}: expected {NOT_FOUND}, got {:?}",
                answer.error_code()
            );
            let reported = message(&answer);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {expected:?}, got {reported:?}"
            );
        }
    }
}

/// The third rule: every documented form of one function's name — the `function:` resource
/// type left out of the full ARN included — reaches the same function, so a setting written
/// through one form is read back through another.
#[tokio::test]
async fn every_documented_name_form_reaches_the_same_function() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    create_function(&router, HELD).await;

    // (case, the `FunctionName` the write carries, the setting it writes — alternating, so
    // each row's read back proves THAT row's write landed)
    let forms: Vec<(&str, String, &str)> = vec![
        ("the bare name", HELD.to_string(), "Allow"),
        (
            "the function: prefix form",
            format!("function:{HELD}"),
            "Terminate",
        ),
        (
            "the partial ARN",
            format!("{ACCOUNT}:function:{HELD}"),
            "Allow",
        ),
        ("the full ARN", function_arn(HELD), "Terminate"),
        (
            "the full ARN with no resource type",
            format!("arn:aws:lambda:{REGION}:{ACCOUNT}:{HELD}"),
            "Allow",
        ),
    ];

    for (case, reference, setting) in forms {
        let written = call(
            &router,
            "PUT",
            &format!("/2024-08-31/functions/{reference}/recursion-config"),
            &json!({ "RecursiveLoop": setting }),
        )
        .await;
        assert_eq!(
            (written.status, written.string("RecursiveLoop")),
            (200, Some(setting.to_string())),
            "case {case:?}: expected PutFunctionRecursionConfig to answer the setting it \
             stored, got {} {}",
            written.status,
            written.text()
        );

        // Read back through the BARE name: one record, however it was addressed.
        let read = call(
            &router,
            "GET",
            &format!("/2024-08-31/functions/{HELD}/recursion-config"),
            &Value::Null,
        )
        .await;
        assert_eq!(
            (read.status, read.string("RecursiveLoop")),
            (200, Some(setting.to_string())),
            "case {case:?}: expected the stored setting back through the bare name, got {} {}",
            read.status,
            read.text()
        );

        // And the configuration read reaches the same function through that form.
        let configuration = call(
            &router,
            "GET",
            &format!("/2015-03-31/functions/{reference}/configuration"),
            &Value::Null,
        )
        .await;
        assert_eq!(
            (configuration.status, configuration.string("FunctionName")),
            (200, Some(HELD.to_string())),
            "case {case:?}: expected GetFunctionConfiguration to report {HELD:?}, got {} {}",
            configuration.status,
            configuration.text()
        );
    }
}

/// The `Message` of a refusal, under either spelling the model's error shapes give it.
fn message(answer: &Answer) -> String {
    answer
        .string("Message")
        .or_else(|| answer.string("message"))
        .unwrap_or_else(|| answer.text())
}
